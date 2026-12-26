# The language profile

Pyxidize compiles one profile per release. This page describes
`pyxidize-0.15`, the profile of 0.15.0 (in development).
It says exactly what is accepted, what each construct means, where that
meaning comes from, and what is rejected.

Pyxidize has two modes (decision D27, since 0.3.0):

- **Typed mode** compiles a statically typed subset: every name has one
  inferred type, and values are plain Rust `i64`, `String` and lists. This
  is the 0.2.0 profile, and most of this page describes it.
- **Dynamic mode** compiles programs that the typed subset cannot: a name
  that holds values of different types, `None` used as a value, tuples,
  dictionaries, since 0.4.0 exceptions, floats, long integers and `%`
  formatting, and since 0.5.0 classes and modules. Every value is a run-time checked `Value`, and type errors
  happen at run time, with 1.0.1's messages. See *Dynamic mode* and
  *Exceptions and numbers* below.

By default (`--mode auto`) Pyxidize uses typed mode when the program fits it
and dynamic mode otherwise. `--mode typed` makes every type problem a
compile-time error, as in 0.2.0; `--mode dynamic` always compiles
dynamically.

Each rule is tagged with its source:

- **[1.0.1]**: behaviour read from the Python 1.0.1 sources or manual (see
  [Historical reference](../internals/historical-reference.md));
- **[profile]**: a choice made for this release, usually a restriction.
  Choices are recorded in [Decisions](../internals/decisions.md).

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
- **[1.0.1]** String literals use single or double quotes, with the same
  meaning (D41). Escapes: `\\ \' \" \b
  \f \t \n \r \v \a`, octal `\ooo`, hex `\xhh…` (all following hex digits are
  read; the value is truncated to a byte). Unknown escapes keep the backslash.
- **[1.0.1]** Integer literals: decimal, octal with a leading `0`, hex with
  `0x`.
- **[profile]** Integers must fit in a signed 64-bit integer (`E106`). Python
  1.0.1 used the C `long`, which was 32 bits on most machines of the time.
- **[1.0.1]** Strings hold bytes, and any byte can appear in a literal,
  through an escape such as `'\377'` or directly in the source file.
- **[profile]** Not supported: floating-point literals (`E501`), long
  integers `10L` (`E502`). A decimal literal like `09` is read by 1.0.1 as a
  float, so it is rejected too (`E503`).

## Values and types

There are four kinds of type:

| Type | Values | Rust representation |
|---|---|---|
| `int` | signed 64-bit integers | `i64`, checked arithmetic |
| `str` | immutable byte strings | `String` of characters 0 to 255, cloned when a variable is read |
| `list of T` | mutable lists whose items all have type `T` | `pyxidize_rt::List<T>`, a shared handle (`Rc<RefCell<Vec<T>>>`) |
| `None` | the result of a procedure | `()` |

`T` can be any type but `None`, including another list: `[[1, 2], [3]]` is a
`list of list of int`.

- **[1.0.1]** Lists are shared: `b = a` and passing `a` to a function give
  another name for the same list, so `b.append(1)` changes `a` too. `a[:]`
  makes a copy.
- **[profile]** Strings are byte strings (decision D22). A byte from 128 to
  255 is held as the Unicode character with that number and written to
  standard output as the single byte again, so output matches 1.0.1 byte for
  byte.
- **[1.0.1]** There is no Boolean type and no `True`/`False`. Comparisons and
  `not` give the ints `1` and `0`. Using `True` or `False` gives `E308` with a
  note saying so. **[profile]** The "Boolean literals" of this release are the
  ints `1` and `0`.
- **[1.0.1]** Truth: `0`, `''` and `[]` are false, everything else is true.
- **[profile]** Every variable, parameter and function result has exactly one
  type for the whole program. Programs that give a name two types are
  rejected (`E401`).
- **[profile]** A list holds one type: `[1, 'a']` is rejected (`E401`), and
  so is a list that contains itself.
- **[profile]** `None` is only the result of a procedure (a function with no
  `return` value). It cannot be stored, printed, compared or passed (`E404`).
  The name `None` may be used in `return None` and as a statement.

## Statements

| Statement | Notes |
|---|---|
| `x = expr`, `a = b = expr` | The value is evaluated once, then assigned to the targets left to right. |
| `a[i] = expr`, `a[i:j] = list` | Lists only; strings cannot be changed (`E401`). See *Lists* below. |
| `print a, b` / `print a,` / `print` | See *Printing* below. |
| `if`/`elif`/`else` | |
| `while`/`else` | **[1.0.1]** The `else` suite runs when the loop ends without `break`. |
| `for x in seq:`/`else` | Over a list, a string or `range(...)`. In typed mode the target is one name; dynamic mode takes any target (since 0.11.0). See *`for` loops* below. |
| `break`, `continue` | Inside loops only (`E212`). |
| `def f(a, b):` | Positional parameters only. In typed mode at the top level of the module; dynamic mode runs `def` anywhere (since 0.11.0, D50). |
| `return`, `return expr` | Inside functions only (`E211`). |
| `global a, b` | Applies from where it appears, as in 1.0.1 (dynamic mode, since 0.11.0); typed mode wants it before any use of the names. |
| `pass` | |
| expression statement | **[1.0.1]** A value that is not None is printed on its own line, using its string conversion (see *Printing*). |

Several simple statements may share a line with `;`.

## Expressions

Operators, from lowest to highest precedence, as in 1.0.1's grammar:

| Operators | Types |
|---|---|
| `or`, `and` | Both operands one type; **[1.0.1]** the result is the last operand evaluated. |
| `not` | Any int or str; gives `1` or `0`. |
| `<  >  ==  >=  <=  <>  !=` | Both operands one type. **[1.0.1]** Chains like `a < b <= c` evaluate each operand at most once, left to right, and stop at the first false comparison. `<>` and `!=` are the same. |
| `in`, `not in` | `str in str` (one byte, see below) and `T in list of T`. They chain with the other comparisons. |
| `+`, `-` | `int + int`, `str + str` and `list + list` (concatenation), `int - int`. |
| `*`, `/`, `%` | `int * int`, `str * int`, `int * str`, `list * int`, `int * list`, `int / int`, `int % int`. |
| unary `-`, `+` | ints. |
| `s[i]`, `s[i:j]` | Indexing and slicing of strings and lists. |
| `f(a, b)`, `a.append(x)` | Calls of functions, built-ins and bindings by name, and of list methods. |
| `` `x` `` | **[1.0.1]** Backquotes give the string conversion of `x` (see *Printing*). |

**[profile]** Strings compare byte by byte, with bytes as unsigned numbers.
(1.0.1's `string_compare` compared the first byte as a C `char`, which is
signed on some machines, so bytes from 128 up could sort first there.)
**[1.0.1]** Lists compare item by item; when one list is the start of the
other, the shorter is smaller.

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
| `len(s)` | `str -> int`, `list of T -> int` |
| `abs(n)` | `int -> int` |
| `str(x)` | any type but None `-> str`; for a list, its string conversion |
| `ord(c)` | `str -> int`; **[1.0.1]** `ValueError: ord() arg must have length 1` unless `c` is one byte |
| `chr(n)` | `int -> str`; **[1.0.1]** `ValueError: chr() arg not in range(256)` |
| `range(stop)`, `range(start, stop)`, `range(start, stop, step)` | ints `-> list of int` |

**[1.0.1]** `range()` counts as 1.0.1's `builtin_range`: with a positive step
it stops before `stop`, with a negative step it stops after it, and a step of
`0` raises `ValueError: zero step for range()`. **[profile]** In
`for x in range(...)` the list is never built (nothing else can see it), so
the loop counts without allocating; `range()` anywhere else builds the list.

## Strings and lists as sequences

- **[1.0.1]** `s[i]`: a negative index counts from the end once (`s[-1]` is
  the last item). Out of range raises `IndexError: string index out of range`
  or `IndexError: list index out of range`. Indexing a string gives a string
  of one byte.
- **[1.0.1]** `s[i:j]`: either bound may be left out. Negative bounds count
  from the end once; then both are clamped to the sequence, and an end before
  the start gives an empty result. Slicing never raises. Slicing a list gives
  a new list.
- **[1.0.1]** `c in s` for strings tests one byte: `c` must be a string of
  length 1, otherwise `TypeError: string member test needs char left
  operand`. For lists, `x in l` compares items with `==`.

### Lists

- **[1.0.1]** `a[i] = x` replaces an item; out of range raises `IndexError:
  list assignment index out of range`.
- **[1.0.1]** `a[i:j] = b` replaces the slice with the items of the list `b`,
  which may be longer or shorter; `a[i:j] = a` copies `a` first.
- **[1.0.1]** `a + b` and `a * n` make new lists; `a * n` with `n <= 0` is
  `[]`.
- **[1.0.1]** The list methods of 1.0.1 (`Objects/listobject.c`):

| Method | Result | Notes |
|---|---|---|
| `a.append(x)` | None | |
| `a.insert(i, x)` | None | **[1.0.1]** `i` is clamped to the list; a negative `i` is not counted from the end, so `insert(-1, x)` inserts at the front. |
| `a.remove(x)` | None | Removes the first item equal to `x`; `ValueError: list.remove(x): x not in list` if there is none. |
| `a.index(x)` | int | The position of the first equal item; `ValueError: list.index(x): x not in list`. |
| `a.count(x)` | int | |
| `a.reverse()` | None | |
| `a.sort()` | None | Sorts in place, smallest first. **[profile]** `sort(f)` with a comparison function needs functions as values (`E524`). |

- **[1.0.1]** Strings have no methods in Python 1.0.1; string functions live
  in the `string` module, which comes with `import` in 0.5.0. An unknown
  method is `E407`.

## `for` loops

- **[1.0.1]** `for x in seq:` assigns each item of `seq` to `x` in turn, then
  runs the `else` suite if the loop did not end with `break`.
- **[1.0.1]** Like 1.0.1's `FOR_LOOP` instruction, the loop reads a list by
  index each time round, so items appended during the loop are visited too.
  The sequence expression is evaluated once.
- **[1.0.1]** The loop variable keeps its last value after the loop.
  **[profile]** Because the loop may run zero times, the definite-assignment
  check does not count it (or anything assigned in the body) as assigned
  after the loop; assign it before the loop if it is read afterwards.
Built-in names, function names and binding names cannot be assigned or used
as parameters (`E305`, `E302`).

## Scopes

- **[1.0.1]** A name assigned anywhere in a function is local to it, unless
  declared `global`. Other names are module variables.
- **[1.0.1]** Reading a module variable before it is assigned raises
  `NameError` at run time. **[profile]** This is checked at run time only for
  variables that functions use; module-only variables and function locals
  must be *definitely assigned* on every path, checked at compile time
  (`E310`). The analysis is conservative: assignments inside a `while` or
  `for` loop do not count after the loop.
- **[profile]** In typed mode, functions are defined at the top level only,
  once, and a module-level call must come after the `def`; inside function
  bodies any function may be called. Functions are not values. Dynamic mode
  follows 1.0.1 (since 0.11.0): see *Names, definitions and classes*.

## Printing

**[1.0.1]** `print` follows the `softspace` rule of `Python/ceval.c`:

- each item is preceded by a space unless output is at the start of a line;
- ints are printed in decimal, strings as their raw text, lists as their
  string conversion;
- after a string whose last character is whitespace other than a space,
  no space is written before the next item;
- `print` without a trailing comma ends the line; with a trailing comma the
  line stays open; a bare `print` writes a newline;
- an open line is ended before an expression statement prints, before a
  traceback, and when the program exits.

**[1.0.1]** Expression statements print the string conversion: ints in
decimal; strings quoted with `'`, or with `"` when the text contains `'` but
no `"`, with the quote and backslash escaped and bytes below 32 or from 127 up
written as three-digit octal (`'tab\011here'`); lists as `[1, 2, 'a']`, with
each item's string conversion. Backquotes give the same text.

## Type inference

Python 1.0.1 has no type annotations, so every type is inferred:

1. Each variable, parameter, function result and expression gets an
   inference slot. Types are structural: a slot can be `list of` another
   slot, so `[]` is a list whose item type is filled in later, for example by
   an `append`.
2. Literals, operators, built-ins, list methods and bindings fix types;
   assignments, call sites, list items and `return` statements join slots
   (unification). Functions are monomorphic: all calls of a function share
   its parameter types.
3. `*` is resolved once one operand or the result is known. Indexing,
   slicing, `len()`, `in` and `for` work on strings and lists, so they are
   resolved once the sequence's type is known; a value that is neither is
   `E405`.
4. After solving, any variable, parameter or result without a complete type
   is an error (`E402`), and so is an unresolved `*` (`E403`) or a sequence
   that could be a string or a list. An empty list that nothing fills is
   `E402` too. Pyxidize never picks a default type.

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

Every rejection has a stable code; the full list is in
[Diagnostics](diagnostics.md).

## Examples

Accepted programs, with their expected output, are in
[`examples/accepted`](https://github.com/compiler-foundry/pyxidize/tree/main/examples/accepted). Rejected programs, one per kind
of diagnostic, are in [`examples/rejected`](https://github.com/compiler-foundry/pyxidize/tree/main/examples/rejected). A short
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

## Dynamic mode

In dynamic mode the rules on types above do not apply; Python 1.0.1's run-time
rules do.

- **[1.0.1]** Any name can hold any value, and `None` is an ordinary value:
  it can be stored, passed, returned, compared (it equals only itself) and
  printed (`None`). A procedure returns `None`.
- **[1.0.1]** Tuples: `(1, 2)`, `1, 2`, `(1,)` and `()`, in expressions,
  assignments and `return a, b`. They support indexing, slicing, `len()`,
  `in`, `+`, `*`, comparison and `for`; they cannot be changed. They print
  as `(1, 2)` and `(1,)`. Assigning to a tuple of names (`a, b = t`) is
  unpacking, which comes in 0.6.0 (`E511`).
- **[1.0.1]** Dictionaries: `{}` and `{k: v, ...}`, `d[k]`, `d[k] = v`,
  `len()`, comparison, and the methods `keys()`, `values()`, `items()` and
  `has_key(k)`. Keys can be ints, strings, `None` and tuples of those; a
  list or dictionary as a key raises `TypeError: unhashable type`. A missing
  key raises `KeyError` with the key. **[profile]** Dictionaries keep the
  order in which keys were first added (decision D19); 1.0.1 used its hash
  order, which programs could not rely on.
- **[1.0.1]** Values of different types compare by the names of their types
  (`None` < `dictionary` < `int` < `list` < `string` < `tuple`), so lists of
  mixed values can be sorted.
- **[1.0.1]** Operations check their operands at run time and raise 1.0.1's
  errors: `TypeError: number coercion failed` for `1 + 'a'`, `TypeError:
  illegal argument type for built-in operation` for `'a' + 1`, `TypeError:
  bad operand type(s) for -`, `TypeError: can't multiply sequence with
  non-int`, `TypeError: len() of unsized object`, `TypeError: loop over
  non-sequence`, `TypeError: unsubscriptable object`, `TypeError: can't
  assign to this subscripted object`, and for methods `TypeError:
  attribute-less object` (ints, strings, tuples, `None`) or `AttributeError`
  with the name (lists and dictionaries).
- **[1.0.1]** Reading a variable before it is assigned raises `NameError`
  with its name at run time, instead of the compile-time `E310` of typed
  mode.
- **[profile]** The program is compiled in one mode as a whole: when any part
  needs dynamic mode, every value of the program is a `Value`, except
  local variables that only ever hold ints or floats, which are plain
  Rust numbers since 0.10.0 (D48).

## Exceptions and numbers (0.4.0)

These compile in dynamic mode; in typed mode each is `E410`.

### Exceptions

- **[1.0.1]** Exceptions are strings. `raise E` and `raise E, value` raise
  one; a tuple stands for its first item, and anything other than a string
  raises `TypeError: exceptions must be strings`.
- **[1.0.1]** The built-in exceptions are names bound to strings that hold
  their own names: `AccessError`, `AttributeError`, `ConflictError`,
  `EOFError`, `IOError`, `ImportError`, `IndexError`, `KeyError`,
  `KeyboardInterrupt`, `MemoryError`, `NameError`, `OverflowError`,
  `RuntimeError`, `SyntaxError`, `SystemError`, `SystemExit`, `TypeError`,
  `ValueError` and `ZeroDivisionError`. A program may assign these names.
- **[1.0.1]** `try:` has either one or more `except` clauses or one
  `finally` clause, never both. `except E:`, `except E, target:`, `except
  (E1, E2):` and a bare `except:` (which must be last, else `E213`) are
  tried in order; `target` gets the exception's value. An error that no
  clause catches goes on to the caller.
- **[1.0.1]** The value of a built-in error is its message, a string, and of
  `KeyError` the missing key.
- **[1.0.1]** `finally` runs however the body ends (normally, by `return`,
  `break`, `continue` or an exception), and an exception is raised again
  after it.
- **[1.0.1]** An uncaught exception prints `Name: value`, or `Name` alone
  when there is no value, after the traceback line. `SystemExit` exits
  without a message: status 0 with no value, its value as the status when
  that is an int, otherwise status 1 after printing the value.
- **[profile]** D28: `except` compares exception names by value. 1.0.1
  compares the string objects by identity, so two equal string literals in
  different functions were different exceptions there; the usual idiom,
  `error = 'mymodule.error'` raised and caught through the name, behaves the
  same in both.

### Floats and long integers

- **[1.0.1]** Float literals: `1.5`, `2.`, `0.5e-3`, `1E10` (a number
  starting with a dot is not a literal in 1.0.1). Long literals end in `L`
  or `l`: `10L`, `0x1fL`, `017L`. A float literal too large is `E107`.
- **[1.0.1]** Floats are C doubles. `print` and `repr()` use C's `%.12g`
  and add `.0` when the result looks like an integer: `1/3.0` prints
  `0.333333333333`, `2.0` prints `2.0`, `1e12` prints `1e+12`.
- **[1.0.1]** Long integers have no size limit and print with an `L`
  (`10L`). Ints never turn into longs by themselves: an int result that does
  not fit is still `OverflowError`.
- **[1.0.1]** Mixed arithmetic and comparisons coerce: int, then long, then
  float (`1 + 2.5` is `3.5`, `2L * 1.5` is `3.0`, `1 == 1.0` is true), and
  equal numbers are the same dictionary key (`d[1]`, `d[1L]`, `d[1.0]`).
- **[1.0.1]** `/` on longs is floor division and `%` takes the sign of the
  divisor, as for ints; `%` on floats takes the sign of the divisor too.
  Errors: `ZeroDivisionError: float division`, `float modulo`,
  `float divmod()`, `long division or modulo`.
- **[1.0.1]** Built-ins: `float(x)`, `int(x)` (truncates a float; a long too
  big raises `ValueError: long int too long to convert`), `long(x)`,
  `divmod(a, b)`, `pow(a, b)` (ints raise `ValueError` for a negative
  exponent and `OverflowError: integer pow()` on overflow), `round(x)` and
  `round(x, n)`, `hex(x)` and `oct(x)` (`hex(-1)` is `'-0x1'`, longs end in
  `L`). `int()` of a string is a `TypeError` in 1.0.1 (that is
  `string.atoi`, which comes with `import` in 0.5.0).
- **[profile]** `int()` of a float too large for an int raises
  `OverflowError: float too large to convert`; 1.0.1's C cast is undefined
  there.

### `%` formatting

- **[1.0.1]** `format % args` works like C's `sprintf`, as 1.0.1's
  `formatstring`: a tuple supplies one value per conversion, any other value
  is the only one. Flags `-`, `+`, space, `#` and `0`; a width and a
  precision, either of which may be `*`; the conversions `s`, `d`, `i`, `u`,
  `o`, `x`, `X`, `e`, `E`, `f`, `g`, `G`, `c` and `%%`.
- **[1.0.1]** `%s` needs a string and `%d` an int (not a long or float);
  errors: `TypeError: not enough arguments for format string`, `not all
  arguments converted`, `%s wants string`, `int argument required`, `float
  argument required`, `%c requires int or char`, `ValueError: unsupported
  format character`, `incomplete format`.
- **[profile]** D29: the digits of `%e`, `%f` and `%g` come from Rust's
  correctly rounded float formatting, which agrees with glibc's `printf`;
  the layout (exponent sign and two digits, trailing zeros removed by `%g`)
  is C's.

## Classes and modules (0.5.0)

These compile in dynamic mode; in typed mode each is `E410`, except the
program's own modules, which the compiler links before choosing a mode.

### Classes

- **[1.0.1]** `class Name:` and `class Name(Base1, Base2):`, anywhere, and
  any statement in the body (since 0.11.0; see *Names, definitions and
  classes*).
- **[1.0.1]** Calling a class makes an instance and calls `__init__` with
  the arguments, if the class or a base has one; `__init__` must return
  None (`TypeError: __init__() should return None`), and a class without it
  takes no arguments (`TypeError: this classobject() takes no arguments`).
- **[1.0.1]** `obj.name` looks in the instance's own attributes, then in the
  class and its bases, depth first, left to right; a missing name is
  `AttributeError` with the name. A method found through an instance is
  bound to it. `obj.name = v` sets the instance's attribute, `C.name = v`
  the class's. `obj.__class__`, `C.__name__` and `C.__bases__` work.
- **[1.0.1]** `C.method(obj, args)` calls a method through its class, which
  is how a subclass calls its base class's `__init__`.
- **[1.0.1]** `print`, backquotes and `str()` use `__repr__` when an
  instance's class defines it, also inside lists, tuples and dictionaries;
  otherwise an instance prints as `<C instance at ...>` with its address.
  Instances compare and hash by address.
- **[1.0.1]** Functions are values: they can be stored, passed and called
  (`f = obj.method`, `twice(inc, 5)`). Calling something that is not a
  function, a method or a class is `TypeError: call of non-function`.
- **[profile]** `__del__` is not called. Since 0.10.0 the other special
  methods are (see [operator methods](#operator-methods)); since 0.6.0 the
  result of an expression can be called (`ops[0](1)`).

### The program's own modules

- **[1.0.1]** `import m` and `from m import a, b` (or `*`) of a module `m.py`
  in the program's directory, anywhere. A module's code runs once, when
  the first import of it is reached (since 0.12.0, D52; inside a function
  too). `m.x` reads and `m.x = v` writes the module's variable; `m.f(args)`
  calls its function; `from m import a` makes `a` the module's `a`. A
  module that imports itself, or an import cycle, sees the part of the
  module already run (since 0.12.0).
- **[profile]** D31: the compiler links the modules into one program before
  it checks types (each module is first checked on its own), so a program
  with modules can still be compiled in typed mode. A missing module is
  `E528`, errors inside a module `E531` (with the module's own messages),
  and `from m import name` of a name `m` does not define `E529`.
- **[profile]** A run-time error inside a module's code names the program's
  file in its traceback line, with the module's line number.

### `string`, `math` and `sys`

- **[1.0.1]** `string` as `Lib/string.py`, with the functions that 1.0.1
  replaces from its built-in `strop` module (`split`, `splitfields`,
  `joinfields`, `strip`, `lower`, `upper`, `swapcase`, `index`, `rindex`):
  `lower upper swapcase strip split join splitfields joinfields index rindex
  find rfind atoi atof atol ljust rjust center zfill expandtabs`, and the
  constants `whitespace lowercase uppercase letters digits hexdigits
  octdigits`. `atoi('12x')` raises the string exception
  `string.atoi_error` with the argument as its value; `index` raises
  `ValueError: substring not found`; `find` returns -1.
- **[1.0.1]** `math`: `acos asin atan atan2 ceil cos cosh exp fabs floor fmod
  frexp ldexp log log10 modf pow sin sinh sqrt tan tanh`, `pi` and `e`.
  Results that are not numbers raise `ValueError: math domain error`, and
  results too large `OverflowError: math range error`.
- **[1.0.1]** `sys.argv` (the program's file name, then the arguments) and
  `sys.exit([status])`, which raises `SystemExit`.
- **[profile]** Other modules of 1.0.1's library come with later releases
  (the roadmap lists them).

## Functions (0.6.0)

These compile in dynamic mode; in typed mode each is `E410`.

### `lambda` and functions as values

- **[1.0.1]** `lambda params: expr` makes a function whose body returns
  `expr`. It takes the same parameters as `def`: names, tuple parameters
  and a last `*rest`. Without a name it prints as
  `<anonymous function at ...>`.
- **[1.0.1]** There are no nested scopes: a `lambda` sees its own
  parameters, the module's names and the built-ins, never the variables of
  the function it is written in. Reading such a name raises `NameError`
  when the `lambda` runs (warning `W308`, with a note); pass the value in
  as an argument, as 1.0.1 programs do.
- **[1.0.1]** Built-in functions and the functions of `string`, `math` and
  `sys` are values too (`f = len`, `map(string.upper, words)`); they print
  as `<built-in function __builtin__.len>` (since 0.12.0, as in 1.0.1:
  `strop.upper` for `string.upper`). As in 1.0.1's `call_builtin`, a built-in
  that takes one argument and is given several gets the tuple of them, so
  `map(len, a, b)` measures the pairs. Since 0.11.0 `map`, `filter`,
  `reduce` and `apply` are values too; `eval`, `input` and Rust bindings
  can only be called (`E524`).
- **[1.0.1]** Any expression can be called: `ops[0](1)`, `f(1)(2)`,
  `(lambda x: x)(3)`.

### `map`, `filter`, `reduce`, `apply` and `sort`

- **[1.0.1]** `map(f, s1, ..., sn)` calls `f` with one item of each
  sequence and returns a list as long as the longest; shorter sequences
  give None. With `f` None it returns the items themselves, or tuples of
  them for two sequences or more. It needs at least two arguments.
- **[1.0.1]** `filter(f, s)` keeps the items for which `f(item)` is true
  (the true items with `f` None); a string gives a string, a tuple a tuple,
  anything else a list.
- **[1.0.1]** `reduce(f, s)` and `reduce(f, s, initial)` fold the sequence
  from the left; an empty sequence with no initial value is
  `TypeError: reduce of empty sequence with no initial value`.
- **[1.0.1]** `apply(f, args)` calls `f` with the items of the tuple
  `args`; anything but a tuple is `TypeError: bad argument list`.
- **[1.0.1]** `list.sort(f)` sorts with a comparison function that returns
  a negative, zero or positive int; anything else is
  `TypeError: comparison function should return int`.
- **[profile]** Sequences are lists, tuples and strings (strings give
  one-character strings), as for `for` loops.

### Parameters and calls

- **[1.0.1]** A call passes exactly as many arguments as the function has
  parameters. A call of a `def` function by name is checked at compile time
  (`E406`); any other call at run time, with 1.0.1's
  `TypeError: arg count mismatch`.
- **[1.0.1]** `def f(a, *rest):` takes at least the parameters before the
  star; `rest` is a tuple of the other arguments. Too few are
  `TypeError: not enough arguments`.
- **[1.0.1]** A tuple parameter `def f((x, y), z):` unpacks its argument as
  an assignment would.
- **[1.0.1]** Default argument values do not exist in 1.0.1 (D21):
  `def f(x=1):` is a syntax error (`E205`).

### Unpacking and `del`

- **[1.0.1]** `a, b = v` and `(a, (b, c)) = v` unpack a tuple, `[a, b] = v`
  a list, left to right; so do `for k, v in pairs:` and the targets of
  `except E, (a, b):`. A tuple target needs a tuple
  (`TypeError: unpack non-tuple`, `ValueError: unpack tuple of wrong
  size`), a list target a list (`unpack non-list`, `unpack list of wrong
  size`), as in 1.0.1.
- **[1.0.1]** `del name`, `del seq[i]`, `del seq[i:j]`, `del obj.attr` and
  `del a, b`. A deleted name is unassigned: reading it is `NameError`, and
  deleting a name that is not assigned is `NameError` too. `del` of a
  missing list item is `IndexError: list assignment index out of range`, of
  a missing key `KeyError` with the key, of a missing attribute
  `AttributeError: delete non-existing instance attribute`.
- **[profile]** D34: a name deleted inside a loop counts as unassigned
  everywhere in that loop and after it, so it is checked at run time there.

## Files and the command line (0.7.0)

These compile in dynamic mode; in typed mode each is `E410`.

### File objects

- **[1.0.1]** `open(name, mode)` opens a file as C's `fopen`, with the modes
  `'r'`, `'w'`, `'a'`, `'r+'`, `'w+'` and `'a+'` (a `'b'` is ignored). 1.0.1
  needs both arguments: `open(name)` is `E406`, with a note. A file that
  cannot be opened raises `IOError` with the value `(errno, strerror)`,
  as `IOError: (2, 'No such file or directory')`.
- **[1.0.1]** The methods are those of `Objects/fileobject.c`: `read()` reads
  to the end and `read(n)` at most n bytes; `readline()` keeps the newline
  and `readline(n)` stops after n bytes; `readlines()` returns the rest as
  a list; `write(s)`, `writelines(list)`, `seek(offset[, whence])`,
  `tell()`, `flush()`, `fileno()`, `isatty()` and `close()`. Files have no
  other attributes in 1.0.1. At the end of the file, reading gives `''`.
- **[1.0.1]** Any method of a closed file but `close` raises
  `ValueError: I/O operation on closed file`. Writing to a file opened for
  reading is `IOError: (9, 'Bad file descriptor')`; reading a file opened
  for writing gives `''`, as C's unchecked `fread`.
- **[1.0.1]** A file prints as `<open file 'name', mode 'r' at ...>` (or
  `closed`), compares and hashes by address, and is closed when the
  program no longer uses it. Files are not sequences: loop over
  `f.readlines()`, or call `f.readline()` until it returns `''`.
- **[profile]** D35: reads and writes are buffered as by C's stdio, and every
  open file is flushed when the program ends. Strings are byte strings
  (D22): files are read and written byte for byte.

### Standard input and output

- **[1.0.1]** `sys.stdin`, `sys.stdout` and `sys.stderr` are file objects.
  `print` writes to whatever `sys.stdout` holds, so `sys.stdout =
  open('log', 'w')` sends `print` to the file; the soft space belongs to
  the file, and `write()` clears it.
- **[1.0.1]** `raw_input()` and `raw_input(prompt)` end an open `print`
  line, write the prompt to `sys.stdout`, and read a line from `sys.stdin`
  without its newline; at the end of the input they raise
  `EOFError: EOF when reading a line`.
- **[profile]** Only file objects can be assigned to `sys.stdin`,
  `sys.stdout` and `sys.stderr` (1.0.1 also takes any object with a
  `write` method); anything else is a `TypeError`. Other attributes of a
  built-in module can be set since 0.12.0. Tracebacks go to the real
  standard error.

### `os`, `posix` and `os.path`

- **[1.0.1]** `posix`, as `Modules/posixmodule.c`: `getcwd chdir listdir
  mkdir(path, mode) rmdir unlink rename link symlink readlink stat lstat
  chmod utime(path, (atime, mtime)) system popen(command, mode) getpid
  getppid getuid geteuid getgid getegid getpgrp umask kill _exit`,
  `environ` (a dictionary made at start-up; changing it does not change
  the environment of commands) and `error`. A failure raises `posix.error`
  with `(errno, strerror)`. `stat` gives the ten numbers `(mode, ino, dev,
  nlink, uid, gid, size, atime, mtime, ctime)`; `listdir` includes `.` and
  `..`, in the order the system gives; `system` and `popen` run the
  command with `/bin/sh`, and `system` and a pipe's `close` give the wait
  status (exit code times 256).
- **[1.0.1]** `os`, as `Lib/os.py` on Unix: everything in `posix`, plus
  `name` (`'posix'`), `curdir`, `pardir`, `sep` and `path`. `os.error` is
  `posix.error`.
- **[1.0.1]** `os.path` (also `import posixpath`), as `Lib/posixpath.py`:
  `normcase isabs join(a, b) split splitext basename dirname commonprefix
  exists isdir isfile islink samefile ismount walk expanduser expandvars
  normpath`. As in 1.0.1, `splitext('a.tar.gz')` is `('a', '.tar.gz')`
  (the first dot of the last part), `join` takes exactly two parts, and
  `walk(top, func, arg)` calls `func(arg, dirname, names)`.
- **[1.0.1]** `stat`, as `Lib/stat.py`: `ST_MODE` to `ST_CTIME`, the `S_IF*`
  and permission constants, and `S_ISDIR`, `S_ISREG`, `S_ISLNK` and the
  other tests.
- **[profile]** `expanduser` expands `~` from `HOME`, but leaves `~user`
  unchanged (that needs the `pwd` module). Process control (`fork`, the
  `exec` family, `wait`, pipes and file descriptors) is not offered.

### `time`, `getopt`, `glob` and `fnmatch`

- **[1.0.1]** `time`, as `Modules/timemodule.c`: `time() sleep(secs)
  millisleep(ms) millitimer() gmtime(t) localtime(t) asctime(tuple)
  ctime(t) mktime(tuple)`, and `timezone`, `altzone`, `daylight` and
  `tzname`. Time tuples are `(year, month, day, hour, minute, second,
  weekday, yearday, isdst)` with January as 1, Monday as 0 and January 1
  as day 1.
- **[1.0.1]** `getopt.getopt(args, options)` as `Lib/getopt.py`: a list of
  `(option, value)` pairs, with `''` for a flag, and the other arguments;
  an unknown option or a missing value raises `getopt.error` (the string
  `'getopt error'`) with a message.
- **[1.0.1]** `glob.glob(pattern)` and `fnmatch.fnmatch(name, pattern)` with
  `*`, `?`, `[abc]`, `[a-z]` and `[!abc]`; `glob` leaves out names that
  start with a dot unless the pattern does, and returns names in the order
  the system lists them.
- **[profile]** D36: these modules are written in Rust from 1.0.1's sources,
  not compiled from them; the time functions call the C library on Unix.

## Text and binary data (0.8.0)

These compile in dynamic mode; in typed mode each is `E410`.

### `regex` and `regsub`

- **[1.0.1]** `regex` is 1.0.1's only regular expression module, with
  Emacs syntax: `\(` and `\)` group, `\|` separates alternatives, `*`,
  `+` and `?` repeat, `.` is any character but a newline, `[...]` and
  `[^...]` are sets (a `]` first is part of the set), `^` and `$` anchor to
  a line, `\1` to `\9` match a group again, `\w` and `\W` are word and
  other characters, `\<`, `\>` and `\b` test word edges, and `` \` `` and
  `\'` the ends of the string. Python 1.0.1 has no `re` module.
- **[1.0.1]** `regex.compile(pattern[, translate])` makes a regex object
  with `match(string[, pos])` (the length of a match at `pos`, or -1),
  `search(string[, pos])` (the position of the first match, or -1) and
  `group(i)` or `group(i, j, ...)`; its `regs` attribute holds the 100
  registers of the last success as `(start, end)` pairs (`(-1, -1)` for a
  group that did not take part), `last` the string it matched, and
  `translate` the table. `regex.match(pattern, string)` and
  `regex.search(pattern, string)` compile the pattern for one use.
  `regex.casefold` is a table that folds upper case to lower.
- **[1.0.1]** A bad pattern raises `regex.error` with 1.0.1's message, such as
  `Badly placed parenthesis` or `Regular expression ends prematurely`. A
  match that needs more than 4100 backtracking points raises
  `regex.error: match failure`, as in 1.0.1, so `\(a\|b\)*` cannot match
  thousands of characters, while `a*` can.
- **[1.0.1]** `regex.set_syntax(flags)` changes the syntax for later
  patterns and returns the old flags; `regex_syntax` names them
  (`RE_SYNTAX_AWK`, `RE_SYNTAX_EGREP`, `RE_SYNTAX_GREP`, `RE_NO_BK_PARENS`
  and the others).
- **[1.0.1]** `\B` matches where `\b` does, except at the ends of the
  string: a bug of 1.0.1's `regexpr.c`, kept (D37).
- **[1.0.1]** `regsub.sub(pattern, replacement, string)` replaces the first
  match, `regsub.gsub` every match, and `regsub.split(string, pattern)`
  splits at the matches. In a replacement, `\1` to `\9` stand for groups
  and `\\` for a backslash. The pattern can be a string or a regex
  object.

### `struct` and `array`

- **[1.0.1]** `struct.pack(format, v1, ...)`, `struct.unpack(format,
  string)` and `struct.calcsize(format)`, with the codes `x` (pad), `c`
  (a one-character string), `b`, `h`, `i`, `l` (ints) and `f`, `d`
  (floats), each with an optional count (`'3h'`). `f` and `d` take floats
  only. Errors raise `struct.error`, such as `bad char in fmt`.
- **[1.0.1]** `array.array(typecode[, initializer])` with the type codes
  `c b h i l f d` and a list or string to start from. Arrays support
  `len`, indexing, slicing, `+` with an array of the same type, `*`, item
  and slice assignment, `del`, `in`, `for` and comparison, and the methods
  `append insert reverse byteswap tolist fromlist tostring fromstring tofile
  fromfile` (and `read`, `write`), and the attribute `typecode`. An item of
  the wrong type is a `TypeError` such as `array item must be integer`.
- **[profile]** D38: like 1.0.1, both use the machine's own sizes,
  alignment and byte order. On today's 64-bit Unix machines `l` is 8
  bytes, where most machines of 1994 had 4, so binary data written with
  `l` differs from what those machines wrote; `h` and `i` are the same.

## Dynamic features (0.9.0)

These compile in dynamic mode; in typed mode each is `E410`.

### Attributes by name

- **[1.0.1]** `getattr(object, name)`, `setattr(object, name, value)` and
  `hasattr(object, name)` take the name as a string. `hasattr` gives 1
  when `getattr` would succeed and 0 on any error. A name that is not a
  string is `TypeError: bad argument list (format '(OS)')`.
- **[1.0.1]** `object.__dict__` is the instance's or the class's own
  dictionary, the same object each time: a key added or deleted through
  it is an attribute added or deleted. `__class__`, `__name__` and
  `__bases__` read as before.
- **[1.0.1]** Every attribute whose name starts and ends with `__` is
  read-only on instances and classes: `p.__foo__ = 1`,
  `C.__init__ = f` and `del p.__dict__` raise
  `TypeError: read-only special attribute`. A class body still defines
  `__init__`, `__repr__` and the other special methods.
- **[1.0.1]** `dir(object)` gives the sorted keys of its `__dict__`;
  for an object without one it is
  `TypeError: dir() argument must have __dict__ attribute`. `dir()` with
  no argument gives the sorted names bound in the current scope: in a
  function its bound locals, at the top level the module's bound
  variables, its functions, its imported names and `__name__`.
- **[1.0.1]** A method of a built-in type without a call is a bound
  method: `add = items.append` then `add(4)`, or `getattr(f, 'write')`.
  It prints as `<built-in method append of list object at ...>`.
  `__methods__` lists a type's methods, sorted. Lists, dictionaries,
  files, regex objects and arrays have read-only attributes
  (`TypeError: object has read-only attributes`); strings, numbers and
  tuples have none (`TypeError: attribute-less object`).
- **[1.0.1]** A function's `func_name` and a bound method's `im_func`,
  `im_self` and `im_class` can be read.

### `eval` and `input`

- **[1.0.1]** `eval(string)` evaluates an expression list in the
  caller's names: its local variables, then the module's variables, its
  functions, imported names and the built-ins. `eval(string, globals)`
  and `eval(string, globals, locals)` look in those dictionaries instead.
  Leading blanks are skipped.
- **[1.0.1]** `input()` and `input(prompt)` read a line like `raw_input`
  and evaluate it the same way: a user who types `limit + 1` gets the
  value.
- **[1.0.1]** A string that does not parse raises `SyntaxError` with
  1.0.1's message: `invalid syntax`, `invalid token` or
  `unexpected EOF while parsing`. An unknown name is a `NameError`.
- **[profile]** D39: the string is read by a small expression evaluator
  inside the runtime, which knows the same expressions as the compiler:
  numbers, strings, tuples, lists, dictionaries, backquotes, arithmetic,
  comparisons, `in`, `not`, `and`, `or`, indexing, slicing, attributes and
  calls (since 0.10.0 also `is` and the bitwise operators). A `lambda` in
  the string is a `SyntaxError` that names it:
  `lambda in eval() is outside the Pyxidize profile`.
- **[profile]** D39: `exec` (`E512`), `execfile()` and `compile()`
  (`E533`) are rejected at compile time: running statements from a string
  would need the whole compiler inside every binary. `eval` and `input`
  can only be called, not used as values (`E524`).

## What 1.0.1's own tests need (0.10.0)

Running 1.0.1's regression tests (see
[conformance](../project/conformance.md)) showed what common programs use.
These compile in dynamic mode, except the bitwise operators on ints, which
compile in typed mode too.

- **[1.0.1]** `is` and `is not`. **[profile]** D42: lists, dictionaries,
  instances, classes, files and other mutable objects are the same object
  only if they are one object; None, numbers, strings and tuples are
  compared by type and value, which is what 1.0.1 shows for the values a
  program usually compares (`x is None`, `type(a) is type(b)`).
- **[1.0.1]** The bitwise operators `|`, `^`, `&`, `<<`, `>>` and `~` on
  ints and long ints, with 1.0.1's precedence (`|` lowest, then `^`, `&`
  and the shifts, all above comparisons and below `+`). Long ints behave
  as two's complement. `<<` on an int does not check for overflow, as in
  1.0.1; a shift by 64 or more gives 0 (or -1 for `>>` of a negative int),
  and a negative count is `ValueError: negative shift count`. Floats and
  other values are `TypeError: bad operand type(s) for |`.
- **[1.0.1]** Double-quoted strings, read like single-quoted ones (D41, a
  correction: earlier releases rejected them). Floats may start with a
  dot: `.5`, `.3e14`.
- **[1.0.1]** `type(x)` gives a type object, which prints as
  `<type 'int'>` and compares equal to another of the same type. `cmp(a,
  b)` gives 1.0.1's own results (since 0.11.0: for strings the difference
  of the first differing bytes' sign, for tuples and lists of different
  lengths the length difference); `min` and `max` take one sequence or several
  arguments; `repr(x)` is `` `x` ``; `hash(x)` uses 1.0.1's own hash
  functions for numbers, strings and tuples; `id(x)` is a number unique to
  a live object; `coerce(a, b)` converts two numbers to one kind.
  Since 0.11.0 `xrange` gives an xrange object, as in 1.0.1: it prints
  as a tuple, indexes and repeats, has `tolist()`, and cannot be sliced
  or concatenated (D46 retired).
- **[1.0.1]** A built-in module is a value: `if sys:`, `type(sys)`,
  `getattr(string, 'upper')`, `m = string` then `m.lower(s)`. It prints as
  `<module 'string'>`.
- **[1.0.1]** `sys.path` is a list (the directories of `PYTHONPATH`, then
  `.`) and `sys.modules` a dictionary (filled since 0.14.0; D45
  retired).
- **[1.0.1]** `import` and `from ... import` can appear inside functions
  and blocks. **[profile]** D43: the imported names are seen by the whole
  module, and a module of the program's own runs when the importing module
  starts, not when the statement is reached.
- **[1.0.1]** A program's own function, variable or parameter can have the
  name of a built-in, such as `range`, `len` or `min`; it hides the
  built-in (D44).
- **[profile]** `pyxidize check`, `emit` and `build` take `--path DIR` to
  look for imported modules in more directories, such as 1.0.1's own `Lib`.

### Operator methods

In a program with classes, operators, truth tests, indexing and some
built-ins call an instance's special methods, as 1.0.1's `classobject.c`
and `ceval.c` do (D47).

- **[1.0.1]** `a + b` with an instance on the left calls `a.__add__(b)`,
  and `a * b` calls `a.__mul__(b)`, with `b` as it is. `n * a`, with a
  number on the left, also calls `a.__mul__(n)`.
- **[1.0.1]** The other binary operators (`-`, `/`, `%`, `divmod`, `pow`,
  `&`, `|`, `^`, `<<`, `>>`) first coerce: the left operand's `__coerce__`,
  or else the right one's, must give a pair of the same type, and the
  method is looked up on that pair's first value (`__sub__`, `__div__`,
  `__mod__`, `__divmod__`, `__pow__`, `__and__`, `__or__`, `__xor__`,
  `__lshift__`, `__rshift__`). With no `__coerce__` the error is
  `TypeError: number coercion failed`. `5 - a` coerces too, so it calls
  the pair's `__sub__`.
- **[1.0.1]** `-a`, `+a`, `abs(a)` and `~a` call `__neg__`, `__pos__`,
  `__abs__` and `__invert__`; `int`, `long`, `float`, `hex` and `oct`
  call `__int__`, `__long__`, `__float__`, `__hex__` and `__oct__`.
- **[1.0.1]** Comparisons, `cmp`, `min`, `max`, `in` and `list.sort()`
  call `__cmp__` when both values are instances; its result's sign decides
  (an error or a result that is not an int counts as equal). An instance
  and a number are coerced first. Without `__cmp__`, instances compare by
  address; an instance and a value of another type compare by type name.
- **[1.0.1]** Truth tests (`if`, `while`, `not`, `and`, `or`) call
  `__nonzero__`, or else `__len__`; an instance with neither is true.
- **[1.0.1]** `len(a)` calls `__len__`, which must give an int that is not
  negative. `a[i]`, `a[i] = v` and `del a[i]` call `__getitem__`,
  `__setitem__` and `__delitem__`. `a[i:j]` and slice assignment and
  deletion call `__getslice__`, `__setslice__` and `__delslice__` with
  ints: a missing bound is 0 or `len(a)`, and a negative one has
  `len(a)` added.
- **[1.0.1]** `for x in a` calls `__getitem__(0)`, `__getitem__(1)` and so
  on until it raises `IndexError`; `x in a` does the same and compares
  each item with `x`.
- **[1.0.1]** `hash(a)` and dictionary keys call `__hash__`; an instance
  whose class has `__cmp__` but no `__hash__` is `TypeError: unhashable
  instance`, and one with neither hashes by address.
- **[1.0.1]** A method that the operation needs and the class lacks is
  `AttributeError` with the method's name.

### Speed

**[profile]** D48: in a program compiled in dynamic mode, a local
variable that only ever holds ints (or only floats) and is always
assigned before it is read is compiled to a Rust `i64` (or `f64`), with
the same overflow and division checks as before. Nothing a program can
observe changes; integer and float loops run several times faster
(about 4 times on an integer benchmark and about 20 times on a float
loop). Programs that need no dynamic features still compile entirely to
plain Rust types, as since 0.1.0.

## Names, definitions and classes (0.11.0)

These compile in dynamic mode; typed mode asks for it (`E410`). Each rule
was checked against a Python 1.0.1 built from its sources.

- **[1.0.1]** A name that is not bound where it is read, or a function
  called before its `def` has run, raises `NameError` when the line runs,
  with the name as the value. The compiler warns (`W308`, `W309`).
  `True` and `False` stay errors (`E308`): they mark a program written
  for a later Python.
- **[1.0.1]** `def` is a statement that binds a name (D50): a function can
  be defined in a block (`if`, `while`, `for`, `try`), defined twice,
  replaced by an assignment, or defined inside another function. A
  function defined inside another sees only its own names, the module's
  and the built-ins (no nested scopes).
- **[1.0.1]** A class body is code (D51): any statement may appear in it,
  it reads the names it bound earlier, and the names it binds become the
  class's attributes. A class can be defined in a block, inside a function
  or inside another class. A class body sees its own names, the module's
  and the built-ins, not an enclosing function's locals.
- **[1.0.1]** A `for` loop's target can be any assignable expression:
  `for a[i] in x:`, `for obj.attr in x:`, stored each time round.
- **[1.0.1]** `global` applies from where it appears: a name stored in the
  function before its `global` statement is local there, and global
  after it; a name only read before it is the module's.
- **[1.0.1]** Reading or deleting a function's local before it is bound
  raises `NameError: undefined local variable` (ceval.c, `LOAD_FAST`).
- **[1.0.1]** Each module has `__name__`: `'__main__'` for the program,
  the module's name in an imported module.
- **[1.0.1]** A backquote may start an item after a comma:
  `(x, `x`)`. As in 1.0.1, `` `a,` `` is a syntax error.
- **[1.0.1]** Built-ins called with the wrong number of arguments get
  1.0.1's messages (a built-in given several arguments gets them as one
  tuple, as before); a function called with the wrong count raises
  `TypeError: arg count mismatch` when the call runs.
- **[profile]** Pyxidize's ints are 64-bit; a 1.0.1 built for 32-bit
  machines overflows at 2**31. The operator sweep (`conformance/sweep`)
  leaves those values out.

## Modules and exceptions (0.12.0)

These compile in dynamic mode, except imports that run when reached,
which typed mode compiles too. Each was checked against a Python 1.0.1
built from its sources.

- **[1.0.1]** A module's code runs when its first import is reached (D52):
  inside a function, the first call that reaches the `import` runs it.
  Import cycles and a module importing itself work (`E530` retired).
- **[1.0.1]** A module is an object: `m = helper` prints
  `<module 'helper'>`; `getattr`, `hasattr`, `setattr`, `dir`, `del m.x`
  and `m.__dict__` work on it, and any attribute can be set, new ones too
  (D53). A built-in module keeps attributes a program sets
  (`sys.foobar = 3`; `E532` retired). A missing attribute is
  `AttributeError: name`.
- **[1.0.1]** `import m` binds `m` like an assignment, so a program may
  assign an imported name (`except ImportError: struct = None`) or use it
  as a local.
- **[1.0.1]** `reload(m)` runs one of the program's modules again and
  gives None; a built-in module stays as it is; anything else is
  `TypeError: reload() argument must be module`.
- **[1.0.1]** `import __main__` makes the program a module whose
  attributes are its variables and functions; `__builtin__.len` is `len`.
- **[1.0.1]** An uncaught exception prints every frame, from the
  outermost in, each followed by its source line when the file can be
  read, as traceback.c does. **[profile]** A frame inside one of the
  program's modules names the program's file, with the module's line.
- **[1.0.1]** An `except` clause sets `sys.exc_type`, `sys.exc_value` and
  `sys.exc_traceback`; an uncaught exception sets `sys.last_type`,
  `sys.last_value` and `sys.last_traceback`. A traceback object has
  `tb_lineno`, `tb_next` and `tb_lasti`; **[profile]** there are no frame
  objects (`tb_frame` is `AttributeError`).
- **[1.0.1]** Built-in functions print with 1.0.1's names:
  `<built-in function __builtin__.len>`, `strop.upper` for `string.upper`.
- **[1.0.1]** A built-in method gets no argument, the one argument, or the
  tuple of several: `l.append(1, 2)` appends `(1, 2)`; the messages are
  1.0.1's (`bad argument list (format '(iO)')`, `no arguments needed`).
- **[profile]** D45 stays: `sys.modules` starts empty (retired in
  0.14.0).

## The `access` statement (0.13.0)

`access` compiles in dynamic mode (D54). Each rule was checked against a
Python 1.0.1 built from its sources; `conformance/access` holds the
programs and 1.0.1's output.

- **[1.0.1]** `access a, b: private, public read` puts an access object in
  each name of the current scope (module, class body or function); it
  takes the name's value, if it has one, and that value's type, unless it
  is None. `access *: mode` gives the mode to every name that the module
  or class body binds afterwards for the first time, `def` and `class`
  included; in a function it does nothing, as in 1.0.1.
- **[1.0.1]** The access types are `public`, `protected` and `private`
  with `read`, `write`, both or neither (neither means both), and the mode
  is their bits (`private` is 0600, `public read` is 0004). Any other word
  is warning W310 (1.0.1 prints "bad access type" when it compiles) and
  counts as nothing. `access` is a keyword.
- **[1.0.1]** Reading needs a read bit, writing or deleting a write bit,
  and a new value must have the type the access object took. Errors are
  `AccessError` with 1.0.1's messages: `read access denied`,
  `write access denied`, `no current value`,
  `assign value of inappropriate type` and `can't override access` (an
  `access` statement for a name that already has one).
- **[1.0.1]** Who asks decides which bits count. The owner (the class
  whose dictionary holds the access object, or the module or function
  that made it) and privileged code use all three kinds; a class that is a
  subclass or a base of the owning class uses the protected and public
  bits; everyone else the public bits. A class or instance attribute is
  asked for by the class whose method is running, which is the class the
  method was found in (an unbound `Base.__init__(self)` counts too), and
  by nobody outside methods. A module variable read as `m.x`, with
  `getattr` or after `from m import x` is asked for by the running code's
  module. Code is privileged when its class has a `__privileged__`
  attribute or its module a `__privileged__` variable (even one whose
  access object has lost its value, as 1.0.1 looks up the name).
- **[1.0.1]** Names in their own scope are the owner's, with two of 1.0.1's
  details: a class body reads its own names as the module does
  (`LOAD_NAME`), so a private class variable cannot be read in the body
  that made it; and `global x` in a function, then `x = v` or `del x`,
  replaces or removes the module's access object (`STORE_GLOBAL` and
  `DELETE_GLOBAL` look in the function's locals). `del` of a function's
  local also removes its access object (`DELETE_FAST`).
- **[1.0.1]** An instance gets its own copy of every access object of its
  class and its bases that has no value (the bases' first); two of the
  same name are `ConflictError: name`. An access object with a value stays
  in the class: assigning the name on an instance makes an ordinary
  instance attribute.
- **[1.0.1]** An access object is a value of type `access`, seen in
  `__dict__`: it has `ac_value`, `ac_owner`, `ac_type` and `ac_mode`, and
  prints as `<access object, value 0x..., owner C, type -, mode 0600>`.
  `hasattr` gives 0 where reading would fail. A private `__init__` is not
  run when an instance is made, as in 1.0.1.
- **[profile]** `from m import *` makes each public name stand for `m`'s
  variable, as for every import, instead of copying the values anyone may
  read: a name that only `m` may read raises `AccessError` instead of
  `NameError`.
- **[1.0.1]** An error inside a class body passes out of a frame at the
  `class` line, as 1.0.1's call of the body does (0.13.0, for every
  program).

## `exec`, `execfile` and `compile` (0.14.0)

They run in an interpreter that the binary carries (D55), with the
compiler's own parser, so they need the dynamic runtime. Each rule was
checked against a Python 1.0.1 built from its sources;
`conformance/exec` holds the programs and 1.0.1's output, and 1.0.1's
`test_grammar`, `test_exceptions` and `test_builtin`, which use all three,
print what 1.0.1 prints.

- **[1.0.1]** `exec code`, `exec code in globals` and
  `exec code in globals, locals` run a string, an open file or a code
  object. At the top level the code runs in the module's namespace; in a
  function it sees the function's variables and its assignments change
  them; with dictionaries it runs in those, and `global` in the code
  writes to the first one.
- **[1.0.1]** Interpreted code can do anything a program can: `def`,
  `class`, `import`, `try`, `print`, calls of the program's functions and
  methods, and its own `exec`. Functions and classes it defines are values
  the program can call and instantiate.
- **[1.0.1]** `execfile(file)`, `execfile(file, globals)` and
  `execfile(file, globals, locals)` run a file the same way.
- **[1.0.1]** `compile(string, filename, 'exec')` and
  `compile(string, filename, 'eval')` give a code object for `exec` and
  `eval`; any other mode is `ValueError: compile() mode must be 'exec' or
  'eval'`, as 1.0.1 has no `'single'`.
- **[1.0.1]** A syntax error in the code is `SyntaxError: invalid syntax`;
  a decimal literal too large for an int is `OverflowError: integer
  literal too large`.
- **[1.0.1]** In a function that runs `exec`, names the code creates that
  the function does not have stay with the function: later reads,
  `dir()` and later `exec` statements see them.
- **[1.0.1]** `dir()` at the top level of a program that uses `exec` lists
  the module's names, those `exec` made included.
- **[1.0.1]** In a program that uses `exec`, `eval` and `input` go through
  the interpreter too, so they accept any expression and see what `exec`
  defined. **[profile]** Other programs keep D39's expression evaluator.
- **[1.0.1]** An import of a module that is neither built in nor next to
  the program raises `ImportError: No module named m` when it runs, so
  `try: import m` / `except ImportError` works. **[profile]** It is also
  warning W311 at compile time.
- **[1.0.1]** `sys.modules` starts with `__builtin__`, `__main__` and
  `sys`, and gets each module when it is imported (D45 retired).
  **[profile]** 1.0.1 also lists the modules that its library modules
  import, such as `posix` for `os`.
- **[1.0.1]** `sys.maxint` exists. **[profile]** It is 9223372036854775807,
  since Pyxidize's ints are 64-bit, and octal and hex literals up to 64
  bits wrap as 1.0.1 reads them (`0xffffffffffffffff` is -1).
  **[1.0.1]** `dir(sys)` and `sys.__dict__` list a built-in module's
  members.
- **[profile]** An error raised in interpreted code reports the line of
  the `exec` statement, with no frames inside the interpreted code.
- **[profile]** `exec` in a class body runs in the module's namespace.
- **[profile]** The `access` statement in interpreted code raises
  SystemError.
- **[profile]** test_grammar's branch for 64-bit ints has a sign on the
  wrong side, which fails on any 64-bit 1.0.1; the conformance test runs it
  with the sign moved.

## The first C modules (0.15.0)

Each rule was checked against a Python 1.0.1 built from its sources with
these modules (`tools/build-python-1.0.1-cmods.sh`); `conformance/cmods`
holds the programs and 1.0.1's output. Objects of these modules are one
kind of value in the runtime (D56), so they work wherever 1.0.1's do:
methods, `__methods__`, attributes, `len`, indexing and, for `mpz`,
arithmetic, comparison and the number conversions.

- **[1.0.1]** `strop` has `string`'s functions and the constants
  `whitespace`, `lowercase` and `uppercase` (the C locale's).
- **[1.0.1]** `marshal.dump`, `load`, `dumps` and `loads` read and write
  1.0.1's format: `None`, ints, floats, longs, strings, tuples, lists and
  dictionaries; any other object is written as the unknown marker `?`, as
  in 1.0.1. **[profile]** An int that
  does not fit in 32 bits is written as a long, since Pyxidize's ints are
  64-bit; 1.0.1 reads it back as a long.
- **[1.0.1]** `md5.new` and `md5.md5` give objects with `update`,
  `digest` and `copy`.
- **[1.0.1]** `rotor.newrotor(key[, n])` gives 1.0.1's Enigma-like cipher,
  byte for byte, with `encrypt`, `encryptmore`, `decrypt`, `decryptmore`
  and `setkey`.
- **[1.0.1]** `pwd` and `grp` read the system's user and group database.
- **[1.0.1]** `select.select(r, w, x[, timeout])` takes numbers and
  objects with a `fileno()` method and returns the objects it was given.
  **[profile]** It uses `poll()`, so file descriptors above 1023 work.
- **[1.0.1]** `fcntl.fcntl` and `fcntl.ioctl` take an int or a string
  argument.
- **[1.0.1]** `socket` has `socket`, `fromfd`, `gethostname`,
  `gethostbyname` and `getservbyname`, the address families and socket
  types, and socket objects with all 18 of 1.0.1's methods (`makefile`
  gives a file object). Addresses are `(host, port)` tuples or Unix path
  strings, and 1.0.1's two-argument forms such as `bind(host, port)` work.
  **[profile]** `SIGPIPE` is ignored once a socket exists, so writing to
  a closed connection raises `socket.error`.
- **[1.0.1]** `posix` (and `os`) gain `fork`, `execv`, `execve`, `wait`,
  `waitpid`, `pipe`, `open`, `close`, `dup`, `read`, `write`, `lseek`,
  `fstat`, `fdopen`, `nice`, `uname`, `setuid`, `setgid`, `setpgrp`,
  `setsid`, `setpgid`, `tcgetpgrp` and `tcsetpgrp`, and `_exit` leaves
  without flushing, as in C.
- **[profile]** `mpz` uses the `num-bigint` crate in place of GNU MP
  (D56). **[1.0.1]** `mpz.mpz` takes an int, a long, a string (little
  endian bytes) or an mpz; `powm`, `gcd`, `gcdext`, `sqrt`, `sqrtrem` and
  `divm` and the method `binary` follow `mpzmodule.c`, with its messages.
  **[profile]** Its limb is 64 bits, so a repr shows `L` from 2⁶³ and
  `int()` accepts values up to 2⁶³ − 1, where 1.0.1 on 32-bit machines
  switches at 2³¹; `>>` rounds toward minus infinity, as with the GNU MP 6
  the reference interpreter was built with (GNU MP 1 rounded toward
  zero).
- **[profile]** `dbm` uses the `redb` crate in place of ndbm (D56).
  **[1.0.1]** `dbm.open(name, 'r' | 'w' | 'rw', mode)` gives a database
  with `keys`, `has_key`, `len`, indexing, assignment and `del`, and
  1.0.1's errors. **[profile]** The database is the single file
  `name.db` (as with the ndbm of BSD systems) in redb's format, so it
  cannot share files with a C program; `keys()` come back sorted.
- **[profile]** A program that imports `mpz` or `dbm` turns on that
  module's crates in its copy of the runtime, so its first build fetches
  them from crates.io (or uses Cargo's cache); other programs still build
  offline.
- **[1.0.1]** A call in an expression statement or a `print` item runs
  once. (0.14.0 and earlier ran it two or three times in some programs
  with classes.)

## Not in 0.15.0

`__del__`,
frame objects, and the later waves of 1.0.1's C modules (`thread`,
`parser`, `audioop` and the rest). The [roadmap](../project/roadmap.md) says when each
arrives. (Keyword arguments are not missing: Python 1.0.1 has none; its
grammar allows only positional arguments in a call.)
