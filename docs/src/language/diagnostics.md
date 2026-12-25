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
- `E6xx`: reserved for binding errors.

## E1xx: lexical

| Code | Meaning |
|---|---|
| E101 | A backslash that is not at the end of a line. |
| E102 | A bracket is still open at the end of the file. |
| E103 | More than 100 levels of indentation (1.0.1's limit). |
| E104 | Inconsistent dedent: a line does not line up with any enclosing block. |
| E105 | An invalid number, such as `12abc`. |
| E106 | An integer literal does not fit in 64 bits (write a long, `10L`). |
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
| E301 | A function is defined twice. |
| E302 | A function is named like a binding or an imported name (built-in names can be hidden since 0.10.0). |
| E303 | A parameter appears twice. |
| E304 | `global x` comes after a use of `x` in the same function. |
| E305 | Assignment to a binding, a function, an imported name or `None` (built-in names can be assigned since 0.10.0). |
| E306 | A parameter is also declared `global`. |
| E308 | A name or function is not defined. `True`/`False` get a note: 1.0.1 has neither. Inside a `lambda`, a note says that it cannot see the function around it (no nested scopes). |
| E309 | A module-level call runs before the function's `def` (a `NameError` in 1.0.1). |
| E310 | A variable may be read before it is assigned on some path. |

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
| E512 | `exec` (D39), `access` (`raise` was accepted in 0.4.0, `import` in 0.5.0, `del` in 0.6.0) |
| E513 | *Retired in 0.6.0* (`*args` and tuple parameters are accepted in dynamic mode) |
| E514 | *Retired in 0.6.0* (`lambda` is accepted in dynamic mode) |
| E515 | *Retired in 0.10.0* (`is` and `is not` are accepted in dynamic mode) |
| E516 | *Retired in 0.10.0* (the bitwise operators are accepted) |
| E517 | *Retired in 0.6.0* (any expression can be called in dynamic mode) |
| E518 | *Retired in 0.5.0* (attribute access is accepted in dynamic mode) |
| E519 | *Retired in 0.2.0* (indexing and slicing) |
| E520 | *Retired in 0.3.0* (dictionaries) |
| E521 | *Retired in 0.2.0* (backquote string conversion) |
| E522 | Conditional function definitions |
| E523 | Nested function definitions |
| E524 | `map`, `filter`, `reduce`, `apply`, `eval`, `input` or a Rust binding used as a value (other built-ins and module functions are values in dynamic mode since 0.6.0), or calling a module constant |
| E525 | An item, slice or attribute as the target of a `for` loop (`for a[0] in x:`) |
| E526 | A statement other than `def`, a simple assignment, `pass` or a docstring in a class body |
| E527 | A class defined inside a function or a block |
| E528 | A module that is not found (imports inside functions and blocks are accepted since 0.10.0) |
| E529 | A name a module does not define (`from m import x`, `string.nothere`) |
| E530 | An import cycle between the program's modules |
| E531 | Errors inside an imported module (its own messages follow as notes) |
| E532 | Assigning a built-in module's attribute other than `sys.stdin`, `sys.stdout` and `sys.stderr` (`sys.argv = []`), or deleting one |
| E533 | `execfile()` and `compile()`: running statements from a string needs a full interpreter (D39) |

Each `E5xx` also produces an `unsupported_construct` event.
