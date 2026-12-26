import pwd, grp, select, fcntl, socket, posix, string
e = pwd.getpwuid(0)
print e[0], e[2], e[3], e[5], len(e)
print pwd.getpwnam('root')[2]
print len(pwd.getpwall()) > 0, pwd.getpwall()[0][0]
for f, a in [(pwd.getpwuid, 54321), (pwd.getpwnam, 'nobody-here'), (grp.getgrgid, 54321), (grp.getgrnam, 'nobody-here')]:
	try:
		f(a)
	except KeyError, v:
		print 'KeyError', v
g = grp.getgrgid(0)
print g[0], g[2], type(g[3]), grp.getgrnam('root')[2], len(grp.getgrall()) > 0
print socket.AF_INET, socket.AF_UNIX, socket.SOCK_STREAM, socket.SOCK_DGRAM, socket.SOCK_RAW, socket.error, select.error
print socket.gethostbyname('127.0.0.1'), socket.gethostbyname(''), socket.gethostbyname('<broadcast>'), socket.gethostbyname('localhost')
print socket.getservbyname('ftp', 'tcp'), socket.getservbyname('domain', 'udp')
try:
	socket.getservbyname('nonesuch', 'tcp')
except socket.error, v:
	print 'socket.error', v
try:
	socket.gethostbyname('no.such.host.invalid')
except socket.error, v:
	print 'socket.error', v
print type(socket.gethostname())
s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
print type(s), s.__methods__
s.setsockopt(1, 2, 1)
s.bind(('127.0.0.1', 0))
s.listen(1)
host, port = s.getsockname()
print host, port > 0
c = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
c.connect('127.0.0.1', port)
conn, addr = s.accept()
print addr[0], conn.getpeername()[0], c.getpeername() == (host, port)
r, w, x = select.select([conn], [c], [], 1.0)
print len(r), len(w) == 1, w[0] is c, x
c.send('hello there')
r, w, x = select.select([conn, s], [], [], 1.0)
print len(r), r[0] is conn, conn.avail(), s.avail()
print conn.recv(5), conn.recv(100)
f = c.makefile('w')
f.write('line one\nline two\n')
f.close()
c.shutdown(1)
g = conn.makefile('r')
print g.readlines()
print `conn.recv(10)`
c.close()
conn.close()
s.close()
try:
	s.fileno()
	s.listen(1)
except socket.error, v:
	print 'socket.error', v[0] in (9,)
u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u.bind('127.0.0.1', 0)
u2 = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
u2.sendto('datagram', u.getsockname())
data, frm = u.recvfrom(100)
print data, frm[0], frm == u2.getsockname()
try:
	posix.unlink('/tmp/pyx-c2.sock')
except posix.error:
	pass
us = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
us.bind('/tmp/pyx-c2.sock')
us.listen(1)
uc = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
uc.connect('/tmp/pyx-c2.sock')
uconn, uaddr = us.accept()
print us.getsockname(), `uaddr`
uc.send('unix')
print uconn.recv(10)
posix.unlink('/tmp/pyx-c2.sock')
print select.select([], [], [], 0)
p = posix.pipe()
print select.select([p[0]], [p[1]], [], 0) == ([], [p[1]], [])
posix.write(p[1], 'x')
print select.select([p[0], p[0]], [], [], 0) == ([p[0]], [], [])
fl = fcntl.fcntl(p[0], 3)
print type(fl), fcntl.fcntl(p[0], 1)
try:
	fcntl.fcntl(99, 1)
except IOError, v:
	print 'IOError', v
try:
	select.select([1], [], [], 'x')
except TypeError, v:
	print 'TypeError', v
try:
	select.select(1, [], [])
except TypeError, v:
	print 'TypeError', v
class F:
	def __init__(self, fd): self.fd = fd
	def fileno(self): return self.fd
o = F(p[0])
r, w, x = select.select([o], [], [], 0)
print r[0] is o
