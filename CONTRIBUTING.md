# Contributing to Pyxidize

Pyxidize is a solo project today, and contributions are welcome. The aim is
a fully working Rust front end for Python 1, then 2.x and 3.x; see the
[README](https://github.com/compiler-foundry/pyxidize/blob/main/README.md) for the vision and [architecture](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/internals/architecture.md) for
the path.

## Setting up

```sh
asdf install          # uses .tool-versions; any Rust >= 1.85 works
cargo test            # unit, integration and end-to-end tests
```

The end-to-end tests generate Rust projects and build them with Cargo, so
they need `cargo` on the `PATH`. They build offline.

Before sending a change:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## How the code is organised

Stages are separate modules with plain-data boundaries: `syntax` (tokens,
parser, AST), `semantics` (resolution, inference, typed representation),
`codegen` (Rust and Cargo generation), `host` (filesystem and Cargo
adapters), and `main.rs` (the CLI). Domain modules never touch the
filesystem, processes or the terminal. See
[architecture](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/internals/architecture.md).

## Semantics come from 1.0.1, not from modern Python

When adding or changing behaviour:

1. Find what Python 1.0.1 does in its sources or manual (see
   [historical reference](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/internals/historical-reference.md)), and cite
   the file in a comment or test.
2. If Pyxidize does something else on purpose, record it in
   [decisions](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/internals/decisions.md) and tag the rule **[profile]** in
   [profile](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/language/profile.md).
3. Mark test expectations as **[1.0.1]** or **[profile]** (see
   `tests/run.rs`).

Do not use a modern Python interpreter to decide expected output.

## Adding a language feature

A typical path, for example `for` loops:

1. Parser: turn the `E5xx` rejection into an AST node.
2. Analyzer: resolve names, add constraints, extend the typed representation.
3. Generator: emit Rust; extend `src/codegen/template/pyxidize_rt.rs` if the
   runtime needs support.
4. Events: report any new representation decision.
5. Tests: parsing, typing and an end-to-end program with its expected output.
6. Docs: the language profile and, if relevant, a decision record.

## Diagnostics

Codes are stable: never reuse one for a different meaning. Ranges are listed
in [diagnostics](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/language/diagnostics.md).
Messages say what is wrong in plain words, and a note says why or what to do
instead.

## Generated code

Keep generated Rust readable and deterministic: no hash-map iteration order
in output, a `// py N:` comment for every statement, and no dependency of
generated programs on the compiler crate.
