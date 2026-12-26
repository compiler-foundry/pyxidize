import mpz
a = mpz.mpz(12345)
b = mpz.mpz(-678)
print a, b, `a`, str(b), type(a)
print a + b, a - b, a * b, a / b, a % b, divmod(a, b), divmod(b, a)
print -a, +b, abs(b), ~a, a << 10, b >> 3, a & b, a | b, a ^ b
print pow(a, 2), pow(b, 3), pow(mpz.mpz(-1), 7), pow(mpz.mpz(0), 0)
print a + 5, 5 + a, a * 2L, 3L * a, a + 1.5, 2.5 * a, a / 7, 100 / a
print a == 12345, a < b, b < a, cmp(a, 12345L), cmp(a, 99999), a == mpz.mpz(12345)
print int(a), long(b), float(a), hex(a), oct(b), hex(mpz.mpz(0))
big = mpz.mpz(123456789012345678901234567890L)
print big, big * big, big / 7, big % 1000, -big
print mpz.mpz('abc'), mpz.mpz(''), `mpz.mpz('\001\002').binary()`, `mpz.mpz(65).binary()`, `mpz.mpz(0).binary()`
print mpz.powm(4, 13, 497), mpz.powm(3, 0, 7), mpz.gcd(48, 180), mpz.gcd(-48, 18)
print mpz.gcdext(240, 46), mpz.gcdext(-12, 18), mpz.gcdext(0, 5)
print mpz.sqrt(1000000), mpz.sqrtrem(1000001), mpz.divm(1, 3, 7), mpz.divm(10, 4, 13)
for f, args in [(mpz.divm, (1, 2, 4)), (mpz.mpz, ([],))]:
	try:
		print apply(f, args)
	except (ValueError, TypeError), v:
		print 'error', v
for x, y in [(a, 0), (a, mpz.mpz(0))]:
	try:
		print x / y
	except ZeroDivisionError, v:
		print 'ZeroDivisionError', v
try:
	print a % 0
except ZeroDivisionError, v:
	print 'ZeroDivisionError', v
try:
	print pow(a, -1)
except ValueError, v:
	print 'ValueError', v
try:
	print a << -1
except ValueError, v:
	print 'ValueError', v
try:
	print mpz.mpz(-5).binary()
except ValueError, v:
	print 'ValueError', v
try:
	print int(big)
except ValueError, v:
	print 'ValueError', v
if mpz.mpz(0): print 'true'
else: print 'false'
print a.__methods__, mpz.mpz(a) is a
print [mpz.mpz(3), mpz.mpz(1), mpz.mpz(2)], max(mpz.mpz(3), mpz.mpz(9))
l = [mpz.mpz(3), mpz.mpz(1), 2]
l.sort()
print l
