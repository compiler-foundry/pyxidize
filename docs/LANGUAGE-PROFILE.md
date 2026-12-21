# The 0.1.0 language profile

Pyxidize 0.1.0 compiles one profile, `pyxidize-0.1`: a statically typed subset
of Python 1.0.1. This page says exactly what is accepted, what each construct
means, where that meaning comes from, and what is rejected.

Each rule is tagged with its source:

- **[1.0.1]**: behaviour read from the Python 1.0.1 sources or manual (see
  [HISTORICAL-REFERENCE.md](HISTORICAL-REFERENCE.md));
- **[profile]**: a choice made for this release, usually a restriction.
  Choices are recorded in [DECISIONS.md](DECISIONS.md).

Modern Python was not used as an oracle. Where 1.0.1 and today's Python differ
(for example, expression statements print their value in 1.0.1 scripts),
Pyxidize follows 1.0.1.

## Lexical structure

- **[1.0.1]** Indentation: a tab moves to the next multiple of 8 columns; a
  form feed resets the column. At most 100 levels. A dedent must return to an
  earlier level, otherwise `E104 inconsistent dedent`.
- **[1.0.1]** Blank lines and comment-only lines are ignored. Inside `()`,
  line breaks and indentation are ignored. A backslash at the end of a line
  joins it with the next.
- **[1.0.1]** String literals use single quotes only. Escapes: `\\ \' \" \b
  \f \t \n \r \v \a`, octal `\ooo`, hex `\xhh…` (all following hex digits are
  read; the value is truncated to a byte). Unknown escapes keep the backslash.
  Double-quoted strings are rejected (`E201`).
- **[1.0.1]** Integer literals: decimal, octal with a leading `0`, hex with
  `0x`.
- **[profile]** Integers must fit in a signed 64-bit integer (`E106`). Python
  1.0.1 used the C `long`, which was 32 bits on most machines of the time.
- **[profile]** Strings are ASCII only (`E504`).
- **[profile]** Not supported: floating-point literals (`E501`), long
  integers `10L` (`E502`). A decimal literal like `09` is read by 1.0.1 as a
  float, so it is rejected too (`E503`).

## Values and types

There are three types:

| Type | Values | Rust representation |
|---|---|---|
| `int` | signed 64-bit integers | `i64`, checked arithmetic |
| `str` | immutable ASCII strings | `String`, cloned when a variable is read |
| `None` | the result of a procedure | `()` |

- **[1.0.1]** There is no Boolean type and no `True`/`False`. Comparisons and
  `not` give the ints `1` and `0`. Using `True` or `False` gives `E308` with a
  note saying so. **[profile]** The "Boolean literals" of this release are the
  ints `1` and `0`.
- **[1.0.1]** Truth: `0` and `''` are false, everything else is true.
- **[profile]** Every variable, parameter and function result has exactly one
  type for the whole program. Programs that give a name two types are
  rejected (`E401`).
- **[profile]** `None` is only the result of a procedure (a function with no
  `return` value). It cannot be stored, printed, compared or passed (`E404`).
  The name `None` may be used in `return None` and as a statement.

## Statements

| Statement | Notes |
|---|---|
| `x = expr`, `a = b = expr` | Targets are names only. The value is evaluated once, then assigned left to right. |
| `print a, b` / `print a,` / `print` | See *Printing* below. |
| `if`/`elif`/`else` | |
| `while`/`else` | **[1.0.1]** The `else` suite runs when the loop ends without `break`. |
| `break`, `continue` | Inside loops only (`E212`). |
| `def f(a, b):` | Positional parameters only, at the top level of the module. |
| `return`, `return expr` | Inside functions only (`E211`). |
| `global a, b` | Must come before any use of the names in the function (`E304`). |
| `pass` | |
| expression statement | **[1.0.1]** A value that is not None is printed on its own line, using its string conversion (see *Printing*). |

Several simple statements may share a line with `;`.

## Expressions

Operators, from lowest to highest precedence, as in 1.0.1's grammar:

| Operators | Types |
|---|---|
| `or`, `and` | Both operands one type; **[1.0.1]** the result is the last operand evaluated. |
| `not` | Any int or str; gives `1` or `0`. |
| `<  >  ==  >=  <=  <>  !=` | Both operands one type (int or str). **[1.0.1]** Chains like `a < b <= c` evaluate each operand at most once, left to right, and stop at the first false comparison. `<>` and `!=` are the same. |
| `+`, `-` | `int + int`, `str + str` (concatenation), `int - int`. |
| `*`, `/`, `%` | `int * int`, `str * int`, `int * str`, `int / int`, `int % int`. |
| unary `-`, `+` | ints. |
| `f(a, b)` | Calls of functions, built-ins and bindings by name. |

**[profile]** Strings compare byte by byte (they are ASCII).

### Integer arithmetic

- **[1.0.1]** `/` is floor division and `%` gives a remainder with the sign of
  the divisor: `-7 / 2 == -4`, `-7 % 2 == 1`, `7 % -2 == -1`.
- **[1.0.1]** Division or remainder by zero raises `ZeroDivisionError:
  integer division or modulo`.
- **[1.0.1]** Overflow raises `OverflowError` with 1.0.1's messages
  (`integer addition`, `integer subtraction`, `integer multiplication`,
  `integer negation`). **[profile]** The limit is 64 bits.
- **[profile]** `i64::MIN / -1` raises `OverflowError: integer division`
  (1.0.1 left this to the C compiler). `i64::MIN % -1` is `0`.
- **[1.0.1]** Unary `+` returns its operand; `abs()` of a negative number
  negates it, so `abs(i64::MIN)` raises `integer negation`.
- **[profile]** `s * n` with `n <= 0` is `''` **[1.0.1]**; a result too large to
  allocate raises `MemoryError`.

### Evaluation order

- **[1.0.1]** Operands and arguments are evaluated left to right. In an
  assignment the value is evaluated before anything is stored.
- `print a, b` evaluates and prints `a`, then evaluates and prints `b`, so
  output from a call inside `b` appears after `a`.

### Built-in functions

**[1.0.1]** names, **[profile]** restricted signatures:

| Function | Signature |
|---|---|
| `len(s)` | `str -> int` |
| `abs(n)` | `int -> int` |
| `str(x)` | `int -> str` or `str -> str` |

Built-in names, function names and binding names cannot be assigned or used
as parameters (`E305`, `E302`).

## Scopes

- **[1.0.1]** A name assigned anywhere in a function is local to it, unless
  declared `global`. Other names are module variables.
- **[1.0.1]** Reading a module variable before it is assigned raises
  `NameError` at run time. **[profile]** This is checked at run time only for
  variables that functions use; module-only variables and function locals
  must be *definitely assigned* on every path, checked at compile time
  (`E310`). The analysis is conservative: assignments inside a `while` loop
  do not count after the loop.
- **[profile]** Functions are defined at the top level only: no nested or
  conditional `def` (`E523`, `E522`), and no redefinition (`E301`). A
  module-level call must come after the `def` (`E309`); inside function bodies
  any function may be called. Functions are not values (`E524`).

## Printing

**[1.0.1]** `print` follows the `softspace` rule of `Python/ceval.c`:

- each item is preceded by a space unless output is at the start of a line;
- ints are printed in decimal, strings as their raw text;
- after a string whose last character is whitespace other than a space,
  no space is written before the next item;
- `print` without a trailing comma ends the line; with a trailing comma the
  line stays open; a bare `print` writes a newline;
- an open line is ended before an expression statement prints, before a
  traceback, and when the program exits.

**[1.0.1]** Expression statements print the string conversion: ints in
decimal; strings quoted with `'`, or with `"` when the text contains `'` but
no `"`, with the quote and backslash escaped and other control bytes written
as three-digit octal (`'tab\011here'`).

## Type inference

Python 1.0.1 has no type annotations, so every type is inferred:

1. Each variable, parameter, function result and expression gets an
   inference slot.
2. Literals, operators, built-ins and bindings fix types; assignments,
   call sites and `return` statements join slots (unification). Functions are
   monomorphic: all calls of a function share its parameter types.
3. `*` is resolved once one operand or the result is known.
4. After solving, any variable, parameter or result without a type is an
   error (`E402`), and an unresolved `*` is `E403`. Pyxidize never picks a
   default type.

Diagnostics for conflicts name both reasons, for example:

```
error[E401]: type conflict in assignment to `x`: int and str do not mix
  --> type_conflict.py:3:1
  = note: int: integer literal at line 2, column 5
  = note: str: string literal at line 3, column 5
```

## Run-time errors

A raised exception stops the program with exit status 1 and a traceback on
standard error, in 1.0.1's format but with only the innermost line
**[profile]**:

```
Traceback (innermost last):
  File "zdiv.py", line 2
ZeroDivisionError: integer division or modulo
```

## Rejected programs

Diagnostics have stable codes:

| Range | Meaning |
|---|---|
| `E1xx` | lexical errors (`E101` stray backslash, `E102` unclosed bracket, `E103` too deep, `E104` inconsistent dedent, `E105` bad number, `E106` integer too large, `E107` unterminated string, `E108` unexpected character) |
| `E2xx` | not Python 1.0.1 (`E201` double quotes, `E203` augmented assignment, `E204` `**`, `E205` invalid syntax, `E206` unexpected indent, `E207` stray `else`/`elif`, `E208` bad assignment target, `E209` missing block, `E210` adjacent strings, `E211` `return` outside a function, `E212` `break`/`continue` outside a loop) |
| `E3xx` | names and scopes (`E301` redefined function, `E302` reserved function name, `E303` duplicate parameter, `E304` late `global`, `E305` assigning a reserved name, `E306` global parameter, `E308` undefined name, `E309` called before `def`, `E310` maybe unassigned) |
| `E4xx` | types (`E401` conflict, `E402` cannot infer, `E403` ambiguous `*`, `E404` None used as a value, `E406` wrong number of arguments) |
| `E5xx` | valid 1.0.1, outside this profile (`E501`-`E504` floats, longs, non-ASCII; `E510` `for`/`try`/`class`; `E511` tuples; `E512` `del`, imports, `raise`, `exec`, `access`; `E513` `*args` and tuple parameters; `E514` `lambda`; `E515` `in`, `not in`, `is`; `E516` bitwise operators; `E517` calling an expression; `E518` attributes; `E519` indexing and slicing; `E520` lists and dictionaries; `E521` backquotes; `E522` conditional `def`; `E523` nested `def`; `E524` functions as values) |
| `E6xx` | reserved for binding errors |

## Examples

Accepted programs, with their expected output, are in
[`examples/accepted`](../examples/accepted). Rejected programs, one per kind
of diagnostic, are in [`examples/rejected`](../examples/rejected). A short
pair:

```python
# accepted
def rep(s, n):
    return s * n          # s: str, n: int, result: str (from the call below)
print rep('ab', 3)        # ababab
```

```python
# rejected: E402, nothing fixes the type of v
def show(v):
    print v
```

## Not in 0.1.0

Floats, long integers, tuples, lists, dictionaries, slicing, `for`, classes,
exceptions (`try`, `raise`), imports and modules, `eval`/`exec`, `lambda`,
functions as values, default and keyword arguments, bitwise operators,
`in`/`is`, backquotes, string formatting, and the standard library. See
[ARCHITECTURE.md](ARCHITECTURE.md) for how later versions can add them.
