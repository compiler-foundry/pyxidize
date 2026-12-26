//! The built-in modules: `string`, `math` and `sys` (0.5.0), with the
//! behaviour of Python 1.0.1's `Lib/string.py` (with the `strop` functions
//! that replace parts of it), `Modules/mathmodule.c` and
//! `Python/sysmodule.c`; and since 0.7.0 `os`, `posix`, `os.path`
//! (`posixpath`), `stat`, `time`, `getopt`, `glob` and `fnmatch`, which
//! live in [`crate::os`].
//!
//! Generated code calls [`call`] with the qualified name (`"string.atoi"`)
//! and reads constants with [`attr`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::value::{self, Value};
use crate::{ErrorKind, PyErr, PyResult};

/// `string.whitespace` as `strop` builds it from C's `isspace`.
const WHITESPACE: &str = "\t\n\x0b\x0c\r ";

thread_local! {
    /// Attributes a program set on a module that the module does not
    /// define (0.12.0), by module name, in the order they were set.
    static EXTRAS: RefCell<HashMap<String, Vec<(String, Value)>>> = RefCell::new(HashMap::new());
    static ARGV: RefCell<Option<Value>> = const { RefCell::new(None) };
    static PATH: RefCell<Option<Value>> = const { RefCell::new(None) };
    static SYS_MODULES: RefCell<Option<Value>> = const { RefCell::new(None) };
}

/// An attribute a program set on module `m` (0.12.0).
pub fn extra_get(m: &str, name: &str) -> Option<Value> {
    EXTRAS.with(|e| {
        e.borrow()
            .get(m)
            .and_then(|v| v.iter().find(|(n, _)| n == name).map(|(_, x)| x.clone()))
    })
}

/// Sets an attribute of module `m` that the module does not define.
pub fn extra_set(m: &str, name: &str, value: Value) {
    EXTRAS.with(|e| {
        let mut e = e.borrow_mut();
        let attrs = e.entry(m.to_string()).or_default();
        match attrs.iter_mut().find(|(n, _)| n == name) {
            Some(slot) => slot.1 = value,
            None => attrs.push((name.to_string(), value)),
        }
    })
}

/// Deletes such an attribute; false when there is none.
pub fn extra_del(m: &str, name: &str) -> bool {
    EXTRAS.with(|e| {
        let mut e = e.borrow_mut();
        let Some(attrs) = e.get_mut(m) else {
            return false;
        };
        let before = attrs.len();
        attrs.retain(|(n, _)| n != name);
        attrs.len() < before
    })
}

/// The names of the attributes a program set on module `m`.
pub fn extra_names(m: &str) -> Vec<String> {
    EXTRAS.with(|e| {
        e.borrow()
            .get(m)
            .map(|v| v.iter().map(|(n, _)| n.clone()).collect())
            .unwrap_or_default()
    })
}

/// A module constant. `script` is the program's file name, which is
/// `sys.argv[0]`, as in 1.0.1.
pub fn attr(name: &str, script: &str) -> Value {
    if let Some((m, a)) = name.rsplit_once('.')
        && let Some(v) = extra_get(m, a)
    {
        return v;
    }
    if let Some(v) = crate::cmods::attr(name).or_else(|| crate::unixmods::attr(name)) {
        return v;
    }
    #[cfg(feature = "dbm")]
    if let Some(v) = crate::dbm::attr(name) {
        return v;
    }
    let lower = "abcdefghijklmnopqrstuvwxyz";
    let upper = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    match name {
        "string.whitespace" => Value::str(WHITESPACE),
        "string.lowercase" => Value::str(lower),
        "string.uppercase" => Value::str(upper),
        "string.letters" => Value::from(format!("{lower}{upper}")),
        "string.digits" => Value::str("0123456789"),
        "string.hexdigits" => Value::str("0123456789abcdefABCDEF"),
        "string.octdigits" => Value::str("01234567"),
        "string.atoi_error" => Value::str(ATOI_ERROR),
        "string.atof_error" => Value::str(ATOF_ERROR),
        "string.atol_error" => Value::str("non-integer argument to string.atol"),
        // `strop` replaces `index`, and string.py then sets this.
        "string.index_error" => Value::str("ValueError"),
        "sys.exc_type" => crate::exc_info(0),
        "sys.exc_value" => crate::exc_info(1),
        "sys.exc_traceback" => crate::exc_info(2),
        "sys.last_type" => crate::exc_info(3),
        "sys.last_value" => crate::exc_info(4),
        "sys.last_traceback" => crate::exc_info(5),
        "math.pi" => Value::Float(std::f64::consts::PI),
        "math.e" => Value::Float(std::f64::consts::E),
        "sys.stdin" => crate::files::sys_file(0),
        "sys.stdout" => crate::files::sys_file(1),
        "sys.stderr" => crate::files::sys_file(2),
        // The module search path: `PYTHONPATH`'s directories, then the
        // current one. A compiled program loads no modules from it, but
        // programs read and change it.
        "sys.path" => PATH.with(|p| {
            p.borrow_mut()
                .get_or_insert_with(|| {
                    let mut items: Vec<Value> = std::env::var("PYTHONPATH")
                        .unwrap_or_default()
                        .split(':')
                        .filter(|s| !s.is_empty())
                        .map(Value::str)
                        .collect();
                    items.push(Value::str("."));
                    Value::list(items)
                })
                .clone()
        }),
        // [1.0.1] The modules imported so far, as module objects (0.14.0;
        // D45 retired): 1.0.1 starts with these three.
        "sys.modules" => SYS_MODULES.with(|m| {
            m.borrow_mut()
                .get_or_insert_with(|| {
                    let d = crate::value::Dict::new();
                    for n in ["__builtin__", "__main__", "sys"] {
                        d.set_str(n, Value::Module(std::rc::Rc::from(n)));
                    }
                    Value::Dict(d)
                })
                .clone()
        }),
        "sys.maxint" => Value::Int(i64::MAX),
        "sys.argv" => ARGV.with(|a| {
            a.borrow_mut()
                .get_or_insert_with(|| {
                    let mut items = vec![Value::str(script)];
                    items.extend(std::env::args().skip(1).map(Value::from));
                    Value::list(items)
                })
                .clone()
        }),
        other => crate::os::attr(&crate::os::canonical(other))
            .or_else(|| crate::regex::attr(other))
            .or_else(|| crate::binary::attr(other))
            .unwrap_or(Value::None),
    }
}

/// Assigns a module attribute: `sys.stdout = f` and the like (0.7.0),
/// and since 0.12.0 any other, which the module keeps from then on.
pub fn set_attr(name: &str, v: Value, line: u32) -> PyResult<()> {
    let i = match name {
        "sys.stdin" => 0,
        "sys.stdout" => 1,
        "sys.stderr" => 2,
        _ => {
            let (m, a) = name.rsplit_once('.').unwrap_or(("", name));
            extra_set(m, a, v);
            return Ok(());
        }
    };
    crate::files::set_sys_file(i, v, line)
}

const ATOI_ERROR: &str = "non-integer argument to string.atoi";
const ATOF_ERROR: &str = "non-float argument to string.atof";

fn bad(line: u32) -> PyErr {
    PyErr::new(
        ErrorKind::TypeError,
        "illegal argument type for built-in operation",
        line,
    )
}

fn text(v: &Value, line: u32) -> PyResult<Rc<str>> {
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(bad(line)),
    }
}

fn int(v: &Value, line: u32) -> PyResult<i64> {
    v.as_int().ok_or_else(|| bad(line))
}

fn float(v: &Value, line: u32) -> PyResult<f64> {
    match v {
        Value::Int(i) => Ok(*i as f64),
        Value::Float(f) => Ok(*f),
        Value::Long(l) => Ok(l.to_f64()),
        _ => Err(bad(line)),
    }
}

fn is_space(c: char) -> bool {
    WHITESPACE.contains(c)
}

fn value_error(m: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::ValueError, m, line)
}

/// A string exception, as `raise atoi_error, str` in string.py.
fn raise_str(name: &str, v: Value, line: u32) -> PyErr {
    value::raise(&Value::str(name), Some(v), line)
}

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// `strop.index` and `strop.rindex`.
fn find(s: &str, sub: &str, start: Option<i64>, last: bool, line: u32) -> PyResult<i64> {
    let s = chars(s);
    let sub = chars(sub);
    let (len, n) = (s.len() as i64, sub.len() as i64);
    let mut i = 0;
    if let Some(st) = start {
        i = if st < 0 { st + len } else { st };
        if i < 0 || i + n > len {
            return Err(value_error("start offset out of range", line));
        }
    }
    if n == 0 {
        return Ok(if last { len } else { i });
    }
    let matches = |j: i64| s[j as usize..(j + n) as usize] == sub[..];
    if last {
        let mut j = len - n;
        while j >= i {
            if matches(j) {
                return Ok(j);
            }
            j -= 1;
        }
    } else {
        let mut j = i;
        while j <= len - n {
            if matches(j) {
                return Ok(j);
            }
            j += 1;
        }
    }
    Err(value_error("substring not found", line))
}

/// string.py's `atoi`, `atol` and `atof`: an optional sign, leading zeros
/// dropped, then the digits read as a Python literal.
fn ato(s: &str, kind: char, line: u32) -> PyResult<Value> {
    let err_name = if kind == 'f' { ATOF_ERROR } else { ATOI_ERROR };
    let err = || raise_str(err_name, Value::str(s), line);
    let (sign, mut rest) = match s.chars().next() {
        Some(c @ ('+' | '-')) => (c, &s[1..]),
        _ => (' ', s),
    };
    if rest.is_empty() {
        return Err(err());
    }
    while rest.starts_with('0')
        && rest.len() > 1
        && (kind != 'f' || rest[1..].starts_with(|c: char| c.is_ascii_digit()))
    {
        rest = &rest[1..];
    }
    let is_float_text = kind == 'f' && rest.contains(['.', 'e', 'E']);
    if kind != 'f' || !is_float_text {
        if !rest.bytes().all(|b| b.is_ascii_digit()) {
            return Err(err());
        }
        let text = if sign == '-' {
            format!("-{rest}")
        } else {
            rest.to_string()
        };
        if kind == 'l' {
            return Ok(value::long_lit(&text));
        }
        return text
            .parse::<i64>()
            .map(Value::Int)
            .map_err(|_| PyErr::new(ErrorKind::OverflowError, "integer literal too large", line));
    }
    // A float: digits, an optional fraction, an optional exponent; 1.0.1's
    // `eval` refuses a leading dot.
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return Err(err());
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return Err(err());
        }
    }
    if i != b.len() {
        return Err(err());
    }
    let x: f64 = rest.parse().map_err(|_| err())?;
    Ok(Value::Float(if sign == '-' { -x } else { x }))
}

fn pad(n: i64) -> String {
    " ".repeat(n.max(0) as usize)
}

/// A math function's result, with 1.0.1's errors: `ValueError: math domain
/// error` (EDOM) and `OverflowError: math range error` (ERANGE).
fn math_result(x: f64, args_finite: bool, line: u32) -> PyResult<Value> {
    if args_finite && x.is_nan() {
        return Err(value_error("math domain error", line));
    }
    if args_finite && x.is_infinite() {
        return Err(PyErr::new(
            ErrorKind::OverflowError,
            "math range error",
            line,
        ));
    }
    Ok(Value::Float(x))
}

/// Calls the module function `name` (such as `"string.atoi"`).
pub fn call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::None);
    // [1.0.1] stropmodule.c: lower, upper, swapcase, strip and split take
    // one string (`getargs(args, "s#")`).
    let s0 = || match (name, args) {
        (
            "string.lower" | "string.upper" | "string.swapcase" | "string.strip"
            | "string.split",
            [Value::Str(s)],
        ) => Ok(s.clone()),
        ("string.lower" | "string.upper" | "string.swapcase" | "string.strip" | "string.split", _) => {
            Err(value::bad_format("s#", line))
        }
        _ => text(&arg(0), line),
    };
    match name {
        "string.lower" => Ok(Value::from(s0()?.to_ascii_lowercase())),
        "string.upper" => Ok(Value::from(s0()?.to_ascii_uppercase())),
        "string.swapcase" => Ok(Value::from(
            s0()?
                .chars()
                .map(|c| {
                    if c.is_ascii_lowercase() {
                        c.to_ascii_uppercase()
                    } else {
                        c.to_ascii_lowercase()
                    }
                })
                .collect::<String>(),
        )),
        "string.strip" => Ok(Value::str(s0()?.trim_matches(is_space))),
        "string.split" => Ok(Value::list(
            s0()?
                .split(is_space)
                .filter(|w| !w.is_empty())
                .map(Value::str)
                .collect(),
        )),
        "string.splitfields" => {
            let s = s0()?;
            let sep = text(&arg(1), line)?;
            if sep.is_empty() {
                return Err(value_error("empty separator", line));
            }
            Ok(Value::list(s.split(&*sep).map(Value::str).collect()))
        }
        "string.join" | "string.joinfields" => {
            let sep = if name == "string.join" {
                Rc::from(" ")
            } else {
                text(&arg(1), line)?
            };
            let words = match arg(0) {
                Value::List(l) => l.to_vec(),
                Value::Tuple(t) => t.to_vec(),
                _ => {
                    return Err(PyErr::new(
                        ErrorKind::TypeError,
                        "first argument must be list/tuple",
                        line,
                    ));
                }
            };
            let mut parts = Vec::new();
            for w in words {
                match w {
                    Value::Str(s) => parts.push(s.to_string()),
                    _ => {
                        return Err(PyErr::new(
                            ErrorKind::TypeError,
                            "first argument must be list/tuple of strings",
                            line,
                        ));
                    }
                }
            }
            Ok(Value::from(parts.join(&sep)))
        }
        "string.index" | "string.rindex" | "string.find" | "string.rfind" => {
            let s = s0()?;
            let sub = text(&arg(1), line)?;
            let start = match args.get(2) {
                Some(v) => Some(int(v, line)?),
                None => None,
            };
            let last = name.ends_with("rindex") || name.ends_with("rfind");
            match find(&s, &sub, start, last, line) {
                Ok(i) => Ok(Value::Int(i)),
                // find and rfind catch index_error, which is ValueError.
                Err(e) if name.ends_with("find") && e.is(ErrorKind::ValueError) => {
                    Ok(Value::Int(-1))
                }
                Err(e) => Err(e),
            }
        }
        "string.atoi" => ato(&s0()?, 'i', line),
        "string.atol" => ato(&s0()?, 'l', line),
        "string.atof" => ato(&s0()?, 'f', line),
        "string.ljust" | "string.rjust" | "string.center" => {
            let s = s0()?;
            let width = int(&arg(1), line)?;
            let n = width - crate::len(&s);
            if n <= 0 {
                return Ok(Value::Str(s));
            }
            Ok(Value::from(match name {
                "string.ljust" => format!("{s}{}", pad(n)),
                "string.rjust" => format!("{}{s}", pad(n)),
                _ => {
                    let mut half = n.div_euclid(2);
                    if n % 2 != 0 && width % 2 != 0 {
                        half += 1;
                    }
                    format!("{}{s}{}", pad(half), pad(n - half))
                }
            }))
        }
        "string.zfill" => {
            let s: String = match arg(0) {
                Value::Str(s) => s.to_string(),
                other => crate::Repr::repr(&other),
            };
            let width = int(&arg(1), line)?;
            let n = crate::len(&s);
            if n >= width {
                return Ok(Value::from(s));
            }
            let (sign, body) = match s.chars().next() {
                Some(c @ ('-' | '+')) => (c.to_string(), s[1..].to_string()),
                _ => (String::new(), s.clone()),
            };
            Ok(Value::from(format!(
                "{sign}{}{body}",
                "0".repeat((width - n) as usize)
            )))
        }
        "string.expandtabs" => {
            let s = s0()?;
            let tab = int(&arg(1), line)?;
            let mut res = String::new();
            let mut cur = String::new();
            for c in s.chars() {
                if c == '\t' {
                    let w = cur.chars().count() as i64;
                    cur.push_str(&pad(tab - w.rem_euclid(tab.max(1))));
                } else {
                    cur.push(c);
                }
                if c == '\n' {
                    res.push_str(&cur);
                    cur.clear();
                }
            }
            res.push_str(&cur);
            Ok(Value::from(res))
        }
        "math.frexp" => {
            let x = float(&arg(0), line)?;
            let (m, e) = frexp(x);
            Ok(Value::tuple(vec![Value::Float(m), Value::Int(e)]))
        }
        "math.modf" => {
            let x = float(&arg(0), line)?;
            Ok(Value::tuple(vec![
                Value::Float(x.fract()),
                Value::Float(x.trunc()),
            ]))
        }
        "math.ldexp" => {
            let x = float(&arg(0), line)?;
            let e = int(&arg(1), line)?;
            math_result(x * 2f64.powi(e as i32), x.is_finite(), line)
        }
        n if n.starts_with("math.") => {
            let x = float(&arg(0), line)?;
            let y = if args.len() > 1 {
                float(&arg(1), line)?
            } else {
                0.0
            };
            let r = match &n[5..] {
                "acos" => x.acos(),
                "asin" => x.asin(),
                "atan" => x.atan(),
                "atan2" => x.atan2(y),
                "ceil" => x.ceil(),
                "cos" => x.cos(),
                "cosh" => x.cosh(),
                "exp" => x.exp(),
                "fabs" => x.abs(),
                "floor" => x.floor(),
                "fmod" => x % y,
                "log" => {
                    if x <= 0.0 {
                        f64::NAN
                    } else {
                        x.ln()
                    }
                }
                "log10" => {
                    if x <= 0.0 {
                        f64::NAN
                    } else {
                        x.log10()
                    }
                }
                "pow" => x.powf(y),
                "sin" => x.sin(),
                "sinh" => x.sinh(),
                "sqrt" => x.sqrt(),
                "tan" => x.tan(),
                "tanh" => x.tanh(),
                _ => return Err(bad(line)),
            };
            math_result(r, x.is_finite() && y.is_finite(), line)
        }
        "sys.exit" => Err(value::raise(
            &Value::str("SystemExit"),
            args.first().cloned(),
            line,
        )),
        other if other.starts_with("regex.") || other.starts_with("regsub.") => {
            crate::regex::call(other, args, line)
        }
        other if other.starts_with("struct.") || other.starts_with("array.") => {
            crate::binary::call(other, args, line)
        }
        other
            if other.starts_with("strop.")
                || other.starts_with("marshal.")
                || other.starts_with("md5.")
                || other.starts_with("rotor.") =>
        {
            crate::cmods::call(other, args, line)
        }
        #[cfg(feature = "dbm")]
        other if other.starts_with("dbm.") => crate::dbm::call(other, args, line),
        #[cfg(feature = "mpz")]
        other if other.starts_with("mpz.") => crate::mpz::call(other, args, line),
        "select.select" => crate::unixmods::select(args, &mut |_, _| Err(value::bad_argument(line)), line),
        other
            if other.starts_with("pwd.")
                || other.starts_with("grp.")
                || other.starts_with("fcntl.")
                || other.starts_with("socket.") =>
        {
            crate::unixmods::call(other, args, line)
        }
        other => crate::os::call(&crate::os::canonical(other), args, line),
    }
}

/// C's `frexp`: `x = m * 2**e` with `0.5 <= |m| < 1`.
fn frexp(x: f64) -> (f64, i64) {
    if x == 0.0 || !x.is_finite() {
        return (x, 0);
    }
    let mut e = x.abs().log2().floor() as i64 + 1;
    let mut m = x / 2f64.powi(e as i32);
    // Correct for rounding in log2.
    if m.abs() >= 1.0 {
        m /= 2.0;
        e += 1;
    } else if m.abs() < 0.5 {
        m *= 2.0;
        e -= 1;
    }
    (m, e)
}

/// Modules the program imported (0.14.0): they appear in `sys.modules`.
pub fn note_imported(names: &[&str]) {
    if let Value::Dict(d) = attr("sys.modules", "") {
        for n in names {
            if d.get_str(n).is_none() {
                d.set_str(n, Value::Module(std::rc::Rc::from(*n)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: Value) -> String {
        crate::Repr::repr(&v)
    }

    #[test]
    fn string_module() {
        let c = |n: &str, a: Vec<Value>| call(n, &a, 1).map(s);
        assert_eq!(
            c("string.split", vec![Value::str("  a b\tc ")]).unwrap(),
            "['a', 'b', 'c']"
        );
        assert_eq!(
            c(
                "string.splitfields",
                vec![Value::str("a,,b"), Value::str(",")]
            )
            .unwrap(),
            "['a', '', 'b']"
        );
        assert_eq!(c("string.atoi", vec![Value::str("-007")]).unwrap(), "-7");
        assert_eq!(c("string.atof", vec![Value::str("2.5e1")]).unwrap(), "25.0");
        assert_eq!(c("string.atof", vec![Value::str("3")]).unwrap(), "3");
        assert_eq!(c("string.atol", vec![Value::str("12")]).unwrap(), "12L");
        assert_eq!(
            c("string.find", vec![Value::str("hello"), Value::str("l")]).unwrap(),
            "2"
        );
        assert_eq!(
            c("string.rfind", vec![Value::str("hello"), Value::str("l")]).unwrap(),
            "3"
        );
        assert_eq!(
            c("string.find", vec![Value::str("hello"), Value::str("z")]).unwrap(),
            "-1"
        );
        assert_eq!(
            c("string.center", vec![Value::str("ab"), Value::Int(7)]).unwrap(),
            "'   ab  '"
        );
        assert_eq!(
            c("string.zfill", vec![Value::Int(-3), Value::Int(4)]).unwrap(),
            "'-003'"
        );
        let e = call("string.atoi", &[Value::str("1x")], 1).unwrap_err();
        assert_eq!(&*e.name, "non-integer argument to string.atoi");
        assert_eq!(e.message(), "1x");
        let e = call("string.index", &[Value::str("ab"), Value::str("z")], 1).unwrap_err();
        assert!(e.is(ErrorKind::ValueError));
    }

    #[test]
    fn math_module() {
        assert_eq!(s(call("math.sqrt", &[Value::Int(16)], 1).unwrap()), "4.0");
        let e = call("math.sqrt", &[Value::Int(-1)], 1).unwrap_err();
        assert_eq!(e.message(), "math domain error");
        let e = call("math.exp", &[Value::Int(1000)], 1).unwrap_err();
        assert!(e.is(ErrorKind::OverflowError));
        assert_eq!(
            s(call("math.frexp", &[Value::Float(8.0)], 1).unwrap()),
            "(0.5, 4)"
        );
        assert_eq!(
            s(call("math.floor", &[Value::Float(-1.5)], 1).unwrap()),
            "-2.0"
        );
    }
}
