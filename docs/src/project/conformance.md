# Conformance

Python 1.0.1 came with its own regression tests: `Lib/test/testall.py`
runs six of them and `Lib/test/testall.out` holds the output 1.0.1 prints.
Pyxidize keeps an unchanged copy of these files in
`conformance/python-1.0.1/`, under 1.0.1's copyright notice, and
`tests/conformance.rs` checks each release against them: each test is
compiled, built and run, and passes only if it prints exactly its part of
`testall.out`.

## Results

| Test | 0.10.0 | 0.14.0 |
|------|--------|--------|
| `test_grammar` | Rejected: uses `exec` | **Passes** (with one fix, below) |
| `test_opcodes` | **Passes** | **Passes** |
| `test_operations` | **Passes** | **Passes** |
| `test_builtin` | Rejected: `test_b1` uses `execfile`, `test_b2` uses `reload` | **Passes** |
| `test_exceptions` | Rejected: uses `exec` | **Passes** |
| `test_types` | **Passes** | **Passes** |

**Pass rate: 6 of 6 since 0.14.0**, when `exec`, `execfile` and `compile`
arrived (D55), with `sys.maxint`, `ImportError` at run time and
`sys.modules`. Before 0.10.0, none compiled: they needed `is`, the
bitwise operators, `type`, `cmp`, `min`, imports inside functions,
double-quoted strings and modules as values.

The one fix is to `test_grammar` itself. Pyxidize's `sys.maxint` is
9223372036854775807, so the test takes its branch for 64-bit ints, which
compares `9223372036854775807-1` with `-01000000000000000000000`: the
minus sign is on the wrong side, and negating the most negative int raises
`OverflowError` on any 64-bit 1.0.1. `tests/conformance.rs` runs the test
with the sign moved, as in the 32-bit branch above it; the copy in
`conformance/python-1.0.1/` stays unchanged.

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

## `exec`, `execfile` and `compile`

`conformance/exec` holds two programs written for 0.14.0, `basics.py` and
`files.py` (which runs `helper.py` with `execfile`), and the output a real
Python 1.0.1 prints for each in their `.out` files. They try `exec` at the
top level, in functions and in dictionaries, `def` and `class` in
interpreted code, `eval` and `compile`, names that `exec` creates in a
function, errors raised in interpreted code, `ImportError` for missing
modules and `sys.modules`. `tests/exec.rs` builds both and compares; they
match exactly.

## The first C modules

`conformance/cmods` holds six programs written for 0.15.0 and the output
of a Python 1.0.1 built with those modules
(`tools/build-python-1.0.1-cmods.sh`): `strings_marshal_md5.py`,
`rotor_cipher.py`, `unix_sockets.py` (pwd, grp, socket, select, fcntl),
`posix_process.py` (fork, exec, pipes and file descriptors),
`bignums.py` (mpz) and `databases.py` (dbm). `tests/cmods.rs` builds
each and compares; the mpz and dbm tests fetch crates, so they run only
with `cargo test --test cmods -- --ignored`. `unix_sockets.py` reads the
machine's user database and `/etc/services`, so its output assumes a
Linux system with a `root` user.

## Running it

```text
cargo test --test conformance
```

To try a 1.0.1 script against 1.0.1's library modules:

```text
pyxidize check script.py --path /path/to/python-1.0.1/Lib
```
