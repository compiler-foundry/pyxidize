# Language (0.15.0 profile, `pyxidize-0.15`)

Items marked (0.2.0) are new in 0.2.0; 0.1.0 lacks them and only takes
ASCII strings.

## Accepted

- Literals: decimal, octal (`017`), hex (`0x1F`) ints within 64 bits;
  single- or double-quoted strings with C-style escapes; any byte (0.2.0).
- Statements: assignment (`a = b = 1`; items and slices of lists in 0.2.0),
  `print a, b` (trailing comma keeps the line open), `if`/`elif`/`else`,
  `while`/`else`, `for x in seq:`/`else` (0.2.0), `break`, `continue`,
  `pass`, `def` at module top level, `return`, `global`, and expression
  statements. `;` separates statements on one line.
- Operators: `or`, `and` (return an operand), `not` (gives 1/0), comparisons
  `< > == != <> <= >=` and `in`, `not in` (0.2.0) (chainable, give 1/0),
  `+ -`, `* / %`, unary `- +`, `s[i]`, `s[i:j]`, backquotes (0.2.0).
- Built-ins: `len(str or list)`, `abs(int)`, `str(x)`, `ord(str)`,
  `chr(int)`, `range(...)` (0.2.0).
- List methods (0.2.0): `append`, `insert`, `remove`, `index`, `count`,
  `reverse`, `sort()` (no comparison function). Strings have no methods.

## Types

| Type | Comes from | Rust |
|---|---|---|
| int | int literals, arithmetic, comparisons, `len`, `abs`, `ord` | `i64` |
| str | string literals, `+` of strs, `str * int`, `str()`, `chr`, indexing a str | `String` |
| list of T | `[a, b]`, `range()`, slicing, `+`/`*` of lists | `pyxidize_rt::List<T>` (shared) |
| None | functions with no `return` value | `()` |

- `+` needs both operands of one type; `*` is int*int, or a str or list
  times an int.
- A list holds one type; `[]` gets its type from later use (`append`).
- `and`/`or` operands must share a type. Comparisons too.
- None cannot be stored, printed, passed or compared.

## Semantics to remember

- `-7 / 2` is `-4`; `-7 % 2` is `1`; `7 % -2` is `-1`.
- Overflow raises `OverflowError`; `x / 0` raises `ZeroDivisionError`.
- `print 'a',` then `print 'b'` writes `a b`.
- A line holding just `x` prints `x`'s value; a str prints quoted (`'hi'`).
- Lists are shared: `b = a; b.append(1)` changes `a`. `a[:]` copies.
- `s[-1]` is the last item; slices clamp and never raise.
- `insert(-1, x)` inserts at the front (1.0.1 does not count from the end).
- `c in s` on strings needs a one-byte `c`.
- A `for` loop sees items appended during the loop.
- Names assigned in a function are local unless declared `global` first.
- Locals must be assigned on every path before use (else `E310`); a `for`
  loop variable does not count as assigned after the loop.
- Module code may only call a function after its `def`.

## Dynamic mode (0.3.0)

- Picked when a program has type problems (`E310`, `E401`-`E405`) or uses
  tuples or dictionaries (`E410` in typed mode). The whole program then uses
  run-time checked values.
- Tuples: `(1, 2)`, `1, 2`, `(1,)`, `()`; index, slice, `len`, `in`, `+`,
  `*`, compare, `for`; immutable. `a, b = t` is unpacking (0.6.0, `E511`).
- Dicts: `{}`, `{k: v}`, `d[k]`, `d[k] = v`, `len`, `keys()`, `values()`,
  `items()`, `has_key(k)`; insertion order (D19). `d[1, 2]` is a syntax
  error in 1.0.1: write `d[(1, 2)]`.
- Mixed types compare by type name: None < dictionary < int < list <
  string < tuple.
- Run-time errors use 1.0.1's messages (`TypeError: number coercion
  failed`, `KeyError: k`, `AttributeError: name`, `NameError: x` for an
  unassigned local).

## Exceptions and numbers (0.4.0; dynamic mode)

- `raise E` / `raise E, v`; exceptions are strings. `try:` with `except E:`,
  `except E, v:`, `except (A, B):`, bare `except:` (last), or one `finally:`.
- Built-in exception names are strings (`TypeError`, `KeyError`, ...);
  `raise SystemExit, n` exits with status n.
- Floats `1.5`, `2.`, `1e10` print as `%.12g` (+ `.0`); longs `10L` print
  with `L`. Coercion int < long < float. Ints still overflow.
- `'%5.2f %s' % (x, s)` like C; `%d` needs an int.
- `float int long divmod pow round hex oct`. `int('12')` is a TypeError.

## Classes and modules (0.5.0)

- `class C(Base):` (anywhere since 0.11.0; the body is code: any
  statement, `def` methods, `x = value` class attributes). `__init__` on `C(args)`, `__repr__` for print/backquotes.
  `obj.x`, `obj.x = v`, `C.method(obj, ...)`. Since 0.10.0 operators,
  comparisons, truth, `len`, indexing, slices, `for`, `in`, `hash`,
  `min`/`max`/`cmp`/`sort` and number built-ins call `__add__`, `__mul__`
  (no coercion), `__coerce__` then `__sub__` etc., `__cmp__`, `__nonzero__`,
  `__len__`, `__getitem__`, `__getslice__`, `__hash__`, `__neg__` ... as
  1.0.1 does (D47). `__del__` is never called.
- Speed (0.10.0, D48): in dynamic mode, definitely-assigned locals bound
  only to int (or only float) expressions or range counters compile to
  i64 (f64) with the same checks. Keep a variable to one number kind in a
  hot loop to get this; parameters stay boxed.
- Functions are values in dynamic mode (`f = obj.m; f()`); since 0.6.0
  any expression can be called (`ops[0](1)`).
- `import m` / `from m import f` loads `m.py` next to the program (top level
  only); its code runs at first import.
- `string` (1.0.1 + strop: split, joinfields, atoi, find, ...), `math`,
  `sys.argv`, `sys.exit`.

## Functions (0.6.0; dynamic mode)

- `lambda params: expr` sees only its params, module names and built-ins (no
  nested scopes): pass outer values in as arguments (otherwise a NameError
  when it runs, warning W308).
- `map(f, s1, ...)` pads with None, `map(None, a, b)` zips; `filter` keeps
  the sequence's type for strings and tuples; `reduce(f, s[, init])`;
  `apply(f, tuple)`; `list.sort(cmpfunc)`.
- Built-ins and `string`/`math` functions are values (`map(len, l)`);
  since 0.11.0 `map`/`filter`/`reduce`/`apply` are too.
- `def f(a, *rest)`, `def f((x, y))`, `a, b = b, a`, `[a, b] = list`,
  `for k, v in d.items():`, `del x, l[i], l[i:j], obj.a`.
- Tuple targets need tuples, list targets lists (1.0.1: `a, b = [1, 2]` is
  `TypeError: unpack non-tuple`). No default argument values in 1.0.1.

## Files and the command line (0.7.0; dynamic mode)

- `open(name, mode)`: the mode is required in 1.0.1 (`open(name)` is E406).
  Methods: read([n]) readline([n]) readlines() write(s) writelines(list)
  seek(off[, whence]) tell() flush() fileno() isatty() close(). No `for`
  over a file: use `f.readlines()` or a `readline()` loop until `''`.
- `IOError` and `os.error` values are `(errno, strerror)`:
  `except IOError, (errno, msg):`.
- `print` follows `sys.stdout` (`sys.stdout = open('log', 'w')`);
  `sys.stderr.write(msg)`; `raw_input([prompt])` raises EOFError at the end.
- `os`/`posix` (getcwd listdir mkdir(p, mode) rmdir unlink rename stat
  system popen(cmd, mode) environ error ...), `os.path` (join takes two
  parts; splitext splits at the first dot), `stat`, `time` (tuples: month
  from 1, Monday 0), `getopt.getopt(args, 'ab:')`, `glob.glob`,
  `fnmatch.fnmatch`. `listdir` includes `.` and `..`.

## Text and binary data (0.8.0; dynamic mode)

- `regex` uses Emacs syntax: `\(` `\)` groups, `\|` alternatives, `\<`
  `\>` `\b` word edges, `\w`; there is no `re`. `p = regex.compile(pat)`;
  `p.search(s[, pos])` returns a position or -1, `p.match` a length or -1;
  then `p.regs[0]` is `(start, end)` and `p.group(1)` the text. Bad
  patterns raise `regex.error`. Avoid `\(a\|b\)*` on long strings
  (`match failure` after 4100 backtracking points, as in 1.0.1).
- `regsub.sub(pat, repl, s)`, `regsub.gsub(...)`, `regsub.split(s, pat)`;
  `\1` in `repl` is a group (write `'\\1'` in a normal string).
- `struct.pack('hhl', 1, 2, 3)`, `struct.unpack(fmt, s)`,
  `struct.calcsize(fmt)`: native layout, `l` is 8 bytes on 64-bit Unix.
- `array.array('i', [1, 2])`: a sequence with append, insert, tolist,
  tostring, fromstring, fromlist, tofile, fromfile, byteswap, reverse.

## Dynamic features (0.9.0; dynamic mode)

- `getattr(o, 'name')`, `setattr(o, 'name', v)`, `hasattr(o, 'name')`
  (1 or 0). `o.__dict__` is the attribute dictionary itself: changing it
  changes the attributes. Any `__x__` attribute is read-only.
- `dir(o)`: sorted keys of `o.__dict__`; `dir()`: bound names of the
  current scope (top level adds `__name__`, functions, imports).
- `l.append` without a call is a bound method; `l.__methods__` lists them.
- `eval(s)` evaluates an expression in the caller's names;
  `eval(s, globals[, locals])` uses those dicts. `input([prompt])` is
  `eval(raw_input(prompt))`. Bad strings raise `SyntaxError`; `is`, bitwise
  operators and `lambda` inside the string are `SyntaxError`s too.
- `eval`/`input` can only be called (`E524` as values).

## Added in 0.10.0

- `is`, `is not`; `| ^ & << >> ~` on ints and longs; `"double quotes"`;
  `.5` floats.
- `type(x)` (`<type 'int'>`), `cmp`, `min`, `max`, `repr`, `xrange` (an
  object since 0.11.0), `hash`, `id`, `coerce`; modules as values (`if sys:`,
  `getattr(string, 'upper')`); `sys.path`, `sys.modules`.
- `import` inside functions and blocks; your own `range`, `len` or `min`
  hide the built-ins; `--path DIR` for more module directories.

## Rejected in 0.10.0

`exec` (`E512`), `execfile()` and `compile()` (`E533`), `access`, nested
or conditional `def`, `**` (1.0.1 has none; use `pow`), `reload`.
`__del__` is never called.

## Added in 0.11.0 (dynamic mode)

- An undefined name, or a call before its `def` runs, raises `NameError`
  when the line runs (warnings W308, W309); `True`/`False` stay E308.
- `def` anywhere: in `if`/`while`/`for`/`try`, twice, inside functions (no
  nested scopes), or with the name reassigned (D50).
- `class` anywhere, any statement in its body; the body reads its own
  earlier names, not an enclosing function's (D51).
- Any `for` target (`for a[i] in x:`, `for o.attr in x:`).
- `global x` applies from where it appears: stored before it, `x` is local.
- An unbound local: `NameError: undefined local variable`.
- `__name__` is `'__main__'` in the program, the module name in imports.
- `cmp` gives 1.0.1's raw results; ints are 64-bit (1.0.1 on 32-bit
  machines overflows at 2**31).

## Added in 0.12.0

- A module's code runs at its first import, when reached (inside a function
  too); import cycles work.
- Modules are values (`m = helper`; `getattr`/`setattr`/`dir`/`del m.x`);
  any module attribute can be set, on built-in modules too.
- Imported names can be reassigned (`except ImportError: m = None`).
- `reload(m)` (gives None), `import __main__`, `__builtin__.len`.
- Full tracebacks with source lines; `sys.exc_type`, `sys.exc_value`,
  `sys.exc_traceback` (`tb_lineno`, `tb_next`), `sys.last_*`.
- `l.append(1, 2)` appends the tuple, as in 1.0.1.

## Added in 0.13.0 (dynamic mode)

- `access a, b: private, public read` and `access *: protected` (for the
  names a module or class body binds afterwards), with 1.0.1's rules:
  owner and `__privileged__` code use private bits, related classes
  protected bits, everyone public bits.
- `AccessError` (`read access denied`, `write access denied`,
  `no current value`, `assign value of inappropriate type`) and
  `ConflictError`; values of type `access` in `__dict__` (`ac_mode` ...).
- A bad access type is warning W310. `from m import *` binds a name that
  only `m` may read (AccessError, not NameError as in 1.0.1).

## Added in 0.14.0 (dynamic mode)

- `exec code`, `exec code in g`, `exec code in g, l`, `execfile(f)` and
  `compile(s, name, 'exec' | 'eval')` run in an interpreter in the binary
  (D55), sharing the program's variables, functions, classes and modules.
  In a function, exec changes its variables and keeps new names with it.
- With exec in the program, `eval`/`input` take any expression and see
  what exec defined.
- A missing module is warning W311 and `ImportError` when the import runs.
- `sys.modules` is filled; `sys.maxint` is 2**63-1; `0xffffffffffffffff`
  is -1 (octal and hex literals wrap).
- Errors in interpreted code report the exec line; exec in a class body
  uses the module namespace; `access` inside exec'd code is SystemError.

## Added in 0.15.0 (dynamic mode)

- C modules written in Rust: `strop`, `marshal` (1.0.1's format), `md5`,
  `rotor`, `pwd`, `grp`, `select`, `fcntl`, `socket` (all 18 methods).
- `posix`/`os` gain `fork`, `execv`, `execve`, `wait`, `waitpid`, `pipe`,
  `open`, `close`, `dup`, `read`, `write`, `lseek`, `fstat`, `fdopen`,
  `nice`, `uname`, `setuid`, `setgid`, `setpgrp`, `setsid`, `setpgid`,
  `tcgetpgrp`, `tcsetpgrp`.
- `mpz` (on `num-bigint`) and `dbm` (on `redb`) pull their crate in only
  when imported (D56); such a program's first build needs crates.io.
- Profile notes: mpz limb is 64 bits (`L` in repr from 2**63), `>>`
  floors; marshal writes ints over 32 bits as longs; dbm is one file
  `name.db` with sorted keys.
