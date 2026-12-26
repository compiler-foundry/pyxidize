# The access statement on module variables, names in functions and class
# bodies (Pyxidize 0.13.0). Expected output: modules.out, from a real
# Python 1.0.1.
import sys, accmod
from accmod import secret, shown

def show(label, f, args):
	try:
		print label, '->', `apply(f, args)`
	except:
		print label, '->', sys.exc_type, sys.exc_value

def g1(): return accmod.secret
def g2(): return accmod.counter
def g3(): accmod.counter = 5
def g4(): return getattr(accmod, 'shown')
def g5(): accmod.shown = 'w'
def g6(): del accmod.shown
def g7(): return hasattr(accmod, 'secret'), hasattr(accmod, 'counter')
def g8(): return accmod.later()
def g9(): setattr(accmod, 'secret', 1)
for label, f in [('g1', g1), ('g2', g2), ('g3', g3), ('g4', g4), ('g5', g5),
		 ('g6', g6), ('g7', g7), ('g8', g8), ('g9', g9)]:
	show(label, f, ())
show('secret', lambda: secret, ())
show('shown', lambda: shown, ())
accmod.bump()
accmod.bump()
print accmod.counter, accmod.peek()
d = accmod.__dict__
print type(d['secret']), type(d['counter']), type(d['shown'])

# Module variables of the program.
x = 1
access x: public read, private
x = 2
print x
access y: private
show('y', lambda: y, ())
y = 'a'
y = 3
print y
try:
	access y: public
except AccessError, v:
	print 'override', v
access *: protected
z = [1]
try:
	z = (1,)
except AccessError, v:
	print 'z', v
z = [2]
print z
del z
try:
	print z
except AccessError, v:
	print 'z after del', v
z = [3]
print z
access *: public

access lim: public read, private
lim = 1
def setlim():
	global lim
	lim = 'str'
setlim()
print lim
lim = 2.5
print lim
show('eval', lambda: eval('lim + 1'), ())
access ro: public read
show('ro', lambda: ro, ())
try:
	ro = 1
except AccessError, v:
	print 'ro', v
# Names in functions.
def f():
	access *: public read
	a = 1
	a = 2
	return a
show('f()', f, ())
def g():
	b = 1
	access b: private
	b = 3
	return b
show('g()', g, ())
def g2():
	b = 1
	access b: private
	b = 'x'
	return b
show('g2()', g2, ())
def h():
	access c: public read
	try:
		print c
	except AccessError, v:
		print 'h', v
h()
def q():
	access q1: private
	q1 = 1
	return q1
show('q()', q, ())
def r(a):
	access a: public read
	a = 2
show('r(1)', r, (1,))

# Names in a class body: read through the module, as LOAD_NAME does.
class CB:
	access n: public read, private
	n = 1
	m = n + 1
print CB.m
class CB2:
	access n: private
	n = 1
	try:
		print n
	except AccessError, v:
		print 'class body', v
print 'end'

# Privileged code: a module variable __privileged__, even one whose
# access object has no value left, lets the module's code use everything.
print 'privileged:'
class P:
	access v: private
	def __init__(self): self.v = 1
p = P()
def outside(p): return p.v
show('outside(p)', outside, (p,))
__privileged__ = 1
show('outside(p)', outside, (p,))
del __privileged__
show('outside(p)', outside, (p,))

class CB3:
	access k: private
	k = 1
	print k
