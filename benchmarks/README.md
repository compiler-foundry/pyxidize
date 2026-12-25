# Benchmarks

Small programs that use a dictionary (`d = {}`), so they compile in
dynamic mode, to measure decision D48 (number variables as Rust numbers).

| Program | 0.9.0 | 0.10.0 |
|---|---|---|
| `ints.py` (recursion, a list sieve, a counting loop) | 1.09 s | 0.26 s |
| `floats.py` (a float integration loop) | 0.85 s | 0.04 s |

Measured on 2026-12-25 on the development machine with
`pyxidize build` (release profile). Times vary by machine; the ratio is
what matters.
