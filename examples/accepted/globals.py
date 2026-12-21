# Module variables shared with functions, and the `global` statement.
counter = 0

def bump(by):
    global counter
    counter = counter + by
    return counter

def report():
    print 'counter is', counter

# In Python 1.0.1 an expression statement prints its value unless it is None,
# so these two calls print 5 and 3.
bump(5)
bump(-2)
report()
