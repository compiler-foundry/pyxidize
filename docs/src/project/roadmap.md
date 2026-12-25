# Roadmap

Pyxidize grows from the typed subset of 0.1.0 toward the real goal: running
any Python 1.0.1-era script as a native Rust binary. The releases up to
0.10.0 take it there in steps, and 0.10.0 measures the result against
Python 1.0.1's own test suite. Each one keeps the same pipeline (parse, analyze,
generate, build), the same diagnostics style, and the rule that behaviour
comes from Python 1.0.1, not from modern Python.

This is a plan, not a promise of dates. Pyxidize is a solo project for now,
and the order may change as the work teaches us things.

## 0.2.0: loops and lists

Released on 2026-12-22.

- `for` loops over `range()`, lists and strings.
- Lists of one type, with indexing and slicing, item and slice assignment,
  and the seven 1.0.1 list methods (decision D25).
- Indexing and slicing for strings.
- `len()` for lists as well as strings.
- The built-ins `ord()` and `chr()`, and backquote string conversion.
- `in` and `not in` for strings and lists (D25).
- Strings become byte strings (D22).

The `string` module (`split`, `join`, `strip`, `upper`, `lower`, `atoi`)
waits for `import` in 0.5.0, so scripts keep writing `import string` as they
did in 1994 (see decision D17).

Programs still have one type per name, as in 0.1.0. This release makes
ordinary small scripts (counting, searching, building lists) work without
rewriting `for` as `while`.

## 0.3.0: the dynamic runtime

Released on 2026-12-22.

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

Released on 2026-12-22.

- `try`, `except`, `finally` and `raise`, with 1.0.1's exception rules
  (exceptions in 1.0.1 are strings).
- Floating-point numbers.
- Long integers (`10L`).
- `%` string formatting.

## 0.5.0: programs

Released on 2026-12-23.

- Classes and methods.
- `import` of your own modules.
- A small standard library: `sys`, `string` and `math`. The `string` module
  brings `split`, `join`, `strip`, `upper`, `lower` and `atoi`.

With 0.5.0, most small and medium 1.0.1-era scripts should compile.

## 0.6.0: full functions

Released on 2026-12-24.

- `lambda`, and the built-ins `map()`, `filter()`, `reduce()` and `apply()`.
- `*args` (1.0.1 writes it as the last parameter: `def f(a, *rest):`) and
  tuple parameters (`def f((x, y)):`).
- `global`, `del`, and tuple unpacking in assignments and `for` loops.

Scopes stay exactly as in 1.0.1: a name is local, global or built-in, with
no nested scopes. A `lambda` inside a function cannot see that function's
variables, and old scripts pass them in by hand.

1.0.1 has no default argument values (`def f(x=1):` is a syntax error in
1.0.1), so Pyxidize does not add them to the Python 1 profile.

## 0.7.0: command-line tools

Released on 2026-12-24, with `raw_input`, `os.path`, `stat` and `fnmatch`
too.

- File objects: `open()`, `read()`, `readline()`, `readlines()`, `write()`
  and `close()`.
- `sys.argv`, `sys.stdin`, `sys.stdout`, `sys.stderr` and `sys.exit()`.
- `os` and `posix`, `time`, `getopt` and `glob`.

With 0.7.0, the typical 1994 Unix script (read files, take options, print a
report) should compile and run.

## 0.8.0: text and binary data

Released on 2026-12-25.

- The old `regex` module and `regsub`, with their Emacs-style patterns.
  Python 1.0.1 has no `re` module.
- `struct` and `array`.

## 0.9.0: dynamic features

Released on 2026-12-25.

- `getattr()`, `setattr()`, `hasattr()`, `dir()` and `__dict__`, and
  methods of built-in types as values.
- `eval()` and `input()`, with a small expression evaluator inside the
  binaries that use them. `exec`, `execfile()` and `compile()` are refused
  at compile time with a clear diagnostic (D39).

## 0.10.0: conformance and speed

Released on 2026-12-25. 1.0.1's regression tests run on every build, and 3 of
the 6 pass (see [conformance](conformance.md)).

- Run Python 1.0.1's own `Lib/test` suite and the `Demo/` scripts through
  Pyxidize, and publish the pass rate with each release from then on.
- Compile values to plain Rust types (`i64`, `f64`, `String`, `Vec`)
  wherever the compiler can prove the type, so typed code runs at Rust
  speed while the rest stays dynamic. Done for ints and floats in
  dynamic programs (D48); typed programs already use all four.
- Added on the maintainer's choice: operator methods such as `__add__`,
  `__cmp__`, `__len__` and `__getitem__` (D47).

## 0.11.0: the rest of the language, part 1

Approved 2026-12-25. Everything in Python 1.0.1 except `exec` and `access`
comes first, in two releases.

- A sweep of every operator on every combination of types, every built-in,
  literals and escapes, `%` formatting, comparisons between types and the
  edge cases of long integers and floats, compared line by line with a real
  Python 1.0.1 built from its sources where possible.
- 1.0.1's rules for names and definitions: an undefined name or a call
  before its `def` is a `NameError` at run time; functions are ordinary
  variables (defined twice, assigned, defined inside `if` or inside another
  function, without nested scopes); classes anywhere, with any statement in
  the class body; `for` with item and attribute targets; `map`, `filter`,
  `reduce`, `apply`, `eval` and `input` as values; `global` taking effect
  where it appears; `__name__`.

## 0.12.0: the rest of the language, part 2

- Imports that run when the statement runs, a module importing itself,
  modules as real objects, `reload`, `__main__` and `__builtin__`, a filled
  `sys.modules`.
- Assigning and deleting any module attribute.
- `sys.exc_type`, `sys.exc_value`, `sys.exc_traceback` and traceback
  objects.
- Whatever the 0.11.0 sweep turns up.

## 0.13.0: the `access` statement

1.0.1's experimental access control on names and attributes (private,
protected and public, for reading and writing), used by its own `aifc`,
`sunau`, `wave` and `audiodev` modules. It gets a release of its own
because every name and attribute access has to check it.

## 0.14.0: `exec`, `execfile` and `compile`

Running code given as a string or a file at run time, last because it
needs either strings known when compiling or an interpreter inside the
binary; which one is decided when this release starts.

## After 0.14.0

Sockets, threads and the GUI modules (`stdwin`) come later, because most
1.0.1-era scripts do not use them. The [architecture](../internals/architecture.md)
chapter describes the longer path. Once Python 1 works end to end, the same
libraries can carry a Python 2.x front end, and later an up-to-date
Python 3.x one.
