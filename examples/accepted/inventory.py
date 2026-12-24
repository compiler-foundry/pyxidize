# Files and the command-line modules (0.7.0): write a data file, read it
# back, report through sys.stdout, and clean up with os.
import sys, os, string, getopt, glob, time

work = '/tmp/pyxidize-inventory-' + `os.getpid()`
os.mkdir(work, 0755)
data = os.path.join(work, 'stock.txt')

f = open(data, 'w')
for name, count, price in [('apples', 12, 0.5), ('pears', 0, 0.75), ('figs', 30, 0.25)]:
    f.write('%s:%d:%.2f\n' % (name, count, price))
f.close()

# Options as a script would get them from sys.argv[1:].
opts, args = getopt.getopt(['-t', 'Stock report', '-v', 'extra'], 't:v')
title, verbose = 'Report', 0
for opt, value in opts:
    if opt == '-t': title = value
    if opt == '-v': verbose = 1

report = os.path.join(work, 'report.txt')
save = sys.stdout
sys.stdout = open(report, 'w')
print title
print '=' * len(title)
total = 0.0
for line in open(data, 'r').readlines():
    # A list unpacks into a list target in 1.0.1 (a, b = list is an error).
    [name, count, price] = string.splitfields(line[:-1], ':')
    value = string.atoi(count) * string.atof(price)
    total = total + value
    if verbose or value:
        print string.ljust(name, 8), string.rjust(count, 3), '%6.2f' % value
print 'total', '%.2f' % total
sys.stdout.close()
sys.stdout = save

print open(report, 'r').read(),
names = map(os.path.basename, glob.glob(os.path.join(work, '*.txt')))
names.sort()
print 'files:', names
print 'size of the data file:', os.stat(data)[6], 'bytes'
print 'leftover arguments:', args
print 'stamped', time.asctime((1994, 1, 26, 12, 0, 0, 2, 26, 0))

for name in glob.glob(os.path.join(work, '*')):
    os.unlink(name)
os.rmdir(work)
print 'cleaned up:', not os.path.exists(work)
