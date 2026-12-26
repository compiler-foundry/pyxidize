//! End to end for 0.10.0's language additions: `is`, the bitwise
//! operators, double-quoted strings, more built-ins, modules as values,
//! imports anywhere and programs that hide built-ins.
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of pyxidize (docs/src/language/profile.md).

mod common;
use common::*;
use pyxidize::bindings::BindingSet;

#[test]
fn bitwise_operators_and_shifts() {
    // [1.0.1] int_and ... int_rshift: no overflow check on <<, a count of
    // 64 or more gives 0 (or -1), a negative count is a ValueError; long
    // ints use two's complement (long_bitwise); floats are refused.
    let out = run_ok(
        "ops_bits",
        "print 6 | 3, 6 ^ 3, 6 & 3, 1 << 4, -17 >> 2, ~5, 1 << 64, -1 >> 70\n\
         print 5L & 3, 0x7fffffffffffffffL << 3, -1000000000000000000000L >> 3, ~(-5L), -1L ^ 255\n\
         print 1 | 2 ^ 3 & 4 << 1, 1 << 62 << 1\n\
         try:\n    print 1.0 | 2\nexcept TypeError, msg:\n    print msg\n\
         try:\n    print 1 << -1\nexcept ValueError, msg:\n    print msg\n\
         try:\n    print ~1.5\nexcept TypeError, msg:\n    print msg\n",
    );
    assert_eq!(
        out,
        "7 5 2 16 -5 -6 0 -1\n1L 73786976294838206456L -125000000000000000000L 4L -256L\n3 -9223372036854775808\nbad operand type(s) for |\nnegative shift count\nbad operand type(s) for unary ~\n"
    );
}

#[test]
fn bitwise_operators_in_typed_mode() {
    let m = ok("x = 12\ny = x & 10 | 1 << 4\nprint y, ~y\n");
    assert_eq!(m.mode, pyxidize::semantics::Mode::Typed);
    assert_eq!(
        run_ok(
            "ops_bits_typed",
            "x = 12\ny = x & 10 | 1 << 4\nprint y, ~y\n"
        ),
        "24 -25\n"
    );
}

#[test]
fn identity() {
    // [profile] D42: mutable objects by address, immutable values by type
    // and value.
    let out = run_ok(
        "ops_is",
        "x = [1]\ny = x\n\
         print x is y, x is [1], None is None, 1 is not 2, 'a' is 'a', (1, 2) is (1, 2)\n\
         class C:\n    pass\n\
         a = C()\nb = C()\n\
         print a is a, a is b, a is not b, type(a) is type(b), C is C, len is len\n",
    );
    assert_eq!(out, "1 0 1 1 1 1\n1 0 1 1 1 1\n");
}

#[test]
fn double_quoted_strings() {
    // [1.0.1] tokenizer.c and parsestr read "..." like '...' (D41); repr
    // picks double quotes for a string with a single quote and no double.
    let out = run_ok(
        "ops_quotes",
        "print \"double\", \"it's\", 'say \"hi\"', \"tab\\tend\" == 'tab\\tend'\n\
         print `\"it's\"`, `'plain'`, eval('\"x\" + \\'y\\'')\n",
    );
    assert_eq!(out, "double it's say \"hi\" 1\n\"it's\" 'plain' xy\n");
}

#[test]
fn more_builtins() {
    // [1.0.1] bltinmodule.c: type, cmp, min and max (one sequence or several
    // arguments), repr, xrange, hash (1.0.1's own functions), coerce.
    let out = run_ok(
        "ops_builtins",
        "class C:\n    def __repr__(self):\n        return 'C!'\n\
         print type(1), type('a'), type(1) == type(2), type(type(1)), type(None), type(C())\n\
         print cmp(1, 2), cmp('b', 'a'), cmp(3, 3), min(3, 1, 2), max('hello'), min([4, 2, 8])\n\
         print repr('x'), repr(C()), xrange(3), xrange(1, 10, 3), coerce(1, 2.5), coerce(1, 2L)\n\
         print hash(1), hash(-1), hash('abc'), hash(''), hash((1, 2)), hash(2.5), hash(10L), hash(1.0)\n\
         f = repr\n\
         print f(C()), type(f), type(C)\n\
         try:\n    min([])\nexcept ValueError, msg:\n    print msg\n\
         try:\n    min(5)\nexcept TypeError, msg:\n    print msg\n",
    );
    assert_eq!(
        out,
        "<type 'int'> <type 'string'> 1 <type 'type'> <type 'None'> <type 'instance'>\n\
         -1 1 0 1 o 2\n\
         'x' C! (0, 1, 2) (1, 4, 7) (1.0, 2.5) (1L, 2L)\n\
         1 -2 336163 0 30870075 2147483650 10 1\n\
         C! <type 'builtin_function_or_method'> <type 'class'>\n\
         min() or max() of empty sequence\n\
         min() or max() of non-sequence\n"
    );
}

#[test]
fn modules_as_values() {
    // [1.0.1] a module is an object: true, with a type, and its names can be
    // read with getattr.
    let out = run_ok(
        "ops_modules",
        "import sys, string, os\n\
         if sys: print 'yes'\n\
         print type(sys), string, getattr(string, 'upper')('ab'), getattr(os, 'path').join('a', 'b')\n\
         m = string\n\
         print m.lower('XY'), m.digits, sys.path[-1]\n\
         k = sys.modules.keys()\n\
         k.sort()\n\
         print k, sys.modules['string']\n",
    );
    // sys.modules holds the modules imported (0.14.0; D45 retired). 1.0.1
    // also lists posix and posixpath, which its os module imports.
    assert_eq!(
        out,
        "yes\n<type 'module'> <module 'string'> AB a/b\nxy 0123456789 .\n\
         ['__builtin__', '__main__', 'os', 'string', 'sys'] <module 'string'>\n"
    );
}

#[test]
fn imports_anywhere_and_hidden_builtins() {
    // [profile] D43: an import inside a function or block is seen by the
    // whole module; D44: a program's own names hide the built-ins.
    let src = "def range(n):\n    return 'my range ' + `n`\n\
               def f(s, len):\n    return s[:len]\n\
               min = 5\n\
               print range(3), f('abcdef', 2), min\n\
               def g():\n    import math\n    from string import upper\n    return math.floor(2.5), upper('a')\n\
               print g(), .5 + .25e1\n";
    let out = run_ok("ops_imports", src);
    assert_eq!(out, "my range 3 ab 5\n(2.0, 'A') 3.0\n");
    let out = build_and_run_with_modules(
        "ops_imports_own",
        "def f():\n    import helper\n    return helper.twice(4)\nprint f()\n",
        &[("helper", "def twice(x):\n    return x * 2\n")],
        &BindingSet::new(),
    );
    assert_eq!(out.stdout, "8\n", "{}", out.stderr);
}

#[test]
fn method_parameters_can_be_assigned() {
    // A method that assigns its own parameter (Demo/classes/Complex.py).
    let out = run_ok(
        "ops_method_params",
        "class N:\n    def __init__(self, v):\n        self.v = v\n    def big(a, b):\n        a = a.v\n        b = b.v\n        return a > b\n\
         print N(3).big(N(2))\n",
    );
    assert_eq!(out, "1\n");
}

const V: &str = r#"class V:
    def __init__(self, x):
        self.x = x
    def __repr__(self):
        return 'V(' + `self.x` + ')'
    def __add__(self, o):
        return V(self.x + o.x)
    def __mul__(self, k):
        return V(self.x * k)
    def __cmp__(self, o):
        return cmp(self.x, o.x)
    def __len__(self):
        return self.x
    def __getitem__(self, i):
        if i >= self.x: raise IndexError
        return i * 10
    def __neg__(self):
        return V(-self.x)
    def __nonzero__(self):
        return self.x != 0
    def __coerce__(self, other):
        return self, V(other)
    def __sub__(self, o):
        return V(self.x - o.x)
    def __getslice__(self, i, j):
        return [i, j]
    def __hash__(self):
        return self.x
"#;

#[test]
fn operator_methods() {
    // [1.0.1] classobject.c and ceval.c: `+` calls __add__ and `*` calls
    // __mul__ without coercion when the instance is on the left; other
    // operators coerce with __coerce__ first; __cmp__ orders instances
    // (sort, min, max, cmp, ==, in); __len__ and __getitem__ drive len,
    // indexing, `in` and for loops; slices get bounds from __len__.
    let src = format!(
        "{V}a = V(3)\nb = V(1)\n\
         print a + b, a * 2, 2 * a, -a, a - 1, 5 - a, len(a), a[1], a[-1:], a[:]\n\
         print a > b, a == V(3), max(a, b), min([a, b]), cmp(a, b), 20 in a, 25 in a\n\
         for i in a:\n    print i,\n\
         print\n\
         l = [V(2), V(9), V(1)]\nl.sort()\n\
         print l, hash(a), not V(0), V(0) or 'empty'\n"
    );
    assert_eq!(
        run_ok("ops_methods", &src),
        "V(4) V(6) V(6) V(-3) V(2) V(2) 3 10 [2, 3] [0, 3]\n1 1 V(3) V(1) 1 1 0\n0 10 20\n[V(1), V(2), V(9)] 3 1 empty\n"
    );
}

#[test]
fn operator_method_errors() {
    // [1.0.1] a missing method is an AttributeError naming it; without
    // __coerce__, `-` on an instance fails coercion; a class with __cmp__
    // and no __hash__ is unhashable.
    let out = run_ok(
        "ops_method_errors",
        "class P:\n    def __cmp__(self, o):\n        return 0\n\
         p = P()\n\
         try:\n    p + 1\nexcept AttributeError, msg:\n    print 'AttributeError:', msg\n\
         try:\n    p - 1\nexcept TypeError, msg:\n    print 'TypeError:', msg\n\
         try:\n    hash(p)\nexcept TypeError, msg:\n    print 'TypeError:', msg\n\
         try:\n    len(p)\nexcept AttributeError, msg:\n    print 'AttributeError:', msg\n\
         print p == P(), p < 1 or p > 1\n",
    );
    assert_eq!(
        out,
        "AttributeError: __add__\nTypeError: number coercion failed\nTypeError: unhashable instance\nAttributeError: __len__\n1 1\n"
    );
}

#[test]
fn int_variables_keep_python_semantics() {
    // D48: in dynamic mode, locals that only ever hold ints become Rust
    // i64s; overflow, division by zero, `try`, module-level counters and
    // mixed assignments behave as before. `print` writes each item as it
    // goes, so `100 ` comes before what `g()` prints.
    let out = run_ok(
        "int_vars",
        r#"d = {}
def f(n):
    i = 0
    total = 0
    while i < n:
        total = total + i * 2 - -1
        i = i + 1
    return total
def g():
    big = 1
    try:
        while 1:
            big = big * 1000
    except OverflowError, msg:
        print 'OverflowError:', msg
    z = 0
    try:
        print 5 / z
    except ZeroDivisionError, msg:
        print 'ZeroDivisionError:', msg
    return big
def h():
    x = 1
    x = 'one'
    y = 7
    del y
    return x
k = 0
for j in range(5):
    k = k + j % 3
a = b = 3
print f(10), g() > 0, h(), k, j, a + b, -7 / 2, -7 % 2
"#,
    );
    assert_eq!(
        out,
        "100 OverflowError: integer multiplication\nZeroDivisionError: integer division or modulo\n1 one 4 4 6 -4 1\n"
    );
}

#[test]
fn float_variables_keep_python_semantics() {
    // D48: locals that only ever hold floats become Rust f64s; mixing in
    // ints converts them, and float division and modulo by zero raise as
    // in the runtime.
    let out = run_ok(
        "float_vars",
        r#"d = {}
def area(r):
    pi = 3.14159
    a = pi * 2 * 2
    half = a / 2
    m = -7.5 % 2
    z = 0.0
    try:
        q = half / z
    except ZeroDivisionError, msg:
        print 'ZeroDivisionError:', msg
    return a, half, m
s = 0.0
for i in range(4):
    s = s + i * 0.5
print area(2), s, s > 2, s == 3, 1.0 / 3
"#,
    );
    assert_eq!(
        out,
        "ZeroDivisionError: float division\n(12.56636, 6.28318, 0.5) 3.0 1 1 0.333333333333\n"
    );
}
