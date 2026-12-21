# Rust bindings

Declare each Rust function explicitly in a JSON file and pass it with
`--bindings`:

```json
{
  "crates": [{ "package": "my-math", "path": "../my-math" }],
  "functions": [
    { "name": "gcd", "rust_path": "my_math::gcd",
      "params": ["int", "int"], "returns": "int" }
  ]
}
```

- `path` is relative to the bindings file; it becomes a path dependency.
- The first segment of `rust_path` must be a declared crate, with `-` as `_`.
- Types: `int` = `i64`; `str` = `&str` in, `String` out; `none` = `()`
  (return only).
- The Python name cannot be a keyword, `None`, or also a variable or `def`.
- Rust signature for the example: `pub fn gcd(a: i64, b: i64) -> i64`.

Schema: `schemas/bindings.jtd.json` (JSON Type Definition, RFC 8927).
