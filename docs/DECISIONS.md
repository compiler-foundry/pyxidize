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

## D12. One crate, generated runtime copied into each project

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
[HISTORICAL-REFERENCE.md](HISTORICAL-REFERENCE.md).

## D16. MIT licence

Chosen by the maintainer on 2026-12-21: MIT, with the standard README
signature block.

## Open questions for the maintainer

- GitHub organization for the repository.
- Whether to keep D4 (printing expression statements) as the default or add
  an option like 1.0.1's `-k`.
