# Historical reference: Python 1.0.1

Python 1.0.1 (February 1994) is the semantic baseline of Pyxidize. This page
says where the reference came from and which files were read.

## Obtaining the sources

The canonical release is
`https://www.python.org/ftp/python/src/python1.0.1.tar.gz`, SHA-256
`1ce4167d0a297a6f9cc74f9b8da53ff359d872c18bf10e98563c7ba4a5f9893b`.

For 0.1.0 that host could not be reached from the build environment, so the
tarball and checksum were **not** verified. The sources were read from the
official CPython repository instead:

```sh
git init cpython-v1.0.1 && cd cpython-v1.0.1
git fetch --depth 1 https://github.com/python/cpython refs/tags/v1.0.1:refs/tags/v1.0.1
git checkout v1.0.1   # d9193c67d66c63e329d01cea009bace2ae67480e
```

That tag was created by `cvs2svn` (`release101`) and is not byte-identical to
the tarball (its `README` still calls the release an alpha, for example).
Findings should be re-checked against the tarball when possible:

```sh
curl -LO https://www.python.org/ftp/python/src/python1.0.1.tar.gz
echo "1ce4167d0a297a6f9cc74f9b8da53ff359d872c18bf10e98563c7ba4a5f9893b  python1.0.1.tar.gz" | sha256sum -c
```

Building the 1.0.1 interpreter with a modern C compiler was tried and did not
succeed quickly; it was not needed for 0.1.0. A working 1994 interpreter would
be a valuable oracle for differential testing later.

Reference sources are kept outside this repository. No code from Python
1.0.1 is included in Pyxidize; its behaviour was reimplemented from reading
the sources and manuals. The short error messages reproduced in generated
programs (such as `integer division or modulo`) come from those sources.

## Files read

| File | What it settled |
|---|---|
| `Grammar/Grammar` | Statements and expressions; no `**`, no augmented assignment, `<>` |
| `Parser/tokenizer.c` | Tab size 8, 100 indentation levels, "inconsistent dedent", single- and double-quoted strings, line joining |
| `Python/compile.c` | String escapes (`parsestr`), number parsing, local-variable rules (`optimize`), chained comparisons |
| `Python/ceval.c` | `print` and soft spaces, expression statements, truth tests, comparisons, `not` |
| `Objects/intobject.c` | Overflow checks and messages, floor division and remainder |
| `Objects/stringobject.c` | String conversion (quotes, octal escapes), repetition |
| `Python/traceback.c` | Traceback format |
| `Python/pythonmain.c` | `-k` / `PYTHONKILLPRINT` for expression statements |
| `Python/bltinmodule.c` | Built-in functions |
| `Doc/ref*.tex` | Language reference: scopes, Boolean operations, comparisons, `print` |
| `Include/opcode.h`, `Lib/test/` | Context; the tests are candidates for a future conformance suite |

## Notice

Python 1.0.1 is:

```
Copyright 1991, 1992, 1993, 1994 by Stichting Mathematisch Centrum,
Amsterdam, The Netherlands.

                        All Rights Reserved
```

distributed under the permission notice in its `Misc/COPYRIGHT`. If future
versions of Pyxidize include material from those sources (for example the
pure-Python library modules), that notice must be reproduced with them.
