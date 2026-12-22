# Strings as sequences: split a sentence into words by hand, then count
# letters, without the string module (it comes with import in 0.5.0).
def split(s):
    words = []
    word = ''
    for c in s + ' ':
        if c == ' ':
            if word:
                words.append(word)
            word = ''
        else:
            word = word + c
    return words

def capitalize(w):
    c = w[0]
    if 'a' <= c <= 'z':
        c = chr(ord(c) - 32)
    return c + w[1:]

words = split('the quick brown fox jumps over the lazy dog')
print len(words), 'words'
words.sort()
print words
print words.count('the'), 'times the'
caps = []
for w in words:
    caps.append(capitalize(w))
print caps[:3], '...'
vowels = 0
for w in words:
    for c in w:
        if c in 'aeiou':
            vowels = vowels + 1
print vowels, 'vowels'
`words[0]`
