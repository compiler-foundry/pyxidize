# Conformance

Python 1.0.1 came with its own regression tests: `Lib/test/testall.py`
runs six of them and `Lib/test/testall.out` holds the output 1.0.1 prints.
Pyxidize keeps an unchanged copy of these files in
`conformance/python-1.0.1/`, under 1.0.1's copyright notice, and
`tests/conformance.rs` checks each release against them: each test is
compiled, built and run, and passes only if it prints exactly its part of
`testall.out`.

## Results

| Test | 0.10.0 | Why not |
|------|--------|---------|
| `test_grammar` | Rejected | Uses `exec` (`E512`), which runs statements from a string (D39) |
| `test_opcodes` | **Passes** | |
| `test_operations` | **Passes** | |
| `test_builtin` | Rejected | Its `test_b1` uses `execfile` (`E533`, D39); its `test_b2` uses `reload` and sets an attribute of `sys` |
| `test_exceptions` | Rejected | Uses `exec` (`E512`) |
| `test_types` | **Passes** | |

**Pass rate: 3 of 6.** Before 0.10.0, none compiled: they needed `is`,
the bitwise operators, `type`, `cmp`, `min`, imports inside functions,
double-quoted strings and modules as values.

## Demo scripts

1.0.1's `Demo/` directory has no expected output, so it is a measure of
what compiles rather than a pass or fail. With `--path` pointing at 1.0.1's
`Lib` (for `calendar`, `tokenize` and the other library modules written in
Python), these compile with 0.10.0:

- `Demo/scripts`: `eqfix.py`, `fact.py`, `from.py`, `ftpstats.py`,
  `lpwatch.py`, `makedir.py`, `markov.py`, `mkrcs.py`, `pi.py`,
  `unbirthday.py`, `update.py`.
- `Demo/classes`: `Complex.py`, `Dates.py`, `Rat.py`, `Rev.py`, `Vec.py`.
  All five run to the end; `Complex.py`, `Rat.py` and `Vec.py` use
  operator methods such as `__add__`, `__coerce__` and `__cmp__` (D47).

The others need a C module of 1.0.1 (`audioop`, `md5`, `rgbimg`, `select`,
`marshal`, `dbm`), assign to a name that is also a function (`primes.py`),
use a name that is never defined (`bitvec.py`, a bug in the demo itself) or
import `__builtin__` (`Range.py`).

## The `access` statement

`conformance/access` holds two programs written for 0.13.0, `classes.py`
and `modules.py` (with the module `accmod.py`), and the output a real
Python 1.0.1 prints for each, standard output then standard error, in
their `.out` files. They try every rule of the `access` statement:
private, protected and public bits, `access *`, inherited and privileged
access, instance copies and `ConflictError`, module variables from another
module, names in functions and class bodies, type checks and `del`.
`tests/access.rs` builds both and compares; they match exactly. 1.0.1's
own `Lib/wave.py`, which protects its readers' and writers' state with
`access`, also writes and reads a WAV file as under 1.0.1.

## Running it

```text
cargo test --test conformance
```

To try a 1.0.1 script against 1.0.1's library modules:

```text
pyxidize check script.py --path /path/to/python-1.0.1/Lib
```
