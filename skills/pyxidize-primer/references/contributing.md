# Changing Pyxidize

- Layout: `src/runtime/syntax` (lexer, parser, AST, shared with the
  runtime's `exec` interpreter since 0.14.0), `src/semantics` (analysis,
  inference, typed IR), `src/codegen` (Rust generation and the runtime
  template in `template/`), `src/host` (filesystem and Cargo adapters),
  `src/main.rs` (CLI). Domain modules never do I/O.
- Adding a construct: parser node (replacing its `E5xx`), analyzer
  constraints and typed IR, generator and runtime, events, tests
  (`tests/parsing.rs`, `tests/typing.rs`, `tests/run.rs`), docs.
- Semantics: cite the 1.0.1 source file; tag test expectations `[1.0.1]` or
  `[profile]`; record deliberate differences in
  `docs/src/internals/decisions.md`.
- Diagnostic codes are stable; never reuse one.
- Before a commit: `cargo fmt --check`, `cargo clippy --all-targets -- -D
  warnings`, `cargo test` (end-to-end tests run `cargo` offline).
- Generated code must stay deterministic and readable.
