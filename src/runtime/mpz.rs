//! `mpz` (`Modules/mpzmodule.c`, 0.15.0): 1.0.1's interface to GNU MP's
//! integers, over the `num-bigint` crate instead (D56). [profile] Where
//! 1.0.1 depends on the size of a C long (the `L` in a repr, the limit of
//! `int()`, a string's bytes in `mpz()`), the limb is 64 bits, as Pyxidize's
//! ints are.

use std::cmp::Ordering;
use std::rc::Rc;

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

use crate::files;
use crate::long::Long;
use crate::native::{Native, NativeObj};
use crate::value::{self as pv, Value};
use crate::{ErrorKind, PyErr, PyResult};

/// An mpz object.
pub struct MpzObj(pub BigInt);

fn mpz(x: BigInt) -> Value {
    Value::Native(Rc::new(MpzObj(x)))
}

fn value_error(m: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::ValueError, m, line)
}

fn zero_div(m: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::ZeroDivisionError, m, line)
}

fn of(v: &Value) -> Option<&BigInt> {
    crate::native::downcast::<MpzObj>(v).map(|m| &m.0)
}

fn from_long(l: &Long) -> BigInt {
    let digits = l.digits15();
    let mut x = BigInt::zero();
    for d in digits.iter().rev() {
        x = (x << 15) + BigInt::from(*d);
    }
    if l.is_negative() { -x } else { x }
}

fn to_long(x: &BigInt) -> Long {
    let mut digits = Vec::new();
    let mut m = x.abs();
    let mask = BigInt::from(0x7fff);
    while !m.is_zero() {
        digits.push((&m & &mask).to_u16().unwrap_or(0));
        m >>= 15;
    }
    Long::from_digits15(x.is_negative(), &digits)
}

/// [1.0.1] mpz_mpzcoerce: an mpz, int or long as an mpz.
fn coerce_arg(v: &Value, line: u32) -> PyResult<BigInt> {
    match v {
        Value::Int(i) => Ok(BigInt::from(*i)),
        Value::Long(l) => Ok(from_long(l)),
        _ => of(v)
            .cloned()
            .ok_or_else(|| PyErr::new(ErrorKind::TypeError, "number coercion (to mpzobject) failed", line)),
    }
}

/// [1.0.1] mpz_format: `mpz(...)`, `0x...` or `0...`, with `L` for a
/// number that does not fit in a (64-bit) C long.
fn format(x: &BigInt, base: u32, withname: bool) -> String {
    let mut s = String::new();
    if withname {
        s.push_str("mpz(");
    }
    let base = if x.is_zero() { 10 } else { base };
    if x.is_negative() {
        s.push('-');
    }
    match base {
        16 => s.push_str("0x"),
        8 => s.push('0'),
        _ => {}
    }
    s.push_str(&x.abs().to_str_radix(base));
    let limbs = x.magnitude().iter_u64_digits().count();
    let low = x.magnitude().iter_u64_digits().next().unwrap_or(0);
    if limbs > 1 || (low as i64) < 0 {
        s.push('L');
    }
    if withname {
        s.push(')');
    }
    s
}

/// The module's functions.
pub fn call(name: &str, args: &[Value], line: u32) -> PyResult<Value> {
    let one = |format: &str| -> PyResult<BigInt> {
        let [a] = args else { return Err(pv::bad_format(format, line)) };
        coerce_arg(a, line)
    };
    let many = |n: usize, format: &str| -> PyResult<Vec<BigInt>> {
        if args.len() != n {
            return Err(pv::bad_format(format, line));
        }
        args.iter().map(|a| coerce_arg(a, line)).collect()
    };
    match name {
        "mpz.mpz" => {
            let [a] = args else { return Err(pv::bad_format("O", line)) };
            Ok(match a {
                Value::Int(i) => mpz(BigInt::from(*i)),
                Value::Long(l) => mpz(from_long(l)),
                // [1.0.1] the bytes are C chars, sign-extended to an
                // unsigned long before they are or-ed in.
                Value::Str(s) => {
                    let mut x = BigInt::zero();
                    for (i, &b) in files::to_bytes(s).iter().enumerate() {
                        let d = b as i8 as i64 as u64;
                        x |= BigInt::from(d) << (8 * i);
                    }
                    mpz(x)
                }
                _ if of(a).is_some() => a.clone(),
                _ => {
                    return Err(PyErr::new(
                        ErrorKind::TypeError,
                        "mpz.mpz() expects integer, long, string or mpz object argument",
                        line,
                    ));
                }
            })
        }
        "mpz.powm" => {
            let v = many(3, "(OOO)")?;
            let (b, e, m) = (&v[0], &v[1], &v[2]);
            if m.is_zero() {
                return Err(zero_div("mpz.powm by zero", line));
            }
            if e.is_zero() {
                return Ok(mpz(BigInt::one()));
            }
            let mm = m.abs();
            let r = b.mod_floor(&mm).modpow(&e.abs(), &mm);
            if e.is_negative() {
                return Ok(mpz(divm(&BigInt::one(), &r, m)));
            }
            Ok(mpz(r))
        }
        "mpz.gcd" => {
            let v = many(2, "(OO)")?;
            Ok(mpz(v[0].gcd(&v[1])))
        }
        "mpz.gcdext" => {
            let v = many(2, "(OO)")?;
            let (g, s, t) = gcdext(&v[0], &v[1]);
            Ok(Value::tuple(vec![mpz(g), mpz(s), mpz(t)]))
        }
        "mpz.sqrt" => {
            let x = one("O")?;
            if x.is_negative() {
                return Err(value_error("mpz.sqrt of negative number", line));
            }
            Ok(mpz(x.sqrt()))
        }
        "mpz.sqrtrem" => {
            let x = one("O")?;
            if x.is_negative() {
                return Err(value_error("mpz.sqrtrem of negative number", line));
            }
            let r = x.sqrt();
            let rem = &x - &r * &r;
            Ok(Value::tuple(vec![mpz(r), mpz(rem)]))
        }
        "mpz.divm" => {
            let v = many(3, "(OOO)")?;
            let z = divm(&v[0], &v[1], &v[2]);
            if z.is_zero() {
                return Err(value_error("gcd(den, mod) != 1 or num == 0", line));
            }
            Ok(mpz(z))
        }
        _ => Err(PyErr::new(ErrorKind::AttributeError, name, line)),
    }
}

/// [1.0.1] mpz_divm: `num / den` modulo `mod`, by the extended Euclidean
/// algorithm with truncating division; 0 when the gcd is not 1.
fn divm(num: &BigInt, den: &BigInt, m: &BigInt) -> BigInt {
    let (mut s0, mut s1) = (num.clone(), BigInt::zero());
    let (mut d0, mut d1) = (den.clone(), m.clone());
    while !d1.is_zero() {
        let (q, r) = d0.div_rem(&d1);
        d0 = std::mem::replace(&mut d1, r);
        let x = &s0 - &s1 * &q;
        s0 = std::mem::replace(&mut s1, x);
    }
    if d0 != BigInt::one() {
        return BigInt::zero();
    }
    if m.is_zero() {
        return s0;
    }
    s0.mod_floor(m)
}

/// GNU MP's mpz_gcdext: `g = s*a + t*b` with the smallest cofactors, `g`
/// not negative.
fn gcdext(a: &BigInt, b: &BigInt) -> (BigInt, BigInt, BigInt) {
    if b.is_zero() {
        return (a.abs(), a.signum(), BigInt::zero());
    }
    if a.is_zero() {
        return (b.abs(), BigInt::zero(), b.signum());
    }
    let (mut r0, mut r1) = (a.abs(), b.abs());
    let (mut s0, mut s1) = (BigInt::one(), BigInt::zero());
    let (mut t0, mut t1) = (BigInt::zero(), BigInt::one());
    while !r1.is_zero() {
        let (q, r) = r0.div_rem(&r1);
        r0 = std::mem::replace(&mut r1, r);
        let s = &s0 - &q * &s1;
        s0 = std::mem::replace(&mut s1, s);
        let t = &t0 - &q * &t1;
        t0 = std::mem::replace(&mut t1, t);
    }
    if a.is_negative() {
        s0 = -s0;
    }
    if b.is_negative() {
        t0 = -t0;
    }
    (r0, s0, t0)
}

impl NativeObj for MpzObj {
    fn type_name(&self) -> &'static str {
        "mpz"
    }
    fn is_number(&self) -> bool {
        true
    }
    fn methods(&self) -> &'static [&'static str] {
        &["binary"]
    }
    fn call_method(&self, _me: &Native, _name: &str, args: &[Value], line: u32) -> PyResult<Value> {
        // [1.0.1] mpz_binary: the magnitude's bytes, least significant
        // first, without trailing zero bytes.
        if !args.is_empty() {
            return Err(PyErr::new(ErrorKind::TypeError, "no arguments needed", line));
        }
        if self.0.is_negative() {
            return Err(value_error("mpz.binary() arg must be >= 0", line));
        }
        let (_, bytes) = self.0.to_bytes_le();
        let bytes = if self.0.is_zero() { Vec::new() } else { bytes };
        Ok(files::from_bytes(&bytes))
    }
    fn repr(&self) -> Option<String> {
        Some(format(&self.0, 10, true))
    }
    fn coerce(&self, me: &Value, other: &Value, line: u32) -> Option<PyResult<(Value, Value)>> {
        // [1.0.1] mpz_coerce: the other number becomes an mpz, except a
        // float, which makes this one a float.
        Some(match other {
            Value::Float(_) => self.unary("float", line).unwrap().map(|f| (f, other.clone())),
            Value::Int(_) | Value::Long(_) => coerce_arg(other, line).map(|x| (me.clone(), mpz(x))),
            _ if of(other).is_some() => Ok((me.clone(), other.clone())),
            _ => return None,
        })
    }
    fn binary(&self, op: &str, other: &Value, line: u32) -> Option<PyResult<Value>> {
        let a = &self.0;
        let b = of(other)?;
        Some((|| -> PyResult<Value> {
            Ok(match op {
                "+" => mpz(a + b),
                "-" => mpz(a - b),
                "*" => mpz(a * b),
                "/" => {
                    if b.is_zero() {
                        return Err(zero_div("mpz./ by zero", line));
                    }
                    mpz(a.div_floor(b))
                }
                "%" => {
                    if b.is_zero() {
                        return Err(zero_div("mpz.% by zero", line));
                    }
                    mpz(a.mod_floor(b))
                }
                "divmod" => {
                    if b.is_zero() {
                        return Err(zero_div("mpz.divmod by zero", line));
                    }
                    let (q, r) = a.div_mod_floor(b);
                    Value::tuple(vec![mpz(q), mpz(r)])
                }
                "pow" => {
                    if b.is_zero() {
                        return Ok(mpz(BigInt::one()));
                    }
                    if b.is_negative() {
                        return Err(value_error("mpz.pow to negative exponent", line));
                    }
                    if a.is_zero() || a.is_one() {
                        return Ok(mpz(a.clone()));
                    }
                    if *a == BigInt::from(-1) {
                        return Ok(mpz(if b.is_even() { BigInt::one() } else { a.clone() }));
                    }
                    if *b >= BigInt::from(0x10000) {
                        return Err(value_error("mpz.pow outrageous exponent", line));
                    }
                    mpz(num_traits::pow(a.clone(), b.to_usize().unwrap_or(0)))
                }
                "<<" => {
                    if b.is_negative() {
                        return Err(value_error("mpz.<< negative shift count", line));
                    }
                    if *b >= BigInt::from(0x10000) {
                        return Err(value_error("mpz.<< outrageous shift count", line));
                    }
                    mpz(a << b.to_usize().unwrap_or(0))
                }
                ">>" => {
                    if b.is_negative() {
                        return Err(value_error("mpz.>> negative shift count", line));
                    }
                    let Some(n) = b.to_u64() else {
                        return Err(PyErr::new(ErrorKind::MemoryError, "", line));
                    };
                    // [profile] rounds toward minus infinity, as the
                    // oracle built with GMP 6 does (GMP 1's mpz_div_2exp
                    // truncated toward zero).
                    mpz(a >> n)
                }
                "&" => mpz(a & b),
                "|" => mpz(a | b),
                "^" => mpz(a ^ b),
                _ => return Err(pv::bad_argument(line)),
            })
        })())
    }
    fn unary(&self, op: &str, line: u32) -> Option<PyResult<Value>> {
        let x = &self.0;
        Some(Ok(match op {
            "neg" => mpz(-x),
            "pos" => mpz(x.clone()),
            "abs" => mpz(x.abs()),
            "invert" => mpz(!x),
            "int" => match x.to_i64() {
                Some(i) if i != i64::MIN => Value::Int(i),
                _ => return Some(Err(value_error("mpz.int() arg too long to convert", line))),
            },
            "long" => Value::long(to_long(x)),
            "float" => Value::Float(x.to_f64().unwrap_or(f64::INFINITY)),
            "hex" => Value::from(format(x, 16, true)),
            "oct" => Value::from(format(x, 8, true)),
            _ => return None,
        }))
    }
    fn nonzero(&self) -> Option<bool> {
        Some(!self.0.is_zero())
    }
    fn compare(&self, other: &Value) -> Option<Ordering> {
        of(other).map(|b| self.0.cmp(b))
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr_and_conversions() {
        let x = BigInt::parse_bytes(b"-123456789012345678901234567890", 10).unwrap();
        assert_eq!(format(&x, 10, true), "mpz(-123456789012345678901234567890L)");
        assert_eq!(format(&BigInt::from(255), 16, true), "mpz(0xff)");
        assert_eq!(from_long(&to_long(&x)), x);
        assert_eq!(divm(&BigInt::from(1), &BigInt::from(3), &BigInt::from(7)), BigInt::from(5));
        assert_eq!(gcdext(&BigInt::from(240), &BigInt::from(46)).0, BigInt::from(2));
    }

}
