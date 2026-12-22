---
name: pyxidize-primer
description: >
  Primer for working with Pyxidize, the compiler from a restricted subset of
  Python 1.0.1 to Rust. Use when writing, checking, compiling or debugging
  Python 1.0.1 programs with Pyxidize; when reading its diagnostics (codes
  E101-E525); when declaring Rust bindings (bindings.json); when reading its
  compiler events; or when changing the Pyxidize code base itself. Triggers
  on: "pyxidize", "compile Python 1.0.1 to Rust", "Python 1 to Rust",
  "pyxidize check/emit/build", an error like "error[E401]".
license: MIT
metadata:
  version: 0.1.0
  repository: https://github.com/compiler-foundry/pyxidize
---

# Pyxidize primer

Pyxidize turns a Python 1.0.1 script into a Cargo project and a native
binary. It accepts a **statically typed subset**: ints (i64), strings,
functions, `if`/`elif`/`else`, `while`/`else`, `print`; 0.2.0 (in
development) adds lists, `for` loops, indexing and slicing.

## The five rules that matter most

1. **It is Python 1.0.1, not modern Python.** Single-quoted strings only, no
   `True`/`False` (use `1`/`0`), no `**`, no `+=`, `print` is a statement,
   `/` on ints is floor division, and a bare expression statement prints its
   value.
2. **One type per name.** Every variable, parameter and result is int, str,
   a list of one type, or None (procedures only). Types are inferred;
   nothing is guessed.
3. **Check before you build.** `pyxidize check FILE` is fast and prints every
   diagnostic; fix those first.
4. **Never invent semantics.** Behaviour comes from the 1.0.1 sources or is
   a recorded profile decision. Do not use a modern Python interpreter as
   the reference.
5. **Do not overwrite.** `--out-dir` must be new, empty or written by
   Pyxidize before; `--events FILE` must not exist.

## Commands

```sh
pyxidize check prog.py                       # diagnostics only
pyxidize emit  prog.py --out-dir out/prog    # write the Cargo project
pyxidize build prog.py --out-dir out/prog    # build; prints the binary path
#   --bindings bindings.json   --events events.jsonl (or -)   --debug
```

## Where the details are

| Need | Read |
|---|---|
| What the language accepts and means | [references/language.md](references/language.md) |
| A diagnostic code and how to fix it | [references/diagnostics.md](references/diagnostics.md) |
| Calling Rust functions from Python | [references/bindings.md](references/bindings.md) |
| Using the library, events, generated code | [references/library-and-events.md](references/library-and-events.md) |
| Changing Pyxidize itself | [references/contributing.md](references/contributing.md) |
| Ready-to-adapt programs | [examples/](examples/) |

The full manual is the mdBook in the repository's `docs/` folder.
