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

#[test]
fn loop_targets_and_function_values() {
    // [1.0.1] compile.c com_for_stmt: the target is any assignable
    // expression, stored each time round; map, filter, reduce and apply
    // are values like the other built-ins.
    let out = run_ok(
        "names_targets",
        "class P:\n    def __init__(self): self.v = 0\np = P()\nd = [0, 0, 0]\ni = 0\n\
         for d[i] in [7, 8, 9]:\n    i = i + 1\nprint d\n\
         for p.v in range(4):\n    pass\nprint p.v\n\
         fs = [map, filter, reduce, apply]\ndef add(a, b): return a + b\ndef odd(x): return x % 2\n\
         print fs[0](None, [1, 2], [3, 4])\nprint fs[1](odd, range(6))\n\
         print fs[2](add, range(5))\nprint fs[3](add, (2, 3))\n\
         m = map\nprint m(lambda x: x * 2, 'ab')\n",
    );
    assert_eq!(
        out,
        "[7, 8, 9]\n3\n[(1, 3), (2, 4)]\n[1, 3, 5]\n10\n5\n['aa', 'bb']\n"
    );
}

#[test]
fn global_applies_from_where_it_appears() {
    // [1.0.1] compile.c: a name stored before the function's `global`
    // statement is local there and global after it; a name only read
    // before it is the module's. Each module has its `__name__`.
    let out = run_ok(
        "names_global",
        "x = 'g'\ndef f():\n    print x\n    global x\n    x = 'set by f'\nf()\nprint x\n\
         w = 0\ndef h2():\n    w = 1\n    global w\nh2()\nprint w\n\
         v = 'outer'\ndef k():\n    v = 'local?'\n    print v\n    global v\n    print v\nk()\n\
         print __name__\n",
    );
    assert_eq!(out, "g\nset by f\n0\nlocal?\nouter\n__main__\n");
    // [1.0.1] ceval.c LOAD_FAST: reading a function's local before it is
    // bound.
    let r = build_and_run(
        "names_unbound",
        "y = 'glob'\ndef t():\n    print y\n    y = 1\nt()\n",
        &pyxidize::bindings::BindingSet::new(),
    );
    assert!(r.stderr.ends_with("NameError: undefined local variable\n"), "{}", r.stderr);
}

#[test]
fn imports_run_when_reached() {
    // [1.0.1] import.c: a module's code runs at its first import, when
    // the statement is reached (inside a function too); a module that
    // imports itself, or a cycle, sees the part already run.
    let modules = [
        ("helper2", "print 'loading helper2'\nv = 7\ndef get(): return v\n"),
        ("a", "print 'a starts'\nimport b\nx = 1\ndef fa(): return 'fa', b.y\nprint 'a ends'\n"),
        ("b", "print 'b starts'\nimport a\ny = 2\nimport selfie\nprint 'b ends'\n"),
        ("selfie", "import selfie\nz = 3\nprint 'selfie', z, __name__\n"),
    ];
    let main = "def f():\n    import helper2\n    return helper2.get()\nprint 'start'\nprint f()\nprint f()\n\
                import a\nprint a.x, a.fa()\nif a.x:\n    import b\nprint b.y\n";
    let r = build_and_run_with_modules(
        "names_imports",
        main,
        &modules,
        &pyxidize::bindings::BindingSet::new(),
    );
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    let out = r.stdout;
    assert_eq!(
        out,
        "start\nloading helper2\n7\n7\na starts\nb starts\nselfie 3 selfie\nb ends\na ends\n1 ('fa', 2)\n2\n"
    );
}

#[test]
fn modules_are_objects() {
    // [1.0.1] moduleobject.c: a module is an object whose attributes are
    // its dictionary: read, set (new ones too), deleted and listed by
    // name, through a variable or getattr; a built-in module keeps
    // attributes a program sets.
    let modules = [(
        "helper",
        "size = 10\nclass Box:\n    size = 2\ndef outer(n): return n + size\n",
    )];
    let main = "import helper\nm = helper\nprint m\nprint m.size, getattr(helper, 'size'), hasattr(m, 'nope')\n\
                helper.size = 99\nprint helper.size, m.size\nprint dir(helper)\n\
                m.newattr = 5\nprint getattr(helper, 'newattr'), m.outer(1)\ndel m.newattr\n\
                print hasattr(m, 'newattr')\ntry:\n    print m.nothere\nexcept AttributeError, v:\n    print 'AttributeError', v\n\
                import sys\nsys.foobar = 3\nprint sys.foobar\n";
    let r = build_and_run_with_modules(
        "names_modules",
        main,
        &modules,
        &pyxidize::bindings::BindingSet::new(),
    );
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(
        r.stdout,
        "<module 'helper'>\n10 10 0\n99 99\n['Box', '__name__', 'outer', 'size']\n5 100\n0\nAttributeError nothere\n3\n"
    );
}

#[test]
fn reload_main_and_builtin() {
    // [1.0.1] import.c reload_module runs a module's code again (and gives
    // None); `__main__` is the program as a module, `__builtin__` the
    // built-in functions' module.
    let modules = [("counter", "count = 0\ncount = count + 1\nprint 'counter loaded', count\n")];
    let main = "import counter\nimport __main__\nimport __builtin__\nx = 5\ndef f(): return __main__.x * 2\n\
                print __main__.x, f(), __builtin__.len('abc'), __builtin__.abs(-3)\n\
                __main__.x = 7\nprint x\nm = __main__\nprint getattr(m, 'x'), hasattr(m, 'f')\n\
                print reload(counter)\nprint counter.count\nimport string\nprint reload(string)\n\
                try:\n    reload(3)\nexcept TypeError, v:\n    print v\n";
    let r = build_and_run_with_modules(
        "names_reload",
        main,
        &modules,
        &pyxidize::bindings::BindingSet::new(),
    );
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(
        r.stdout,
        "counter loaded 1\n5 10 3 3\n7\n7 1\ncounter loaded 1\nNone\n1\nNone\nreload() argument must be module\n"
    );
}

#[test]
fn tracebacks_and_exc_info() {
    // [1.0.1] traceback.c: an uncaught exception prints every frame from
    // the outermost in, with the source line when the file can be read;
    // ceval.c sets sys.exc_type, sys.exc_value and sys.exc_traceback (whose
    // tb_lineno and tb_next run from the handler's frame in) in a handler.
    let src = "import sys\ndef inner(x):\n    return 10 / x\ndef outer(x):\n    return inner(x) + 1\n\
               try:\n    outer(0)\nexcept ZeroDivisionError:\n    print sys.exc_type, sys.exc_value\n\
               \x20   tb = sys.exc_traceback\n    while tb:\n        print tb.tb_lineno,\n        tb = tb.tb_next\n    print\n\
               class C:\n    def m(self): return outer(0)\nprint 'before'\nC().m()\n";
    let r = build_and_run("names_tb", src, &pyxidize::bindings::BindingSet::new());
    assert_eq!(r.stdout, "ZeroDivisionError integer division or modulo\n7 5 3\nbefore\n");
    assert_eq!(
        r.stderr,
        "Traceback (innermost last):\n  File \"names_tb.py\", line 18\n  File \"names_tb.py\", line 16\n\
         \x20 File \"names_tb.py\", line 5\n  File \"names_tb.py\", line 3\n\
         ZeroDivisionError: integer division or modulo\n"
    );
}

#[test]
fn imported_names_can_be_assigned() {
    // [1.0.1] `import m` and `from m import f` bind names like any
    // assignment, so a program can rebind them (`except ImportError:
    // struct = None`) or use them as local names.
    let out = run_ok(
        "names_rebind",
        "try:\n    import struct\nexcept ImportError:\n    struct = None\nprint struct\n\
         print struct.pack('h', 1) == '\\001\\000'\nfrom string import upper\nif not upper:\n    upper = None\n\
         print upper('x')\ndef f():\n    string = 3\n    return string\nprint f()\nimport string\nprint string.upper('q')\n",
    );
    assert_eq!(out, "<module 'struct'>\n1\nX\n3\nQ\n");
}
