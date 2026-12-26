//! Arbitrary-precision integers: Python 1.0.1's long integers (`10L`,
//! `Objects/longobject.c`), written out here so that generated programs
//! keep depending on nothing but this runtime.
//!
//! A [`Long`] is a sign and a magnitude in base 2^32, least significant
//! limb first, with no high zero limbs; zero has no limbs and is never
//! negative. The algorithms are the schoolbook ones: programs of the 1.0.1
//! era use long integers for exact arithmetic on a few hundred digits, not
//! for cryptography.

use std::cmp::Ordering;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Long {
    neg: bool,
    mag: Vec<u32>,
}

fn trim(mag: &mut Vec<u32>) {
    while mag.last() == Some(&0) {
        mag.pop();
    }
}

fn cmp_mag(a: &[u32], b: &[u32]) -> Ordering {
    if a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    for (x, y) in a.iter().rev().zip(b.iter().rev()) {
        match x.cmp(y) {
            Ordering::Equal => continue,
            other => return other,
        }
    }
    Ordering::Equal
}

fn add_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut out = Vec::with_capacity(long.len() + 1);
    let mut carry = 0u64;
    for (i, &x) in long.iter().enumerate() {
        let sum = x as u64 + *short.get(i).unwrap_or(&0) as u64 + carry;
        out.push(sum as u32);
        carry = sum >> 32;
    }
    if carry != 0 {
        out.push(carry as u32);
    }
    out
}

/// `a - b` for `a >= b`.
fn sub_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for (i, &x) in a.iter().enumerate() {
        let mut d = x as i64 - *b.get(i).unwrap_or(&0) as i64 - borrow;
        if d < 0 {
            d += 1 << 32;
            borrow = 1;
        } else {
            borrow = 0;
        }
        out.push(d as u32);
    }
    trim(&mut out);
    out
}

fn mul_mag(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let t = out[i + j] as u64 + x as u64 * y as u64 + carry;
            out[i + j] = t as u32;
            carry = t >> 32;
        }
        let mut k = i + b.len();
        while carry != 0 {
            let t = out[k] as u64 + carry;
            out[k] = t as u32;
            carry = t >> 32;
            k += 1;
        }
    }
    trim(&mut out);
    out
}

/// Divides by a single limb; returns the quotient and the remainder.
fn divmod_small(a: &[u32], d: u32) -> (Vec<u32>, u32) {
    let mut out = vec![0u32; a.len()];
    let mut rem = 0u64;
    for i in (0..a.len()).rev() {
        let cur = (rem << 32) | a[i] as u64;
        out[i] = (cur / d as u64) as u32;
        rem = cur % d as u64;
    }
    trim(&mut out);
    (out, rem as u32)
}

fn shl1(a: &mut Vec<u32>, bit: u32) {
    let mut carry = bit;
    for x in a.iter_mut() {
        let next = *x >> 31;
        *x = (*x << 1) | carry;
        carry = next;
    }
    if carry != 0 {
        a.push(carry);
    }
}

/// Truncating division of magnitudes (`b` not zero).
fn divmod_mag(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    if cmp_mag(a, b) == Ordering::Less {
        return (Vec::new(), a.to_vec());
    }
    if b.len() == 1 {
        let (q, r) = divmod_small(a, b[0]);
        let r = if r == 0 { Vec::new() } else { vec![r] };
        return (q, r);
    }
    let mut q = vec![0u32; a.len()];
    let mut r: Vec<u32> = Vec::new();
    for i in (0..a.len() * 32).rev() {
        let bit = (a[i / 32] >> (i % 32)) & 1;
        shl1(&mut r, bit);
        trim(&mut r);
        if cmp_mag(&r, b) != Ordering::Less {
            r = sub_mag(&r, b);
            q[i / 32] |= 1 << (i % 32);
        }
    }
    trim(&mut q);
    (q, r)
}

impl Long {
    fn from_parts(neg: bool, mut mag: Vec<u32>) -> Long {
        trim(&mut mag);
        let neg = neg && !mag.is_empty();
        Long { neg, mag }
    }

    pub fn zero() -> Long {
        Long::default()
    }

    pub fn from_i64(v: i64) -> Long {
        let m = v.unsigned_abs();
        Long::from_parts(v < 0, vec![m as u32, (m >> 32) as u32])
    }

    pub fn is_zero(&self) -> bool {
        self.mag.is_empty()
    }

    /// [1.0.1] `longintrepr.h`: the magnitude in 15-bit digits, least
    /// significant first, as `marshal` writes them (0.15.0).
    pub fn digits15(&self) -> Vec<u16> {
        let bits = self.mag.len() * 32;
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < bits {
            let mut d = 0u16;
            for k in 0..15 {
                let b = pos + k;
                if b < bits && (self.mag[b / 32] >> (b % 32)) & 1 == 1 {
                    d |= 1 << k;
                }
            }
            out.push(d);
            pos += 15;
        }
        while out.last() == Some(&0) {
            out.pop();
        }
        out
    }

    /// The number from 15-bit digits, least significant first.
    pub fn from_digits15(neg: bool, digits: &[u16]) -> Long {
        let bits = digits.len() * 15;
        let mut mag = vec![0u32; bits.div_ceil(32)];
        for (i, d) in digits.iter().enumerate() {
            for k in 0..15 {
                if (d >> k) & 1 == 1 {
                    let b = i * 15 + k;
                    mag[b / 32] |= 1 << (b % 32);
                }
            }
        }
        Long::from_parts(neg, mag)
    }

    pub fn is_negative(&self) -> bool {
        self.neg
    }

    /// The value as an `i64`, when it fits.
    pub fn to_i64(&self) -> Option<i64> {
        if self.mag.len() > 2 {
            return None;
        }
        let m = self.mag.first().copied().unwrap_or(0) as u64
            | (self.mag.get(1).copied().unwrap_or(0) as u64) << 32;
        if self.neg {
            if m <= i64::MAX as u64 + 1 {
                Some((m as i64).wrapping_neg())
            } else {
                None
            }
        } else if m <= i64::MAX as u64 {
            Some(m as i64)
        } else {
            None
        }
    }

    pub fn to_f64(&self) -> f64 {
        let mut f = 0.0f64;
        for &limb in self.mag.iter().rev() {
            f = f * 4294967296.0 + limb as f64;
        }
        if self.neg { -f } else { f }
    }

    /// The integer part of a float (`long(2.5)` is `2L`); `None` for
    /// infinities and NaN.
    pub fn from_f64(x: f64) -> Option<Long> {
        if !x.is_finite() {
            return None;
        }
        let neg = x < 0.0;
        let mut v = x.abs().trunc();
        let mut digits = Vec::new();
        while v >= 1.0 {
            let limb = v % 4294967296.0;
            digits.push(limb as u32);
            v = ((v - limb) / 4294967296.0).trunc();
        }
        Some(Long::from_parts(neg, digits))
    }

    /// Parses digits in `base` (2 to 36), with an optional sign; `base` 0
    /// reads a `0x` prefix as hexadecimal and a leading `0` as octal, as
    /// `long_scan` does. A trailing `l` or `L` is allowed.
    pub fn parse(text: &str, base: u32) -> Option<Long> {
        let mut s = text.trim();
        let mut neg = false;
        if let Some(rest) = s.strip_prefix('-') {
            neg = true;
            s = rest;
        } else if let Some(rest) = s.strip_prefix('+') {
            s = rest;
        }
        s = s.strip_suffix(['l', 'L']).unwrap_or(s);
        let mut base = base;
        if base == 0 {
            if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                base = 16;
                s = rest;
            } else if s.len() > 1 && s.starts_with('0') {
                base = 8;
                s = &s[1..];
            } else {
                base = 10;
            }
        }
        if s.is_empty() {
            return None;
        }
        let mut mag: Vec<u32> = Vec::new();
        for c in s.chars() {
            let d = c.to_digit(base)?;
            let mut carry = d as u64;
            for limb in mag.iter_mut() {
                let t = *limb as u64 * base as u64 + carry;
                *limb = t as u32;
                carry = t >> 32;
            }
            if carry != 0 {
                mag.push(carry as u32);
            }
        }
        Some(Long::from_parts(neg, mag))
    }

    pub fn neg(&self) -> Long {
        Long::from_parts(!self.neg, self.mag.clone())
    }

    pub fn abs(&self) -> Long {
        Long::from_parts(false, self.mag.clone())
    }

    pub fn add(&self, other: &Long) -> Long {
        if self.neg == other.neg {
            return Long::from_parts(self.neg, add_mag(&self.mag, &other.mag));
        }
        match cmp_mag(&self.mag, &other.mag) {
            Ordering::Less => Long::from_parts(other.neg, sub_mag(&other.mag, &self.mag)),
            _ => Long::from_parts(self.neg, sub_mag(&self.mag, &other.mag)),
        }
    }

    pub fn sub(&self, other: &Long) -> Long {
        self.add(&other.neg())
    }

    pub fn mul(&self, other: &Long) -> Long {
        Long::from_parts(self.neg != other.neg, mul_mag(&self.mag, &other.mag))
    }

    /// `long_hash` over 1.0.1's 15-bit digits, with its "32-bit circular
    /// shift" as it behaves on a 64-bit machine.
    pub fn hash_1_0_1(&self) -> i64 {
        let mut digits = Vec::new();
        let mut m = self.abs();
        let base = Long::from_i64(1 << 15);
        while !m.is_zero() {
            let (q, r) = m.divmod(&base).expect("non-zero base");
            digits.push(r.to_i64().unwrap_or(0));
            m = q;
        }
        let mut x: i64 = 0;
        for &d in digits.iter().rev() {
            x = ((x << 15) & !0x7fff) | ((x >> 17) & 0x7fff);
            x = x.wrapping_add(d);
        }
        if self.neg { x.wrapping_neg() } else { x }
    }

    /// `~self`: `-(self + 1)` (`long_invert`).
    pub fn invert(&self) -> Long {
        self.add(&Long::from_i64(1)).neg()
    }

    /// `self << n` (`long_lshift`).
    pub fn shl(&self, n: u64) -> Long {
        let words = (n / 32) as usize;
        let bits = (n % 32) as u32;
        let mut mag = vec![0u32; words];
        let mut carry = 0u32;
        for &d in &self.mag {
            if bits == 0 {
                mag.push(d);
            } else {
                mag.push((d << bits) | carry);
                carry = d >> (32 - bits);
            }
        }
        if carry != 0 {
            mag.push(carry);
        }
        Long::from_parts(self.neg, mag)
    }

    /// `self >> n`, rounding towards minus infinity (`long_rshift`).
    pub fn shr(&self, n: u64) -> Long {
        if self.neg {
            return self.invert().shr(n).invert();
        }
        let words = (n / 32) as usize;
        if words >= self.mag.len() {
            return Long::zero();
        }
        let bits = (n % 32) as u32;
        let src = &self.mag[words..];
        let mut mag = Vec::with_capacity(src.len());
        for i in 0..src.len() {
            let lo = src[i] >> bits;
            let hi = if bits == 0 {
                0
            } else {
                src.get(i + 1).map_or(0, |&h| h << (32 - bits))
            };
            mag.push(lo | hi);
        }
        Long::from_parts(false, mag)
    }

    /// Two's complement words of `self`, `len` of them.
    fn twos(&self, len: usize) -> Vec<u32> {
        let mut w: Vec<u32> = (0..len).map(|i| *self.mag.get(i).unwrap_or(&0)).collect();
        if self.neg {
            let mut carry = 1u64;
            for x in w.iter_mut() {
                let v = u64::from(!*x) + carry;
                *x = v as u32;
                carry = v >> 32;
            }
        }
        w
    }

    fn from_twos(mut w: Vec<u32>) -> Long {
        let neg = w.last().is_some_and(|&x| x & 0x8000_0000 != 0);
        if neg {
            let mut carry = 1u64;
            for x in w.iter_mut() {
                let v = u64::from(!*x) + carry;
                *x = v as u32;
                carry = v >> 32;
            }
        }
        Long::from_parts(neg, w)
    }

    /// `&`, `|` and `^` on two's complement values (`long_bitwise`).
    pub fn bitwise(&self, other: &Long, op: u8) -> Long {
        let len = self.mag.len().max(other.mag.len()) + 1;
        let a = self.twos(len);
        let b = other.twos(len);
        let w = a
            .iter()
            .zip(b.iter())
            .map(|(x, y)| match op {
                b'&' => x & y,
                b'|' => x | y,
                _ => x ^ y,
            })
            .collect();
        Long::from_twos(w)
    }

    /// Floor division and remainder, as 1.0.1's `l_divmod`: the remainder
    /// takes the sign of the divisor. `None` when dividing by zero.
    pub fn divmod(&self, other: &Long) -> Option<(Long, Long)> {
        if other.is_zero() {
            return None;
        }
        let (q, r) = divmod_mag(&self.mag, &other.mag);
        let mut q = Long::from_parts(self.neg != other.neg, q);
        let mut r = Long::from_parts(self.neg, r);
        if !r.is_zero() && r.neg != other.neg {
            r = r.add(other);
            q = q.sub(&Long::from_i64(1));
        }
        Some((q, r))
    }

    /// `self ** exp` for `exp >= 0`.
    pub fn pow(&self, exp: &Long) -> Long {
        let mut result = Long::from_i64(1);
        let mut base = self.clone();
        let mut e = exp.clone();
        let two = Long::from_i64(2);
        while !e.is_zero() {
            let (q, r) = e.divmod(&two).expect("two is not zero");
            if !r.is_zero() {
                result = result.mul(&base);
            }
            e = q;
            if !e.is_zero() {
                base = base.mul(&base);
            }
        }
        result
    }

    /// Digits in `base` (8, 10 or 16), lowercase, without a sign.
    pub fn digits(&self, base: u32) -> String {
        if self.mag.is_empty() {
            return "0".to_string();
        }
        // Peel off chunks that fit in one limb.
        let (chunk, width) = match base {
            10 => (1_000_000_000u32, 9),
            16 => (1 << 28, 7),
            8 => (1 << 30, 10),
            _ => (base, 1),
        };
        let mut parts = Vec::new();
        let mut cur = self.mag.clone();
        while !cur.is_empty() {
            let (q, r) = divmod_small(&cur, chunk);
            parts.push(r);
            cur = q;
        }
        let mut out = String::new();
        for (i, p) in parts.iter().rev().enumerate() {
            let s = match base {
                16 => format!("{p:x}"),
                8 => format!("{p:o}"),
                _ => p.to_string(),
            };
            if i > 0 {
                for _ in s.len()..width {
                    out.push('0');
                }
            }
            out.push_str(&s);
        }
        out
    }
}

impl PartialOrd for Long {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Long {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.neg, other.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => cmp_mag(&self.mag, &other.mag),
            (true, true) => cmp_mag(&other.mag, &self.mag),
        }
    }
}

impl std::fmt::Display for Long {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.neg {
            write!(f, "-")?;
        }
        write!(f, "{}", self.digits(10))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(s: &str) -> Long {
        Long::parse(s, 10).unwrap()
    }

    #[test]
    fn arithmetic_matches_decimal() {
        let a = l("123456789012345678901234567890");
        let b = l("-987654321098765432109876543210");
        assert_eq!(a.add(&b).to_string(), "-864197532086419753208641975320");
        assert_eq!(
            a.mul(&b).to_string(),
            "-121932631137021795226185032733622923332237463801111263526900"
        );
        let (q, r) = b.divmod(&a).unwrap();
        // Floor division: -8.000000072... rounds down to -9.
        assert_eq!(q.to_string(), "-9");
        assert_eq!(r.to_string(), "123456780012345678001234567800");
        assert_eq!(q.mul(&a).add(&r), b);
        assert_eq!(
            l("2").pow(&l("100")).to_string(),
            "1267650600228229401496703205376"
        );
    }

    #[test]
    fn conversions() {
        assert_eq!(Long::from_i64(i64::MIN).to_i64(), Some(i64::MIN));
        assert_eq!(l("9223372036854775808").to_i64(), None);
        assert_eq!(Long::parse("0x1f", 0).unwrap().to_string(), "31");
        assert_eq!(Long::parse("017L", 0).unwrap().to_string(), "15");
        assert_eq!(Long::from_f64(-2.9).unwrap().to_string(), "-2");
        assert_eq!(
            Long::from_f64(1e20).unwrap().to_string(),
            "100000000000000000000"
        );
        assert_eq!(l("255").digits(16), "ff");
        assert_eq!(l("-7").divmod(&l("2")).unwrap().1.to_string(), "1");
    }
}
