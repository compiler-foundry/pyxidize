# Calls a Rust function declared in examples/bindings.json.
a = 1071
b = 462
print 'gcd(1071, 462) =', gcd(a, b)
print 'lcm(4, 6) =', 4 * 6 / gcd(4, 6)
