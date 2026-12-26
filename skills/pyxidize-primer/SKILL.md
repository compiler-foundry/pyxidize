---
name: pyxidize-primer
description: >
  Primer for working with Pyxidize, the compiler from a restricted subset of
  Python 1.0.1 to Rust. Use when writing, checking, compiling or debugging
  Python 1.0.1 programs with Pyxidize; when reading its diagnostics (codes
  E101-E533); when declaring Rust bindings (bindings.json); when reading its
  compiler events; or when changing the Pyxidize code base itself. Triggers
  on: "pyxidize", "compile Python 1.0.1 to Rust", "Python 1 to Rust",
  "pyxidize check/emit/build", an error like "error[E401]".
license: MIT
metadata:
  version: 0.15.0
  repository: https://github.com/compiler-foundry/pyxidize
---

# Pyxidize primer

Pyxidize turns a Python 1.0.1 script into a Cargo project and a native
binary. It accepts ints (i64), strings, functions, `if`/`elif`/`else`,
`while`/`else`, `print`, lists, `for` loops, indexing and slicing (0.2.0),
tuples, dictionaries and `None` as a value (0.3.0), and exceptions, floats,
long integers and `%` formatting (0.4.0), and classes, your own modules,
`string`, `math` and `sys` (0.5.0), and `lambda`, `map`, `filter`, `reduce`, `apply`,
`*args`, unpacking and `del` (0.6.0), and files, `sys.stdout`, `os`,
`time`, `getopt` and `glob` (0.7.0), and `regex`, `regsub`, `struct` and
`array` (0.8.0), and `getattr`, `setattr`, `hasattr`, `dir`, `__dict__`,
`eval` and `input` (0.9.0), and `is`, bitwise operators, `type`, `cmp`,
`min`, `max`, operator methods such as `__add__` and faster number
variables (0.10.0), and 1.0.1's rules for names, `def` and `class`
anywhere, checked against a real 1.0.1 (0.11.0), and imports that run
when reached, modules as objects and full tracebacks (0.12.0), and the
`access` statement (0.13.0), `exec`, `execfile` and `compile` run by
an interpreter in the binary (0.14.0), and the first wave of 1.0.1's C
modules, with `mpz` and `dbm` on Rust crates (0.15.0). Everything
since 0.3.0 needs
**dynamic mode**: a program that does not fit the typed rules is
compiled with run-time checked values instead
(`--mode auto`, the default; `--mode typed` keeps 0.2.0's strictness).

## The five rules that matter most

1. **It is Python 1.0.1, not modern Python.** No triple-quoted strings, no
   `True`/`False` (use `1`/`0`), no `**`, no `+=`, `print` is a statement,
   `/` on ints is floor division, and a bare expression statement prints its
   value.
2. **One type per name, or dynamic mode.** In typed mode every variable,
   parameter and result is int, str, a list of one type, or None
   (procedures only), inferred and never guessed. In 0.3.0 a program that
   breaks this compiles in dynamic mode, where errors show at run time;
   `pyxidize check` prints which mode it picked.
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
