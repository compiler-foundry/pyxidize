//! End to end: source → Rust → Cargo build → run, checking the output.
//!
//! Each expectation is marked with where it comes from:
//! - [1.0.1] behaviour read from the Python 1.0.1 sources or manual;
//! - [profile] a choice of the 0.1.0 profile (documented in
//!   docs/src/language/profile.md).

mod common;
use common::*;

#[test]
fn floor_division_and_remainder() {
    // [1.0.1] Objects/intobject.c i_divmod: floor division, remainder
    // takes the sign of the divisor.
    let out = run_ok(
        "divmod",
        "print 7 / 2, 7 % 2\nprint -7 / 2, -7 % 2\nprint 7 / -2, 7 % -2\nprint -7 / -2, -7 % -2\nprint 0 / 5, 0 % -5\n",
    );
    assert_eq!(out, "3 1\n-4 1\n-4 -1\n3 -1\n0 0\n");
}

#[test]
fn integer_limits() {
    // [profile] 64-bit integers; i64::MIN % -1 is 0 (mathematically exact).
    let out = run_ok(
        "limits",
        "m = -9223372036854775807 - 1\nprint m, m % -1, 9223372036854775807\n",
    );
    assert_eq!(out, "-9223372036854775808 0 9223372036854775807\n");
}

fn expect_error(name: &str, src: &str, line: u32, last: &str, stdout: &str) {
    let r = build_and_run(name, src, &pyxidize::bindings::BindingSet::new());
    assert_eq!(r.code, Some(1), "stderr: {}", r.stderr);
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
fn overflow_raises_overflow_error() {
    // [1.0.1] messages from Objects/intobject.c; [profile] the 64-bit limit.
    expect_error(
        "ovf_add",
        "print 1\nprint 9223372036854775807 + 1\n",
        2,
        "OverflowError: integer addition",
        "1\n",
    );
    expect_error(
        "ovf_mul",
        "x = 3037000500\nprint x * x\n",
        2,
        "OverflowError: integer multiplication",
        "",
    );
    expect_error(
        "ovf_neg",
        "m = -9223372036854775807 - 1\nprint -m\n",
        2,
        "OverflowError: integer negation",
        "",
    );
    expect_error(
        "ovf_abs",
        "m = -9223372036854775807 - 1\nprint abs(m)\n",
        2,
        "OverflowError: integer negation",
        "",
    );
    // [profile] 1.0.1 left MIN / -1 undefined (C); we raise.
    expect_error(
        "ovf_div",
        "m = -9223372036854775807 - 1\nprint m / -1\n",
        2,
        "OverflowError: integer division",
        "",
    );
}

#[test]
fn division_by_zero() {
    // [1.0.1] ZeroDivisionError "integer division or modulo"; a pending
    // soft space is ended before the traceback (flushline).
    expect_error(
        "zdiv",
        "print 'a',\nprint 1 % 0\n",
        2,
        "ZeroDivisionError: integer division or modulo",
        "a\n",
    );
}

#[test]
fn unassigned_global_is_a_name_error() {
    // [1.0.1] reading a global before it is assigned raises NameError.
    expect_error(
        "nameerr",
        "def f():\n    return g\nprint f()\ng = 1\n",
        2,
        "NameError: g",
        "",
    );
}

#[test]
fn print_soft_space_rules() {
    // [1.0.1] Python/ceval.c PRINT_ITEM / PRINT_NEWLINE / flushline.
    let out = run_ok(
        "softspace",
        "print 'a',\nprint 'b'\nprint 'x\\n',\nprint 'y'\nprint 'p ',\nprint 'q'\nprint\nprint 1, 'two', 3\nprint 'end',\n",
    );
    assert_eq!(out, "a b\nx\ny\np  q\n\n1 two 3\nend\n");
}

#[test]
fn expression_statements_print_their_value() {
    // [1.0.1] PRINT_EXPR: non-None values are printed with their string
    // conversion; procedure results (None) are not.
    let out = run_ok(
        "exprstmt",
        "def p():\n    pass\n1 + 2\n'it\\'s'\n'a\"b\\'c'\n'tab\\there'\np()\nprint 'x',\n7\n",
    );
    assert_eq!(out, "3\n\"it's\"\n'a\"b\\'c'\n'tab\\011here'\nx\n7\n");
}

#[test]
fn comparisons_chain_and_short_circuit() {
    // [1.0.1] Doc/ref5.tex: each operand evaluated at most once, left to
    // right; evaluation stops at the first false comparison.
    let out = run_ok(
        "chain",
        "def t(n):\n    print 'eval', n\n    return n\nprint t(1) < t(2) < t(0) < t(5)\nprint t(1) < t(2) <= t(2)\n",
    );
    assert_eq!(
        out,
        "eval 1\neval 2\neval 0\n0\neval 1\neval 2\neval 2\n1\n"
    );
}

#[test]
fn and_or_return_an_operand() {
    // [1.0.1] Doc/ref5.tex: `and`/`or` return the last evaluated operand;
    // `not` gives 1 or 0.
    let out = run_ok(
        "boolops",
        "def t(n):\n    print 'eval', n\n    return n\nprint t(0) and t(1)\nprint t(2) or t(3)\nprint '' or 'default'\nprint not 'x', not ''\n",
    );
    assert_eq!(out, "eval 0\n0\neval 2\n2\ndefault\n0 1\n");
}

#[test]
fn truth_values_are_ints() {
    // [1.0.1] comparisons yield 1 or 0; there is no Boolean type.
    let out = run_ok(
        "truth",
        "x = 3 > 2\nprint x, x + 1, 2 == 3\nif 'a': print 'nonempty'\nif not 0: print 'zero is false'\n",
    );
    assert_eq!(out, "1 2 0\nnonempty\nzero is false\n");
}

#[test]
fn branches_and_loops() {
    let out = run_ok(
        "loops",
        "\
def classify(n):
    if n < 0:
        return 'neg'
    elif n == 0:
        return 'zero'
    else:
        return 'pos'

i = -1
while i <= 1:
    print classify(i),
    i = i + 1
print

i = 0
while i < 10:
    i = i + 1
    if i % 2 == 0:
        continue
    if i > 7:
        break
    print i,
print

def find(n, target):
    i = 0
    while i < n:
        if i == target:
            break
        i = i + 1
    else:
        return -1
    return i

print find(5, 3), find(5, 9)
",
    );
    assert_eq!(out, "neg zero pos\n1 3 5 7\n3 -1\n");
}

#[test]
fn recursion_and_functions() {
    let out = run_ok(
        "recursion",
        "def fact(n):\n    if n <= 1:\n        return 1\n    return n * fact(n - 1)\nprint fact(20)\ndef ack(m, n):\n    if m == 0:\n        return n + 1\n    if n == 0:\n        return ack(m - 1, 1)\n    return ack(m - 1, ack(m, n - 1))\nprint ack(2, 3)\n",
    );
    assert_eq!(out, "2432902008176640000\n9\n");
}

#[test]
fn strings() {
    // [1.0.1] negative repetition counts give the empty string.
    let out = run_ok(
        "strs",
        "s = 'ab'\nprint s * 3, 2 * s, len(s * 0), len(s * -1)\nprint s + 'c' == 'abc', 'b' > 'abc'\nprint str(-12) + str('x')\n",
    );
    assert_eq!(out, "ababab abab 0 0\n1 1\n-12x\n");
}

#[test]
fn globals_and_multiple_assignment() {
    let out = run_ok(
        "globs",
        "total = 0\nname = 'n'\ndef add(k):\n    global total\n    total = total + k\ndef label():\n    return name + ':'\nadd(2)\nadd(3)\na = b = 4\nprint label(), total, a + b\n",
    );
    assert_eq!(out, "n: 5 8\n");
}

#[test]
fn rust_keywords_as_python_names() {
    let out = run_ok(
        "keywords",
        "def match(type, fn):\n    loop = type + fn\n    return loop\nimpl = match(1, 2)\nprint impl\n",
    );
    assert_eq!(out, "3\n");
}

#[test]
fn external_binding() {
    let r = build_and_run(
        "binding",
        "print gcd(1071, 462), gcd(-4, 6)\n",
        &fixture_bindings(),
    );
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(r.stdout, "21 2\n");
}

#[test]
fn accepted_examples_match_expected_output() {
    let dir = repo_root().join("examples/accepted");
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("py") {
            continue;
        }
        let stem = path.file_stem().unwrap().to_str().unwrap().to_string();
        let src = std::fs::read_to_string(&path).unwrap();
        let expected = std::fs::read_to_string(path.with_extension("expected"))
            .unwrap_or_else(|_| panic!("missing {stem}.expected"));
        let bindings = if src.contains("gcd(") {
            fixture_bindings()
        } else {
            pyxidize::bindings::BindingSet::new()
        };
        let r = build_and_run(
            &format!("example-{stem}").replace('_', "-"),
            &src,
            &bindings,
        );
        assert_eq!(r.code, Some(0), "{stem}: {}", r.stderr);
        assert_eq!(r.stdout, expected, "{stem}");
        count += 1;
    }
    assert!(count >= 5);
}

#[test]
fn rejected_examples_are_rejected() {
    let dir = repo_root().join("examples/rejected");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("py") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        assert!(
            check_auto(&src).is_err(),
            "{} should be rejected",
            path.display()
        );
    }
}

#[test]
fn typed_examples_need_dynamic_mode() {
    // Rejected in typed mode, compiled dynamically in auto mode (D27).
    let dir = repo_root().join("examples/typed");
    let mut count = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("py") {
            continue;
        }
        let src = std::fs::read_to_string(&path).unwrap();
        assert!(
            check(&src).is_err(),
            "{} should fail in typed mode",
            path.display()
        );
        let m = check_auto(&src)
            .unwrap_or_else(|d| panic!("{} should compile in auto mode:\n{d}", path.display()));
        assert_eq!(m.mode, pyxidize::semantics::Mode::Dynamic);
        count += 1;
    }
    assert!(count >= 5);
}

#[test]
fn return_none_and_procedures() {
    let out = run_ok(
        "procs",
        "def warn(n):\n    if n > 1:\n        print 'big'\n        return None\n    print 'small'\n    return\nwarn(5)\nwarn(0)\n",
    );
    assert_eq!(out, "big\nsmall\n");
}
