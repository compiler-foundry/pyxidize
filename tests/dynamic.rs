//! End to end for 0.3.0's dynamic mode: values of any type, None, tuples
//! and dictionaries, checked at run time.
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of pyxidize (docs/src/language/profile.md).

mod common;
use common::*;

fn expect_error(name: &str, src: &str, line: u32, last: &str, stdout: &str) {
    let r = build_and_run(name, src, &pyxidize::bindings::BindingSet::new());
    assert_eq!(
        r.code,
        Some(1),
        "stdout: {}\nstderr: {}",
        r.stdout,
        r.stderr
    );
    assert_eq!(r.stdout, stdout);
    // The innermost frame; callers' frames come before it since 0.12.0.
    let innermost = format!("  File \"{name}.py\", line {line}\n{last}\n");
    assert!(
        r.stderr.starts_with("Traceback (innermost last):\n") && r.stderr.ends_with(&innermost),
        "{}",
        r.stderr
    );
}

#[test]
fn auto_mode_picks_dynamic_only_when_needed() {
    use pyxidize::semantics::Mode;
    assert_eq!(check_auto("x = 1\nprint x\n").unwrap().mode, Mode::Typed);
    assert_eq!(
        check_auto("x = 1\nx = 'a'\nprint x\n").unwrap().mode,
        Mode::Dynamic
    );
    assert_eq!(check_auto("t = (1, 2)\n").unwrap().mode, Mode::Dynamic);
    // Errors that are not about types still stop the program.
    assert!(check_auto("x = 1\nx = 'a'\nbreak\n").is_err());
    // [1.0.1] an undefined name is a NameError when the line runs (0.11.0):
    // dynamic mode compiles it, with a warning.
    let m = check_auto("x = 1\nx = 'a'\nprint y\n").unwrap();
    assert_eq!(m.mode, Mode::Dynamic);
    assert_eq!(m.warnings[0].code, "W308");
}

#[test]
fn names_change_type_and_none_is_a_value() {
    // [1.0.1] any name can hold any value; None prints as None and equals
    // only itself.
    let out = run_ok(
        "dyn_types",
        "x = 1\nprint x\nx = 'one'\nprint x\nx = None\nprint x, x == None, x == 0\n\
         def f(v):\n    if v == None:\n        return 'nothing'\n    return v\n\
         print f(None), f(3), f('s')\n\
         def p():\n    pass\nprint p()\n",
    );
    assert_eq!(out, "1\none\nNone 1 0\nnothing 3 s\nNone\n");
}

#[test]
fn tuples() {
    // [1.0.1] Objects/tupleobject.c: (1,) for one item, () for none.
    let out = run_ok(
        "dyn_tuples",
        "t = 1, 'a', [2]\nprint t, len(t), t[0], t[-1], t[1:], (1,), ()\n\
         def pair(a, b):\n    return a, b\nprint pair(1, 2) + (3,), 2 * (0,)\n\
         for x in t:\n    print x,\nprint\nprint 'a' in t, (1, 2) < (1, 3), `t`\n",
    );
    assert_eq!(
        out,
        "(1, 'a', [2]) 3 1 [2] ('a', [2]) (1,) ()\n(1, 2, 3) (0, 0)\n1 a [2]\n1 1 (1, 'a', [2])\n"
    );
    expect_error(
        "dyn_tuple_set",
        "t = (1, 2)\nt[0] = 5\n",
        2,
        "TypeError: can't assign to this subscripted object",
        "",
    );
    expect_error(
        "dyn_tuple_index",
        "t = (1, 2)\nprint t[2]\n",
        2,
        "IndexError: tuple index out of range",
        "",
    );
}

#[test]
fn dictionaries() {
    // [1.0.1] Objects/mappingobject.c: keys, values, items, has_key;
    // [profile] D19: insertion order.
    let out = run_ok(
        "dyn_dicts",
        "d = {'ann': 31, 'bob': 25}\nd['cy'] = 40\nd['ann'] = 32\n\
         print d, d['bob'], len(d)\n\
         print d.keys(), d.values(), d.items(), d.has_key('cy'), d.has_key('zed')\n\
         e = {}\ne[(1, 2)] = 'pair'\ne[3] = None\nprint e, e[(1, 2)] == 'pair'\n\
         print {} < {'a': 1}, {'a': 1} == {'a': 1}\n",
    );
    assert_eq!(
        out,
        "{'ann': 32, 'bob': 25, 'cy': 40} 25 3\n['ann', 'bob', 'cy'] [32, 25, 40] [('ann', 32), ('bob', 25), ('cy', 40)] 1 0\n{(1, 2): 'pair', 3: None} 1\n1 1\n"
    );
    expect_error(
        "dyn_key_error",
        "d = {'a': 1}\nprint d['b']\n",
        2,
        "KeyError: b",
        "",
    );
    expect_error(
        "dyn_unhashable",
        "d = {}\nd[[1]] = 2\n",
        2,
        "TypeError: unhashable type",
        "",
    );
}

#[test]
fn mixed_types_compare_by_type_name() {
    // [1.0.1] Objects/object.c cmpobject: different types compare by their
    // type names ("None" < "dictionary" < "int" < "list" < "string" <
    // "tuple").
    let out = run_ok(
        "dyn_cmp",
        "x = [(1,), 'a', [2], 3, None, {}]\nx.sort()\nprint x\nprint 1 < 'a', 'a' < 1, [] < ()\n",
    );
    assert_eq!(out, "[None, {}, 3, [2], 'a', (1,)]\n1 0 1\n");
}

#[test]
fn run_time_type_errors() {
    // [1.0.1] Python/ceval.c and bltinmodule.c messages.
    expect_error(
        "dyn_add",
        "x = 1\nx = 'a'\nprint 1 + x\n",
        3,
        "TypeError: number coercion failed",
        "",
    );
    expect_error(
        "dyn_concat",
        "x = 'a'\nx = 1\nprint 'b' + x\n",
        3,
        "TypeError: illegal argument type for built-in operation",
        "",
    );
    expect_error(
        "dyn_sub",
        "x = 1\nx = 'a'\nprint x - 1\n",
        3,
        "TypeError: bad operand type(s) for -",
        "",
    );
    expect_error(
        "dyn_len",
        "x = 'a'\nx = 1\nprint len(x)\n",
        3,
        "TypeError: len() of unsized object",
        "",
    );
    expect_error(
        "dyn_attr",
        "x = [1]\nx = 1\nx.append(2)\n",
        3,
        "TypeError: attribute-less object",
        "",
    );
    expect_error(
        "dyn_attr_dict",
        "x = [1]\nx = {}\nx.append(2)\n",
        3,
        "AttributeError: append",
        "",
    );
    expect_error(
        "dyn_loop",
        "x = [1]\nx = 5\nfor i in x:\n    pass\n",
        3,
        "TypeError: loop over non-sequence",
        "",
    );
}

#[test]
fn unassigned_names_raise_name_error() {
    // [1.0.1] reading a local before assignment raises NameError at run
    // time; in dynamic mode pyxidize keeps that behaviour.
    expect_error(
        "dyn_name",
        "def f(n):\n    if n:\n        r = n\n    return r\nprint f(5)\nx = 'a'\nx = 1\nprint f(0)\n",
        4,
        // [1.0.1] ceval.c LOAD_FAST (0.11.0).
        "NameError: undefined local variable",
        "5\n",
    );
}

#[test]
fn bindings_work_in_dynamic_mode() {
    // A bound Rust function takes and returns plain i64; dynamic mode
    // converts at the call and raises TypeError for a non-int argument.
    let src = "x = 'a'\nx = 12\nprint gcd(x, 18)\ny = gcd(7, 21) * 'ab'\nprint y\nx = 'no'\nprint gcd(x, 2)\n";
    let r = build_and_run("dyn_bind", src, &fixture_bindings());
    assert_eq!(r.code, Some(1), "{}", r.stderr);
    assert_eq!(r.stdout, "6\nababababababab\n");
    assert!(
        r.stderr
            .ends_with("line 7\nTypeError: illegal argument type for built-in operation\n"),
        "{}",
        r.stderr
    );
}
