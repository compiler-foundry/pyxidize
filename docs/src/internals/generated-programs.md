# Generated programs

`pyxidize emit` writes a complete Cargo project. Its only dependencies are
binding crates, so it builds offline, and it does not depend on Pyxidize.

## Layout

```text
out/fib/
├── .pyxidize-generated     marker: allows `emit` to write here again
├── Cargo.toml              standalone package with its own [workspace]
├── pyxidize-map.json       source map
└── src/
    ├── main.rs             the program
    └── pyxidize_rt.rs      run-time support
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

## `pyxidize_rt.rs`

The runtime module implements what the profile keeps from 1.0.1:

| Function | Behaviour |
|---|---|
| `add`, `sub`, `mul`, `neg`, `abs` | Checked; `OverflowError` with 1.0.1's message |
| `div`, `rem` | Floor division; remainder with the divisor's sign; `ZeroDivisionError` |
| `concat`, `repeat` | String concatenation and repetition (negative counts give `''`) |
| `global` | Reads a shared module variable, or raises `NameError` |
| `repr_str` | 1.0.1's string conversion (quote choice, octal escapes) |
| `Out` | Standard output with the `print` soft-space rule |
| `PyErr::report` | `Traceback (innermost last):` and the error line |

## The source map

`pyxidize-map.json` lists, for each mapped Rust line, the Python line and
column it came from, and whether it is a function or a statement. Its format
is
[`schemas/source-map.jtd.json`](https://github.com/compiler-foundry/pyxidize/blob/main/schemas/source-map.jtd.json).

## Determinism

The same input gives byte-identical files. No hash-map iteration order
reaches the output, and nothing time- or machine-dependent is written except
the binding crate paths you supply.
