# Strings: concatenation, repetition, comparison and printing.
def greet(name):
    return 'Hello, ' + name + '!'

def stars(n):
    return '*' * n

print greet('world')
print stars(5), len(stars(5))
print 'abc' < 'abd', 'b' > 'abc'
print str(42) + str(-1)
s = 'tab\there'
s
'it\'s'
print 'no newline',
print 'then this'
