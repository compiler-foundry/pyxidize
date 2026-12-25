# grep.py: print the lines that match a regular expression, like grep.
# Usage: grep [-i] [-n] [-v] pattern [file ...]   (standard input without files)
# Patterns are Python 1.0.1's regex syntax, as in Emacs: \( \) \| \< \>.
import sys, regex, getopt

try:
    opts, args = getopt.getopt(sys.argv[1:], 'inv')
except getopt.error, msg:
    sys.stderr.write('grep: ' + msg + '\n')
    sys.exit(2)
if not args:
    sys.stderr.write('usage: grep [-i] [-n] [-v] pattern [file ...]\n')
    sys.exit(2)
ignore = number = invert = 0
for opt, arg in opts:
    if opt == '-i': ignore = 1
    if opt == '-n': number = 1
    if opt == '-v': invert = 1

try:
    if ignore:
        prog = regex.compile(args[0], regex.casefold)
    else:
        prog = regex.compile(args[0])
except regex.error, msg:
    sys.stderr.write('grep: bad pattern: ' + msg + '\n')
    sys.exit(2)

def scan(f, name):
    found = 0
    n = 0
    while 1:
        line = f.readline()
        if not line:
            break
        n = n + 1
        if (prog.search(line) >= 0) <> invert:
            found = 1
            out = ''
            if name:
                out = name + ':'
            if number:
                out = out + `n` + ':'
            sys.stdout.write(out + line)
    return found

files = args[1:]
found = 0
if not files:
    found = scan(sys.stdin, '')
for name in files:
    try:
        f = open(name, 'r')
    except IOError, (errno, msg):
        sys.stderr.write('grep: ' + name + ': ' + msg + '\n')
        continue
    if len(files) > 1:
        found = scan(f, name) or found
    else:
        found = scan(f, '') or found
    f.close()
if found:
    sys.exit(0)
sys.exit(1)
