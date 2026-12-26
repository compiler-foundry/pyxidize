import posix, sys
fd = posix.open('/tmp/pyx-c4.txt', 01101, 0644)
print posix.write(fd, 'hello world\n')
posix.close(fd)
fd = posix.open('/tmp/pyx-c4.txt', 0)
print `posix.read(fd, 5)`, posix.lseek(fd, 0, 1), posix.lseek(fd, 6, 0), `posix.read(fd, 100)`, `posix.read(fd, 10)`
print posix.fstat(fd)[6]
d = posix.dup(fd)
posix.lseek(d, 0, 0)
f = posix.fdopen(d, 'r')
print f.readline(), `f`[:20]
posix.close(fd)
try:
	posix.close(fd)
except posix.error, v:
	print 'posix.error', v
try:
	posix.open('/nonexistent/x', 0)
except posix.error, v:
	print 'posix.error', v
print len(posix.uname()), type(posix.uname()[0])
r, w = posix.pipe()
sys.stdout.flush()
pid = posix.fork()
if pid == 0:
	posix.close(r)
	posix.write(w, 'from child')
	posix._exit(3)
posix.close(w)
print posix.read(r, 100)
p, st = posix.waitpid(pid, 0)
print p == pid, st
pid = posix.fork()
if pid == 0:
	posix.execv('/bin/echo', ['echo', 'exec', 'works'])
p, st = posix.wait()
print p == pid, st
pid = posix.fork()
if pid == 0:
	posix.execve('/bin/sh', ['sh', '-c', 'echo $PYXV'], {'PYXV': 'env works'})
print posix.waitpid(pid, 0)[1]
try:
	posix.execv('/bin/echo', 5)
except TypeError, v:
	print 'TypeError', v
print posix.nice(0) >= 0
posix.unlink('/tmp/pyx-c4.txt')
