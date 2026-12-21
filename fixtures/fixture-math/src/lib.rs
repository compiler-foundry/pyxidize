//! A small numerical crate used by pyxidize's binding demonstration.

/// Greatest common divisor (Euclid), always non-negative.
pub fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a as i64
}

#[cfg(test)]
mod tests {
    #[test]
    fn gcd_works() {
        assert_eq!(super::gcd(1071, 462), 21);
        assert_eq!(super::gcd(-4, 6), 2);
        assert_eq!(super::gcd(0, 0), 0);
    }
}
