//! C `printf` number formatting (`%e`, `%f`, `%g`, `%d`, `%o`, `%x`), which
//! Python 1.0.1 uses for `repr()` of floats and for `%` formatting.
//!
//! [profile] D29: Rust's float formatting is correctly rounded, as glibc's
//! `printf` is, so the digits agree; the layout (exponent sign and at least
//! two exponent digits, trailing-zero removal for `%g`) is C's.

fn special(x: f64, upper: bool) -> Option<String> {
    let s = if x.is_nan() {
        if x.is_sign_negative() { "-nan" } else { "nan" }
    } else if x.is_infinite() {
        if x < 0.0 { "-inf" } else { "inf" }
    } else {
        return None;
    };
    Some(if upper {
        s.to_uppercase()
    } else {
        s.to_string()
    })
}

/// `%.{prec}e`.
pub fn format_e(x: f64, prec: usize, upper: bool, alt: bool) -> String {
    if let Some(s) = special(x, upper) {
        return s;
    }
    let s = format!("{x:.prec$e}");
    let (mant, exp) = s.split_once('e').expect("Rust writes an exponent");
    let exp: i32 = exp.parse().expect("exponent is a number");
    let mut out = mant.to_string();
    if alt && prec == 0 {
        out.push('.');
    }
    out.push(if upper { 'E' } else { 'e' });
    out.push(if exp < 0 { '-' } else { '+' });
    let digits = exp.unsigned_abs().to_string();
    if digits.len() < 2 {
        out.push('0');
    }
    out.push_str(&digits);
    out
}

/// `%.{prec}f`.
pub fn format_f(x: f64, prec: usize, alt: bool) -> String {
    if let Some(s) = special(x, false) {
        return s;
    }
    let mut s = format!("{x:.prec$}");
    if alt && prec == 0 {
        s.push('.');
    }
    s
}

/// `%.{prec}g`: `%e` or `%f`, whichever C picks, without trailing zeros
/// unless `alt` (`#`).
pub fn format_g(x: f64, prec: usize, upper: bool, alt: bool) -> String {
    if let Some(s) = special(x, upper) {
        return s;
    }
    let p = if prec == 0 { 1 } else { prec };
    let e = format!("{x:.prec$e}", prec = p - 1);
    let exp: i32 = e
        .split_once('e')
        .expect("Rust writes an exponent")
        .1
        .parse()
        .expect("exponent is a number");
    let mut s = if exp < -4 || exp >= p as i32 {
        format_e(x, p - 1, upper, alt)
    } else {
        format_f(x, (p as i32 - 1 - exp) as usize, alt)
    };
    if !alt {
        let (num, tail) = match s.find(['e', 'E']) {
            Some(i) => (s[..i].to_string(), s[i..].to_string()),
            None => (s.clone(), String::new()),
        };
        let num = if num.contains('.') {
            num.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            num
        };
        s = num + &tail;
    }
    s
}

/// `repr()` and `print` of a float (`Objects/floatobject.c`,
/// `float_buf_repr`): `%.12g`, with `.0` added when that looks like an
/// integer.
pub fn float_repr(x: f64) -> String {
    let mut s = format_g(x, 12, false, false);
    let digits = s.strip_prefix('-').unwrap_or(&s);
    if digits.bytes().all(|b| b.is_ascii_digit()) {
        s.push_str(".0");
    }
    s
}

/// `%d`, `%o`, `%x` and `%X` of a C long with a precision (the minimum
/// number of digits, 1 by default) and `#`.
pub fn format_int(x: i64, prec: usize, conv: char, alt: bool) -> String {
    let m = x.unsigned_abs();
    let mut digits = match conv {
        'o' => format!("{m:o}"),
        'x' => format!("{m:x}"),
        'X' => format!("{m:X}"),
        _ => m.to_string(),
    };
    if prec == 0 && x == 0 {
        digits.clear();
    }
    while digits.len() < prec {
        digits.insert(0, '0');
    }
    let prefix = match conv {
        'o' if alt && !digits.starts_with('0') => "0",
        'x' if alt && x != 0 => "0x",
        'X' if alt && x != 0 => "0X",
        _ => "",
    };
    let sign = if x < 0 { "-" } else { "" };
    format!("{sign}{prefix}{digits}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_c() {
        assert_eq!(float_repr(1.0), "1.0");
        assert_eq!(float_repr(0.1), "0.1");
        assert_eq!(float_repr(1.0 / 3.0), "0.333333333333");
        assert_eq!(float_repr(1e12), "1e+12");
        assert_eq!(float_repr(123456789012.0), "123456789012.0");
        assert_eq!(float_repr(-2.5e-5), "-2.5e-05");
        assert_eq!(float_repr(f64::INFINITY), "inf");
        assert_eq!(format_e(1234.5, 2, false, false), "1.23e+03");
        assert_eq!(format_e(0.0, 0, true, true), "0.E+00");
        assert_eq!(format_f(2.5, 0, false), "2");
        assert_eq!(format_f(1.23456, 2, false), "1.23");
        assert_eq!(format_g(100000.0, 6, false, false), "100000");
        assert_eq!(format_g(1000000.0, 6, false, false), "1e+06");
        assert_eq!(format_g(0.0001, 6, false, false), "0.0001");
        assert_eq!(format_g(0.00001, 6, false, false), "1e-05");
        assert_eq!(format_g(2.5, 6, false, true), "2.50000");
        assert_eq!(format_int(255, 1, 'x', true), "0xff");
        assert_eq!(format_int(-8, 4, 'o', false), "-0010");
        assert_eq!(format_int(0, 0, 'd', false), "");
    }
}
