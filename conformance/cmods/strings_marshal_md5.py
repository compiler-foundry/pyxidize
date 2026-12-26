import strop, marshal, md5
print strop.upper('abc'), strop.splitfields('a,b,,c', ','), `strop.whitespace`
print strop.index('hello', 'l'), strop.rindex('hello', 'l'), strop.joinfields(['x', 'y'], '-')
print strop.lower, strop.uppercase
try:
	strop.index('abc', 'z')
except ValueError, v:
	print 'ValueError', v
for x in [None, 1, -5, 2147483647, 12L, -123456789012345678901234567890L, 3.25, 'hi\0there', (1, 'a'), [1, [2, 3]], {'k': 1}, ()]:
	s = marshal.dumps(x)
	print `s`, marshal.loads(s) == x, `marshal.loads(s)`
f = open('/tmp/pyx-cmods-m.dat', 'w')
marshal.dump([1, 2.5, 'three'], f)
marshal.dump({'a': (1, 2)}, f)
f.close()
f = open('/tmp/pyx-cmods-m.dat', 'r')
print marshal.load(f), marshal.load(f)
try:
	marshal.load(f)
except EOFError, v:
	print 'EOFError', v
try:
	marshal.loads('x')
except TypeError, v:
	print 'TypeError', v
try:
	marshal.dump(1, 2)
except TypeError, v:
	print 'TypeError', v
print `marshal.dumps(open)`
m = md5.md5()
print `m.digest()`
m.update('abc')
m2 = m.copy()
m2.update('def')
print `m.digest()`, `m2.digest()`, `md5.md5('abcdef').digest()`
print type(m), m.__methods__
try:
	m.digest(1)
except TypeError, v:
	print 'TypeError', v
try:
	m.nothing
except AttributeError, v:
	print 'AttributeError', v
