import dbm, posix
for f in ['/tmp/pyx-c6.db', '/tmp/pyx-c6.dir', '/tmp/pyx-c6.pag']:
	try:
		posix.unlink(f)
	except posix.error:
		pass
try:
	dbm.open('/tmp/pyx-c6', 'r', 0644)
except dbm.error, v:
	print 'dbm.error', v
try:
	dbm.open('/tmp/pyx-c6', 'x', 0644)
except dbm.error, v:
	print 'dbm.error', v
d = dbm.open('/tmp/pyx-c6', 'rw', 0644)
print type(d), d.__methods__, len(d)
d['one'] = '1'
d['two'] = 'zwei'
d['bin\000ary'] = '\377\000\001'
print len(d), d['one'], `d['bin\000ary']`, d.has_key('two'), d.has_key('three')
k = d.keys(); k.sort(); print k
d['one'] = 'uno'
print d['one']
del d['two']
print len(d), d.has_key('two')
for bad in ['two', 'nope']:
	try:
		print d[bad]
	except KeyError, v:
		print 'KeyError', v
try:
	del d['nope']
except KeyError, v:
	print 'KeyError', v
try:
	d[1] = 'x'
except TypeError, v:
	print 'TypeError', v
try:
	d['x'] = 1
except TypeError, v:
	print 'TypeError', v
try:
	print d[1]
except TypeError, v:
	print 'TypeError', v
d = None
r = dbm.open('/tmp/pyx-c6', 'r', 0)
k = r.keys(); k.sort(); print k, r['one']
try:
	r['new'] = 'value'
except dbm.error, v:
	print 'dbm.error', v
