//! Name resolution, type inference and the checks that reject programs.

mod common;
use common::*;

use pyxidize::semantics::ValueType;
use pyxidize::semantics::ValueType::{Int, None as NoneT, Str};
use pyxidize::semantics::tir::GlobalStorage;

#[test]
fn parameters_inferred_from_operations() {
    let m = ok("def f(a, b):\n    return a - b\n");
    assert_eq!(param_type(&m, "f", "a"), Int);
    assert_eq!(return_type(&m, "f"), Int);
}

#[test]
fn parameters_inferred_from_call_sites() {
    let m = ok("def show(x):\n    print x\nshow('hi')\n");
    assert_eq!(param_type(&m, "show", "x"), Str);
    assert_eq!(return_type(&m, "show"), NoneT);
}

#[test]
fn inference_flows_through_returns_and_calls() {
    let m = ok(
        "def id(x):\n    return x\ndef twice(s):\n    return id(s) + id(s)\nprint twice('ab')\n",
    );
    assert_eq!(param_type(&m, "id", "x"), Str);
    assert_eq!(return_type(&m, "twice"), Str);
}

#[test]
fn multiplication_is_resolved_from_either_side() {
    let m = ok("def rep(s, n):\n    return s * n\nprint rep('ab', 3)\n");
    assert_eq!(param_type(&m, "rep", "s"), Str);
    assert_eq!(param_type(&m, "rep", "n"), Int);
    let m = ok("def area(w, h):\n    return w * h\nprint area(2, 3) - 1\n");
    assert_eq!(return_type(&m, "area"), Int);
}

#[test]
fn ambiguous_multiplication_is_an_error() {
    assert_code("def f(a, b):\n    return a * b\n", "E403");
}

#[test]
fn unconstrained_parameter_is_an_error() {
    assert_code("def show(v):\n    print v\n", "E402");
}

#[test]
fn conflicting_assignments() {
    assert_code("x = 1\nx = 'a'\n", "E401");
    assert_code("x = 'a' + 1\n", "E401");
    assert_code("x = 'a' - 'b'\n", "E401");
    assert_code("print 1 < 'a'\n", "E401");
    assert_code("print 1 and 'a'\n", "E401");
}

#[test]
fn conflicting_call_sites_are_monomorphic() {
    assert_code(
        "def f(x):\n    return x\nprint f(1)\nprint f('a')\n",
        "E401",
    );
}

#[test]
fn conflicting_returns() {
    assert_code(
        "def f(n):\n    if n:\n        return 1\n    return 'one'\n",
        "E401",
    );
}

#[test]
fn value_and_implicit_none_returns_conflict() {
    assert_code(
        "def f(n):\n    if n:\n        return 1\nprint f(1)\n",
        "E401",
    );
}

#[test]
fn procedure_results_have_no_value() {
    assert_code("def p():\n    print 1\nx = p()\n", "E404");
    assert_code("def p():\n    return\nprint p()\n", "E404");
}

#[test]
fn procedure_calls_are_fine_as_statements() {
    let m = ok("def p():\n    print 1\np()\n");
    assert_eq!(return_type(&m, "p"), NoneT);
}

#[test]
fn undefined_names_and_true_false() {
    assert_code("print y\n", "E308");
    assert_code("x = True\n", "E308");
    assert_code("print nope(1)\n", "E308");
}

#[test]
fn arity_is_checked() {
    assert_code("def f(a):\n    return a\nprint f(1, 2)\n", "E406");
    assert_code("print len('a', 'b')\n", "E406");
}

#[test]
fn builtins_have_fixed_signatures() {
    ok("print len('abc'), abs(-3), str(5), str('s')\n");
    assert_code("print len(5)\n", "E405");
    assert_code("print abs('x')\n", "E401");
}

#[test]
fn locals_must_be_definitely_assigned() {
    assert_code(
        "def f(n):\n    if n:\n        y = 1\n    return y\nprint f(1)\n",
        "E310",
    );
    assert_code(
        "def f(n):\n    while n:\n        y = 1\n        n = 0\n    return y\nprint f(1)\n",
        "E310",
    );
    ok("def f(n):\n    if n:\n        y = 1\n    else:\n        y = 2\n    return y\nprint f(1)\n");
}

#[test]
fn module_locals_must_be_definitely_assigned() {
    assert_code("if 1:\n    pass\nelse:\n    z = 1\nprint z\n", "E310");
}

#[test]
fn globals_used_by_functions_are_shared() {
    let m = ok("n = 1\ndef get():\n    return n\nprint get()\nk = 2\nprint k\n");
    let n = m.globals.iter().find(|g| g.name == "n").unwrap();
    let k = m.globals.iter().find(|g| g.name == "k").unwrap();
    assert_eq!(n.storage, GlobalStorage::Shared);
    assert_eq!(k.storage, GlobalStorage::ModuleLocal);
}

#[test]
fn global_statement() {
    ok("c = 0\ndef inc():\n    global c\n    c = c + 1\ninc()\nprint c\n");
    // `global` after a use: dynamic mode follows 1.0.1's rule (0.11.0).
    assert_code("c = 0\ndef inc():\n    c = 1\n    global c\n", "E410");
    assert_code("def f(c):\n    global c\n    return 1\n", "E306");
}

#[test]
fn assignment_makes_a_local() {
    // Without `global`, assigning inside a function creates a local, as in
    // Python 1.0.1, even if a module variable has the same name.
    let m = ok("x = 'module'\ndef f():\n    x = 5\n    return x\nprint f(), x\n");
    assert_eq!(return_type(&m, "f"), Int);
}

#[test]
fn calls_before_def_are_rejected_at_module_level() {
    assert_code("print f()\ndef f():\n    return 1\n", "E309");
    // Inside a function the call happens later, so it is fine.
    ok("def a():\n    return b()\ndef b():\n    return 1\nprint a()\n");
}

#[test]
fn reserved_names() {
    // D44: a program's own names hide the built-ins, as in 1.0.1.
    ok("len = 3\nprint len\n");
    ok("def len(x):\n    return 1\nprint len('abc')\n");
    // A function's name assigned again, or a function defined twice, binds
    // a variable in dynamic mode (D50).
    assert_code("def f():\n    return 1\nf = 2\n", "E410");
    assert_code("def f():\n    return 1\ndef f():\n    return 2\n", "E410");
    assert_code("def f(a, a):\n    return a\n", "E303");
}

#[test]
fn functions_as_values_need_dynamic_mode() {
    assert_code("def f():\n    return 1\nx = f\n", "E410");
}

#[test]
fn nested_and_conditional_defs() {
    // Dynamic mode runs them as statements that bind a variable (D50).
    assert_code(
        "def f():\n    def g():\n        return 1\n    return 1\n",
        "E410",
    );
    assert_code("if 1:\n    def g():\n        return 1\n", "E410");
}

#[test]
fn control_flow_placement() {
    assert_code("return 1\n", "E211");
    assert_code("break\n", "E212");
    assert_code("def f():\n    continue\n", "E212");
}

#[test]
fn infinite_loops_with_return_do_not_fall_off() {
    let m = ok(
        "def f(n):\n    while 1:\n        if n > 3:\n            return n\n        n = n + 1\nprint f(0)\n",
    );
    assert_eq!(return_type(&m, "f"), Int);
}

#[test]
fn bindings_are_typed() {
    let source = pyxidize::SourceFile::new("t.py", "print gcd(4, 'x')\n");
    let err = pyxidize::check_with(
        &source,
        &fixture_bindings(),
        pyxidize::semantics::Mode::Typed,
        &mut pyxidize::events::NoopObserver,
    )
    .unwrap_err();
    assert!(err.contains_code("E401"));
    let source = pyxidize::SourceFile::new("t.py", "gcd = 1\n");
    let err = pyxidize::check(
        &source,
        &fixture_bindings(),
        &mut pyxidize::events::NoopObserver,
    )
    .unwrap_err();
    assert!(err.contains_code("E305"));
}

// ---------------------------------------------------------------------------
// 0.2.0: lists, sequences and `for` loops

#[test]
fn list_types_are_inferred_structurally() {
    let m = ok(
        "def total(l):\n    s = 0\n    for x in l:\n        s = s + x\n    return s\nprint total([1, 2])\n",
    );
    assert_eq!(param_type(&m, "total", "l"), ValueType::list(Int));
    let m = ok("def names():\n    r = []\n    r.append('a')\n    return r\nprint names()\n");
    assert_eq!(return_type(&m, "names"), ValueType::list(Str));
    let m = ok("def grid(n):\n    return [[n]]\nprint grid(1)\n");
    assert_eq!(
        return_type(&m, "grid"),
        ValueType::list(ValueType::list(Int))
    );
}

#[test]
fn indexing_follows_the_sequence_type() {
    let m = ok("def first(s):\n    return s[0]\nprint first('abc')\n");
    assert_eq!(return_type(&m, "first"), Str);
    let m = ok("def first(s):\n    return s[0]\nprint first([1])\n");
    assert_eq!(return_type(&m, "first"), Int);
    let m = ok("def tail(s):\n    return s[1:]\nprint tail([1])\n");
    assert_eq!(return_type(&m, "tail"), ValueType::list(Int));
}

#[test]
fn a_list_holds_one_type() {
    assert_code("x = [1, 'a']\n", "E401");
    assert_code("x = [1]\nx.append('a')\n", "E401");
    assert_code("x = [1]\nx = x + ['a']\n", "E401");
    assert_code("x = []\nx.append(x)\n", "E401");
}

#[test]
fn strings_cannot_be_changed_in_place() {
    assert_code("s = 'abc'\ns[0] = 'x'\n", "E401");
    assert_code("s = 'abc'\ns[0:1] = 'x'\n", "E401");
    assert_code("s = 'abc'\ns.append('x')\n", "E401");
}

#[test]
fn sequence_operations_need_a_sequence() {
    assert_code("x = 5\nprint x[0]\n", "E405");
    assert_code("for c in 5:\n    pass\n", "E405");
    assert_code("print 1 in 2\n", "E405");
    assert_code("print len(5)\n", "E405");
}

#[test]
fn unknown_methods_are_named() {
    assert_code("x = [1]\nx.push(2)\n", "E407");
    assert_code("s = 'a'\nprint s.upper()\n", "E407");
    assert_code("x = [2, 1]\nx.sort(1)\n", "E410");
    assert_code("x = [1]\nx.append(1, 2)\n", "E406");
}

#[test]
fn an_unfilled_empty_list_is_not_guessed() {
    assert_code("x = []\nprint x\n", "E402");
    assert_code("print len([])\n", "E402");
    // Fine once something fixes the item type.
    ok("x = []\nx.append(1)\nprint x\n");
    ok("x = []\nprint x == [1]\n");
}

#[test]
fn for_loop_variables_follow_the_sequence() {
    let m = ok(
        "def f(s):\n    n = 0\n    for c in s:\n        n = n + ord(c)\n    return n\nprint f('ab')\n",
    );
    assert_eq!(param_type(&m, "f", "s"), Str);
    assert_code("for i in range(3):\n    print i + 'a'\n", "E401");
    assert_code("for i in range('a'):\n    pass\n", "E401");
}

#[test]
fn loop_variables_are_not_assigned_after_the_loop() {
    assert_code("for i in range(3):\n    pass\nprint i\n", "E310");
    ok("i = -1\nfor i in range(3):\n    pass\nprint i\n");
}

#[test]
fn builtins_of_the_0_2_profile() {
    ok("print ord('a'), chr(97), range(3), range(1, 3), range(5, 0, -2)\n");
    assert_code("print ord(97)\n", "E401");
    assert_code("print chr('a')\n", "E401");
    assert_code("print range(1, 2, 3, 4)\n", "E406");
    assert_code("print range('a')\n", "E401");
}

#[test]
fn membership_types() {
    ok("print 'a' in 'abc', 2 in [1, 2], 3 not in [1]\n");
    assert_code("print 1 in 'abc'\n", "E401");
    assert_code("print 'a' in [1]\n", "E401");
}
