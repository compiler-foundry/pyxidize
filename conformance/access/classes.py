# The access statement on class and instance attributes (Pyxidize 0.13.0).
# Expected output: classes.out, from a real Python 1.0.1.
import sys

def show(label, f, args):
	try:
		print label, '->', `apply(f, args)`
	except:
		print label, '->', sys.exc_type, sys.exc_value

def keys(d):
	k = d.keys()
	k.sort()
	return k

class C:
	access x: private
	access y: protected
	access z: public
	access w: public read
	def __init__(self):
		self.x = 1
		self.y = 2
		self.z = 3
	def getx(self): return self.x
	def gety(self): return self.y

class D(C):
	def dy(self): return self.y
	def dx(self): return self.x

c = C()
d = D()
show('c.getx()', c.getx, ())
show('c.gety()', c.gety, ())
show('c.z', lambda c: c.z, (c,))
show('d.dy()', d.dy, ())
show('c.x', lambda c: c.x, (c,))
show('c.y', lambda c: c.y, (c,))
show('d.dx()', d.dx, ())
show('d.y', lambda d: d.y, (d,))
show('c.w', lambda c: c.w, (c,))
c.z = 'str'
show('c.z', lambda c: c.z, (c,))
print keys(C.__dict__)
print keys(c.__dict__)
print type(C.__dict__['x']), C.__dict__['x'].ac_mode, C.__dict__['x'].ac_type
print C.__dict__['x'].ac_value, C.__dict__['x'].ac_owner is C
print type(c.__dict__['x']), c.__dict__['x'].ac_value
show('hasattr(c, "x")', hasattr, (c, 'x'))
show('getattr(c, "x")', getattr, (c, 'x'))
show('setattr(c, "x", 3)', setattr, (c, 'x', 3))
show('setattr(c, "z", 4)', setattr, (c, 'z', 4))

class K:
	access a: private
	access b: protected
	def __init__(self): self.a = 1; self.b = 2
	def peek(self, other): return other.a

class Priv:
	__privileged__ = 1
	def look(self, k): return k.a
	def put(self, k): k.a = 7

class Sub(K):
	def lookb(self, k): return k.b
	def looka(self, k): return k.a

class Other:
	def lookb(self, k): return k.b

k1 = K()
k2 = K()
show('k1.peek(k2)', k1.peek, (k2,))
show('Priv().look(k1)', Priv().look, (k1,))
Priv().put(k1)
show('Priv().look(k1)', Priv().look, (k1,))
show('Sub().lookb(k1)', Sub().lookb, (k1,))
show('Sub().looka(k1)', Sub().looka, (k1,))
show('Other().lookb(k1)', Other().lookb, (k1,))
def meth(self): return self.a
K.meth = meth
show('k1.meth()', k1.meth, ())
k1.c = 5
show('k1.c', lambda k: k.c, (k1,))

class L(K):
	access a: public
show('L()', L, ())

class N:
	access p, q: private, public read
	access r: read write
	access s: public write
	access t: protected read, private
print N.__dict__['p'].ac_mode, N.__dict__['q'].ac_mode, N.__dict__['r'].ac_mode, N.__dict__['s'].ac_mode, N.__dict__['t'].ac_mode

class O:
	v = 1
	access v: public
show('O.v = "x"', setattr, (O, 'v', 'x'))
O.v = 2
o = O()
o.v = 'str'
print o.v, O.v, keys(o.__dict__)

class A:
	access *: public read
	def m(self): return 1
	x = 5
show('A.x = 6', setattr, (A, 'x', 6))
show('A().m()', A().m, ())
show('A.m = 3', setattr, (A, 'm', 3))

class B:
	access x: private
	x = 1
	x = 2
	def get(self): return B.x
	def put(self, v): B.x = v
class BB(B):
	def get2(self): return B.x
show('B().get()', B().get, ())
show('B.x', lambda: B.x, ())
show('B.x = 3', setattr, (B, 'x', 3))
B().put(4)
show('B().get()', B().get, ())
show('BB().get2()', BB().get2, ())
show('BB().get()', BB().get, ())

class X:
	access *: private
	def hid(self): return 'hid'
	access *: public
	def pub(self): return self.hid()
x = X()
show('x.pub()', x.pub, ())
show('x.hid', getattr, (x, 'hid'))
show('x.hid()', lambda x: x.hid(), (x,))
print X.__dict__['hid'].ac_mode, X.__dict__['pub'].ac_mode, X.__dict__['hid'].ac_type

class U:
	access x: public
class V(U):
	pass
v = V()
v.x = 3
print v.x, keys(v.__dict__)
del v.x
show('v.x', getattr, (v, 'x'))
v.x = [1]
show('v.x', getattr, (v, 'x'))


class Wave:
	access _file, _nchannels: private
	def initfp(self, file):
		self._file = file
		self._nchannels = 2
	def __init__(self, f):
		self.initfp(f)
	def getnchannels(self):
		return self._nchannels
	access *: private
	def _read(self): return self._file
	access *: public
	def read(self): return self._read()
w = Wave('data')
show('w.getnchannels()', w.getnchannels, ())
show('w.read()', w.read, ())
show('w._file', lambda w: w._file, (w,))
show('w._read()', lambda w: w._read(), (w,))

class Init:
	access *: private
	def __init__(self): print 'init runs'
show('Init()', lambda: type(Init()), ())
show('Init(1)', Init, (1,))

class Base:
	access v: private
	def __init__(self, v): self.v = v
	def get(self): return self.v
	def __repr__(self): return 'Base(%d)' % self.v
	def __add__(self, o): return self.v + o.v
class Sub(Base):
	def __init__(self, v):
		Base.__init__(self, v)
	def both(self): return Base.get(self)
s = Sub(3)
show('s.get()', s.get, ())
show('s.both()', s.both, ())
show('Base.get(s)', Base.get, (s,))
show('map', map, (Base.get, [s, Sub(4)]))
show('repr', repr, (s,))
show('add', lambda a, b: a + b, (s, Sub(5)))
show('s.v', lambda s: s.v, (s,))
g = s.get
show('g()', g, ())

class Bad:
	access m: public read
	def m(self): return 'm'
