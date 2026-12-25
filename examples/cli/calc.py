# calc.py: a desk calculator. Each line is an expression; 'name = expr'
# keeps a result. The last result is called _.
# Usage: calc   (reads standard input until end of file)
import sys, string, math

names = {'pi': math.pi, 'e': math.e, 'sqrt': math.sqrt, '_': 0}
while 1:
    try:
        line = raw_input()
    except EOFError:
        break
    line = string.strip(line)
    if not line or line[0] == '#':
        continue
    target = '_'
    i = string.find(line, '=')
    if i > 0 and line[i+1:i+2] != '=' and line[i-1] not in '<>!':
        target = string.strip(line[:i])
        line = line[i+1:]
    try:
        value = eval(line, names)
    except (SyntaxError, NameError, ZeroDivisionError, TypeError), msg:
        sys.stderr.write('calc: ' + msg + '\n')
        continue
    names[target] = value
    names['_'] = value
    print value
