# exec, eval and compile: statements in the program's namespace, in a
# function, in dictionaries; 1.0.1 printed basics.out.
x = 1
exec 'x = x + 1'
print x
exec 'y = x * 10\nprint "y is", y'
print y
def f(a):
	b = 2
	exec 'b = a + b'
	return b
print f(5)
exec 'def g(n): return n * 3'
print g(4)
exec 'class K:\n\tdef m(self): return "m"\n'
k = K()
print k.m()
d = {}
exec 'z = 1; w = 2' in d
k2 = d.keys(); k2.sort(); print k2, d['z']
g2 = {}; l2 = {}
exec 'global a; a = 1; b = 2' in g2, l2
print g2, l2
print eval('x + y')
c = compile('x * 2', '<s>', 'eval')
print eval(c)
c2 = compile('q = 5', '<s>', 'exec')
exec c2
print q
try:
	exec '/\n'
except SyntaxError, v:
	print 'SyntaxError', v
import string
exec 'print string.upper("abc")'
