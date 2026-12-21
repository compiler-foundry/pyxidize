# Diagnostics

Every diagnostic has a stable code. A code never changes meaning between
versions. Diagnostics are printed with the source line and, where useful,
notes that say why or what to do instead:

```text
error[E402]: cannot infer the type of parameter `v` of `show`
  --> ambiguous.py:2:10
  |
2 | def show(v):
  |          ^
  = note: no operation inside the function and no call site fixes its type; Pyxidize does not guess
```

Ranges:

- `E1xx`: lexical errors;
- `E2xx`: syntax that is not Python 1.0.1;
- `E3xx`: names and scopes;
- `E4xx`: types;
- `E5xx`: valid Python 1.0.1 outside the 0.1.0 profile;
- `E6xx`: reserved for binding errors.

## E1xx: lexical

| Code | Meaning |
|---|---|
| E101 | A backslash that is not at the end of a line. |
| E102 | A bracket is still open at the end of the file. |
| E103 | More than 100 levels of indentation (1.0.1's limit). |
| E104 | Inconsistent dedent: a line does not line up with any enclosing block. |
| E105 | An invalid number, such as `12abc`. |
| E106 | An integer literal does not fit in 64 bits. |
| E107 | An unterminated string literal. |
| E108 | An unexpected character. |

## E2xx: not Python 1.0.1

| Code | Meaning |
|---|---|
| E201 | Double-quoted strings; 1.0.1 has single quotes only. |
| E203 | Augmented assignment such as `+=`. |
| E204 | The `**` operator. |
| E205 | Invalid syntax (the message says what was expected). |
| E206 | Unexpected indentation. |
| E207 | `else`, `elif`, `except` or `finally` without a matching statement. |
| E208 | Assignment to something other than a name. |
| E209 | A block was expected after `:`. |
| E210 | Adjacent string literals; 1.0.1 does not join them. |
| E211 | `return` outside a function. |
| E212 | `break` or `continue` outside a loop. |

## E3xx: names and scopes

| Code | Meaning |
|---|---|
| E301 | A function is defined twice. |
| E302 | A function is named like a built-in or a binding. |
| E303 | A parameter appears twice. |
| E304 | `global x` comes after a use of `x` in the same function. |
| E305 | Assignment to a built-in, a binding, a function or `None`. |
| E306 | A parameter is also declared `global`. |
| E308 | A name or function is not defined. `True`/`False` get a note: 1.0.1 has neither. |
| E309 | A module-level call runs before the function's `def` (a `NameError` in 1.0.1). |
| E310 | A variable may be read before it is assigned on some path. |

## E4xx: types

| Code | Meaning |
|---|---|
| E401 | Type conflict: one name, parameter or result would need two types. The notes give the reason for each. |
| E402 | A type cannot be inferred: nothing in the program fixes it. |
| E403 | An ambiguous `*`: it could be int × int, str × int or int × str. |
| E404 | None (a procedure's result) used where a value is needed. |
| E406 | Wrong number of arguments. |

## E5xx: outside the 0.1.0 profile

These programs are valid Python 1.0.1; a later Pyxidize may accept them.

| Code | Construct |
|---|---|
| E501 | Floating-point literals |
| E502 | Long integer literals (`10L`) |
| E503 | Decimal literals with a leading zero and an 8 or 9 (1.0.1 reads them as floats) |
| E504 | Non-ASCII characters in strings |
| E510 | `for`, `try` and `class` statements |
| E511 | Tuples |
| E512 | `del`, `import`, `from`, `raise`, `exec`, `access` |
| E513 | `*args` and tuple parameters |
| E514 | `lambda` |
| E515 | `in`, `not in`, `is` |
| E516 | Bitwise operators: `\|`, `^`, `&`, `<<`, `>>`, `~` |
| E517 | Calling the result of an expression |
| E518 | Attribute access |
| E519 | Indexing and slicing |
| E520 | Lists and dictionaries |
| E521 | Backquote string conversion |
| E522 | Conditional function definitions |
| E523 | Nested function definitions |
| E524 | Functions used as values, or variables called as functions |

Each `E5xx` also produces an `unsupported_construct` event.
