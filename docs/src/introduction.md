<p align="center"><img src="images/pyxidize-logo.png" alt="The Pyxidize logo: a glowing snake cast in an iron mould" width="260"></p>

# Pyxidize

**Pyxidize compiles Python 1.0.1 into Rust.** You give it a Python script
from 1994; it gives you readable Rust source and a native binary.

```python
def fib(n):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

print 'fib(30) =', fib(30)
```

```console
$ pyxidize build fib.py --out-dir out/fib
out/fib/target/release/fib
$ out/fib/target/release/fib
fib(30) = 832040
```

## The vision

The goal is a **fully working Rust front end for the Python 1 language**:
every Python 1.0.1-era script compiled into a native Rust binary that behaves
the way the 1994 interpreter did.

Getting there means building, as reusable Rust libraries, the parts every
dynamic language implementation needs: a tokenizer and parser with
historical fidelity, typed and untyped intermediate representations, a
dynamic value runtime, and *compilation profiles* that decide, explicitly and
observably, how each dynamic feature becomes Rust. Python 1.0.1 is the first
semantic baseline because it is small enough to get completely right.

Once Python 1 works end to end, the same libraries can carry a **Python 2.x**
front end, and later an **up-to-date Python 3.x** one.

Pyxidize is a solo project for now. The plan is to make the Python 1 front end
fully working first, as a solid and honest base, so that it can attract
community members to attempt the 2.x and 3.x versions together.

## What 0.1.0 does

Version 0.1.0 is the first, deliberately small step: a compiler for a
**statically typed subset** of Python 1.0.1, with every stage in place,
tested and replaceable.

- Integers (64-bit, checked) and ASCII strings; assignment; arithmetic with
  1.0.1's floor division; chained comparisons; `and`/`or`/`not`;
  `if`/`elif`/`else`; `while`/`else`; `break`/`continue`; functions,
  recursion and `global`; 1.0.1's `print` statement with its soft-space
  rules.
- All types inferred, with no annotations and no guessing.
- 1.0.1 run-time behaviour: `OverflowError`, `ZeroDivisionError`,
  `NameError`, and 1.0.1-style tracebacks.
- Readable Rust with a `// py N:` comment on every statement, plus a JSON
  source map.
- Explicit Rust bindings, compiler events as JSON Lines, and an offline
  build.

## New in 0.15.0 (in development)

The first wave of 1.0.1's C modules: `strop`, `marshal`, `md5`, `rotor`,
`pwd`, `grp`, `select`, `fcntl` and `socket` written in Rust, `posix`'s
process and file descriptor calls, and `mpz` and `dbm` on the Rust crates
`num-bigint` and `redb`, which only a program that imports them pulls in.

## New in 0.14.0

0.14.0 adds `exec`, `execfile` and `compile`: an interpreter in the binary
runs code from strings, files and code objects with the program's own
variables, functions, classes and modules. All six of 1.0.1's regression
tests now print what 1.0.1 prints.

## New in 0.13.0

0.13.0 adds 1.0.1's `access` statement: access objects that guard names,
class and instance attributes and module variables, with its private,
protected and public rules, `__privileged__` code, type checks,
`AccessError` and `ConflictError`, checked against a real 1.0.1.

## New in 0.12.0

0.12.0 runs a module's code when its first import is reached (import
cycles included), makes modules objects with `reload`, `__main__` and
`__builtin__`, lets any module attribute be set, and prints full
tracebacks with source lines, with `sys.exc_type`, `sys.exc_value` and
`sys.exc_traceback` set in handlers.

## New in 0.11.0

0.11.0 compares every operator and many built-ins with a real Python
1.0.1 built from its sources (about 12,000 cases, all matching) and
follows 1.0.1's rules for names: an undefined name is a `NameError` when
the line runs, `def` and `class` work anywhere, a class body can hold any
statement, and `global` applies from where it appears.

## New in 0.10.0

0.10.0 runs 1.0.1's own regression tests on every build (3 of the 6
pass) and adds what they needed: `is`, the bitwise operators,
double-quoted strings, `type`, `cmp`, `min`, `max`, `repr`, `hash`,
modules as values, imports inside functions and built-in names a program
can reuse. It also calls operator methods (`__add__`, `__cmp__`,
`__len__`, `__getitem__` and the rest), so 1.0.1's `Demo/classes` run,
and dynamic programs keep int and float variables as plain Rust numbers,
which makes their loops several times faster.

## New in 0.9.0

0.9.0 added `getattr`, `setattr`, `hasattr`, `dir` and
`__dict__`, methods of built-in types as values, and `eval` and `input`
through a small expression evaluator inside the binary, all in dynamic
mode. `exec` and `execfile` are refused at compile time.

## New in 0.8.0

0.8.0 added the `regex` module (1.0.1's Emacs-style
regular expressions), `regsub`, `struct` and `array`, all in dynamic mode.

## New in 0.7.0

0.7.0 added file objects and `open`, `sys.stdin`,
`sys.stdout` and `sys.stderr`, `raw_input`, and the modules `os`, `posix`,
`os.path`, `stat`, `time`, `getopt`, `glob` and `fnmatch`, all in dynamic
mode.

## New in 0.6.0

0.6.0 added `lambda`, `map`, `filter`, `reduce`
and `apply`, built-in functions as values, `*args`, tuple parameters,
unpacking (`a, b = b, a`) and `del`, all in dynamic mode.

## New in 0.5.0

0.5.0 added classes, importing your own modules,
and the `string`, `math` and `sys` modules.

## New in 0.4.0

0.4.0 added exceptions (`try`, `except`, `finally`,
`raise`), floats, long integers and `%` string formatting, all in dynamic
mode.

## New in 0.3.0

0.3.0 added a dynamic mode where every value is checked at run time, so names
can change type and `None` is a value, plus tuples and dictionaries.
Programs that fit the typed profile still compile to plain Rust types. The
[language profile](language/profile.md) describes 0.3.0.

## New in 0.2.0

0.2.0 added lists (shared between names, as in
1.0.1, each with one inferred item type) and their methods, `for` loops over
lists, strings and `range()`, indexing and slicing, `in` and `not in`,
backquotes, `ord()` and `chr()`, and byte strings.

Start with [Getting started](guide/getting-started.md), or read
[the language profile](language/profile.md) for the exact rules.
