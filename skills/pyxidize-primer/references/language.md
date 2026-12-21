# Language (0.1.0 profile)

## Accepted

- Literals: decimal, octal (`017`), hex (`0x1F`) ints within 64 bits;
  single-quoted ASCII strings with C-style escapes.
- Statements: assignment to names (`a = b = 1`), `print a, b` (trailing comma
  keeps the line open), `if`/`elif`/`else`, `while`/`else`, `break`,
  `continue`, `pass`, `def` at module top level, `return`, `global`, and
  expression statements. `;` separates statements on one line.
- Operators: `or`, `and` (return an operand), `not` (gives 1/0), comparisons
  `< > == != <> <= >=` (chainable, give 1/0), `+ -`, `* / %`, unary `- +`.
- Built-ins: `len(str)`, `abs(int)`, `str(int or str)`.

## Types

| Type | Comes from | Rust |
|---|---|---|
| int | int literals, arithmetic, comparisons, `len`, `abs` | `i64` |
| str | string literals, `+` of strs, `str * int`, `str()` | `String` |
| None | functions with no `return` value | `()` |

- `+` needs both operands of one type; `*` is int*int, str*int or int*str.
- `and`/`or` operands must share a type. Comparisons too.
- None cannot be stored, printed, passed or compared.

## Semantics to remember

- `-7 / 2` is `-4`; `-7 % 2` is `1`; `7 % -2` is `-1`.
- Overflow raises `OverflowError`; `x / 0` raises `ZeroDivisionError`.
- `print 'a',` then `print 'b'` writes `a b`.
- A line holding just `x` prints `x`'s value; a str prints quoted (`'hi'`).
- Names assigned in a function are local unless declared `global` first.
- Locals must be assigned on every path before use (else `E310`).
- Module code may only call a function after its `def`.

## Rejected in 0.1.0

floats, longs, tuples, lists, dicts, indexing, slicing, `for`, classes,
`try`/`raise`, imports, `lambda`, `in`/`is`, bitwise operators, backquotes,
nested or conditional `def`, functions as values. Rewrite `for` loops as
`while` loops with a counter.
