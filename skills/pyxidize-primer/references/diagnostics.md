# Diagnostics and fixes

Format: `error[CODE]: message`, then `--> file:line:column`, the source line,
and `= note:` lines with reasons.

| Code | Usual cause | Fix |
|---|---|---|
| E104 | A line's indentation matches no open block | Align it with an enclosing block (tabs count to the next multiple of 8) |
| E201 | `"text"` | Use `'text'` |
| E203 | `x += 1` | `x = x + 1` |
| E204 | `a ** b` | Write a loop or function; 1.0.1 has no power operator |
| E210 | `'a' 'b'` | `'a' + 'b'` |
| E211/E212 | `return` or `break` in the wrong place | Move it into a function or loop |
| E304 | `global x` after using `x` | Put `global` first in the function |
| E305 | Assigning `len`, a function name or `None` | Rename the variable |
| E308 | Undefined name, often `True`/`False`, or an outer variable inside a `lambda` | Define it; use `1`/`0`; pass the outer value in as a parameter |
| E309 | Module code calls `f()` above `def f` | Move the call below the `def` |
| E310 | Variable assigned only on some paths | Assign it before the `if`, or in every branch |
| E401 | One name with two types; a list with two item types; `s[0] = 'x'` on a string | Use separate names, convert with `str()`, build a new string |
| E402 | Nothing fixes a type (an uncalled function's parameter, an empty list nothing fills) | Call the function, use the parameter, or append to the list |
| E403 | `a * b` with both types unknown | Fix one operand's type elsewhere |
| E404 | A procedure's result used as a value | Make the function `return` a value, or call it as a statement |
| E405 | Indexing, `len()`, `in` or `for` on an int | Use a str or a list |
| E406 | Wrong argument count; `open(name)` without a mode | Match the definition; write `open(name, 'r')` |
| E410 | A tuple, dict or dict method with `--mode typed` | Use auto mode (the default), or rewrite with lists |
| E407 | Not a list method (`x.push`, `s.upper()`) | Use 1.0.1's list methods; string functions come with `import string` in 0.5.0 |
| E524 | `x = map` (map, filter, reduce, apply, eval, input or a Rust binding as a value) | Call it directly, or wrap it: `lambda f, s: map(f, s)` |
| E512 | `exec 'x = 1'` | Use `eval` for expressions, or a dictionary: `d[name] = eval(expr)` |
| E533 | `execfile('f.py')`, `compile(...)` | Import the file as a module, or `eval` an expression |
| E205 | `def f(x=1):` | 1.0.1 has no default values: pass every argument, or take `*rest` |
| E532 | `sys.argv = []` (assigning a module attribute) | Only sys.stdin, sys.stdout and sys.stderr can be assigned; copy `sys.argv[:]` into your own name |
| E407 | `p.search(s)` in typed mode | Use auto mode (regex objects need dynamic mode) |
| E5xx | Valid 1.0.1, outside the profile | Rewrite with supported constructs (see language.md) |

The full table is in the book: `docs/src/language/diagnostics.md`.
| E526-E531 | Class body statements, nested classes, imports in blocks or missing modules, missing module names, import cycles, errors in a module | See the book's diagnostics chapter |
