# execfile, compile modes, imports found at run time, and errors raised in
# code that exec runs; 1.0.1 printed files.out.
import sys
count = 0
execfile('helper.py')
execfile('helper.py')
print count, twice('ab')
d = {'count': 10}
execfile('helper.py', d)
print d['count'], count
try:
	c = compile('1', '<s>', 'single')
except ValueError, v:
	print 'ValueError', v
c = compile('for i in range(3): total = total + i\n', '<s>', 'exec')
total = 0
exec c
exec c
print total
src = 'def fact(n):\n\tif n <= 1: return 1\n\treturn n * fact(n - 1)\n'
exec src
print fact(10), fact(1)
def run(code):
	y = 0
	exec code
	return dir(), y
print run('x = 3\ny = x * x\n')
try:
	exec 'raise ValueError, "inner"'
except ValueError, v:
	print 'caught', v
try:
	exec 'import nosuchmodule'
except ImportError, v:
	print 'ImportError', v
try:
	import alsomissing
except ImportError, v:
	print 'ImportError', v
try:
	print eval('undefined_name')
except NameError, v:
	print 'NameError', v
exec 'exec "nested = 42"'
print nested
exec 'import string\nprint string.joinfields(["a", "b"], "-")'
print sys.modules.has_key('string')
g = {}
exec 'def h(): return 7' in g
print g['h']()
exec 'print 1,' ; print 2
