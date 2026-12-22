//! End to end for 0.2.0: lists, strings as sequences, `for` loops and the
//! built-ins that come with them.
//!
//! Each expectation is marked with where it comes from:
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of the 0.2.0 profile (docs/src/language/profile.md).

mod common;
use common::*;

fn expect_error(name: &str, src: &str, line: u32, last: &str, stdout: &str) {
    let r = build_and_run(name, src, &pyxidize::bindings::BindingSet::new());
    assert_eq!(r.code, Some(1), "stderr: {}", r.stderr);
    assert_eq!(r.stdout, stdout);
    let expected =
        format!("Traceback (innermost last):\n  File \"{name}.py\", line {line}\n{last}\n");
    assert_eq!(r.stderr, expected);
}

#[test]
fn indexing_and_slicing() {
    // [1.0.1] Python/ceval.c apply_subscript and apply_slice: a negative
    // index or bound counts from the end once; Objects/listobject.c
    // list_slice and Objects/stringobject.c string_slice clamp the bounds,
    // and an end before the start gives an empty result.
    let out = run_ok(
        "seq_slices",
        "s = 'abcdef'\n\
         x = [0, 1, 2, 3, 4, 5]\n\
         print s[0], s[-1], s[-6], x[2], x[-2]\n\
         print s[1:3], s[:2], s[4:], s[:], s[-2:], s[:-2], s[-100:2], s[2:100]\n\
         print x[1:3], x[4:2], x[-100:-4], x[10:]\n\
         print `s[3:1]`, `s[10:]`\n",
    );
    assert_eq!(
        out,
        "a f a 2 4\nbc ab ef abcdef ef abcd ab cdef\n[1, 2] [] [0, 1] []\n'' ''\n"
    );
}

#[test]
fn index_errors() {
    // [1.0.1] messages from Objects/stringobject.c and Objects/listobject.c.
    expect_error(
        "seq_str_index",
        "s = 'ab'\nprint s[1]\nprint s[2]\n",
        3,
        "IndexError: string index out of range",
        "b\n",
    );
    expect_error(
        "seq_list_index",
        "x = [1]\nprint x[-2]\n",
        2,
        "IndexError: list index out of range",
        "",
    );
    expect_error(
        "seq_list_set",
        "x = [1]\nx[1] = 2\n",
        2,
        "IndexError: list assignment index out of range",
        "",
    );
}

#[test]
fn lists_are_shared() {
    // [1.0.1] assignment and argument passing share one list object.
    let out = run_ok(
        "seq_shared",
        "def add(l, v):\n    l.append(v)\n\
         a = [1]\nb = a\nadd(b, 2)\nc = a[:]\nc.append(3)\n\
         print a, b, c, a == b, a == c\n\
         x = y = []\nx.append('z')\nprint y\n",
    );
    assert_eq!(out, "[1, 2] [1, 2] [1, 2, 3] 1 0\n['z']\n");
}

#[test]
fn list_methods() {
    // [1.0.1] Objects/listobject.c: insert clamps its position and does not
    // count a negative one from the end; index, count and remove use
    // equality; sort and reverse work in place.
    let out = run_ok(
        "seq_methods",
        "x = [3, 1, 2]\n\
         x.insert(0, 9)\nx.insert(-1, 8)\nx.insert(100, 7)\nprint x\n\
         x.remove(9)\nprint x, x.index(2), x.count(1)\n\
         x.sort()\nprint x\nx.reverse()\nprint x\n\
         w = ['b', 'a', 'B']\nw.sort()\nprint w\n",
    );
    assert_eq!(
        out,
        "[8, 9, 3, 1, 2, 7]\n[8, 3, 1, 2, 7] 3 1\n[1, 2, 3, 7, 8]\n[8, 7, 3, 2, 1]\n['B', 'a', 'b']\n"
    );
    expect_error(
        "seq_remove",
        "x = [1]\nx.remove(2)\n",
        2,
        "ValueError: list.remove(x): x not in list",
        "",
    );
    expect_error(
        "seq_index",
        "x = [1]\nprint x.index(2)\n",
        2,
        "ValueError: list.index(x): x not in list",
        "",
    );
}

#[test]
fn slice_assignment() {
    // [1.0.1] list_ass_slice: replaces, inserts or deletes; `a[i:j] = a`
    // copies the right side first.
    let out = run_ok(
        "seq_ass_slice",
        "a = ['0', '1', '2', '3']\na[1:3] = ['x']\nprint a\n\
         a[1:1] = ['y', 'z']\nprint a\n\
         a[:2] = []\nprint a\n\
         b = [1, 2]\nb[1:] = b\nprint b\n\
         b[-1:] = [9]\nprint b\n",
    );
    let out = out.replace(['\''], "");
    assert_eq!(
        out,
        "[0, x, 3]\n[0, y, z, x, 3]\n[z, x, 3]\n[1, 1, 2]\n[1, 1, 9]\n"
    );
}

#[test]
fn for_loops() {
    // [1.0.1] FOR_LOOP reads the sequence by index each time round, so a
    // list that grows during the loop is read to its new end; `else` runs
    // unless the loop ends with `break`.
    let out = run_ok(
        "seq_for",
        "x = [1, 2]\n\
         for v in x:\n    if v < 4:\n        x.append(v + 2)\n    print v,\nprint\n\
         for c in 'hey':\n    print c,\nelse:\n    print '!'\n\
         i = -1\nfor i in range(3):\n    if i == 1:\n        break\nelse:\n    print 'not printed'\nprint i\n\
         for i in range(0):\n    print 'never'\nelse:\n    print 'empty'\n\
         for i in range(2):\n    for j in range(3):\n        if j == 1:\n            continue\n        print i, j\n",
    );
    assert_eq!(out, "1 2 3 4 5\nh e y !\n1\nempty\n0 0\n0 2\n1 0\n1 2\n");
}

#[test]
fn range_counts_like_python_1() {
    // [1.0.1] Python/bltinmodule.c builtin_range.
    let out = run_ok(
        "seq_range",
        "print range(5), range(2, 5), range(0, 10, 3), range(5, 0, -2), range(3, 3), range(0, -3)\n\
         for i in range(-9223372036854775807 - 1, -9223372036854775807 + 2):\n    print i,\nprint\n",
    );
    assert_eq!(
        out,
        "[0, 1, 2, 3, 4] [2, 3, 4] [0, 3, 6, 9] [5, 3, 1] [] []\n-9223372036854775808 -9223372036854775807 -9223372036854775806\n"
    );
    expect_error(
        "seq_range_zero",
        "for i in range(1, 2, 0):\n    pass\n",
        1,
        "ValueError: zero step for range()",
        "",
    );
}

#[test]
fn list_operators_and_printing() {
    // [1.0.1] list_concat, list_repeat (a negative count gives []),
    // list_compare, list_repr; `print` writes a list's items with repr.
    let out = run_ok(
        "seq_ops",
        "a = [1, 2]\n\
         print a + [3], a * 2, 0 * a, a * -1, [] + a\n\
         print [1, 2] < [1, 3], [1, 2] < [1], [[1]] == [[1]], ['a'] > ['A']\n\
         print [['x', 'y' * 2], ['y']]\n\
         if a:\n    print 'non-empty'\n\
         if not a[2:]:\n    print 'empty'\n\
         print a and [9], [] or a\n\
         a\n",
    );
    assert_eq!(
        out,
        "[1, 2, 3] [1, 2, 1, 2] [] [] [1, 2]\n1 0 1 1\n[['x', 'yy'], ['y']]\nnon-empty\nempty\n[9] [1, 2]\n[1, 2]\n"
    );
}

#[test]
fn membership() {
    // [1.0.1] Python/ceval.c cmp_member: one byte at a time for strings.
    let out = run_ok(
        "seq_in",
        "print 'b' in 'abc', 'd' in 'abc', 'd' not in 'abc', 2 in [1, 2], [1] in [[1]]\n\
         print 1 < 2 in [2], 'a' in 'ab' in ['ab']\n",
    );
    assert_eq!(out, "1 0 1 1 1\n1 1\n");
    expect_error(
        "seq_in_err",
        "print 'ab' in 'abc'\n",
        1,
        "TypeError: string member test needs char left operand",
        "",
    );
}

#[test]
fn byte_strings() {
    // [1.0.1] strings hold bytes; Python/bltinmodule.c ord/chr;
    // [profile] D22: bytes 128-255 are kept and written as single bytes.
    let r = build_and_run(
        "seq_bytes",
        "s = chr(200) + '\\377'\nprint len(s), ord(s[0]), ord(s[1]), `s`\nprint s\nprint ord('A'), chr(97)\n",
        &pyxidize::bindings::BindingSet::new(),
    );
    assert_eq!(r.code, Some(0), "stderr: {}", r.stderr);
    let mut expected = b"2 200 255 '\\310\\377'\n".to_vec();
    expected.extend_from_slice(&[200, 255, b'\n']);
    expected.extend_from_slice(b"65 a\n");
    assert_eq!(r.raw, expected);
    expect_error(
        "seq_chr",
        "print chr(256)\n",
        1,
        "ValueError: chr() arg not in range(256)",
        "",
    );
    expect_error(
        "seq_ord",
        "print ord('ab')\n",
        1,
        "ValueError: ord() arg must have length 1",
        "",
    );
}

#[test]
fn backquotes_and_str() {
    // [1.0.1] backquotes give the repr; str() of a list is its repr.
    let out = run_ok(
        "seq_repr",
        "x = ['a', 'b']\nprint `x`, `-5`, `'q'`, str([2]) + '!'\n",
    );
    assert_eq!(out, "['a', 'b'] -5 'q' [2]!\n");
}
