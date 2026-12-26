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

Released on 2026-12-25. Everything in Python 1.0.1 except `exec` and
`access` comes first, in two releases. All 53 sweep programs print what a
real 1.0.1 prints, and every rule below holds; `eval` and `input` stay
callable only.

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

Released on 2026-12-25. Everything below is done except a filled
`sys.modules` (D45 stays); all 55 sweep programs match 1.0.1.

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

Released on 2026-12-26 (D54): access objects on names, class and
instance attributes and module variables, with 1.0.1's owners, callers,
`__privileged__` code, type checks and errors. `conformance/access` matches
1.0.1, and `wave` works. `from m import *` binds names that only `m` may
read, where 1.0.1 leaves them unbound.

## 0.14.0: `exec`, `execfile` and `compile`

Running code given as a string or a file at run time, last because it
needs either strings known when compiling or an interpreter inside the
binary; the maintainer picked the interpreter (D55).

Released on 2026-12-26: the compiler's parser is shared with the
runtime, which interprets every 1.0.1 statement and shares the program's
variables, functions, classes and modules. `conformance/exec` matches
1.0.1, and all six of 1.0.1's regression tests pass. A missing module is
`ImportError` at run time, `sys.modules` is filled and `sys.maxint`
exists. Errors in interpreted code report the `exec` line.

## After 0.14.0: 1.0.1's C modules, in waves

Proposed on 2026-12-25 and added to the roadmap on the maintainer's word;
the release numbers below are proposals until each wave is approved.

- **0.15.0, the portable C modules:** `socket`, `select`,
  `pwd`, `fcntl`, `dbm`, `md5`, `mpz`, `rotor`, and `marshal` and `strop`,
  which parts of the library import. Released on 2026-12-26. The maintainer's
  rule (2026-12-26): modules that need a C library use Rust crates
  instead, pulled in only when a program imports them (D56). `mpz` uses
  `num-bigint`, `dbm` uses `redb`; the others, `grp` and `posix`'s
  process and file descriptor calls are written in Rust in the runtime.
  `conformance/cmods` matches a 1.0.1 built with these modules.
- **0.16.0 (proposed):** `thread`.
- **0.17.0 (proposed):** `parser`, `audioop`, `imageop` and `rgbimg`.
- **Likely left out or stubbed, the maintainer's call:** the SGI modules
  (`al`, `cd`, `cl`, `fl`, `fm`, `gl`, `imgfile`, `sgi`, `sv`), Sun's
  `sunaudiodev`, the Macintosh `mac`, and the `stdwin` GUI, which need
  machines and libraries that no longer exist.

## The standard library, module by module

All of it goes into the one runtime crate that every built program
carries (D49). Pyxidize has 16 of 1.0.1's modules built in, written in
Rust from 1.0.1's sources (D36): `string`, `math`, `sys`, `os`, `posix`, `posixpath`,
`stat`, `time`, `getopt`, `glob`, `fnmatch`, `regex`, `regsub`,
`regex_syntax`, `struct` and `array`. A program that imports one of them
gets the built-in one.

1.0.1's `Lib/` has 72 modules written in Python. Checked with
`pyxidize check --path Lib` on 2026-12-25 (0.10.0), each needs the
release below. "Compiles" means that `pyxidize check` accepts it; its
output is compared with 1.0.1's in the 0.11.0 sweep. Where a module stops
at a first error, later errors may still turn up.

| Modules | What they need | Release |
|---|---|---|
| `UserDict`, `UserList`, `bisect`, `calendar`, `cmp`, `codehack`, `colorsys`, `commands`, `dircache`, `dump`, `emacs`, `fpformat`, `grep`, `imghdr`, `linecache`, `multifile`, `mutex`, `packmail`, `pipes`, `poly`, `rand`, `regexp`, `repr`, `rfc822`, `sched`, `shutil`, `sunaudio`, `symbol`, `tempfile`, `token`, `tokenize`, `util`, `whrandom` | nothing more | compiles with 0.10.0 |
| `fnmatch`, `getopt`, `glob`, `regex_syntax`, `regsub`, `stat` | nothing more; the built-in versions are used | compiles with 0.10.0 |
| `tzparse`, `zmod` | a function name that is also assigned; a name that is never defined (only an error if that line runs) | 0.11.0 |
| `dospath` | a name that is never defined (`false`, a bug in the module), `os.fstat` | 0.11.0 and 0.12.0 |
| `builtin` | the `__builtin__` module | 0.12.0 |
| `cmd`, `newdir` | the `__main__` module | 0.12.0 |
| `statcache`, `cmpcache`, `dircmp` | a module that imports itself | 0.12.0 |
| `dis` | `sys.last_traceback` | 0.12.0 |
| `os`, `ospath` | imports of `mac` and `dos` that only run on those systems; the built-in `os` is used meanwhile | 0.12.0 |
| `wave` | the `access` statement | 0.13.0 |
| `sunau`, and `aifc`, `sndhdr`, `toaiff`, `whatsound`, which import `aifc` | `access`, the C module `audioop`, and for `aifc` SGI's `cl` | 0.13.0, then `audioop` (0.17.0, proposed); `cl` left out |
| `audiodev` | `access`, then SGI's `al` or Sun's `sunaudiodev` to play sound | 0.13.0, sound left out |
| `importall`, `persist`, `tb` | `exec` | 0.14.0 |
| `bdb`, `pdb`, `profile` | `exec`, and the debugger hooks `sys.settrace` and `sys.setprofile` with frame objects | 0.14.0, hooks to be planned |
| `string`, `stringold` | the C module `strop` (the built-in `string` is used meanwhile) | 0.15.0 |
| `posixpath` | the C module `pwd` for `expanduser` (the built-in `posixpath` is used meanwhile) | 0.15.0 |
| `ftplib`, `mimetools`, `nntplib` | the C module `socket`; `ftplib` also `marshal` | 0.15.0 |
| `Queue` | the C module `thread` | 0.16.0 (proposed) |
| `macpath` | the Macintosh module `mac` | left out or stubbed |

The folders beside them follow the same rules: `lib-old` (9 older modules:
`newdir` and `tb` as above, `whatsound` needs `aifc`, the rest compile or
need only modules in `Lib`), `stdwin` and `lib-stdwin` (31 modules for the
`stdwin` GUI, left out or stubbed), and `plat-irix5`, `irix5`,
`plat-sunos4` and `sunos4` (SGI and Sun constants and hardware modules;
the files that only define constants, such as `FCNTL` and `SOCKET`, can
compile as they are, the rest are left out).

## Later

The [architecture](../internals/architecture.md) chapter describes the
longer path. Once Python 1 works end to end, the same
libraries can carry a Python 2.x front end, and later an up-to-date
Python 3.x one.
