# The command line

```text
pyxidize check SOURCE [OPTIONS]
pyxidize emit  SOURCE --out-dir DIR [OPTIONS]
pyxidize build SOURCE --out-dir DIR [OPTIONS]
```

| Command | What it does |
|---|---|
| `check` | Parses and type-checks `SOURCE`, and reports diagnostics. Writes nothing. |
| `emit` | Writes a Cargo project for `SOURCE` into `DIR`. |
| `build` | Like `emit`, then runs `cargo build` in `DIR` and prints the binary's path. |

| Option | Meaning |
|---|---|
| `--out-dir DIR` | The project directory (`emit`, `build`). |
| `--bindings FILE` | A JSON file declaring Rust functions the program may call. See [Rust bindings](bindings.md). |
| `--events FILE` | Write compiler decisions as JSON Lines to `FILE`, or to standard output with `-`. See [Compiler events](events.md). |
| `--package NAME` | Cargo package and binary name. The default comes from the source file name: `fib.py` gives `fib`. |
| `--path DIR` | Also look for imported modules in `DIR`, after the source file's own directory. Give it more than once for several directories, like `PYTHONPATH` (0.10.0). |
| `--debug` | `build` without optimisations. |
| `--mode MODE` | `auto` (default): typed mode when every name has one type, dynamic mode otherwise; `typed`: type problems are errors; `dynamic`: every value is checked at run time (decision D27). `check` prints which mode it used. |
| `-h`, `--help` | Show help. |
| `-V`, `--version` | Show the version. |

## Output locations

`emit` and `build` write these files into `DIR`:

| File | Content |
|---|---|
| `Cargo.toml` | A standalone package with its own `[workspace]` |
| `src/main.rs` | The generated program |
| `pyxidize-runtime/` | A copy of the `pyxidize-runtime` crate (run-time support), so the project builds offline |
| `pyxidize-map.json` | The source map |
| `.pyxidize-generated` | The marker that allows regeneration |

`build` compiles into `DIR/target` (whatever `CARGO_TARGET_DIR` says) with
`--offline` (except for a program that imports `mpz` or `dbm`, whose
crates come from crates.io, D56), and prints `DIR/target/release/<package>`, or
`DIR/target/debug/<package>` with `--debug`. Nothing is installed globally.

## Overwrite policy

`DIR` may be missing (it is created), empty, or a directory Pyxidize wrote
before (it holds `.pyxidize-generated`). Anything else is refused and left
untouched. In a directory written before, only the generated files are
replaced; `target/` and any files you added stay.

`--events FILE` never overwrites an existing file.

## Exit status

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | The program has errors (diagnostics on standard error) |
| 2 | Usage error |
| 3 | File, overwrite or build error |
