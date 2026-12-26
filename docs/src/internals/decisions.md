# Decisions

Significant choices made while building 0.1.0. Each one is reversible; they
are listed so they can be reviewed and changed.

## D1. Truth values are the ints 1 and 0

Python 1.0.1 has no `True`/`False` and no Boolean type: comparisons return
the int objects `1` and `0` (`Include/intobject.h`, `Python/ceval.c`
`cmp_outcome`). The brief asked for "Boolean literals"; 0.1.0 treats `1` and
`0` as the Boolean literals and introduces no new syntax. `True`/`False` are
undefined names with a note explaining why.

## D2. Strings are in the profile

The brief listed only integers. With ints alone, type inference has almost
nothing to decide. Adding ASCII strings (`+`, `*` with an int, comparison,
`len`, `str`, printing) gives inference real work (for example, `s * n`
needs both operand types) and makes the example programs useful.

## D3. `elif`, `and`, `or`, `not`, `pass`, `break`, `continue`, `global`, `while`/`else`

All are in the 1.0.1 grammar and needed by ordinary small programs, so they
are supported although the brief did not list them.

## D4. Expression statements print their value

In 1.0.1, an expression statement whose value is not `None` is printed, in
scripts too (`PRINT_EXPR` in `Python/ceval.c`, unless the interpreter runs
with `-k`). Pyxidize keeps this. It surprises readers used to modern
Python, so the examples point it out.

## D5. Module variables: two representations

1.0.1 raises `NameError` when a global is read before assignment. Module
variables that a function uses are stored as `Option<T>` fields and checked
at run time, as 1.0.1 does. Variables used only by module-level code are
plain Rust locals, checked for definite assignment at compile time. The
choice is reported as a `representation_selected` event.

## D6. Function locals must be definitely assigned

Reading a function local that may be unassigned is rejected at compile time
(`E310`) instead of raising `NameError` at run time. The check is
conservative: assignments inside a loop do not count after it.

## D7. Functions are module-level and resolved statically

No nested or conditional `def`, no redefinition, no functions as values. A
module-level call must come after its `def` (in 1.0.1 an earlier call raises
`NameError`). Calls inside function bodies may name any function, even one
defined later; in 1.0.1 that works as long as the call runs after the
definition, which is the usual case.

## D8. 64-bit checked integers

1.0.1 used the C `long` (32 bits on most machines in 1994) and raised
`OverflowError` on overflow. Pyxidize uses `i64` with checked operations and
the same messages. Its multiplication check is exact (1.0.1 compared through
`double`). `i64::MIN / -1` raises `OverflowError: integer division` (C
undefined behaviour in 1.0.1); `i64::MIN % -1` is `0`.

## D9. Monomorphic functions, no default types

Each function has one signature. Parameters are inferred from operations in
the body and from call sites; if nothing fixes a type, compilation fails
(`E402`). Generic functions would need either specialisation per call site or
a dynamic representation; both are left for later.

## D10. `print` follows 1.0.1's soft-space rule exactly

Including the details: no space after a string ending in a tab or newline,
a pending line ended at exit and before tracebacks.

## D11. Tracebacks show the innermost line only

The format follows `Python/traceback.c`, but only the line where the error
happened is tracked.

## D12. One crate, generated runtime copied into each project (revised by D26)

The generated program depends only on its own `pyxidize_rt.rs` and binding
crates, so it builds offline and does not depend on the compiler's version.

## D13. Overwrite policy

`emit` and `build` write only into a missing directory, an empty one, or one
holding the `.pyxidize-generated` marker; they replace only the generated
files. `--events FILE` never overwrites an existing file.

## D14. Rust names

Python names are kept. Names that clash with Rust keywords or with names the
generated program uses (`cx`, `run`, `main`, …) get a `_py` suffix, and so
do names already ending in `_py`, which keeps the mapping one-to-one.

## D15. Reference sources from the CPython git tag

python.org could not be reached from the build environment, so the 1.0.1
tarball and its SHA-256 could not be checked. The reference is the official
CPython repository's `v1.0.1` tag. See
[Historical reference](historical-reference.md).

## D16. MIT licence

Chosen by the maintainer on 2026-12-21: MIT, with the standard README
signature block.

## D17. 0.2.0 adds string built-ins only; the `string` module waits for `import`

Decided 2026-12-21. Version 0.2.0 adds `len()`, `ord()`, `chr()`, backquote
conversion, and indexing and slicing for strings. The functions of 1.0.1's
`string` module (`split`, `join`, `strip`, `upper`, `lower`, `atoi`) arrive
with `import` in 0.5.0, so programs keep writing `import string` as in 1994,
and no stand-in built-ins have to be withdrawn later.

## D18. The runtime becomes its own crate at 0.3.0

Decided 2026-12-21. With the dynamic runtime, run-time support moves out of
the copied `pyxidize_rt.rs` into a crate, `pyxidize-runtime`. Compiled
programs depend on the runtime but not on the compiler, so they stay small,
and the runtime gets its own version and tests. This revises D12 from 0.3.0
on.

## D19. Dictionaries keep insertion order

Decided 2026-12-21, for 0.3.0. Python 1.0.1 iterated dictionaries in hash-table
order, which programs could not rely on. Pyxidize uses insertion order and
documents it as a known difference: it costs no real fidelity and makes
output stable and testable.

## D20. The dynamic runtime comes at 0.3.0

Decided 2026-12-21. Exceptions (string exceptions in 1.0.1) and classes need
values of any type, so the dynamic runtime comes before them rather than
after. Static inference stays, as an optimisation for types that can be
proven. See the [roadmap](../project/roadmap.md).

## D21. The Python 1 profile has no default argument values

Decided 2026-12-22, for 0.6.0. Python 1.0.1's grammar (`varargslist` in
`Grammar/Grammar`) has `*rest` and tuple parameters but no `name=value`
parameters; default values came in a later release. The Python 1 profile
follows 1.0.1 and rejects them with a diagnostic, so code that compiles
with Pyxidize also runs on 1.0.1. A Python 2.x front end would add them.

## D22. Strings are byte strings

Decided 2026-12-22, for 0.2.0. Python 1.0.1 strings hold bytes, and 0.2.0's
`chr()` can make any byte from 0 to 255. The 0.1.0 rule "strings are ASCII"
could not hold any more, so it is gone: string literals accept every byte
(escapes and raw bytes in the source), and the generated program keeps each
byte as the Rust `char` with the same number, inside an ordinary `String`.
`len()`, indexing and slicing count characters, with a fast path for ASCII
text; `print` writes each character back as one byte, so output matches
1.0.1 byte for byte. Rust's ordering of such strings is the unsigned byte
order. A dedicated byte-string type was the other option; it would have
made every generated string operation noisier for a gain only in speed on
non-ASCII text. The cost: a binding that returns text with characters above
255 has them written as UTF-8.

## D23. Lists are shared handles with one item type

Decided 2026-12-22, for 0.2.0. Lists in 1.0.1 are mutable objects that names
share, and programs rely on it (a function appends to the list it was
given). Copying a `Vec` on assignment would silently change results, so a
list is `pyxidize_rt::List<T>`, an `Rc<RefCell<Vec<T>>>` whose clone copies
the handle. Inference stays static: every list has one item type, found
structurally (`list of list of int`), and an empty list gets its item type
from later use or is rejected (`E402`), never a default. Lists of mixed
types wait for the dynamic runtime (0.3.0).

## D24. `for` reads sequences by index; `range()` loops do not build a list

Decided 2026-12-22, for 0.2.0. 1.0.1's `FOR_LOOP` instruction indexes the
sequence again on each pass and stops at the end, so items appended during
the loop are visited. The generated loop does the same (`while let Some(x) =
list.item(i)`), not Rust's `for` over a snapshot. For `for x in
range(...)` the list `range()` would build is invisible to the program, so
the loop counts directly with 1.0.1's element count; the only difference is
that a huge range cannot run out of memory.

## D25. 0.2.0 also brings `in`, `not in` and the list methods

Decided 2026-12-22. The roadmap named lists, `for`, indexing, slicing,
`len()`, `ord()`, `chr()` and backquotes. Lists are not usable without their
methods (`append` above all) and item assignment, and `x in list` is the
usual way to search one, so 0.2.0 includes all seven 1.0.1 list methods,
item and slice assignment, `+` and `*` on lists, and `in`/`not in` for
strings and lists. `is` waits for the dynamic runtime, where identity means
something. `sort()` with a comparison function waits for functions as values
(0.6.0).

## D26. Generated projects carry a copy of the runtime crate

Decided 2026-12-22, for 0.3.0 (carries out D18). The runtime is now a crate,
`pyxidize-runtime` (`runtime/` in the workspace; its source is in
`src/runtime/` so that it ships inside the `pyxidize` package). `emit` writes
a copy of it into `pyxidize-runtime/` in the generated project, and the
program depends on it by path. Depending on a crates.io version instead
would need the network on the first build, which breaks the offline rule;
the copy keeps every project self-contained and pinned to the compiler that
made it. A crates.io option can come later, once the runtime is published.
The generated `main.rs` says `use pyxidize_runtime as pyxidize_rt;`, so
generated code reads as before.

## D27. Two modes, typed and dynamic, chosen per program

Decided 2026-12-22, for 0.3.0 (carries out D20). The typed profile stays
exactly as in 0.2.0. A program it rejects only for type reasons (`E310`,
`E401` to `E405`, or a construct such as a tuple that has no static type,
`E410`) is compiled in dynamic mode, where every value is a
`pyxidize_rt::value::Value` and every operation checks types at run time
with 1.0.1's messages. Auto mode is the default; `--mode typed` keeps 0.2.0's
strictness and `--mode dynamic` forces the dynamic runtime. The mode is
chosen for the whole program: mixing typed and dynamic values in one program
needs conversions at every boundary, which is the 0.10.0 item "compile values
to plain Rust types wherever the compiler can prove them". New language
features (exceptions, classes) will be built for dynamic mode first. In
dynamic mode, reading an unassigned variable raises `NameError` at run time,
as in 1.0.1, instead of `E310`.

## D28. Exceptions match by name, not by object

Decided 2026-12-22, for 0.4.0. Python 1.0.1's `except` compares the raised
string with each listed string by identity (`cmp_exception` in
`Python/ceval.c`), so equal literals in different functions were different
exceptions. Pyxidize compares by value. The 1.0.1 idiom, a module-level name
such as `error = 'mymodule.error'` that code raises and catches through the
name, behaves identically; only programs that relied on two equal literals
being different exceptions differ, and those are rare and fragile in 1.0.1
itself (constants are shared within a function).

## D29. Float formatting through Rust, laid out like C

Decided 2026-12-22, for 0.4.0. `repr()` of a float and `%e`, `%f`, `%g` use
C's `printf` in 1.0.1. The runtime has no C dependency, so it uses Rust's
float formatting, which is correctly rounded as glibc's is, and rewrites the
layout to C's: exponent with a sign and at least two digits, `%g` choosing
between `%e` and `%f` by C's rule and dropping trailing zeros unless `#`.

## D30. Overflow where 1.0.1 is undefined

Decided 2026-12-22, for 0.4.0. `int()` of a float that does not fit is a C
cast with undefined behaviour in 1.0.1; Pyxidize raises `OverflowError:
float too large to convert`. `long()` of an infinity or NaN does the same.

## D31. The program's modules are linked before analysis

Decided 2026-12-23, for 0.5.0. `import m` of the program's own `m.py` is
resolved by a linker that runs between parsing and analysis. Each module is
parsed and checked as a program on its own; then its top-level names are
renamed `m.name` (a dot cannot occur in a Python name, so nothing clashes),
its code is placed where the program first imports it, and the importer's
`m.x`, `m.x = v`, `m.f(...)` and `from m import` names are rewritten. The
rest of the compiler then sees one module, so typed mode, the definite
assignment check and code generation need nothing new, and a program with
modules builds to one binary. The cost: a run-time error in module code
names the program's file in its traceback. Module discovery is a port
(`linker::ModuleLoader`); the command line looks next to the program.

## D32. Classes call `__init__` and `__repr__` only, for now

Decided 2026-12-23, for 0.5.0. 1.0.1 calls many special methods on
instances (`__cmp__`, `__len__`, `__getitem__`, the number methods,
`__del__`). 0.5.0 supports the two that ordinary programs of the era rely on
most: `__init__` on instantiation and `__repr__` for printing (also inside
containers). Instances compare and hash by address, as 1.0.1 does for
classes without `__cmp__`. The others are listed as not yet supported.
(0.10.0 adds them; see D47.)

## D33. A `lambda` is a function of its own; built-ins are values

Decided 2026-12-24, for 0.6.0. The parser keeps a `lambda` as a function
definition inside the expression (its body returns the expression; tuple
parameters become hidden parameters unpacked at the top). The analyzer
registers every `lambda` in the module as a function named `lambda.N` and
the expression becomes that function as a value, which prints as
`<anonymous function at ...>`. Scoping is 1.0.1's: a `lambda` sees its
parameters, the module and the built-ins, so the generated code needs no
closures. Built-in functions and built-in module functions become values
(`Value::Builtin`) called through the runtime, with 1.0.1's `call_builtin`
rule: a one-argument built-in given several arguments gets their tuple.
`map`, `filter`, `reduce`, `apply` and `sort(f)` live in the runtime and get
a closure from the generated code to call function values. Calls of values
with the wrong number of arguments now raise 1.0.1's
`TypeError: arg count mismatch` (0.5.0 said `bad argument list`, which 1.0.1
keeps for an argument list that is not a tuple).

## D34. `del` in the definite assignment check

Decided 2026-12-24, for 0.6.0. `del name` makes the name unassigned, and
deleting a name that may be unassigned is a read of it. The check is not a
fixed point over loops, so a name deleted anywhere in a loop body (or a
`try` body) counts as unassigned throughout the loop, after it and in the
handlers. Such names become run-time checked (`NameError`), never compile
errors, since `del` is dynamic mode only. In auto mode, a program that
needs dynamic mode now reports the errors dynamic mode finds rather than
typed mode's.

## D35. Files buffer like stdio, and `print` follows `sys.stdout`

Decided 2026-12-24, for 0.7.0. A 1.0.1 file object is a C `FILE *`. Pyxidize
keeps a read buffer and a write buffer per file, flushes or seeks back when
a program switches between reading and writing, writes `sys.stderr` at
once, and flushes every open file when the program ends (C's `exit` does
the same). A file is closed when the program no longer holds it, as with
1.0.1's reference counting. `print` and expression statements write to
whatever `sys.stdout` holds and keep the soft space on that file object, so
`sys.stdout = f` redirects them and `f.write()` clears the soft space, as in
`writeobject` and `softspace`. Only file objects can stand in for the
standard files; 1.0.1 also calls a `write` method of any object, which
needs calls from the runtime into the program and can come later.

## D36. The command-line modules are written in Rust from 1.0.1's sources

Decided 2026-12-24, for 0.7.0. `os.py`, `posixpath.py`, `stat.py`,
`getopt.py`, `glob.py` and `fnmatch.py` are Python in 1.0.1, and `posix`
and `time` are C. Pyxidize writes all of them in its runtime, following
those sources line by line, rather than compiling the Python ones: they
need `regex`, `try` on module import and other features the profile does
not have yet, and a native version builds into every program without extra
files. `os.x` is `posix.x` and `os.path.x` is `posixpath.x`. The runtime
stays free of dependencies (generated programs must build offline), so
`time` and a few `posix` calls (`umask`, the user ids) declare the C
functions they need, on Unix only. Process control (`fork`, `exec`, `wait`,
descriptors) is left out.

## D37. `regex` is a port of 1.0.1's `regexpr.c`, bugs included

Decided 2026-12-24, for 0.8.0. 1.0.1's `regex` module wraps Tatu Ylonen's
`regexpr.c`, an Emacs-style backtracking matcher. Pyxidize ports it
operation by operation: the same byte code from the same compiler, the
same failure stack with its limit of 4100 points (beyond it, `regex.error:
match failure`), registers that are not restored on backtracking, and the
run-time change of a loop's jump into an update jump when the loop cannot
backtrack (which is what lets `a*` match long strings without reaching the
limit). A modern engine would accept more patterns and match some of them
differently, so programs would not behave as they did in 1994. The port
keeps the bugs a program can observe, such as `\B` matching at word edges
like `\b`. `regsub` follows `Lib/regsub.py`.

## D38. `struct` and `array` use the machine's layout

Decided 2026-12-24, for 0.8.0. 1.0.1's `struct` and `array` read and write C
types in place, so their sizes, alignment and byte order are the machine's.
Pyxidize does the same, as 1.0.1 compiled today would: `h` is 2 bytes, `i`
4, `l` 8 on 64-bit Unix (4 on the 32-bit machines of 1994), `f` 4 and `d` 8.
An array keeps its items as those bytes, so `tostring`, `byteswap` and
`tofile` give what 1.0.1 gives on the same machine. A program that must
read files written by a 32-bit machine can use `h` and `i`.

## D39. `eval` and `input` carry a small expression evaluator

Partly superseded in 0.14.0 by D55: in a program that uses `exec`,
`execfile` or `compile`, `eval` and `input` go through the interpreter
too. Other programs keep the expression evaluator described here.

Decided 2026-12-25, for 0.9.0, by the maintainer's pick among three
options. 1.0.1 runs `eval`, `input`, `exec` and `execfile` with its own
compiler and interpreter. Embedding a full interpreter in each binary
would be the largest job of any release; refusing all four would also rule
out `input()`, which many scripts of the time use to read numbers. So
binaries that call `eval` or `input` carry a tokenizer, parser and
evaluator for expressions only, written for the runtime (it has no
dependencies) and limited to the expressions the compiler accepts. The
generated code hands it the caller's variables, the module's variables
(which are then kept in the shared globals), the functions and imported
names, and a callback for calls of program functions, methods of
instances and `__repr__`. `exec`, `execfile()` and `compile()` stay
compile-time errors (`E512`, `E533`).

## D40. Attributes live in a real dictionary

Decided 2026-12-25, for 0.9.0. Instances and classes kept their
attributes in a small list. 1.0.1 keeps them in a dictionary and hands
that dictionary out as `__dict__`, so a key set through it is an
attribute. They are now a dictionary too; lookups of a few attributes
still scan it without hashing. Every `__name__`-shaped attribute is
read-only, as in `classobject.c`.

## D41. Double-quoted strings are accepted (correction)

Decided 2026-12-25, for 0.10.0. Since 0.1.0 the lexer rejected `"..."`
with `E201`, on the belief that 1.0.1 had single quotes only. Running
1.0.1's own `Lib/test/test_grammar.py` showed otherwise: `Parser/tokenizer.c`
reads double-quoted strings exactly like single-quoted ones, and
`parsestr` in `Python/compile.c` accepts either quote. Both are now
accepted, in compiled code and in `eval`, and `E201` is retired.
Representations pick their quotes as 1.0.1's `string_repr` does: single,
unless the string holds a single quote and no double quote.

## D42. `is` compares mutable objects by identity, values by value

Decided 2026-12-25, for 0.10.0. In 1.0.1, `is` compares object addresses.
Lists, dictionaries, instances, classes, files, arrays and regex objects
are shared objects here too, so they compare by address. None, numbers,
strings and tuples are values in Pyxidize's runtime, often made fresh
where 1.0.1 shared one object (small ints, the constants of one function),
so they compare by type and value. For the comparisons programs make in
practice, `x is None`, `type(a) is type(b)` and `a is b` on objects, the
results are 1.0.1's; `1000 is 1000` gives 1 where 1.0.1 might give 0.

## D43. Imports inside functions and blocks are seen module-wide

Decided 2026-12-25, for 0.10.0. 1.0.1 binds an import inside a function to
that function's locals, and runs a module's code when the statement is
first reached. Pyxidize resolves modules at compile time: an import of a
built-in module anywhere makes its name usable in the whole module, and an
import of one of the program's own modules inside a function or block is
moved to the top of the importing module, so its code runs when that
module starts. 1.0.1's regression tests and Demo scripts import this way
(`test_support.unload` imports `sys` inside a function).

## D44. A program's own names hide the built-ins

Decided 2026-12-25, for 0.10.0. Built-in functions were reserved names
(`E302`, `E305`). In 1.0.1 they are ordinary names looked up last, and
programs define their own `range` or take a parameter named `len`. A
function, variable or parameter of the program now hides the built-in of
that name, wherever the program's name is visible.

## D45. `sys.modules` starts empty (retired in 0.14.0)

Retired 2026-12-26: since 0.14.0 `sys.modules` starts with `__builtin__`,
`__main__` and `sys`, as in 1.0.1, and each module the program imports,
its own or a built-in one, is added as a module object when the import
runs; a module that `exec`'d code imports is added too. 1.0.1 also lists
the modules that its Python-written library modules import (`os` imports
`posix` and `posixpath`); Pyxidize's built-in modules import nothing.
Decided 2026-12-25, for 0.10.0. A compiled program's modules are part of
the binary, not objects loaded at run time, so `sys.modules` is an empty
dictionary that a program can still change. `sys.path` lists the
directories of `PYTHONPATH`, then `.`, and is not used to load anything.

## D46. `xrange` gives a list (retired in 0.11.0)

Retired 2026-12-25: since 0.11.0 `xrange` makes an xrange object as in
1.0.1, found by the operator sweep. Decided 2026-12-25, for 0.10.0. 1.0.1's `xrange` makes a range object that
computes its items when asked. Pyxidize gives the same list as `range`:
loops, indexing and `len` behave the same, and only `type()` and printing
the object differ.

## D47. Operator methods are hooks in programs with classes

Decided 2026-12-25, for 0.10.0, on the maintainer's choice of operator
methods before speed. A program with a class compiles every operator,
truth test, index, slice, `for` loop over a sequence, comparison and the
number and sequence built-ins to calls into the runtime's `instances`
module, which looks for an instance among the operands and calls its
special method through the program, following `classobject.c` and
`ceval.c` (no coercion for `+` and `*`, `__coerce__` for the rest,
`__cmp__` for ordering, `__len__` and `__getitem__` for sequences). With no
instance among the operands it does what the plain operation does. A
program with no classes compiles exactly as before, so it pays nothing.
`__del__` is not called: a compiled program frees objects when their last
reference goes, but 1.0.1's order and timing of `__del__` are not kept.

## D48. Number variables in dynamic code are Rust numbers

Decided 2026-12-25, for 0.10.0 (speed). In dynamic mode every value was a
`Value`, so `i = i + 1` built and matched an enum on every step. Now a
local variable that is always assigned before it is read, and that is
only ever bound by assigning an int expression (an int literal, another
such variable, `+ - * / %` or unary `-` and `+` of them) or by being the
counter of a `for` over `range`, is a Rust `i64`; one bound only by float
expressions is an `f64`. A variable that holds both kinds, or anything
else, stays a `Value`. Arithmetic on these expressions calls the same
checked functions as the runtime (`OverflowError: integer addition`,
`ZeroDivisionError: float division`), an int mixed with a float is
converted as 1.0.1 converts it, and comparisons of two numbers compare
the numbers. The value is boxed again only where it leaves (printing,
calls, containers), so behaviour is unchanged. Parameters stay `Value`,
because a caller may pass anything. The runtime also got int fast paths
for arithmetic, comparisons and list indexing, and borrowed variables
are no longer copied. On a benchmark of integer loops, recursion and a
list sieve, dynamic code went from 1.09 s to 0.26 s; a float loop went
from 0.85 s to 0.04 s.

## D49. The whole standard library stays in the one runtime crate

Decided 2026-12-25 by the maintainer ("Keep one crate"). Pyxidize aims to
support all of 1.0.1's standard library: its C modules ported to Rust and
its Python-written modules. They all go into `pyxidize-runtime`, the crate
the compiler copies into every program it builds (D26), not into a
separate `pyxidize-stdlib` crate. Built programs keep building offline
from the copied runtime, with nothing to publish in order.

## D50. In dynamic mode, `def` binds a variable when the function's name needs one

Decided 2026-12-25, for 0.11.0. A module-level function defined once, at
the top level, whose name is never assigned or declared `global`, stays a
plain Rust function called directly, as before. Every other `def` (defined
twice, inside a block, inside a function, or with its name assigned) is
compiled to a function of its own named `name.defN` and the statement
becomes an assignment of a function value to the name, in the scope where
it appears. The behaviour is 1.0.1's; only calls through the variable go
through the run-time call.

## D51. A class body runs in the enclosing scope, with hidden variables

Decided 2026-12-25, for 0.11.0. 1.0.1 runs a class body as code with a
dictionary of its own. Pyxidize compiles it inline in the scope where the
`class` statement appears: each name the body binds is kept in a hidden
variable of that scope (`N:name`, which no Python name can clash with),
cleared before the body runs; afterwards the bound ones become the class's
attributes, in the order the body first binds them. Every `def` in the
body becomes a function of its own (`Class.method`). Reads of a name the
body binds use the hidden variable; other names are the module's or the
built-ins, never an enclosing function's locals, as in 1.0.1. One
difference remains: 1.0.1 falls back to the module's value when a class
body reads one of its own names before binding it (`x = x`); Pyxidize
raises `NameError`.

## D52. Each module's code is a function that its first import calls

Decided 2026-12-25, for 0.12.0. The linker no longer pastes a module's
code where it is first imported. For each module `m` of the program it
makes a flag `m.__loaded__`, keeps `m`'s plain functions (defined once at
its top level, never assigned) as functions of the program, puts the rest
of `m`'s top-level code in a function `m.__body__` whose names are
declared global, and adds `m.__import__`, which sets the flag and calls
`m.__body__` the first time. Every import of `m`, wherever it is, becomes
a call of `m.__import__()`. This is 1.0.1's order of execution, cycles
included, and it still compiles in typed mode.

## D53. A module object's attributes go through generated hooks

Decided 2026-12-25, for 0.12.0. A program's own module is a
`Value::Module` holding its name. Reading, setting, deleting and listing
its attributes by name goes through functions the compiler generates for
the program (`pyx_mod_get` and the rest), which map each attribute to the
module's shared variable or plain function; an attribute the module does
not define is kept in the runtime, as are those a program sets on a
built-in module. `m.x` written in the source still compiles to the
variable directly.

## D54. The `access` statement keeps 1.0.1's access objects

Decided 2026-12-25, for 0.13.0. `access` compiles in dynamic mode only.
The runtime has 1.0.1's access object (`Value::Access`: value, owner,
type, mode; `pyxidize_rt::access`), and a program with an `access`
statement routes every variable read, assignment and `del` through it, so
any name may hold one; such a program keeps every variable as an
`Option<Value>` and no number variables (D48). Who asks follows 1.0.1's
`ceval.c`: a function's own locals and a scope's assignments are the
owner's, module variables and class bodies are read as the running
module, attributes are asked for by the running method's class. Each
function of the program records its module when it starts and takes the
class it was found in from the call (`Callee::Func` of a method that
lookup marked with its class), which stands for 1.0.1's frame owner. The
three places where 1.0.1 skips the access object (`STORE_GLOBAL` and
`DELETE_GLOBAL` in a function, `DELETE_FAST`) skip it here too. A module
or program with an `access` statement keeps every `def` as code that
binds a variable, so that `access *` can protect functions.

## D55. `exec`, `execfile` and `compile` run in an interpreter in the binary

Decided 2026-12-26, for 0.14.0, by the maintainer's pick ("Full
interpreter") among three options: an interpreter, compiling only literal
strings, or both. 1.0.1's debuggers, profiler, `persist` and `test_b1` run
code that is built at run time, so only an interpreter covers them.

The compiler's lexer and parser moved into the runtime
(`src/runtime/syntax/`, with `source.rs` and `diagnostics.rs`), and the
compiler uses the same files, so code that `exec` runs is read with the
same grammar and the same errors as a program. `pyxidize_rt::interp`
walks the syntax tree: every 1.0.1 statement and expression, functions
and classes defined in interpreted code (`Value::IFunc`, `IMethod`), code
objects from `compile` (`Value::Code`), and `.py` modules imported from
interpreted code and found on `sys.path`.

Interpreted code and compiled code share one world. Interpreted code
reaches the program through a host callback (`HostCall`) that the
generated code provides: calls of compiled functions and methods,
attributes, printing, the program's module variables, and imports of the
program's own modules and the built-in ones. Compiled code reaches what
interpreted code made through the same module hooks as other dynamic
names (D53), and calls interpreted functions through `Callee::Interp`.

So a program with `exec`, `execfile` or `compile` keeps every module
variable in the shared globals and generates the module hooks; its
imports become module variables, a name it reads but never assigns is
looked up when it runs (no W308 warning, since `exec` may define it), and
its `eval` and `input` use the interpreter (D39 holds for other programs).
In a function, `exec` gets a dictionary of the function's variables and
the function takes back their new values afterwards; names that the code
creates and the function does not have stay in a dictionary of extra
locals, which `dir()`, later reads and later `exec` statements in that
function see, as with 1.0.1's unoptimized locals.

Kept differences from 1.0.1: an error raised in interpreted code reports
the line of the `exec` statement in the program, with no frames inside
the interpreted code; `exec` in a class body uses the module's namespace;
the `access` statement inside interpreted code raises SystemError. An
import of a module found nowhere is `ImportError` when it runs (W311),
as in 1.0.1, so `try: import m` / `except ImportError` works.

## D56. C modules: one native object kind, and crates only when imported

Decided 2026-12-26, for 0.15.0. The rule is the maintainer's: "For modules
with C dependencies we provide alternative Rust dependencies." For the two
modules of the first wave that need a C library, `mpz` (GNU MP) and `dbm`
(ndbm), the maintainer picked "Crates when imported" among three options:
crates when imported, always-on crates, or writing both in Rust.

Objects of C modules are one kind of value, `Value::Native(Rc<dyn
NativeObj>)` (`pyxidize_rt::native`). The trait has a type name, a list
of methods and a call for them, attributes, a repr, `len`, indexing and
assignment, and for number kinds (1.0.1's `tp_as_number`) coercion,
binary and unary operators, truth and comparison. The arithmetic,
comparison and conversion functions of `value.rs` call those hooks when an
operand is such a number, after the kind's coercion, as 1.0.1's `coerce`
does. A new module adds a type without touching `Value` again.

`mpz` is written over `num-bigint` (with `num-integer` and `num-traits`)
and `dbm` over `redb`, each behind a feature of `pyxidize-runtime`
(`mpz`, `dbm`) with optional dependencies. The generated project's copy of
the runtime always declares the features; when the program imports one of
these modules, the generated manifest adds the module's crates and turns
its feature on by default, and the build drops `--offline`
(`GeneratedProject::registry_crates`). Every other program keeps building
offline with no dependencies (D16). The other modules of the wave
(`strop`, `marshal`, `md5`, `rotor`, `pwd`, `grp`, `select`, `fcntl`,
`socket`) are written in Rust in the runtime, on the C library calls that
the standard library and `libc` declarations give.

Kept differences from 1.0.1: the 64-bit limb of `mpz`, `>>` rounding
toward minus infinity, `marshal` writing ints over 32 bits as longs, and
`dbm`'s single `name.db` file with sorted keys.

## Open questions for the maintainer

- Whether to keep D4 (printing expression statements) as the default or add
  an option like 1.0.1's `-k`.
