<p align="center"><img src="assets/pyxidize-logo.png" alt="The Pyxidize logo: a glowing snake cast in an iron mould" width="240"></p>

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

```sh
$ pyxidize build fib.py --out-dir out/fib
out/fib/target/release/fib
$ out/fib/target/release/fib
fib(30) = 832040
```

```rust
// py 1: def fib(n):
fn fib(cx: &mut Ctx, n: i64) -> PyResult<i64> {
    // py 2: if n < 2:
    if n < 2 {
        // py 3: return n
        return Ok(n);
    }
    // py 4: return fib(n - 1) + fib(n - 2)
    return Ok(pyxidize_rt::add(fib(cx, pyxidize_rt::sub(n, 1, 4)?)?, fib(cx, pyxidize_rt::sub(n, 2, 4)?)?, 4)?);
}
```

## The vision

The goal of Pyxidize is a **fully working Rust front end for the Python 1
language**: every Python 1.0.1-era script compiled into a native Rust binary
that behaves the way the 1994 interpreter did.

Getting there means building, as reusable Rust libraries, the parts every
dynamic language implementation needs: a tokenizer and parser with
historical fidelity, typed and untyped intermediate representations, a
dynamic value runtime, and *compilation profiles* that decide, explicitly
and observably, how each dynamic feature becomes Rust. Python 1.0.1 is the
first semantic baseline because it is small enough to get completely right.

From there the path continues: once Python 1 works end to end, the same
libraries can carry a **Python 2.x** front end, and later an **up-to-date
Python 3.x** one.

### A solo project, looking for company

Pyxidize is a solo project for now. The plan is to make the Python 1 front
end fully working first, as a solid and honest base, so that it can attract
community members to attempt the 2.x and 3.x versions together. If that
sounds interesting, see [CONTRIBUTING.md](https://github.com/compiler-foundry/pyxidize/blob/main/CONTRIBUTING.md).

## What 0.1.0 does

Version 0.1.0 is the first, deliberately small step: a library-first
compiler for a **statically typed subset** of Python 1.0.1, with every stage
in place, tested and replaceable.

- **Language:** integers (64-bit, checked), ASCII strings, assignment,
  arithmetic with 1.0.1's floor division, comparisons (chained), `and`/`or`/
  `not`, `if`/`elif`/`else`, `while`/`else`, `break`/`continue`, functions,
  recursion, `global`, `pass`, and 1.0.1's `print` statement with its
  soft-space rules. There are no `True`/`False` in 1.0.1, and none here:
  truth values are `1` and `0`.
- **Type inference:** Python 1.0.1 has no annotations, so all types are
  inferred from literals, operations, call sites and returns. When nothing
  decides a type, compilation stops with an error; Pyxidize never guesses.
- **Historical behaviour:** overflow raises `OverflowError`, division by
  zero `ZeroDivisionError`, an unassigned global `NameError`, each with a
  1.0.1-style traceback. Expression statements print their value, as in
  1.0.1 scripts.
- **Diagnostics:** errors have stable codes and point at the source.
  Constructs that are valid 1.0.1 but outside this release (`for`, lists,
  classes, …) are named as such; syntax from later Pythons (`**`, `+=`,
  double quotes) is identified as not being 1.0.1.
- **Readable Rust:** one Rust function per Python function, a
  `// py N: source` comment on every statement, and a JSON source map.
- **Rust bindings:** a script can call a Rust function you declare
  explicitly (name, Rust path, parameter and return types).
- **Compiler events:** every stage reports its decisions (types and why,
  representations chosen, bindings) as structured events, optionally as JSON
  Lines.
- **Offline:** compiling needs no network and no AI service. (Since
  0.15.0, a program that imports `mpz` or `dbm` fetches one crate on its
  first build.)

The full definition is in [the language profile](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/language/profile.md).


## New in 0.15.0

0.15.0 adds the first wave of 1.0.1's C modules:

- **Written in Rust:** `strop`, `marshal`, `md5`, `rotor`, `pwd`, `grp`,
  `select`, `fcntl` and `socket`, plus `posix`'s process and file
  descriptor calls (`fork`, `exec`, `pipe`, `read`, `write` and more).
- **On Rust crates:** `mpz` uses `num-bigint` and `dbm` uses `redb`, in
  place of GNU MP and ndbm. Only a program that imports one of them pulls
  the crate in, on its first build.
- **Checked:** six new conformance programs print exactly what a 1.0.1
  with these modules prints.

## New in 0.14.0

0.14.0 adds `exec`, `execfile` and `compile`, run by an interpreter that
the binary carries:

- **Code at run time:** strings, files and code objects run with the
  program's own variables, functions, classes and modules; code they
  define can be called from the program.
- **Checked:** all six of 1.0.1's regression tests now print what 1.0.1
  prints, and two new conformance programs match a real 1.0.1.
- **Imports:** a missing module is `ImportError` when the import runs, and
  `sys.modules` lists the modules imported.

## New in 0.13.0

0.13.0 adds the `access` statement, 1.0.1's experimental access control:

- **Access objects:** `access x: private` and `access *: public read`
  guard names, class and instance attributes and module variables, with
  1.0.1's private, protected and public rules, `__privileged__` code,
  type checks, `AccessError` and `ConflictError`.
- **Checked:** two new conformance programs print exactly what a real
  1.0.1 prints, and 1.0.1's `wave` module, which uses `access`, works.

## New in 0.12.0

0.12.0 finishes modules and exceptions:

- **Imports run when reached:** a module's code runs at its first import,
  even inside a function, and import cycles work.
- **Modules are objects:** `m = helper`, `getattr`, `dir`, `reload`,
  `__main__`, `__builtin__`, and any module attribute can be set.
- **Exceptions:** full tracebacks with source lines, `sys.exc_type`,
  `sys.exc_value` and `sys.exc_traceback`.
- **Sweep:** the `string` module and list and dictionary methods now match
  1.0.1 too.

## New in 0.11.0

0.11.0 checks every operator against a real Python 1.0.1 and follows its
rules for names and definitions:

- **Operator sweep:** about 12,000 cases of every operator and many
  built-ins, compared with a 1.0.1 built from its sources; all match.
- **NameError at run time:** an undefined name, or a call to a function
  before its `def` runs, raises `NameError` when the line runs, with a
  warning from the compiler.
- **`def` and `class` anywhere:** functions and classes can be defined in
  blocks, inside functions and twice; a class body can hold any statement.
- **Smaller rules:** any `for` target, `map` and its friends as values,
  `global` from where it appears, and `__name__`.

## New in 0.10.0

0.10.0 adds conformance and speed:

- **1.0.1's own regression tests** run through Pyxidize on every build;
  3 of the 6 print exactly what 1.0.1 printed (the others use `exec` or
  `execfile`).
- **What they needed:** `is`, the bitwise operators, double-quoted strings
  (1.0.1 does have them), `type`, `cmp`, `min`, `max`, `repr`, `hash`,
  modules as values, imports inside functions and built-in names a
  program can reuse.
- **Operator methods:** instances with `__add__`, `__cmp__`, `__len__`,
  `__getitem__`, `__coerce__` and the rest work with operators,
  comparisons, indexing, `for` loops and the built-ins, so 1.0.1's
  `Demo/classes` (complex numbers, rationals, vectors) run.
- **Speed:** in dynamic programs, variables that only hold ints or floats
  become plain Rust numbers, with the same overflow and division checks.
  Integer loops run about 4 times faster and float loops about 20 times.

## New in 0.9.0

0.9.0 added dynamic features:

- **Attributes by name:** `getattr`, `setattr`, `hasattr`, `dir` and
  `__dict__`, and methods of lists, dictionaries and files as values.
- **`eval` and `input`:** expressions read at run time, evaluated in the
  caller's names by a small evaluator inside the binary. `exec` and
  `execfile` stay compile-time errors.

## New in 0.8.0

0.8.0 added text and binary data:

- **`regex`:** 1.0.1's Emacs-style regular expressions, ported from its C
  code, with `match`, `search`, groups and `regs`; `regsub` for `sub`,
  `gsub` and `split`.
- **`struct` and `array`:** binary records and typed arrays with the
  machine's own layout.

## New in 0.7.0

0.7.0 added command-line tools:

- **Files:** `open(name, mode)`, `read`, `readline`, `readlines`, `write`,
  `seek` and the other file methods, with 1.0.1's `IOError` values.
- **Standard streams:** `sys.stdin`, `sys.stdout` (which `print` follows)
  and `sys.stderr`, and `raw_input`.
- **Modules:** `os`, `posix`, `os.path`, `stat`, `time`, `getopt`, `glob`
  and `fnmatch`.

## New in 0.6.0

0.6.0 added full functions:

- **`lambda`** and **`map`, `filter`, `reduce`, `apply`**, with built-in
  functions as values (`map(len, words)`) and `sort` with a comparison
  function.
- **Parameters:** `*args` and tuple parameters (`def f((x, y)):`).
- **Unpacking and `del`:** `a, b = b, a`, `for k, v in pairs:` and
  `del x[i]`.

Scopes stay as in 1.0.1: a `lambda` cannot see the variables of the
function around it.

## New in 0.5.0

0.5.0 added programs:

- **Classes:** methods, inheritance, class attributes, `__init__` and
  `__repr__`.
- **Your own modules:** `import m` and `from m import f` of `m.py` next to
  the program, linked into one binary.
- **`string`, `math` and `sys`**, as 1.0.1 has them.

## New in 0.4.0

0.4.0 added errors and numbers:

- **Exceptions:** `try`, `except`, `finally` and `raise`, with 1.0.1's
  string exceptions.
- **Floats and long integers:** printed as 1.0.1 prints them; long integers
  have no size limit.
- **`%` string formatting**, and the built-ins `float`, `int`, `long`,
  `divmod`, `pow`, `round`, `hex` and `oct`.

These compile in dynamic mode.

## New in 0.3.0

0.3.0 added the dynamic runtime:

- **Dynamic mode:** programs where a name changes type or `None` is used as
  a value now compile. Every value is checked at run time, with Python
  1.0.1's error messages. By default Pyxidize still uses plain Rust types
  when the whole program fits the typed profile (`--mode auto`);
  `--mode typed` keeps 0.2.0's strict checks.
- **Tuples and dictionaries**, with 1.0.1's dictionary methods; dictionaries
  keep insertion order.
- **`pyxidize-runtime`** is now its own crate, copied into each generated
  project so builds stay offline.

## New in 0.2.0

0.2.0, the first step of the [roadmap](#roadmap), added:

- **Lists:** list displays, indexing, slicing, item and slice assignment,
  `+` and `*`, comparison, and all seven 1.0.1 list methods (`append`,
  `insert`, `remove`, `index`, `count`, `reverse`, `sort`). Lists are shared
  between names, as in 1.0.1, and each holds one inferred item type.
- **`for` loops** over lists, strings and `range()`, with `else`, reading
  the sequence by index as 1.0.1 does.
- **Strings as sequences:** indexing, slicing, `for c in s`, `c in s`,
  `ord()`, `chr()`, and backquotes. Strings are byte strings now, so any
  byte from 0 to 255 works.
- New run-time errors with 1.0.1's messages: `IndexError`, `ValueError`,
  `TypeError`.

## Install and use

Pyxidize needs a Rust toolchain (edition 2024, Rust 1.85 or later; the
repository pins its version for [asdf](https://asdf-vm.com) in
`.tool-versions`).

```sh
cargo install --path .           # or: cargo run -- <command> ...

pyxidize check SOURCE                       # parse and type-check
pyxidize emit  SOURCE --out-dir DIR         # write a Cargo project
pyxidize build SOURCE --out-dir DIR         # emit, then cargo build; prints the binary path
```

Options: `--bindings FILE` (Rust bindings, see below), `--events FILE` (JSON
Lines of compiler decisions; `-` for standard output), `--package NAME`,
`--debug`.

**Output locations.** `emit` and `build` write `Cargo.toml`, `src/main.rs`,
a `pyxidize-runtime/` copy of the runtime crate, `pyxidize-map.json` and a
`.pyxidize-generated` marker
into `DIR`. `build` compiles into `DIR/target` and prints
`DIR/target/release/<package>` (or `debug` with `--debug`). The package name
comes from the source file name (`fib.py` → `fib`).

**Overwriting.** `DIR` may be missing, empty, or a directory Pyxidize wrote
before. Anything else is refused and left untouched. In a directory written
before, only the generated files are replaced. `--events FILE` refuses to
overwrite an existing file. Nothing is installed globally.

**Exit status.** 0 success, 1 the program has errors, 2 usage error, 3 file
or build error.

## Demonstrations

From the repository root:

```sh
cargo run -- build examples/accepted/fib.py --out-dir out/fib
out/fib/target/release/fib

cargo run -- build examples/accepted/arith.py --out-dir out/arith
out/arith/target/release/arith

# A Python script calling a Rust function from a local crate
cargo run -- build examples/accepted/gcd_binding.py --out-dir out/gcd \
    --bindings examples/bindings.json
out/gcd/target/release/gcd-binding

# Rejected programs, with diagnostics
cargo run -- check examples/typed/type_conflict.py --mode typed
cargo run -- check examples/rejected/not_python_1.py

# Compiler decisions as JSON Lines
cargo run -- check examples/accepted/globals.py --events -
```

Each accepted example has its expected output next to it
(`examples/accepted/*.expected`).

## Rust bindings

A bindings file declares, explicitly, the Rust functions a script may call:

```json
{
  "crates": [{ "package": "fixture-math", "path": "../fixtures/fixture-math" }],
  "functions": [
    { "name": "gcd", "rust_path": "fixture_math::gcd",
      "params": ["int", "int"], "returns": "int" }
  ]
}
```

Crate paths are relative to the bindings file and become path dependencies
of the generated project. Types are `int` (`i64`), `str` (`&str` parameter,
`String` result) and `none`. Bindings act like built-in functions; they do
not change module semantics. The same can be done from Rust with
`pyxidize::bindings::BindingSet`.

## Library use

```rust
use pyxidize::{SourceFile, bindings::BindingSet, events::CollectingObserver};

let src = SourceFile::new("hello.py", "print 'hello', 6 * 7\n");
let mut events = CollectingObserver::new();
let module = pyxidize::parse(&src, &mut events)?;                       // syntax tree
let typed = pyxidize::analyze(&module, &BindingSet::new(), &mut events)?; // types
let project = pyxidize::generate(&typed, &src, &Default::default(), &mut events); // Rust
// project.files holds Cargo.toml, src/main.rs, ...; pyxidize::host writes and builds it.
```

## Roadmap

The next releases move from the typed subset toward running any 1.0.1-era
script:

- **0.2.0, loops and lists (released 2026-12-22):** `for` with
  `range()`, lists of one type and their methods, indexing and slicing for
  lists and strings, `in`, `len()`, `ord()`, `chr()` and backquotes. The
  `string` module waits for `import` in 0.5.0.
- **0.3.0, the dynamic runtime (released 2026-12-22):** a value type that can hold anything, so a
  variable can change type and `None` works normally; tuples and
  dictionaries (insertion-ordered). Static types stay, as an optimisation,
  and the runtime becomes its own crate, `pyxidize-runtime`.
- **0.4.0, errors and numbers (released 2026-12-22):** `try`/`except`/`finally`/`raise` with
  1.0.1's exception rules, floats, long integers (`10L`) and `%` string
  formatting.
- **0.5.0, programs (released 2026-12-23):** classes and methods, `import` of your own modules,
  and a small standard library (`sys`, `string`, `math`).
- **0.6.0, full functions (released 2026-12-24):** `lambda`, `map()`, `filter()`, `reduce()` and
  `apply()`, `*args`, tuple parameters, `global`, `del` and tuple
  unpacking. Scopes stay as in 1.0.1: a `lambda` cannot see the enclosing
  function's variables. (1.0.1 has no default argument values.)
- **0.7.0, command-line tools (released 2026-12-24):** file objects and `open()`, `sys.argv`,
  `sys.stdin` and `sys.exit()`, `os` and `posix`, `time`, `getopt` and
  `glob`.
- **0.8.0, text and binary data (released 2026-12-25):** the old `regex` and `regsub` modules
  (1.0.1 has no `re`), plus `struct` and `array`.
- **0.9.0, dynamic features (released 2026-12-25):** `getattr()`,
  `setattr()`, `hasattr()`, `dir()` and `__dict__`, plus `eval()` and
  `input()` through a small expression evaluator in the binary; `exec` and
  `execfile()` are refused at compile time.
- **0.10.0, conformance and speed (released 2026-12-25):** run 1.0.1's own `Lib/test` suite and
  `Demo/` scripts and publish the pass rate, then compile values to plain
  Rust types wherever the compiler can prove them.

- **0.11.0, operators and names (released 2026-12-25):** every operator and
  lesser-known feature checked against 1.0.1, and its rules for names,
  definitions and classes.
- **0.12.0, modules and exceptions (released 2026-12-25):** imports that run when reached,
  modules as objects, `reload`, `__main__` and `__builtin__`, module
  attributes, and `sys.exc_type` and tracebacks.
- **0.13.0, the `access` statement (released 2026-12-26):** 1.0.1's
  experimental access control.
- **0.14.0, `exec`, `execfile` and `compile` (released 2026-12-26):** code from
  strings and files at run time, run by an interpreter in the binary.
- **0.15.0, the portable C modules (released 2026-12-26):** `socket`,
  `select`, `pwd`, `grp`, `fcntl`, `md5`, `rotor`, `marshal` and `strop` in
  Rust, and `mpz` and `dbm` on Rust crates pulled in only when imported.

- **After 0.15.0, more C modules in waves (proposed):** `thread`, then
  `parser`, `audioop`, `imageop` and `rgbimg`. The SGI and Sun hardware modules, `mac` and the
  `stdwin` GUI are likely left out or stubbed.

The roadmap chapter has a module-by-module table of 1.0.1's standard
library and the release each module needs.

Details are in the [roadmap chapter](docs/src/project/roadmap.md).
This is a plan, not a schedule; as a solo project, the order may change.

## Limitations

Not supported yet: frame objects, and the C modules of 1.0.1's standard library
(see the roadmap). In typed mode every variable has a single type;
programs that need more are compiled in dynamic mode, as a whole. Ints are
64-bit. A traceback frame inside one of the program's modules names the
program's file.

The Python 1.0.1 reference was read from CPython's `v1.0.1` git tag because
python.org was unreachable from the build environment; the official tarball
checksum has not been verified yet (see
[the historical reference](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/internals/historical-reference.md)).

## Documentation

The manual is an [mdBook](https://rust-lang.github.io/mdBook/) in
[`docs/`](https://github.com/compiler-foundry/pyxidize/tree/main/docs). Build
and read it locally with `mdbook serve docs --open`. Main chapters:

- [Getting started](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/guide/getting-started.md)
- [The language profile](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/language/profile.md):
  the supported language and its semantics
- [Diagnostics](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/language/diagnostics.md): every error code
- [Architecture](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/internals/architecture.md): stages,
  modules, events, and the path to running any 1.0.1 script
- [Decisions](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/internals/decisions.md): the choices made, for review
- [Historical reference](https://github.com/compiler-foundry/pyxidize/blob/main/docs/src/internals/historical-reference.md):
  where the 1.0.1 semantics come from
- [Roadmap](docs/src/project/roadmap.md)
- [Contributing](https://github.com/compiler-foundry/pyxidize/blob/main/CONTRIBUTING.md)
- `schemas/`: JSON Type Definitions (RFC 8927) for events, bindings and
  source maps

## Agent skill

[`skills/pyxidize-primer`](https://github.com/compiler-foundry/pyxidize/tree/main/skills/pyxidize-primer)
is an Agent Skill that teaches AI coding agents to write, check and compile
Python 1.0.1 programs with Pyxidize, read its diagnostics and declare
bindings. Copy it into your agent's skills folder (for Claude Code,
`~/.claude/skills/`).

## License

MIT License - Copyright (c) 2026 Antonio Ognio

Made with ❤ from 🇵🇪. El Perú es clave 🔑.
