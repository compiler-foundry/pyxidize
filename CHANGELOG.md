# Changelog

All notable changes to Pyxidize are listed here. Versions follow
[Semantic Versioning](https://semver.org).

## 0.15.0 (in development)

The first wave of 1.0.1's C modules. Profile `pyxidize-0.15`.

- `strop`, `marshal` (1.0.1's file format), `md5`, `rotor`, `pwd`, `grp`,
  `select`, `fcntl` and `socket` (all 18 socket methods, `makefile`
  included), written in Rust in the runtime from 1.0.1's sources.
- `mpz` and `dbm` use Rust crates in place of GNU MP and ndbm (D56):
  `num-bigint` for `mpz`, `redb` for `dbm`. The runtime turns them on only
  for a program that imports the module, so only such a program needs the
  network on its first build.
- Objects of C modules (an md5 object, a socket, an mpz number, a dbm
  database) are one generic kind of value in the runtime, with methods,
  attributes, indexing and, for numbers, arithmetic and comparison.
- `posix` gains process and file descriptor calls: `fork`, `execv`,
  `execve`, `wait`, `waitpid`, `pipe`, `open`, `close`, `dup`, `read`,
  `write`, `lseek`, `fstat`, `fdopen`, `nice`, `uname`, `setuid`,
  `setgid`, `setpgrp`, `setsid`, `setpgid`, `tcgetpgrp` and `tcsetpgrp`.
- Fixed: a call in an expression statement or a `print` item ran two or
  three times in some programs with classes.
- `conformance/cmods` adds six programs that print exactly what a 1.0.1
  built with these modules prints; `tools/build-python-1.0.1-cmods.sh`
  builds that interpreter.

## 0.14.0 (2026-12-26)

`exec`, `execfile` and `compile`. Profile `pyxidize-0.14`.

- An interpreter in the binary (D55) runs `exec` (with `in globals,
  locals`), `execfile` and code objects from `compile`, sharing the
  program's variables, functions, classes and modules; functions and
  classes defined in interpreted code can be called from the program.
  The compiler's lexer and parser are shared with the runtime. `E512` and
  `E533` retired.
- In a program that uses them, `eval` and `input` go through the
  interpreter; `dir()` at the top level lists the module's names; names
  `exec` creates in a function stay with it.
- An import of a module found nowhere raises `ImportError` when it runs
  (warning W311; `E528` retired).
- `sys.modules` lists `__builtin__`, `__main__`, `sys` and each imported
  module (D45 retired); `sys.maxint`; `dir(sys)` and `sys.__dict__` list a
  built-in module's members.
- Octal and hex literals up to 64 bits wrap, as 1.0.1 reads them
  (`0xffffffffffffffff` is -1).
- All six of 1.0.1's regression tests pass (test_grammar with a fix to
  its own 64-bit branch); `conformance/exec` adds two programs that print
  exactly what 1.0.1 prints.
- Diagnostics say "outside the Pyxidize profile" instead of naming an old
  release.

## 0.13.0 (2026-12-26)

The `access` statement. Profile `pyxidize-0.13`.

- `access names: types` and `access *: types`, with 1.0.1's access
  objects (D54): private, protected and public read and write bits, the
  owner and `__privileged__` code, related classes, type checks,
  instances' own copies (`ConflictError`), module variables read from
  other modules, `AccessError` with 1.0.1's messages, and `__dict__`
  values of type `access`. A bad access type is warning W310 (`E512` now
  covers only `exec`).
- `conformance/access`: two programs that print exactly what 1.0.1 prints;
  1.0.1's `Lib/wave.py`, which uses `access`, writes and reads a WAV file
  the same way.
- An error inside a class body passes out of a frame at the `class` line,
  as in 1.0.1.
- Fixed: `m.x = v` and `del m.x` inside a function, on one of the
  program's modules, made a local variable instead of setting `m`'s;
  `m.__dict__` on one of the program's modules was a `NameError`.

## 0.12.0 (2026-12-25)

Modules and exceptions. Profile `pyxidize-0.12`.

- A module's code runs when its first import is reached, inside a function
  too (D52); import cycles and a module importing itself work (`E530`
  retired).
- Modules are objects (D53): `m = helper`, `getattr`, `hasattr`,
  `setattr`, `dir`, `del m.x` and `__dict__`; any module attribute can be
  set, on built-in modules too (`E532` retired).
- Imported names can be assigned (`except ImportError: struct = None`).
- `reload`, `__main__` and `__builtin__`.
- Full tracebacks, with each frame's source line when the file can be
  read; `sys.exc_type`, `sys.exc_value`, `sys.exc_traceback`, `sys.last_*`
  and traceback objects.
- The sweep adds the `string` module, list and dictionary methods and
  `print`'s soft space: all 55 programs match 1.0.1. Built-in methods take
  1.0.1's arguments and messages; built-in functions print with 1.0.1's
  names (`__builtin__.len`).

## 0.11.0 (2026-12-25)

The operator sweep and 1.0.1's rules for names and definitions. Profile
`pyxidize-0.11`.

- A Python 1.0.1 built from its sources (`tools/build-python-1.0.1.sh`,
  32-bit) prints its own `testall.out` exactly, and is the reference for
  an operator sweep: about 12,000 cases of every operator and many
  built-ins over 22 sample values, plus rarer features, in
  `conformance/sweep` with 1.0.1's output (`tests/sweep.rs`, run with
  `--ignored`). All 53 programs print exactly what 1.0.1 prints.
- Fixes the sweep found: `cmp` gives 1.0.1's raw results; `coerce` of two
  values of one type; long shift counts; `hex` of a long in upper case;
  the quote `repr` picks for a string with a NUL; 1.0.1's messages for
  `abs`, `chr`, `ord`, `round`, `pow` and for built-ins called with the
  wrong number of arguments; a function called with the wrong count
  raises `TypeError: arg count mismatch` at run time; `xrange` is an
  object of its own (D46 retired).
- An undefined name, or a call before the `def` has run, raises
  `NameError` when the line runs (warnings `W308`, `W309`).
- `def` binds a variable (D50): functions defined in blocks, defined twice,
  replaced by an assignment or defined inside other functions.
- Class bodies are code (D51): any statement, classes in blocks, inside
  functions and inside other classes.
- `for` loops take any target; `map`, `filter`, `reduce` and `apply` are
  values; `global` applies from where it appears; an unbound local raises
  `NameError: undefined local variable`; each module has `__name__`.
- A backquote can start an item after a comma (`Demo/cwilib/form.py`).
- Retired: `E304`, `E522`, `E523`, `E525`, `E526`, `E527`; typed mode asks
  for dynamic mode instead.
- The roadmap now covers 1.0.1's whole standard library, module by
  module, all in the one runtime crate (D49).

## 0.10.0 (2026-12-25)

Conformance and speed. Profile `pyxidize-0.10`.

- Python 1.0.1's regression tests, vendored under `conformance/`, run in
  `tests/conformance.rs`: `test_opcodes`, `test_operations` and
  `test_types` print exactly `testall.out`'s lines.
- `is` and `is not` (D42); `|`, `^`, `&`, `<<`, `>>` and `~` on ints and
  long ints, in typed and dynamic mode.
- Double-quoted strings, which 1.0.1 accepts (D41, a correction; `E201`
  retired), and floats that start with a dot.
- `type` and type objects, `cmp`, `min`, `max`, `repr`, `xrange` (a list,
  D46), `hash` (1.0.1's functions), `id` and `coerce`.
- Built-in modules as values; `sys.path` and `sys.modules` (D45).
- Imports inside functions and blocks (D43); a program's own names hide
  the built-ins (D44).
- Operator methods (D47): operators, comparisons, truth tests, indexing,
  slices, `for` loops, `in`, `len`, `hash`, `min`, `max`, `cmp`,
  `list.sort()` and the number built-ins call an instance's special
  methods (`__add__`, `__coerce__`, `__cmp__`, `__len__`, `__getitem__`,
  `__nonzero__` and the rest), as 1.0.1 does. 1.0.1's `Demo/classes` run.
- Speed (D48): in dynamic programs, locals that only ever hold ints or
  floats are Rust `i64` or `f64`, with the same checks; the runtime has
  fast paths for int arithmetic, comparisons and list indexing, and
  borrowed variables are no longer copied. About 4 times faster on an
  integer benchmark and about 20 times on a float loop.
- `--path DIR` to find imported modules in more directories.
- Fixed: a method that assigned one of its parameters did not build.

## 0.9.0 (2026-12-25)

Dynamic features. Profile `pyxidize-0.9`.

- `getattr`, `setattr` and `hasattr`; `dir(object)` and `dir()` for the
  current scope's bound names.
- `__dict__` of instances and classes is their attribute dictionary,
  shared (D40); every `__name__` attribute is read-only, as in 1.0.1.
- Methods of lists, dictionaries, files, regex objects and arrays as
  values (bound built-in methods) and `__methods__`; `func_name`,
  `im_func`, `im_self` and `im_class`.
- `eval(string[, globals[, locals]])` and `input([prompt])`, with a small
  expression evaluator in the runtime (`eval.rs`, D39) and 1.0.1's
  `SyntaxError` messages.
- `E533` for `execfile()` and `compile()`; `exec` stays `E512` with a note.
- Setting an attribute of a list or dictionary is
  `TypeError: object has read-only attributes`, as in 1.0.1 (was an
  `AttributeError`).
- Examples `settings.py` and the command-line tool `examples/cli/calc.py`.

## 0.8.0 (2026-12-25)

Text and binary data. Profile `pyxidize-0.8`.

- `regex`: a port of 1.0.1's `regexpr.c` and `regexmodule.c` (D37), with
  `compile`, `match`, `search`, `set_syntax`, `casefold` and `error`, and
  regex objects with `match`, `search`, `group`, `regs`, `last` and
  `translate`. `regex_syntax` and its constants.
- `regsub`: `sub`, `gsub` and `split`, as `Lib/regsub.py`.
- `struct` (`pack`, `unpack`, `calcsize`, `error`) and `array` with the
  machine's sizes, alignment and byte order (D38); arrays are sequences.
- Runtime `regex.rs` and `binary.rs`.
- Examples `records.py` and the command-line tool `examples/cli/grep.py`.

## 0.7.0 (2026-12-24)

Command-line tools. Profile `pyxidize-0.7`.

- File objects: `open(name, mode)` and the methods `read`, `readline`,
  `readlines`, `write`, `writelines`, `seek`, `tell`, `flush`, `fileno`,
  `isatty` and `close`, buffered like stdio and closed when no longer used
  (D35). `IOError` and `posix.error` carry `(errno, strerror)`.
- `sys.stdin`, `sys.stdout` and `sys.stderr`; `print` writes to whatever
  `sys.stdout` holds, with the soft space kept on the file. `raw_input`.
- The modules `os` and `posix`, `os.path` (`posixpath`), `stat`, `time`,
  `getopt`, `glob` and `fnmatch`, written in Rust from 1.0.1's sources
  (D36); runtime `files.rs` and `os.rs`.
- `E532` for assigning a module attribute other than the standard files;
  `open(name)` gets a note that 1.0.1 needs the mode.
- Examples `inventory.py` and the command-line tool `examples/cli/wc.py`.

## 0.6.0 (2026-12-24)

Full functions. Profile `pyxidize-0.6`.

- `lambda`, held as a function of its own with 1.0.1's scoping (no nested
  scopes); built-in functions and `string`/`math`/`sys` functions as values
  (D33). Any expression can be called (`ops[0](1)`); `E517` retired.
- `map`, `filter`, `reduce` and `apply` with 1.0.1's rules, and
  `list.sort(f)` with a comparison function (runtime `func.rs`).
- `*args` and tuple parameters; `E513` and `E514` retired.
- Unpacking assignments and `for` targets (`a, b = v`, `[a, b] = v`,
  `for k, v in pairs:`); `E511` retired.
- `del` of names, items, slices and attributes, with `del` in the definite
  assignment check (D34).
- A wrong number of arguments in a call of a value now raises 1.0.1's
  `TypeError: arg count mismatch`; `def f(x=1):` says that 1.0.1 has no
  default argument values.
- In auto mode, a program that needs dynamic mode reports dynamic mode's
  errors instead of typed mode's.

## 0.5.0 (2026-12-23)

Programs: classes, the program's own modules and the first library
modules. Profile `pyxidize-0.5`.

- Classes with methods, inheritance, class attributes, `__init__` and
  `__repr__`; attribute access and assignment; bound methods. Program
  functions are values and can be stored, passed and called (D32).
- `import m` and `from m import ...` of the program's own `m.py`, linked
  into one program before analysis (D31). Library: `check_program`,
  `compile_program` and the `linker::ModuleLoader` port; the CLI looks next
  to the program (`host::FsModuleLoader`).
- The built-in modules `string` (with 1.0.1's `strop` behaviour), `math`
  and `sys` (`argv`, `exit`).
- `pyxidize-runtime` 0.5.0 adds `modules.rs` and class, instance and
  function values.
- New diagnostics `E526` to `E531`; `E510` and `E518` are retired.

## 0.4.0 (2026-12-22)

Errors and numbers, in dynamic mode. Profile `pyxidize-0.4`.

- Exceptions: `try`/`except`/`finally` and `raise`; exceptions are strings
  with a value, as in 1.0.1, and the built-in exception names are strings.
  An uncaught `SystemExit` exits with its value as the status. `except`
  matches names by value (D28).
- Floats (`1.5`, `2.`, `1e10`) printed with 1.0.1's `%.12g`, and long
  integers (`10L`) of any size; mixed arithmetic coerces int, long, float.
- `%` string formatting as 1.0.1's `formatstring` (D29 for float digits).
- New built-ins: `float`, `int`, `long`, `divmod`, `pow`, `round`, `hex`,
  `oct`.
- `pyxidize-runtime` 0.4.0 adds `long.rs` (arbitrary-precision integers)
  and `fmt.rs` (C number formatting).
- New diagnostics `E107` and `E213`; `E501` and `E502` are retired.

## 0.3.0 (2026-12-22)

The dynamic runtime. Profile `pyxidize-0.3`.

- Dynamic mode (decision D27): every value is a run-time checked `Value`,
  so a name can change type and `None` is an ordinary value. Auto mode, the
  default, compiles a program typed when it fits the typed profile and
  dynamically otherwise; `--mode typed|dynamic` chooses. Library:
  `analyze_with`, `check_with`, `compile_with`.
- Tuples and dictionaries (insertion-ordered, D19), with `keys()`,
  `values()`, `items()` and `has_key()`.
- 1.0.1's run-time `TypeError`s, `KeyError` and `AttributeError`, its
  comparison of mixed types by type name, and `NameError` for unassigned
  variables in dynamic mode.
- The runtime is its own crate, `pyxidize-runtime`; generated projects carry
  a copy of it, so they still build offline (D26).
- New diagnostic `E410`; `E511` now means unpacking only; `E520` is retired;
  `d[1, 2]` is reported as a syntax error, as 1.0.1 does.

## 0.2.0 (2026-12-22)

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
