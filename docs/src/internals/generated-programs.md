# Generated programs

`pyxidize emit` writes a complete Cargo project. Its only dependencies are
binding crates, so it builds offline, and it does not depend on Pyxidize.

## Layout

```text
out/fib/
├── .pyxidize-generated     marker: allows `emit` to write here again
├── Cargo.toml              standalone package with its own [workspace]
├── pyxidize-map.json       source map
├── pyxidize-runtime/       copy of the pyxidize-runtime crate (path dependency)
│   ├── Cargo.toml
│   └── src/lib.rs
└── src/
    └── main.rs             the program (`use pyxidize_runtime as pyxidize_rt;`)
```

## `main.rs`

For this source:

```python
counter = 0

def bump(by):
    global counter
    counter = counter + by
    return counter

bump(5)
print counter
```

the generated program has:

- a `Globals` struct holding `counter: Option<i64>`, because a function
  uses it (a read before assignment is a `NameError`, as in 1.0.1);
- a `Ctx` struct with the globals and standard output;
- `fn bump(cx: &mut Ctx, by: i64) -> PyResult<i64>`;
- `fn run(cx: &mut Ctx) -> PyResult<()>` for the module body;
- `fn main()`, which runs `run`, ends any open output line, and prints a
  traceback and exits with status 1 on an error.

Every statement is preceded by a comment with its Python line:

```rust
// py 5: counter = counter + by
let pyx_v1 = pyxidize_rt::add(pyxidize_rt::global(&cx.g.counter, "counter", 5)?, by, 5)?;
cx.g.counter = Some(pyx_v1);
```

Module variables that no function uses are plain Rust locals of `run`.
Python names are kept; names that clash with Rust keywords or with the
program's own names (`cx`, `run`, `main`, …) get a `_py` suffix.

## The runtime crate

The runtime module implements what the profile keeps from 1.0.1:

| Function | Behaviour |
|---|---|
| `add`, `sub`, `mul`, `neg`, `abs` | Checked; `OverflowError` with 1.0.1's message |
| `div`, `rem` | Floor division; remainder with the divisor's sign; `ZeroDivisionError` |
| `concat`, `repeat` | String concatenation and repetition (negative counts give `''`) |
| `global` | Reads a shared module variable, or raises `NameError` |
| `repr_str`, `repr`, `Repr` | 1.0.1's string conversion (quote choice, octal escapes; `[1, 'a']` for lists) |
| `len`, `str_index`, `str_slice`, `str_items`, `str_contains`, `ord`, `chr` | Byte strings as sequences (0.2.0) |
| `List<T>` | A shared list: `get`, `set`, `slice`, `set_slice`, `concat`, `repeat`, `item` (for loops) and the 1.0.1 list methods (0.2.0) |
| `range`, `range_list` | 1.0.1's `range()` count, as numbers to loop over or as a list (0.2.0) |
| `Out` | Standard output with the `print` soft-space rule; bytes 128-255 written as single bytes |
| `PyErr::report` | `Traceback (innermost last):` and the error line |

A `for` loop over a list reads it by index each time round, as 1.0.1 does,
so this program prints `1 2 3 4`:

```python
x = [1, 2]
for v in x:
    if v < 3:
        x.append(v + 2)
    print v,
```

The loop becomes:

```rust
// py 2: for v in x:
let pyx_s2 = x.clone();
let mut pyx_n3 = 0;
while let Some(pyx_x1) = pyx_s2.item(pyx_n3) {
    pyx_n3 += 1;
    v = pyx_x1;
```

## The source map

`pyxidize-map.json` lists, for each mapped Rust line, the Python line and
column it came from, and whether it is a function or a statement. Its format
is
[`schemas/source-map.jtd.json`](https://github.com/compiler-foundry/pyxidize/blob/main/schemas/source-map.jtd.json).

## Determinism

The same input gives byte-identical files. No hash-map iteration order
reaches the output, and nothing time- or machine-dependent is written except
the binding crate paths you supply.
