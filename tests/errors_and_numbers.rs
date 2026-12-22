//! End to end for 0.4.0: exceptions, floats, long integers and `%`
//! formatting, all in dynamic mode (decision D27).
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of pyxidize (docs/src/language/profile.md).

mod common;
use common::*;

fn run_err(name: &str, src: &str) -> Run {
    build_and_run(name, src, &pyxidize::bindings::BindingSet::new())
}

#[test]
fn except_clauses_catch_by_name_and_bind_the_value() {
    // [1.0.1] ceval.c: handlers are tried in order; `except E, v` binds the
    // value; a tuple of names catches any of them; a bare `except` catches
    // everything. Built-in errors carry their message as the value.
    let out = run_ok(
        "exc_basic",
        "error = 'myerror'\n\
         def risky(n):\n    if n == 0:\n        raise error, 'n was zero'\n    if n == 1:\n        raise ValueError\n    if n == 2:\n        return 10 / 0\n    return n * 2\n\
         for i in range(4):\n    try:\n        print 'ok', risky(i)\n    except error, v:\n        print 'caught', v\n    except (ValueError, TypeError):\n        print 'value or type'\n    except ZeroDivisionError, msg:\n        print 'zero:', msg\n\
         try:\n    raise 'bare'\nexcept:\n    print 'bare except'\n\
         try:\n    {}['k']\nexcept KeyError, key:\n    print 'missing', key\n",
    );
    assert_eq!(
        out,
        "ok caught n was zero\nok value or type\nok zero: integer division or modulo\nok 6\nbare except\nmissing k\n"
    );
}

#[test]
fn finally_and_control_flow() {
    // [1.0.1] `finally` runs on every way out of the body: normal end,
    // `break`, `continue`, `return` and an exception, which it re-raises.
    let out = run_ok(
        "exc_finally",
        "def loop():\n    total = 0\n    for i in range(10):\n        try:\n            if i == 3:\n                continue\n            if i == 6:\n                break\n            total = total + i\n        finally:\n            print i,\n    print\n    return total\nprint loop()\n\
         def ret():\n    try:\n        return 'from try'\n    finally:\n        print 'cleanup'\nprint ret()\n\
         try:\n    try:\n        x = [1, 2][5]\n    finally:\n        print 'inner finally'\nexcept IndexError, m:\n    print 'outer caught', m\n\
         def deep(n):\n    if n == 0:\n        raise 'deep', n\n    return deep(n - 1)\ntry:\n    deep(3)\nexcept 'deep', v:\n    print 'deep', v\n",
    );
    assert_eq!(
        out,
        "0 1 2 3 4 5 6\n12\ncleanup\nfrom try\ninner finally\nouter caught list index out of range\ndeep 0\n"
    );
}

#[test]
fn uncaught_exceptions_and_system_exit() {
    // [1.0.1] pythonrun.c print_error: "name: value", or the name alone
    // when there is no value; SystemExit exits quietly with its value.
    let r = run_err("exc_uncaught", "print 'a'\nraise 'MyError', 'went wrong'\n");
    assert_eq!(r.code, Some(1));
    assert_eq!(r.stdout, "a\n");
    assert!(
        r.stderr.ends_with("line 2\nMyError: went wrong\n"),
        "{}",
        r.stderr
    );
    let r = run_err("exc_name_only", "raise 'Plain'\n");
    assert!(r.stderr.ends_with("line 1\nPlain\n"), "{}", r.stderr);
    let r = run_err(
        "exc_exit",
        "print 'bye'\nraise SystemExit, 3\nprint 'not here'\n",
    );
    assert_eq!(
        (r.code, r.stdout.as_str(), r.stderr.as_str()),
        (Some(3), "bye\n", "")
    );
    let r = run_err("exc_not_string", "raise 42\n");
    assert!(
        r.stderr
            .ends_with("TypeError: exceptions must be strings\n"),
        "{}",
        r.stderr
    );
}

#[test]
fn floats() {
    // [1.0.1] floatobject.c: repr is %.12g with ".0" when it looks like an
    // integer; ints and floats mix by coercion; float % keeps the sign of
    // the divisor.
    let out = run_ok(
        "num_floats",
        "x = 7\nprint x / 2.0, x / 2, 1.0, 0.1, 1e12, 123456789012.0, 2.5e-5, 1/3.0, 2.\n\
         print -7.5 % 2, 7.5 % -2, 1 == 1.0, 2 < 2.5, -0.5 < 0\n\
         print int(3.9), int(-3.9), float(3), round(2.5), round(-2.5), round(3.14159, 2)\n\
         print divmod(7.5, 2), pow(2.0, 0.5), abs(-1.5)\n",
    );
    assert_eq!(
        out,
        "3.5 3 1.0 0.1 1e+12 123456789012.0 2.5e-05 0.333333333333 2.0\n\
         0.5 -0.5 1 1 1\n3 -3 3.0 3.0 -3.0 3.14\n(3.0, 1.5) 1.41421356237 1.5\n"
    );
    let r = run_err("num_float_div", "x = 1.0\nprint x / 0\n");
    assert!(
        r.stderr.ends_with("ZeroDivisionError: float division\n"),
        "{}",
        r.stderr
    );
}

#[test]
fn long_integers() {
    // [1.0.1] longobject.c: no size limit, repr with "L", floor division;
    // ints do not turn into longs by themselves (OverflowError).
    let out = run_ok(
        "num_longs",
        "print 10L, 2L * 3, 10L / 3, -10L / 3, -10L % 3, 2L * 1.5\n\
         print pow(2L, 100), long(2.5), int(10L), 1L == 1\n\
         print hex(255), hex(-1), oct(8), oct(0), hex(255L), oct(8L), 0x1fL\n\
         d = {1: 'one'}\nprint d[1.0], d[1L]\n",
    );
    assert_eq!(
        out,
        "10L 6L 3L -4L 2L 3.0\n1267650600228229401496703205376L 2L 10 1\n\
         0xff -0x1 010 0 0xffL 010L 31L\none one\n"
    );
    let r = run_err("num_int_ovf", "x = 9223372036854775807\nprint x + 1\n");
    assert!(
        r.stderr.ends_with("OverflowError: integer addition\n"),
        "{}",
        r.stderr
    );
    let r = run_err("num_long_conv", "x = 2L\nprint int(pow(x, 70L))\n");
    assert!(
        r.stderr
            .ends_with("ValueError: long int too long to convert\n"),
        "{}",
        r.stderr
    );
}

#[test]
fn string_formatting() {
    // [1.0.1] stringobject.c formatstring.
    let out = run_ok(
        "num_format",
        "print 'hello %s, %d years, %.2f%% done' % ('ann', 31, 99.5)\n\
         print '%5d|%-5d|%05d|%+d|% d|' % (42, 42, 42, 42, 42)\n\
         print '%x %X %#x %o %#o' % (255, 255, 255, 8, 8)\n\
         print '%e %E %g %G %10.3f|' % (12345.678, 0.000123, 1e-5, 1e20, 3.14159)\n\
         print '%c%c' % ('a', 66), '%.3s' % 'abcdef', '%s' % 'one', '%*d' % (4, 7)\n",
    );
    assert_eq!(
        out,
        "hello ann, 31 years, 99.50% done\n   42|42   |00042|+42| 42|\nff FF 0xff 10 010\n\
         1.234568e+04 1.230000E-04 1e-05 1E+20      3.142|\naB abc one    7\n"
    );
    for (name, src, msg) in [
        (
            "fmt_few",
            "print '%d %d' % (1,)\n",
            "TypeError: not enough arguments for format string",
        ),
        (
            "fmt_many",
            "print '%d' % (1, 2)\n",
            "TypeError: not all arguments converted",
        ),
        ("fmt_s", "print '%s' % 1\n", "TypeError: %s wants string"),
        (
            "fmt_d",
            "print '%d' % 'x'\n",
            "TypeError: int argument required",
        ),
        (
            "fmt_bad",
            "print '%y' % 1\n",
            "ValueError: unsupported format character",
        ),
    ] {
        let r = run_err(name, src);
        assert!(
            r.stderr.ends_with(&format!("{msg}\n")),
            "{name}: {}",
            r.stderr
        );
    }
}

#[test]
fn typed_mode_names_the_dynamic_features() {
    for src in [
        "x = 1.5\n",
        "x = 10L\n",
        "print '%d' % 3\n",
        "raise 'e'\n",
        "try:\n    pass\nexcept:\n    pass\n",
        "print int(3)\n",
    ] {
        assert!(codes(src).contains(&"E410"), "{src}");
        assert_eq!(
            check_auto(src).unwrap().mode,
            pyxidize::semantics::Mode::Dynamic,
            "{src}"
        );
    }
}
