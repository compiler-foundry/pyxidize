# Text and binary data (0.8.0): read log lines with regex, rewrite them
# with regsub, keep binary records with struct and counts in an array.
import regex, regsub, struct, array, string

log = [
    '1994-01-26 10:02:11 GET /index.html 200 2326',
    '1994-01-26 10:02:15 GET /logo.gif 200 1503',
    '1994-01-26 10:03:02 POST /cgi-bin/guest 500 0',
    'garbage line',
    '1994-01-26 10:04:40 GET /missing.html 404 120',
]

line_re = regex.compile(
    '\([0-9-]+\) \([0-9:]+\) \([A-Z]+\) \([^ ]+\) \([0-9]+\) \([0-9]+\)')
records = []
for line in log:
    if line_re.match(line) < 0:
        print 'skipped:', `line`
        continue
    date, time, method, path, status, size = line_re.group(1, 2, 3, 4, 5, 6)
    records.append(struct.pack('hh', string.atoi(status), string.atoi(size)))

# Each record is a status and a size, packed with the machine's own layout.
print len(records), 'records of', struct.calcsize('hh'), 'bytes'
codes = array.array('l', [0, 0, 0, 0, 0, 0])
total = 0
for r in records:
    status, size = struct.unpack('hh', r)
    codes[status / 100] = codes[status / 100] + 1
    total = total + size
print 'by status class:', codes.tolist()[1:], 'bytes:', total

# regsub: change the date format and hide the paths.
for line in log[:2]:
    line = regsub.sub('\([0-9]+\)-\([0-9]+\)-\([0-9]+\)', '\\3/\\2/\\1', line)
    print regsub.gsub('/[a-z.]+', '/...', line)
print regsub.split('a, b;c ,d', ' *[,;] *')

# Words with regex: the offsets come from the regs attribute.
word = regex.compile('\<[a-z]+\>')
text = 'the old regex module speaks emacs'
pos = 0
found = []
while word.search(text, pos) >= 0:
    start, end = word.regs[0]
    found.append(text[start:end])
    pos = end
print found, regex.search('emacs$', text)

chars = array.array('c', 'pyxidize')
chars.reverse()
print chars.tostring(), len(chars), chars[0]
