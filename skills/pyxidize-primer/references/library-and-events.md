# Library, events and generated code

## Stages

```rust
let src = pyxidize::SourceFile::new("p.py", text);
let module = pyxidize::parse(&src, &mut obs)?;              // syntax::ast::Module
let typed = pyxidize::analyze(&module, &bindings, &mut obs)?; // semantics::TypedModule
let project = pyxidize::generate(&typed, &src, &Default::default(), &mut obs);
pyxidize::host::write_and_build(&project, dir, &mut pyxidize::host::FsProjectWriter,
    &mut pyxidize::host::CargoBuildHost::default(), pyxidize::host::BuildProfile::Release)?;
```

`pyxidize::check` = parse + analyze; `pyxidize::compile` = all but build.
Errors are `Diagnostics`; `render(&src)` formats them.

## Events

Observers: `NoopObserver`, `CollectingObserver`, `JsonLinesObserver`.
Kinds: `parsing_completed`, `unsupported_construct`, `type_resolved` (with a
reason), `function_analysis_completed`, `binding_resolved`,
`representation_selected`, `generation_completed`. Schema:
`schemas/event.jtd.json`.

## Generated project

`Cargo.toml`, `src/main.rs` (one Rust fn per Python fn, `run()` for the
module, `// py N:` comments), `src/pyxidize_rt.rs` (runtime), and
`pyxidize-map.json` (source map). Globals used by functions are
`Option<T>` fields of `Globals`; others are locals of `run()`.
