def fib(n):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

def sieve(n):
    flags = [1] * (n + 1)
    count = 0
    i = 2
    while i <= n:
        if flags[i]:
            count = count + 1
            j = i * i
            while j <= n:
                flags[j] = 0
                j = j + i
        i = i + 1
    return count

total = 0
for k in range(3000000):
    total = total + k % 7
d = {}
print fib(27), sieve(2000000), total
