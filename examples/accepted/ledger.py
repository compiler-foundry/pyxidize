# Exceptions, floats, long integers and % formatting (0.4.0, dynamic mode).
InsufficientFunds = 'InsufficientFunds'

accounts = {}

def open_account(name, amount):
    accounts[name] = amount * 1.0

def withdraw(name, amount):
    if not accounts.has_key(name):
        raise KeyError, name
    if amount > accounts[name]:
        raise InsufficientFunds, (name, accounts[name])
    accounts[name] = accounts[name] - amount

open_account('ann', 120)
open_account('bob', 15.5)

requests = [('ann', 50), ('bob', 20), ('cy', 5)]
for r in requests:
    try:
        withdraw(r[0], r[1])
        print '%-4s took %6.2f, left %8.2f' % (r[0], r[1], accounts[r[0]])
    except InsufficientFunds, info:
        print '%-4s has only %.2f' % info
    except KeyError, who:
        print 'no account for', who

def interest(balance, rate, years):
    for i in range(years):
        balance = balance * (1 + rate)
    return balance

print 'after 10 years: %.2f' % interest(accounts['ann'], 0.05, 10)

# Exact arithmetic with long integers: 30 factorial.
f = 1L
for i in range(1, 31):
    f = f * i
print '30! =', f
print 'digits:', len(`f`) - 1

try:
    print 1 / 0
except ZeroDivisionError, msg:
    print 'caught:', msg
