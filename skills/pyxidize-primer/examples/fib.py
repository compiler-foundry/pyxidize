# Fibonacci numbers, iterative and recursive.

def fib(n):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)

def fib_iter(n):
    a = 0
    b = 1
    i = 0
    while i < n:
        t = a + b
        a = b
        b = t
        i = i + 1
    return a

i = 0
while i <= 10:
    print fib(i),
    i = i + 1
print
print 'fib_iter(90) =', fib_iter(90)
