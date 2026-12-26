# Architecture

## Where this is going

The long-term goal of Pyxidize is to compile **any Python 1.0.1-era script
into a native Rust binary**, and, along the way, to grow a family of reusable
Rust libraries for implementing dynamic languages: tokenizers with
historical fidelity, typed and untyped intermediate representations, a
dynamic value runtime, and *compilation profiles* that decide how each
dynamic feature is represented in Rust.

Version 0.1.0 is deliberately small. It compiles a statically typed subset
(see [the language profile](../language/profile.md)) so that every stage exists,
is tested and is replaceable. Nothing in it blocks the larger goal:

- The front end (tokenizer, parser, syntax tree) already follows the full
  1.0.1 grammar and *recognises* every construct it does not yet compile.
  Growing it means turning `E5xx` rejections into syntax nodes.
- Representation choices live in the analyzer's output and in the
  [profile](https://github.com/compiler-foundry/pyxidize/blob/main/src/profile.rs), not in the generator. A second profile can
  map values to a dynamic `Value` type instead of `i64`/`String`.
- The generated program carries its own runtime module. A dynamic runtime
  crate can replace it without touching the front end.

### Path to running real 1.0.1 scripts

1. **Dynamic value runtime** (`pyxidize-runtime` crate): `Value` = None,
   int, long, float, str, tuple, list, dict, function, class, instance,
   module; exceptions as `Result<Value, PyErr>` (1.0.1 exceptions are
   strings).
2. **Dynamic profile**: lower every function to Rust over `Value`; keep
   static inference as an optimisation (unboxed `i64` where provable), not a
   rule.
3. **Statements and modules**: `for`, `try`/`except`/`finally`, `raise`,
   classes, imports of compiled modules.
4. **Standard library**: compile the pure-Python modules of 1.0.1's `Lib/`
   with Pyxidize itself; write only the C modules (`sys`, `posix`, `time`,
   `math`, `strop`, `regex`, `marshal`, …) in Rust.
5. **`eval`/`exec`**: an interpreter for strings at run time, built from the
   same front end.
6. **Measure**: the share of 1.0.1's `Lib/test` and `Demo/` scripts that
   compile and give the same output as the 1994 interpreter.

## Stages

```
source text ──► tokenize ──► parse ──► syntax tree (ast)
                                          │
                     bindings ──────────► analyze ──► typed module (tir)
                                                          │
                                               generate ──► GeneratedProject
                                                                 │
                                          host: write files ──► cargo build ──► binary
```

Each arrow is a public function. Each stage can be used alone:

| Stage | Function | Input | Output |
|---|---|---|---|
| Parse | `pyxidize::parse` | `SourceFile` | `syntax::ast::Module` or `Diagnostics` |
| Analyze | `pyxidize::analyze` | `Module`, `BindingSet` | `semantics::TypedModule` or `Diagnostics` |
| Generate | `pyxidize::generate` | `TypedModule`, `SourceFile`, `GenOptions` | `codegen::GeneratedProject` (plain data) |
| Build | `host::write_and_build` | `GeneratedProject`, directory, adapters | `BuildOutput` |

`pyxidize::check` and `pyxidize::compile` chain the first two or three
stages.

## Modules

| Module | Concern | Depends on |
|---|---|---|
| `source` | Source files, byte spans, line and column | — |
| `diagnostics` | Errors and warnings with codes and rendering | `source` |
| `events` | Compiler events and observers | `source` |
| `syntax` | Tokens, tokenizer, parser, syntax tree | `source`, `diagnostics`, `events` |
| `semantics` | Types, typed representation, analysis and inference | `syntax`, `bindings` |
| `profile` | The named set of representation decisions | — |
| `bindings` | Explicit Rust bindings and their JSON manifest | `semantics::ValueType` |
| `codegen` | Rust and Cargo generation, source map, runtime template | `semantics`, `profile` |
| `host` | Ports and adapters: filesystem writer, Cargo builder | `codegen` |
| `main.rs` | The CLI: argument parsing, terminal output | everything, as a client |

Since 0.14.0 the files of `source`, `diagnostics` and `syntax`, and the
table of built-in module members (`semantics::modules`), live in
`src/runtime/`: the runtime's interpreter for `exec` reads code with the
same parser (D55), and the compiler includes the same files.

Domain modules (`syntax`, `semantics`, `codegen`) never touch the
filesystem, start processes, read arguments or print. The CLI and the host
adapters do.

### Ports and adapters

`host` defines two ports:

- `ProjectSink`: where generated files go. `FsProjectWriter` writes to disk
  under the overwrite policy (a missing, empty, or pyxidize-written
  directory; anything else is refused).
- `BuildHost`: how a project becomes a binary. `CargoBuildHost` runs
  `cargo build --offline` with the target directory inside the project.

Tests and other tools can supply their own implementations.

### Events

Each stage reports decisions to an `Observer` passed by generic parameter:
`parsing_completed`, `unsupported_construct`, `type_resolved` (with the
reason, such as "inferred from integer literal at line 2, column 5"),
`function_analysis_completed`, `binding_resolved`,
`representation_selected` and `generation_completed`. Observers provided:
`NoopObserver`, `CollectingObserver` (tests and tools), and
`JsonLinesObserver` (the CLI's `--events`). The JSON format is described by
[`schemas/event.jtd.json`](https://github.com/compiler-foundry/pyxidize/blob/main/schemas/event.jtd.json) (JSON Type Definition,
RFC 8927). Events are not stored and there is no run-time tracing.

### Generated programs

A generated project contains:

- `Cargo.toml`: a standalone package (its own `[workspace]`) with path
  dependencies for bindings only, so it builds offline (since 0.15.0, a
  program that imports `mpz` or `dbm` also turns on that module's crates
  in the runtime copy, D56);
- `src/main.rs`: one Rust function per Python function, `run()` for the
  module body, and `main()`; every statement is preceded by a
  `// py N: source text` comment;
- `pyxidize-runtime/`: a copy of the `pyxidize-runtime` crate (checked
  arithmetic, lists, `print` soft spaces, string conversion, tracebacks,
  the `exec` interpreter, and the C modules, whose objects are one
  `Value::Native` kind from `native.rs`, D56), whose source the compiler
  embeds from `src/runtime/` (decision D26);
- `pyxidize-map.json`: the source map (generated line → Python line and
  column; schema in `schemas/source-map.jtd.json`);
- `.pyxidize-generated`: the marker that allows later regeneration.

Generation is deterministic: no hash-map iteration order reaches the
output, and the same input gives byte-identical files.

## Extracting crates later

The modules are shaped to become crates when a second user appears:

- `pyxidize-syntax` (source, diagnostics, tokenizer, parser, AST): useful
  alone for tools that read 1.0.1 code; since 0.14.0 these files are
  already part of `pyxidize-runtime`, which uses them for `exec`;
- `pyxidize-runtime`: done in 0.3.0 (`runtime/` in the workspace; the
  dynamic `Value` runtime grows there);
- `pyxidize-codegen` with profiles as plug-ins;
- `pyxidize` keeps the CLI and the stage-chaining API.

Until then one crate keeps changes cheap.
