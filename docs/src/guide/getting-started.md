# Getting started

## Install

Pyxidize needs a Rust toolchain (edition 2024, Rust 1.85 or later). The
repository pins its versions for [asdf](https://asdf-vm.com) in
`.tool-versions`.

```sh
cargo install pyxidize            # from crates.io, once published
# or, from a checkout:
cargo install --path .
```

`cargo` must stay on the `PATH`: `pyxidize build` runs it to compile the
generated project.

## Your first program

Save this as `hello.py`. Python 1.0.1 strings use single quotes, and `print`
is a statement:

```python
def greet(name):
    return 'Hello, ' + name + '!'

print greet('world')
n = 3
while n > 0:
    print n,
    n = n - 1
print
```

Check it, then build it:

```console
$ pyxidize check hello.py
ok: hello.py (1 function, 1 module variable)
$ pyxidize build hello.py --out-dir out/hello
out/hello/target/release/hello
$ out/hello/target/release/hello
Hello, world!
3 2 1
```

`out/hello` is an ordinary Cargo project. Open `out/hello/src/main.rs` to
see the Rust: each Python function became a Rust function, and each
statement has a `// py N:` comment pointing at its source line.

## When a program is rejected

Pyxidize stops with a diagnostic when a program is outside the 0.1.0 profile
or is not Python 1.0.1:

```console
$ pyxidize check bad.py
error[E401]: type conflict in assignment to `x`: int and str do not mix
  --> bad.py:3:1
  |
3 | x = 'one'
  | ^
  = note: int: integer literal at line 2, column 5
  = note: str: string literal at line 3, column 5
```

Each code is explained in [Diagnostics](../language/diagnostics.md).

## Things that surprise modern Python users

- There are no `True` and `False`: comparisons give `1` and `0`.
- `/` on integers is floor division: `-7 / 2` is `-4`.
- A bare expression on its own line prints its value: a line holding `1 + 2`
  prints `3`.
- Double-quoted strings, `**` and `+=` did not exist yet.
