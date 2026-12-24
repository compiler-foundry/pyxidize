# Functions as values (0.6.0): lambda, map, filter, reduce, apply, *args,
# tuple parameters, unpacking and del, in the style of 1994 scripts.
import string

def compose(f, g):
    # No nested scopes in 1.0.1: the inner function gets f and g as data.
    return (f, g)

def call(pair, x):
    f, g = pair
    return f(g(x))

def total(*numbers):
    return reduce(lambda a, b: a + b, numbers, 0)

def norm1((x, y)):
    return abs(x) + abs(y)

stock = [('apples', 12, 0.5), ('pears', 0, 0.75), ('figs', 30, 0.25)]

# Unpacking in a for loop and in assignments.
for name, count, price in stock:
    print string.ljust(name, 8), count, price
in_stock = filter(lambda (name, count, price): count > 0, stock)
names = map(lambda item: item[0], in_stock)
print 'in stock:', string.joinfields(names, ', ')
value = reduce(lambda acc, (name, count, price): acc + count * price, stock, 0.0)
print 'stock value: %.2f' % value

# Sorting with a comparison function.
def by_count(a, b):
    return a[1] - b[1]
stock.sort(by_count)
print map(lambda (name, count, price): name, stock)

# *args and apply.
print total(), total(1, 2, 3), apply(total, (10, 20))
print map(norm1, [(3, -4), (-1, 1)])

# Built-ins and module functions as values; map with several lists.
print map(len, names), map(string.upper, names)
print map(None, [1, 2, 3], ['one', 'two'])
shout = compose(string.upper, string.strip)
print call(shout, '  quiet  ')

# Swapping and deleting.
a, b = 'first', 'second'
a, b = b, a
print a, b
del stock[0], names[1:]
print len(stock), names
