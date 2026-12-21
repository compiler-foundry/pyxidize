# Changelog

All notable changes to Pyxidize are listed here. Versions follow
[Semantic Versioning](https://semver.org).

## 0.1.0 (2026-12-21)

The first release: a library-first compiler from a statically typed subset
of Python 1.0.1 to readable Rust and native binaries.

- Tokenizer and parser following Python 1.0.1's grammar and tokenizer rules
  (tab size 8, inconsistent dedent, single-quoted strings, line joining).
- Constructs outside the profile are recognised and named (`E5xx`); syntax
  from later Pythons is identified (`E2xx`).
- Semantic analysis: scopes and `global`, definite assignment, and type
  inference by unification for ints, ASCII strings and procedures.
- Rust generation: one function per Python function, `// py N:` comments,
  a JSON source map, deterministic output, and a runtime module copied into
  each project (checked 64-bit arithmetic with floor division, `print` soft
  spaces, expression-statement printing, 1.0.1-style tracebacks).
- Explicit Rust bindings, with a demonstration crate.
- Compiler events, with JSON Lines output.
- CLI: `check`, `emit`, `build`, with a safe overwrite policy.
- Documentation as an mdBook, and the `pyxidize-primer` agent skill.
