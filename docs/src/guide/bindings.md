# Rust bindings

A Python program can call a Rust function, but only one that you declare
explicitly: its Python name, its Rust path, and its parameter and return
types. Nothing is discovered automatically.

## The bindings file

```json
{
  "crates": [
    { "package": "fixture-math", "path": "../fixtures/fixture-math" }
  ],
  "functions": [
    { "name": "gcd", "rust_path": "fixture_math::gcd",
      "params": ["int", "int"], "returns": "int" }
  ]
}
```

- `crates` lists the crates that provide functions. Each becomes a path
  dependency of the generated project. A relative `path` is resolved against
  the bindings file's directory.
- `functions` lists the functions. The first segment of `rust_path` must be a
  declared crate (with `-` written as `_`).
- Types: `int` is `i64`; `str` is passed as `&str` and returned as `String`;
  `none` is `()` (return type only).

The format is described by
[`schemas/bindings.jtd.json`](https://github.com/compiler-foundry/pyxidize/blob/main/schemas/bindings.jtd.json)
(JSON Type Definition, RFC 8927).

## Using it

```python
a = 1071
b = 462
print 'gcd(1071, 462) =', gcd(a, b)
```

```console
$ pyxidize build gcd_binding.py --out-dir out/gcd --bindings examples/bindings.json
out/gcd/target/release/gcd-binding
$ out/gcd/target/release/gcd-binding
gcd(1071, 462) = 21
```

The Rust side is an ordinary function:

```rust
pub fn gcd(a: i64, b: i64) -> i64 { /* ... */ }
```

## Rules

- A binding acts like a built-in function: it is not a module variable, and
  its name cannot be assigned, used as a parameter, or defined with `def`.
- Calls are type-checked against the declared signature (`E401`, `E406`).
- Each use reports a `binding_resolved` event.

## From Rust

```rust
use pyxidize::bindings::{BindingSet, ExternalCrate};
use pyxidize::semantics::ValueType;

let mut set = BindingSet::new();
set.add_crate(ExternalCrate::path("fixture-math", "/abs/path/fixture-math"))?;
set.bind("gcd", "fixture_math::gcd", vec![ValueType::Int, ValueType::Int], ValueType::Int)?;
```

Generic functions, traits, lifetimes and automatic discovery of crate APIs
are outside 0.1.0.
