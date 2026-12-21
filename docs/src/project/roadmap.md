# Roadmap

Pyxidize grows from the typed subset of 0.1.0 toward the real goal: running
any Python 1.0.1-era script as a native Rust binary. The next four releases
take it there in steps. Each one keeps the same pipeline (parse, analyze,
generate, build), the same diagnostics style, and the rule that behaviour
comes from Python 1.0.1, not from modern Python.

This is a plan, not a promise of dates. Pyxidize is a solo project for now,
and the order may change as the work teaches us things.

## 0.2.0: loops and lists

- `for` loops over `range()`.
- Lists of one type, with indexing and slicing.
- Indexing and slicing for strings.
- `len()` for lists as well as strings.
- The built-ins `ord()` and `chr()`, and backquote string conversion.

The `string` module (`split`, `join`, `strip`, `upper`, `lower`, `atoi`)
waits for `import` in 0.5.0, so scripts keep writing `import string` as they
did in 1994 (see decision D17).

Programs still have one type per name, as in 0.1.0. This release makes
ordinary small scripts (counting, searching, building lists) work without
rewriting `for` as `while`.

## 0.3.0: the dynamic runtime

- A value type that can hold anything, so a variable can change type, as it
  can in Python 1.0.1.
- `None` as an ordinary value: stored, passed, compared and printed.
- Tuples and dictionaries. Dictionaries keep insertion order, a documented
  difference from 1.0.1 (decision D19).
- The runtime moves into its own crate, `pyxidize-runtime`, which compiled
  programs depend on instead of a copied module (decision D18).

This is the big turn from "typed subset" to "real Python". Static type
inference stays, but as an optimisation: where a type can be proven, the
generated Rust keeps using plain `i64` and `String`.

The dynamic runtime comes at 0.3.0 and not later on purpose: exceptions and
classes are much easier to build on it than on fixed types.

## 0.4.0: errors and numbers

- `try`, `except`, `finally` and `raise`, with 1.0.1's exception rules
  (exceptions in 1.0.1 are strings).
- Floating-point numbers.
- Long integers (`10L`).
- `%` string formatting.

## 0.5.0: programs

- Classes and methods.
- `import` of your own modules.
- A small standard library: `sys`, `string` and `math`. The `string` module
  brings `split`, `join`, `strip`, `upper`, `lower` and `atoi`.

With 0.5.0, most small and medium 1.0.1-era scripts should compile.

## After 0.5.0

The [architecture](../internals/architecture.md) chapter describes the rest of
the path: `eval` and `exec`, the rest of the standard library (compiling
1.0.1's own pure-Python modules with Pyxidize), and measuring progress
against 1.0.1's `Lib/test` and `Demo/` scripts. Once Python 1 works end to
end, the same libraries can carry a Python 2.x front end, and later an
up-to-date Python 3.x one.
