//! End to end for 0.6.0: lambda, map, filter, reduce, apply, `*args`, tuple
//! parameters, `del` and unpacking (dynamic mode, D27).
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of pyxidize (docs/src/language/profile.md).

mod common;
use common::*;

use pyxidize::bindings::BindingSet;

#[test]
fn lambda_and_the_function_built_ins() {
    // [1.0.1] bltinmodule.c: map pads shorter sequences with None and with
    // None as the function gives the items; filter keeps the type of a
    // string or a tuple; reduce takes an optional initial value.
    let out = run_ok(
        "fn_builtins",
        "def add(a, b):\n    return a + b\n\
         sq = lambda x: x * x\n\
         print sq(7), map(sq, [1, 2, 3]), map(lambda x, y: x + y, [1, 2], [10, 20])\n\
         print map(None, [1, 2, 3], ['a', 'b']), map(None, [4, 5])\n\
         print filter(lambda x: x % 2, range(8)), filter(None, [0, 1, '', 'a'])\n\
         print filter(lambda c: c != 'l', 'hello'), filter(lambda x: x > 1, (1, 2, 3))\n\
         print reduce(add, [1, 2, 3, 4]), reduce(add, [], 100), apply(add, (3, 4))\n\
         print (lambda: 42)(), [sq, add][0](5)\n",
    );
    assert_eq!(
        out,
        "49 [1, 4, 9] [11, 22]\n[(1, 'a'), (2, 'b'), (3, None)] [4, 5]\n[1, 3, 5, 7] [1, 'a']\nheo (2, 3)\n10 100 7\n42 25\n"
    );
}

#[test]
fn built_ins_as_values_and_sorting_with_a_function() {
    // [1.0.1] call_builtin: a one-argument built-in given several gets the
    // tuple of them; listsort calls the comparison function.
    let out = run_ok(
        "fn_builtin_values",
        "import string\nf = len\nprint f('abc'), map(len, ['ab', '']), map(str, [1, 2])\n\
         print map(len, ['ab', 'c'], ['d', 'ef']), map(string.upper, ['a'])\n\
         w = ['pear', 'Apple', 'fig']\n\
         def bylen(a, b):\n    return len(a) - len(b)\n\
         w.sort(bylen)\nprint w\nw.sort(lambda a, b: -bylen(a, b))\nprint w\n",
    );
    assert_eq!(
        out,
        "3 [2, 0] ['1', '2']\n[2, 2] ['A']\n['fig', 'pear', 'Apple']\n['Apple', 'pear', 'fig']\n"
    );
}

#[test]
fn varargs_and_tuple_parameters() {
    // [1.0.1] UNPACK_VARARG puts the rest in a tuple; a tuple parameter is
    // unpacked with UNPACK_TUPLE.
    let out = run_ok(
        "fn_params",
        "def total(first, *rest):\n    s = first\n    for x in rest:\n        s = s + x\n    return s\n\
         def show(*args):\n    print args\n\
         def dist((x1, y1), (x2, y2)):\n    return abs(x2 - x1) + abs(y2 - y1)\n\
         print total(1), total(1, 2, 3), apply(total, (4, 5))\nshow()\nshow(1, 'a')\n\
         print dist((1, 2), (4, 6)), map(lambda (k, v): k + v, [('a', 'b')])\n\
         class Shape:\n    def __init__(self, name, *dims):\n        self.dims = dims\n\
         print Shape('box', 2, 3).dims\n",
    );
    assert_eq!(out, "1 6 9\n()\n(1, 'a')\n7 ['ab']\n(2, 3)\n");
}

#[test]
fn unpacking() {
    // [1.0.1] com_assign: a tuple target unpacks a tuple, a list target a
    // list; stores run left to right.
    let out = run_ok(
        "fn_unpack",
        "a, b = 1, 2\na, b = b, a\nprint a, b\n[c, d] = [3, 4]\n(e, (g, h)) = (5, (6, 7))\nprint c, d, e, g, h\n\
         for k, v in [(1, 'one'), (2, 'two')]:\n    print k, v\n\
         def minmax(s):\n    return min_of(s), max_of(s)\n\
         def min_of(s):\n    return reduce(lambda a, b: (a < b and a) or b, s)\n\
         def max_of(s):\n    return reduce(lambda a, b: (a > b and a) or b, s)\n\
         lo, hi = minmax([3, 1, 4])\nprint lo, hi\n",
    );
    assert_eq!(out, "2 1\n3 4 5 6 7\n1 one\n2 two\n1 4\n");
}

#[test]
fn del_statements() {
    // [1.0.1] DELETE_NAME, DELETE_SUBSCR, DELETE_SLICE, DELETE_ATTR.
    let out = run_ok(
        "fn_del",
        "l = [1, 2, 3, 4, 5]\ndel l[0]\ndel l[1:3]\nd = {'a': 1, 'b': 2}\ndel d['a']\nprint l, d\n\
         z = 10\ndel z\ntry:\n    print z\nexcept NameError, n:\n    print 'NameError', n\n\
         class P:\n    pass\np = P()\np.x = 1\ndel p.x\ntry:\n    print p.x\nexcept AttributeError, n:\n    print 'AttributeError', n\n\
         count = 1\ndef drop():\n    global count\n    del count\ndrop()\ntry:\n    print count\nexcept NameError, n:\n    print 'NameError', n\n\
         i = 0\nwhile i < 2:\n    v = i\n    if i == 1:\n        del v\n    i = i + 1\n\
         try:\n    del l[9]\nexcept IndexError, m:\n    print m\n",
    );
    assert_eq!(
        out,
        "[2, 5] {'b': 2}\nNameError z\nAttributeError x\nNameError count\nlist assignment index out of range\n"
    );
}

#[test]
fn errors_match_1_0_1() {
    // [1.0.1] UNPACK_ARG "arg count mismatch", UNPACK_VARARG "not enough
    // arguments", UNPACK_TUPLE and UNPACK_LIST messages, reduce of an empty
    // sequence.
    let out = run_ok(
        "fn_errors",
        "def add(a, b):\n    return a + b\ndef total(a, *r):\n    return a\n\
         f = add\nt = total\n\
         try:\n    f(1)\nexcept TypeError, m:\n    print m\n\
         try:\n    t()\nexcept TypeError, m:\n    print m\n\
         try:\n    a, b = [1, 2]\nexcept TypeError, m:\n    print m\n\
         try:\n    a, b = (1, 2, 3)\nexcept ValueError, m:\n    print m\n\
         try:\n    [a] = (1,)\nexcept TypeError, m:\n    print m\n\
         try:\n    reduce(add, [])\nexcept TypeError, m:\n    print m\n\
         try:\n    apply(add, 5)\nexcept TypeError, m:\n    print m\n",
    );
    assert_eq!(
        out,
        "arg count mismatch\nnot enough arguments\nunpack non-tuple\nunpack tuple of wrong size\nunpack non-list\nreduce of empty sequence with no initial value\nbad argument list\n"
    );
}

#[test]
fn lambdas_in_modules() {
    // [profile] each module's lambdas are their own functions; a lambda
    // sees its module's names (D31 renames them).
    let r = build_and_run_with_modules(
        "fn_modules",
        "import helper\nfrom helper import pairs\ndouble = lambda x: x + 1\nprint helper.double(4), double(4), helper.triple(2), pairs(7, 8)\n",
        &[(
            "helper",
            "double = lambda x: x * 2\nfactor = 3\ntriple = lambda x: x * factor\ndef pairs(*items):\n    return map(None, items, range(len(items)))\n",
        )],
        &BindingSet::new(),
    );
    assert_eq!(r.code, Some(0), "stderr: {}", r.stderr);
    assert_eq!(r.stdout, "8 5 6 [(7, 0), (8, 1)]\n");
}

#[test]
fn compile_time_checks() {
    // [1.0.1] no default argument values (D21); [profile] a lambda cannot
    // see the function around it (no nested scopes), and calls of `def`
    // functions are checked for arity.
    let found = |src: &str| match pyxidize::check(
        &pyxidize::SourceFile::new("t.py", src),
        &BindingSet::new(),
        &mut pyxidize::events::NoopObserver,
    ) {
        Ok(_) => Vec::new(),
        Err(d) => d.iter().map(|d| (d.code, d.message.clone())).collect(),
    };
    let d = found("def f(x=1):\n    pass\n");
    assert_eq!(d[0].0, "E205");
    assert!(d[0].1.contains("no default argument values"));
    // [1.0.1] no nested scopes: `n` is not visible in the lambda, a
    // NameError when it runs (a warning since 0.11.0).
    let d = found("def scale(l, n):\n    return map(lambda x: x * n, l)\n");
    assert!(d.is_empty(), "{d:?}");
    let d = found("def total(a, *r):\n    return a\ntotal()\n");
    assert_eq!(d[0].0, "E406");
    assert!(d[0].1.contains("at least 1 argument"));
    let d = found("print map(len)\n");
    assert_eq!(d[0].0, "E406");
}
