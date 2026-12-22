# Changelog

All notable changes to Pyxidize are listed here. Versions follow
[Semantic Versioning](https://semver.org).

## Unreleased: 0.2.0 (in development on `wip`)

Loops and lists. Profile `pyxidize-0.2`.

- Lists of one type, shared between names as in 1.0.1: displays, indexing,
  slicing, item and slice assignment, `+`, `*`, comparison, and the seven
  1.0.1 list methods.
- `for` loops over lists, strings and `range()`, with `else`, reading the
  sequence by index each time as 1.0.1's `FOR_LOOP` does.
- Strings as sequences: indexing, slicing, iteration, `in`/`not in`.
- Built-ins `ord()`, `chr()` and `range()`; `len()` and `str()` take lists.
- Backquote string conversion.
- Strings are byte strings (decision D22); non-ASCII literals are accepted.
- Structural type inference (`list of T`), with deferred constraints for
  operations that work on both strings and lists.
- New diagnostics `E405`, `E407`, `E525`; `E504`, `E519` and `E521` are
  retired.
- Run-time `IndexError`, `ValueError` and `TypeError` with 1.0.1's messages.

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
