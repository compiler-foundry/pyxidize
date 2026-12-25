//! End to end for 0.11.0's name and definition rules: a name that is not
//! bound raises `NameError` when the line runs, and `def` is a statement
//! that binds a variable (D50), as in 1.0.1.
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources, and checked
//!   against a 1.0.1 interpreter built from them.

mod common;
use common::*;

#[test]
fn undefined_names_raise_name_error_when_reached() {
    // [1.0.1] ceval.c: LOAD_NAME and LOAD_GLOBAL raise NameError with the
    // name as the value; a call before the `def` has run is the same.
    let out = run_ok(
        "names_undefined",
        "try:\n    x = undefined_name\nexcept NameError, v:\n    print 'NameError', v\n\
         try:\n    f(1)\nexcept NameError, v:\n    print 'early', v\n\
         def f(a): return a + 1\nprint f(1)\n\
         try:\n    nosuch(3)\nexcept NameError:\n    print 'caught'\n",
    );
    assert_eq!(out, "NameError undefined_name\nearly f\n2\ncaught\n");
}

#[test]
fn def_binds_a_variable() {
    // [1.0.1] compile.c: `def` is MAKE_FUNCTION and STORE_NAME, so a
    // function can be defined in a block, defined again, replaced by an
    // assignment or defined inside another function (which sees only its
    // own names and the module's: 1.0.1 has no nested scopes).
    let out = run_ok(
        "names_defs",
        "import sys\nif len(sys.argv) > 5:\n    def g(x): return 'big', x\n\
         else:\n    def g(x): return 'small', x\nprint g(1)\n\
         def h(): return 1\nprint h()\ndef h(): return 2\nprint h()\n\
         def outer(n):\n    def sq(x): return x * x\n    return sq(n) + 1\nprint outer(4)\n\
         def k(): return 'k'\nk = 3\nprint k\n\
         def make():\n    def inner(a, b): return a + b\n    return inner\n\
         add = make()\nprint add(2, 3)\n\
         try:\n    def maybe(): return 'yes'\nexcept:\n    pass\nprint maybe()\n\
         i = 0\nwhile i < 2:\n    def step(): return i * 10\n    print step()\n    i = i + 1\n",
    );
    assert_eq!(out, "('small', 1)\n1\n2\n17\n3\n5\nyes\n0\n10\n");
}

#[test]
fn class_bodies_are_code() {
    // [1.0.1] compile.c com_classdef: the body runs as code with its own
    // namespace (any statement, reading names it bound before), whose
    // names become the class's attributes; a class can be defined in a
    // block, inside a function or inside another class.
    let out = run_ok(
        "names_classes",
        "class A:\n    x = 1\n    y = x + 1\n    if y > 1:\n        z = 'big'\n    else:\n        z = 'small'\n\
         \x20   for i in range(3):\n        pass\n\
         \x20   def get(self): return self.x, self.y, self.z, self.i\n\
         \x20   print 'in body', x, y\nprint A().get()\n\
         def make(n):\n    class B:\n        def __init__(self, v): self.v = v\n\
         \x20       def show(self): return 'B', self.v\n    return B(n)\nprint make(5).show()\n\
         import sys\nif len(sys.argv) > 9:\n    class C:\n        k = 'one'\nelse:\n    class C:\n        k = 'two'\nprint C.k\n\
         class D:\n    class Inner:\n        w = 3\n    def m(self): return 'm1'\n    def m(self): return 'm2'\n\
         print D.Inner.w, D().m()\n\
         g = 'global'\nclass E:\n    q = g\n    del q\n    r = len('abc')\nprint E.r, hasattr(E, 'q')\n",
    );
    assert_eq!(
        out,
        "in body 1 2\n(1, 2, 'big', 2)\n('B', 5)\ntwo\n3 m2\n3 0\n"
    );
}
