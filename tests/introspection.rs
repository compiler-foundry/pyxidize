//! End to end for 0.9.0: `getattr`, `setattr`, `hasattr`, `dir`,
//! `__dict__`, bound built-in methods, `eval` and `input` (dynamic mode,
//! D27; the evaluator is D39).
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of pyxidize (docs/src/language/profile.md).

mod common;
use common::*;

fn ok_io(name: &str, src: &str, stdin: &str) -> String {
    let (r, _) = build_and_run_io(name, src, &[], stdin);
    assert_eq!(r.code, Some(0), "stderr: {}", r.stderr);
    r.stdout
}

const POINT: &str = r#"class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y
    def norm(self):
        return self.x * self.x + self.y * self.y
"#;

#[test]
fn getattr_setattr_hasattr() {
    // [1.0.1] bltinmodule.c: getattr and setattr take (object, string);
    // hasattr is 1 when getattr succeeds and 0 on any error. A method found
    // through an instance is bound.
    let src = format!(
        "{POINT}p = Point(3, 4)\n\
         print getattr(p, 'x'), hasattr(p, 'y'), hasattr(p, 'z'), hasattr(1, 'x')\n\
         setattr(p, 'z', 5)\n\
         print p.z, getattr(p, 'norm')(), getattr(Point, '__name__')\n\
         for name in ['x', 'y', 'z']:\n    setattr(p, name, getattr(p, name) * 10)\n\
         print p.x, p.y, p.z\n\
         try:\n    getattr(p, 'w')\nexcept AttributeError, msg:\n    print 'AttributeError:', msg\n\
         try:\n    getattr(p, 1)\nexcept TypeError, msg:\n    print 'TypeError:', msg\n\
         sa = setattr\n\
         try:\n    sa(p, 'y')\nexcept TypeError, msg:\n    print 'TypeError:', msg\n"
    );
    let out = run_ok("intro_getattr", &src);
    assert_eq!(
        out,
        "3 1 0 0\n5 25 Point\n30 40 50\nAttributeError: w\nTypeError: bad argument list (format '(OS)')\nTypeError: bad argument list (format '(OSO)')\n"
    );
}

#[test]
fn dict_is_the_attribute_dictionary() {
    // [1.0.1] classobject.c: `__dict__` hands out the instance's or the
    // class's own dictionary, so changes through it are changes to the
    // attributes; every `__name__` attribute is read-only.
    let src = format!(
        "{POINT}p = Point(1, 2)\n\
         d = p.__dict__\n\
         print d, d['x']\n\
         d['w'] = 9\n\
         del d['x']\n\
         print p.w, hasattr(p, 'x'), p.__dict__\n\
         print Point.__dict__.has_key('norm'), Point.__dict__.has_key('x')\n\
         Point.__dict__['scale'] = 3\n\
         print p.scale, p.__class__.__name__\n\
         for stmt in ['p.__foo__ = 1', 'Point.__init__ = 2']:\n    try:\n        if stmt[0:2] == 'p.':\n            p.__foo__ = 1\n        else:\n            setattr(Point, '__init__', 2)\n    except TypeError, msg:\n        print 'TypeError:', msg\n\
         try:\n    del p.__dict__\nexcept TypeError, msg:\n    print 'TypeError:', msg\n"
    );
    let out = run_ok("intro_dict", &src);
    assert_eq!(
        out,
        "{'x': 1, 'y': 2} 1\n9 0 {'y': 2, 'w': 9}\n1 0\n3 Point\nTypeError: read-only special attribute\nTypeError: read-only special attribute\nTypeError: read-only special attribute\n"
    );
}

#[test]
fn dir_of_objects_and_scopes() {
    // [1.0.1] builtin_dir: the sorted keys of `__dict__`, or with no
    // argument of the current scope's names (getlocals); the `__main__`
    // module holds `__name__` too. Only bound names are listed.
    let src = format!(
        "import string\n{POINT}p = Point(1, 2)\n\
         p.a = 0\n\
         print dir(p), dir(Point)\n\
         def f(a):\n    b = a + 1\n    print dir()\n    c = 2\n    return b\n\
         f(1)\n\
         print dir()\n\
         try:\n    dir([])\nexcept TypeError, msg:\n    print 'TypeError:', msg\n\
         x = 1\n"
    );
    let out = run_ok("intro_dir", &src);
    assert_eq!(
        out,
        "['a', 'x', 'y'] ['__init__', 'norm']\n['a', 'b']\n2\n['Point', '__name__', 'f', 'p', 'string']\nTypeError: dir() argument must have __dict__ attribute\n"
    );
}

#[test]
fn bound_builtin_methods() {
    // [1.0.1] findmethod: a built-in type's method without a call is a
    // bound method; `__methods__` lists the table, sorted. Lists and
    // dictionaries have read-only attributes.
    let out = run_ok(
        "intro_methods",
        "l = [3, 1, 2]\n\
         add = l.append\n\
         add(0)\n\
         s = getattr(l, 'sort')\n\
         s()\n\
         print l, l.__methods__\n\
         d = {'a': 1}\n\
         print getattr(d, 'keys')(), {}.__methods__\n\
         print map(l.index, [0, 3]), hasattr(l, 'nothere'), hasattr(l, 'count')\n\
         try:\n    l.size = 1\nexcept TypeError, msg:\n    print 'TypeError:', msg\n\
         try:\n    'abc'.upper\nexcept TypeError, msg:\n    print 'TypeError:', msg\n\
         f = len\n\
         print f\n",
    );
    assert_eq!(
        out,
        "[0, 1, 2, 3] ['append', 'count', 'index', 'insert', 'remove', 'reverse', 'sort']\n['a'] ['has_key', 'items', 'keys', 'values']\n[0, 3] 0 1\nTypeError: object has read-only attributes\nTypeError: attribute-less object\n<built-in function __builtin__.len>\n"
    );
}

#[test]
fn eval_sees_the_callers_names() {
    // [1.0.1] exec_eval: the string is an expression list evaluated in the
    // caller's globals and locals, or in the dictionaries given.
    let out = run_ok(
        "intro_eval",
        "import string\n\
         from string import upper\n\
         def square(n):\n    return n * n\n\
         class P:\n    def __init__(self, v):\n        self.v = v\n    def __repr__(self):\n        return 'P(' + `self.v` + ')'\n\
         x = 7\n\
         print eval('x + 1'), eval('  square(x) - 1, [1, 2][1:]')\n\
         print eval('string.upper(\\'abc\\') + upper(\\'q\\') + string.digits[:3]')\n\
         print eval('`P(3)`'), eval('P(4).v * 2'), eval('map(square, range(4))')\n\
         print eval('{\\'a\\': 1, \\'b\\': x}[\\'b\\'] == 7 and not 0 or 5')\n\
         print eval('a * 2', {'a': 21}), eval('a + b', {'a': 1}, {'b': 2})\n\
         def f(y):\n    z = y + 1\n    return eval('x + y + z')\n\
         print f(1), eval('eval(\\'x\\') * 2'), eval('1.5e1 + 2L')\n",
    );
    assert_eq!(
        out,
        "8 (48, [2])\nABCQ012\nP(3) 8 [0, 1, 4, 9]\n1\n42 3\n10 14 17.0\n"
    );
}

#[test]
fn eval_errors() {
    // [1.0.1] err_input's messages for strings that do not parse; the
    // profile's limits (D39) are SyntaxErrors that name the construct.
    let out = run_ok(
        "intro_eval_errors",
        "x = 1\n\
         for s in ['1 +', '1 2', '(1', '\\'abc', '\"q', 'x is x', 'lambda: 1', 'x | 6 >> 1', 'nothere', '1 / 0', '12345678901234567890', 'x = 2']:\n    try:\n        print eval(s)\n    except SyntaxError, msg:\n        print 'SyntaxError:', msg\n    except NameError, msg:\n        print 'NameError:', msg\n    except ZeroDivisionError, msg:\n        print 'ZeroDivisionError:', msg\n    except OverflowError, msg:\n        print 'OverflowError:', msg\n\
         try:\n    eval(1)\nexcept TypeError, msg:\n    print 'TypeError:', msg\n",
    );
    assert_eq!(
        out,
        "SyntaxError: unexpected EOF while parsing\n\
         SyntaxError: invalid syntax\n\
         SyntaxError: unexpected EOF while parsing\n\
         SyntaxError: invalid token\n\
         SyntaxError: invalid token\n\
         1\n\
         SyntaxError: lambda in eval() is outside the Pyxidize profile\n\
         3\n\
         NameError: nothere\n\
         ZeroDivisionError: integer division or modulo\n\
         OverflowError: integer literal too large\n\
         SyntaxError: invalid syntax\n\
         TypeError: eval arguments must be (string|code)[,dict[,dict]]\n"
    );
}

#[test]
fn input_evaluates_the_line() {
    // [1.0.1] builtin_input: raw_input, then eval of the line in the
    // caller's names.
    let out = ok_io(
        "intro_input",
        "limit = 10\n\
         n = input('number? ')\n\
         print n * 2\n\
         t = input()\n\
         print t\n\
         try:\n    input()\nexcept EOFError:\n    print 'EOF'\n",
        "6\nlimit + 1, 'hi'\n",
    );
    assert_eq!(out, "number? 12\n(11, 'hi')\nEOF\n");
}

#[test]
fn checked_at_compile_time() {
    // [profile] D55: exec, execfile and compile run in the interpreter,
    // which needs the dynamic runtime (0.14.0; E512 and E533 retired).
    assert_code("exec 'x = 1'\n", "E410");
    assert_code("execfile('a.py')\n", "E410");
    assert_code("c = compile('1', 'f', 'eval')\n", "E410");
    assert!(check_auto("exec 'x = 1'\nprint x\n").is_ok());
    assert!(check_auto("c = compile('1', 'f', 'eval')\n").is_ok());
    assert_code("f = eval\n", "E524");
    assert_code("print getattr(1)\n", "E406");
    assert_code("print eval()\n", "E406");
    assert_code("print dir(1, 2)\n", "E406");
    assert_code("x = 1\nprint hasattr(x, 'a')\n", "E410");
    assert!(check_auto("x = 1\nprint eval('x')\n").is_ok());
}

#[test]
fn the_calc_example() {
    // examples/cli/calc.py: input lines evaluated in a dictionary of names.
    let src = std::fs::read_to_string(repo_root().join("examples/cli/calc.py")).unwrap();
    let (r, _) = build_and_run_io(
        "example-calc",
        &src,
        &[],
        "1 + 2\nx = _ * 10\nsqrt(x + 6)\n1 / 0\nnope\n# note\nr = 2.0\npi * r * r\nx == 30\n",
    );
    assert_eq!(r.stdout, "3\n30\n6.0\n2.0\n12.5663706144\n1\n");
    assert_eq!(r.stderr, "calc: integer division or modulo\ncalc: nope\n");
    assert_eq!(r.code, Some(0));
}
