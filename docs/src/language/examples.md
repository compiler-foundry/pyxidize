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

## Rejected

Each of these stops with the diagnostics named. Run `pyxidize check` on one to see the messages.

### `type_conflict.py` (E401)

```python
{{#include ../../../examples/rejected/type_conflict.py}}
```

### `ambiguous.py` (E402)

```python
{{#include ../../../examples/rejected/ambiguous.py}}
```

### `procedure_value.py` (E404)

```python
{{#include ../../../examples/rejected/procedure_value.py}}
```

### `maybe_unassigned.py` (E310)

```python
{{#include ../../../examples/rejected/maybe_unassigned.py}}
```

### `true_false.py` (E308)

```python
{{#include ../../../examples/rejected/true_false.py}}
```

### `not_python_1.py` (E201, E203, E204)

```python
{{#include ../../../examples/rejected/not_python_1.py}}
```

### `list_types.py` (E401)

```python
{{#include ../../../examples/rejected/list_types.py}}
```

### `unsupported.py` (E501, E510, E520)

```python
{{#include ../../../examples/rejected/unsupported.py}}
```

### `bad_indent.py` (E104)

```python
{{#include ../../../examples/rejected/bad_indent.py}}
```
