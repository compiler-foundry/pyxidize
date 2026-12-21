# Using the library

Pyxidize is library-first: the CLI is a thin layer over four stages that can
be used on their own.

```rust
use pyxidize::{SourceFile, bindings::BindingSet, events::CollectingObserver};

let src = SourceFile::new("hello.py", "print 'hello', 6 * 7\n");
let mut events = CollectingObserver::new();

// 1. Parse: source text to a syntax tree.
let module = pyxidize::parse(&src, &mut events)?;

// 2. Analyze: names, types and flow checks, to a typed representation.
let typed = pyxidize::analyze(&module, &BindingSet::new(), &mut events)?;

// 3. Generate: a Cargo project as plain data.
let project = pyxidize::generate(&typed, &src, &Default::default(), &mut events);
println!("{}", project.main_rs());
```

Stages 1 and 2 return `Result<_, Diagnostics>`. `Diagnostics::render` formats
them with the source line, as the CLI does.

## Building

Writing files and running Cargo are host operations, behind two ports in
`pyxidize::host`:

```rust
use pyxidize::host::{BuildProfile, CargoBuildHost, FsProjectWriter, write_and_build};

let out = write_and_build(
    &project,
    std::path::Path::new("out/hello"),
    &mut FsProjectWriter,
    &mut CargoBuildHost::default(),
    BuildProfile::Release,
)?;
println!("binary: {}", out.binary.display());
```

`ProjectSink` and `BuildHost` are traits, so tests and other tools can supply
their own.

## Shortcuts

- `pyxidize::check(&src, &bindings, &mut obs)` parses and analyzes.
- `pyxidize::compile(&src, &bindings, &options, &mut obs)` also generates.

## The data types

| Type | Module | What it holds |
|---|---|---|
| `SourceFile`, `Span` | `source` | Text, line starts; byte ranges with line and column |
| `Module` | `syntax::ast` | The syntax tree (serializable to JSON) |
| `TypedModule` | `semantics::tir` | Globals with storage, functions with typed parameters and locals, typed statements |
| `GeneratedProject` | `codegen` | Files (path and contents) and the source map |
| `Diagnostic` | `diagnostics` | Code, message, span and notes |
| `CompilerEvent` | `events` | One decision |
