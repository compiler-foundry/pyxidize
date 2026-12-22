# The sieve of Eratosthenes, with a list of flags.
def primes(n):
    flags = [1] * (n + 1)
    flags[0] = 0
    flags[1] = 0
    for i in range(2, n + 1):
        if flags[i]:
            for j in range(i * i, n + 1, i):
                flags[j] = 0
    found = []
    for i in range(n + 1):
        if flags[i]:
            found.append(i)
    return found

p = primes(50)
print 'primes up to 50:', p
print 'how many:', len(p), 'largest:', p[-1]
