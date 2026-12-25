# Conformance

`python-1.0.1/Lib/test/` holds Python 1.0.1's own regression tests, copied
unchanged from the 1.0.1 release, with their expected output
`testall.out`. They are Copyright 1991-1994 Stichting Mathematisch Centrum,
Amsterdam, and are distributed under the notice in
`python-1.0.1/COPYRIGHT`.

`tests/conformance.rs` compiles each test that `testall.py` runs with
Pyxidize, runs it and compares its output with its part of `testall.out`.
The results for each release are in the book's conformance chapter
(`docs/src/project/conformance.md`).
