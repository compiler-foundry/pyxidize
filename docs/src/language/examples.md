# Examples

The repository's `examples/` folder holds programs that compile and programs that are rejected. The accepted ones are checked by the test suite against their expected output.

## Accepted

### `fib.py`

Fibonacci numbers, iterative and recursive.

```python
{{#include ../../../examples/accepted/fib.py}}
```

Output:

```text
{{#include ../../../examples/accepted/fib.expected}}
```

### `arith.py`

Integer arithmetic as 1.0.1 defines it.

```python
{{#include ../../../examples/accepted/arith.py}}
```

Output:

```text
{{#include ../../../examples/accepted/arith.expected}}
```

### `strings.py`

Strings, repetition, comparison and expression statements.

```python
{{#include ../../../examples/accepted/strings.py}}
```

Output:

```text
{{#include ../../../examples/accepted/strings.expected}}
```

### `globals.py`

Module variables shared with functions, and `global`.

```python
{{#include ../../../examples/accepted/globals.py}}
```

Output:

```text
{{#include ../../../examples/accepted/globals.expected}}
```

### `gcd_binding.py`

A Rust binding (run with `--bindings examples/bindings.json`).

```python
{{#include ../../../examples/accepted/gcd_binding.py}}
```

Output:

```text
{{#include ../../../examples/accepted/gcd_binding.expected}}
```

### `sieve.py`

The sieve of Eratosthenes: lists, `for` loops over `range()`, and item
assignment (0.2.0).

```python
{{#include ../../../examples/accepted/sieve.py}}
```

Output:

```text
{{#include ../../../examples/accepted/sieve.expected}}
```

### `words.py`

Strings as sequences: splitting, indexing, slicing, `ord()`/`chr()`, `in`,
and list methods (0.2.0).

```python
{{#include ../../../examples/accepted/words.py}}
```

Output:

```text
{{#include ../../../examples/accepted/words.expected}}
```

### `bank.py`

Classes, inheritance and the `string` module (0.5.0).

```python
{{#include ../../../examples/accepted/bank.py}}
```

Output:

```text
{{#include ../../../examples/accepted/bank.expected}}
```

### `functional.py`

Functions as values: `lambda`, `map`, `filter`, `reduce`, `apply`, `*args`,
tuple parameters, unpacking and `del` (0.6.0).

```python
{{#include ../../../examples/accepted/functional.py}}
```

Output:

```text
{{#include ../../../examples/accepted/functional.expected}}
```

### `inventory.py`

Files, `sys.stdout` redirection, `getopt`, `glob`, `os` and `time`
(0.7.0). A list unpacks only into a list target
in 1.0.1, hence `[name, count, price] = ...`.

```python
{{#include ../../../examples/accepted/inventory.py}}
```

Output:

```text
{{#include ../../../examples/accepted/inventory.expected}}
```

### `records.py`

Log lines read with `regex`, rewritten with `regsub`, packed with
`struct` and counted in an `array` (0.8.0).

```python
{{#include ../../../examples/accepted/records.py}}
```

Output:

```text
{{#include ../../../examples/accepted/records.expected}}
```

### `settings.py`

A settings object filled from `name = value` lines with `getattr`,
`setattr`, `hasattr`, `dir`, `__dict__` and `eval` (0.9.0). Each value is
evaluated with the settings read so far as its names.

```python
{{#include ../../../examples/accepted/settings.py}}
```

Output:

```text
{{#include ../../../examples/accepted/settings.expected}}
```

### A command-line tool: `calc.py`

`examples/cli/calc.py` is a desk calculator: each line of standard input is
an expression, evaluated with `eval` in a dictionary that keeps named
results and the last result as `_`:

```text
pyxidize build examples/cli/calc.py --out-dir calc
printf 'r = 2.0\npi * r * r\n' | calc/target/release/calc
```

```python
{{#include ../../../examples/cli/calc.py}}
```

### A command-line tool: `grep.py`

`examples/cli/grep.py` prints the lines that match a regular expression in
1.0.1's syntax, with `-i`, `-n` and `-v`:

```text
pyxidize build examples/cli/grep.py --out-dir grep
grep/target/release/grep -n 'def \|class ' examples/cli/grep.py
```

```python
{{#include ../../../examples/cli/grep.py}}
```

### A command-line tool: `wc.py`

`examples/cli/wc.py` counts lines, words and characters like the Unix
`wc`, from files named on the command line or from standard input:

```text
pyxidize build examples/cli/wc.py --out-dir wc
printf 'hello world\n' | wc/target/release/wc
wc/target/release/wc -l README.md CHANGELOG.md
```

```python
{{#include ../../../examples/cli/wc.py}}
```

### A program with its own module

`examples/modules/report.py` imports `examples/modules/geometry.py`; build
it with `pyxidize build examples/modules/report.py --out-dir out`.

```python
{{#include ../../../examples/modules/geometry.py}}
```

```python
{{#include ../../../examples/modules/report.py}}
```

Output:

```text
{{#include ../../../examples/modules/report.expected}}
```

### `ledger.py`

Exceptions, floats, long integers and `%` formatting, compiled in dynamic
mode (0.4.0).

```python
{{#include ../../../examples/accepted/ledger.py}}
```

Output:

```text
{{#include ../../../examples/accepted/ledger.expected}}
```

### `phonebook.py`

Dictionaries, tuples and `None`, compiled in dynamic mode (0.3.0).

```python
{{#include ../../../examples/accepted/phonebook.py}}
```

Output:

```text
{{#include ../../../examples/accepted/phonebook.expected}}
```

## Rejected in typed mode

These programs break the typed profile's rules. `pyxidize check --mode typed`
stops with the diagnostics named; in the default auto mode they compile in
dynamic mode instead, and the problem, if any, shows at run time.

### `type_conflict.py` (E401)

```python
{{#include ../../../examples/typed/type_conflict.py}}
```

### `ambiguous.py` (E402)

```python
{{#include ../../../examples/typed/ambiguous.py}}
```

### `procedure_value.py` (E404)

```python
{{#include ../../../examples/typed/procedure_value.py}}
```

### `maybe_unassigned.py` (E310)

```python
{{#include ../../../examples/typed/maybe_unassigned.py}}
```

### `list_types.py` (E401)

```python
{{#include ../../../examples/typed/list_types.py}}
```

## Rejected

Each of these stops with the diagnostics named, in every mode. Run
`pyxidize check` on one to see the messages.

### `true_false.py` (E308)

```python
{{#include ../../../examples/rejected/true_false.py}}
```

### `not_python_1.py` (E201, E203, E204)

```python
{{#include ../../../examples/rejected/not_python_1.py}}
```

### `unsupported.py` (E512, E515, E516)

```python
{{#include ../../../examples/rejected/unsupported.py}}
```

### `bad_indent.py` (E104)

```python
{{#include ../../../examples/rejected/bad_indent.py}}
```
