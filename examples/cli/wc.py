# wc.py: count lines, words and characters, like the Unix wc.
# Usage: wc [-l] [-w] [-c] [file ...]   (standard input without files)
import sys, string, getopt

def count(f):
    lines = words = chars = 0
    while 1:
        line = f.readline()
        if not line:
            break
        lines = lines + 1
        words = words + len(string.split(line))
        chars = chars + len(line)
    return lines, words, chars

def show(counts, which, name):
    out = ''
    for i in range(3):
        if which[i]:
            out = out + string.rjust(`counts[i]`, 8)
    if name:
        out = out + ' ' + name
    print out

try:
    opts, files = getopt.getopt(sys.argv[1:], 'lwc')
except getopt.error, msg:
    sys.stderr.write('wc: ' + msg + '\n')
    sys.exit(2)
which = [0, 0, 0]
for opt, arg in opts:
    which[string.index('-l-w-c', opt) / 2] = 1
if which == [0, 0, 0]:
    which = [1, 1, 1]

if not files:
    show(count(sys.stdin), which, '')
else:
    totals = [0, 0, 0]
    status = 0
    for name in files:
        try:
            f = open(name, 'r')
        except IOError, (errno, msg):
            sys.stderr.write('wc: ' + name + ': ' + msg + '\n')
            status = 1
            continue
        counts = count(f)
        f.close()
        show(counts, which, name)
        for i in range(3):
            totals[i] = totals[i] + counts[i]
    if len(files) > 1:
        show(totals, which, 'total')
    sys.exit(status)
