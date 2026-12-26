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
- `E5xx`: valid Python 1.0.1 outside the current profile;
- `E6xx`: reserved for binding errors;
- `Wxxx`: warnings (since 0.11.0): the program compiles, but a line will
  raise an error when it runs, as it would in 1.0.1.

## E1xx: lexical

| Code | Meaning |
|---|---|
| E101 | A backslash that is not at the end of a line. |
| E102 | A bracket is still open at the end of the file. |
| E103 | More than 100 levels of indentation (1.0.1's limit). |
| E104 | Inconsistent dedent: a line does not line up with any enclosing block. |
| E105 | An invalid number, such as `12abc`. |
| E106 | A decimal integer literal does not fit in 64 bits (write a long, `10L`). Octal and hex literals up to 64 bits wrap, as 1.0.1 reads them with `strtoul`: `0xffffffffffffffff` is -1 (0.14.0). |
| E107 | A float literal too large for a double. |
| E107 | An unterminated string literal. |
| E108 | An unexpected character. |

## E2xx: not Python 1.0.1

| Code | Meaning |
|---|---|
| E201 | *Retired in 0.10.0* (double-quoted strings, which 1.0.1 does accept; D41) |
| E203 | Augmented assignment such as `+=`. |
| E204 | The `**` operator. |
| E205 | Invalid syntax (the message says what was expected). |
| E206 | Unexpected indentation. |
| E207 | `else`, `elif`, `except` or `finally` without a matching statement. |
| E208 | Assignment to something other than a name, an item or a slice (for example a function call). |
| E209 | A block was expected after `:`. |
| E210 | Adjacent string literals; 1.0.1 does not join them. |
| E211 | `return` outside a function. |
| E212 | `break` or `continue` outside a loop. |
| E213 | A bare `except:` that is not the last clause (1.0.1: "default 'except:' must be last"). |

## E3xx: names and scopes

| Code | Meaning |
|---|---|
| E301 | A method is defined twice in a typed-mode class (a module-level function defined twice binds a variable in dynamic mode since 0.11.0). |
| E302 | A function is named like a binding or an imported name (built-in names can be hidden since 0.10.0). |
| E303 | A parameter appears twice. |
| E304 | *Retired in 0.11.0* (`global` applies from where it appears, as in 1.0.1) |
| E305 | Assignment to a binding or `None` (built-in names can be assigned since 0.10.0, function names in dynamic mode since 0.11.0, imported names in dynamic mode since 0.12.0). |
| E306 | A parameter is also declared `global`. |
| E308 | A name or function is not defined, in typed mode (dynamic mode raises `NameError` when the line runs, with warning `W308`). `True`/`False` are always errors, with a note: 1.0.1 has neither. |
| E309 | A module-level call runs before the function's `def`, in typed mode (dynamic mode: `W309` and `NameError` at run time). |
| W308 | Warning: a name or function is not defined; reading or calling it raises `NameError` when the line runs, as in 1.0.1. Inside a `lambda`, it may be the enclosing function's variable (no nested scopes). |
| W309 | Warning: a module-level call runs before the function's `def`; the call raises `NameError`. |
| E310 | A variable may be read before it is assigned on some path. |
| W310 | Warning: a word in an `access` statement's type is not `public`, `protected`, `private`, `read` or `write`; it counts as nothing, as in 1.0.1, which prints "bad access type" when it compiles (0.13.0). |
| W311 | Warning: an imported module is neither built in nor found next to the program; the import raises `ImportError` with 1.0.1's message when it runs, so `try: import m` / `except ImportError` works (0.14.0). |

## E4xx: types

| Code | Meaning |
|---|---|
| E401 | Type conflict: one name, parameter or result would need two types. The notes give the reason for each. |
| E402 | A type cannot be inferred: nothing in the program fixes it. |
| E403 | An ambiguous `*`: it could be int × int, str × int, int × str, list × int or int × list. |
| E404 | None (a procedure's result) used where a value is needed. |
| E405 | Indexing, slicing, `len()`, `in` or a `for` loop on a value that is neither a string nor a list. |
| E406 | Wrong number of arguments. For `open(name)`, a note says that 1.0.1 needs the mode too. |
| E407 | In typed mode, a method that neither lists, dictionaries, files, regex objects nor arrays have (strings have no methods in 1.0.1). |
| E410 | A construct that only dynamic mode compiles (tuples, dictionaries, dictionary methods; since 0.4.0 `try`, `raise`, floats, long integers, `%` formatting and the number built-ins; since 0.5.0 classes, attributes, function values and the built-in modules; since 0.6.0 `lambda`, `map`, `filter`, `reduce`, `apply`, `*args`, tuple parameters, unpacking, `del` and built-ins as values; since 0.7.0 `open`, `raw_input`, file methods and the modules os, posix, posixpath, stat, time, getopt, glob and fnmatch; since 0.8.0 regex, regsub, regex_syntax, struct and array; since 0.9.0 `getattr`, `setattr`, `hasattr`, `dir`, `eval` and `input`; since 0.10.0 `is`, `type`, `cmp`, `min`, `max`, `xrange`, `hash`, `id`, `coerce` and modules as values), when typed mode was requested. |

In auto mode (the default), `E310`, `E401` to `E405` and `E410` do not stop
the program: it is compiled in dynamic mode instead, where these problems
become run-time checks (decision D27). They are errors with `--mode typed`.
Since 0.6.0, when a program has errors and needs dynamic mode anyway (an
`E410`), auto mode reports the errors dynamic mode finds (D34).

Since 0.2.0, `E401` also covers a list with items of two types, a list that
would contain itself, and changing a string in place (`s[0] = 'x'`), and
`E402` covers an empty list that nothing fills.

## E5xx: outside the profile

These programs are valid Python 1.0.1; a later Pyxidize may accept them.
Codes that a later release made unnecessary are kept, marked *retired*, and
never reused.

| Code | Construct |
|---|---|
| E501 | *Retired in 0.4.0* (floating-point literals) |
| E502 | *Retired in 0.4.0* (long integer literals) |
| E503 | Decimal literals with a leading zero and an 8 or 9 (1.0.1's tokenizer splits them) |
| E504 | *Retired in 0.2.0* (non-ASCII characters in strings; strings are byte strings now) |
| E510 | *Retired in 0.5.0* (`class`, `try` and `for` are accepted) |
| E511 | *Retired in 0.6.0* (unpacking is accepted in dynamic mode) |
| E512 | *Retired in 0.14.0* (`exec` runs in the interpreter, D55; `raise` was accepted in 0.4.0, `import` in 0.5.0, `del` in 0.6.0, `access` in 0.13.0) |
| E513 | *Retired in 0.6.0* (`*args` and tuple parameters are accepted in dynamic mode) |
| E514 | *Retired in 0.6.0* (`lambda` is accepted in dynamic mode) |
| E515 | *Retired in 0.10.0* (`is` and `is not` are accepted in dynamic mode) |
| E516 | *Retired in 0.10.0* (the bitwise operators are accepted) |
| E517 | *Retired in 0.6.0* (any expression can be called in dynamic mode) |
| E518 | *Retired in 0.5.0* (attribute access is accepted in dynamic mode) |
| E519 | *Retired in 0.2.0* (indexing and slicing) |
| E520 | *Retired in 0.3.0* (dictionaries) |
| E521 | *Retired in 0.2.0* (backquote string conversion) |
| E522 | *Retired in 0.11.0* (conditional function definitions run in dynamic mode, D50) |
| E523 | *Retired in 0.11.0* (nested function definitions run in dynamic mode, D50) |
| E524 | `eval`, `input` or a Rust binding used as a value (other built-ins and module functions are values in dynamic mode since 0.6.0, `map`, `filter`, `reduce` and `apply` since 0.11.0), or calling a module constant |
| E525 | *Retired in 0.11.0* (any `for` target in dynamic mode) |
| E526 | *Retired in 0.11.0* (any statement in a class body, D51) |
| E527 | *Retired in 0.11.0* (classes in blocks and functions, D51) |
| E528 | *Retired in 0.14.0* (a module found nowhere is `ImportError` when the import runs, warning W311) |
| E529 | A name a module does not define (`from m import x`, `string.nothere(...)`; since 0.12.0 dynamic mode reads `string.nothere` at run time, where a program may have set it) |
| E530 | *Retired in 0.12.0* (import cycles run as in 1.0.1) |
| E531 | Errors inside an imported module (its own messages follow as notes) |
| E532 | *Retired in 0.12.0* (any module attribute can be assigned or deleted) |
| E533 | *Retired in 0.14.0* (`execfile()` and `compile()` run in the interpreter, D55) |

Each `E5xx` also produces an `unsupported_construct` event.
