# Classes, inheritance and the string module (0.5.0, dynamic mode).
import string

class Account:
    count = 0
    def __init__(self, owner, balance):
        Account.count = Account.count + 1
        self.owner = owner
        self.balance = balance
        self.history = []
    def deposit(self, amount):
        self.balance = self.balance + amount
        self.history.append(('deposit', amount))
    def withdraw(self, amount):
        if amount > self.balance:
            raise 'InsufficientFunds', self.owner
        self.balance = self.balance - amount
        self.history.append(('withdraw', amount))
    def __repr__(self):
        return '<%s: %.2f>' % (self.owner, self.balance)

class Savings(Account):
    def __init__(self, owner, balance, rate):
        Account.__init__(self, owner, balance)
        self.rate = rate
    def add_interest(self):
        self.deposit(self.balance * self.rate)

accounts = [Account('ann', 100), Savings('bob', 200.0, 0.05)]
accounts[0].deposit(50)
accounts[1].add_interest()
try:
    accounts[0].withdraw(500)
except 'InsufficientFunds', who:
    print 'not enough money:', who

for a in accounts:
    print string.ljust(a.owner, 6), a, len(a.history), 'operations'
print accounts, Account.count, 'accounts'
print string.joinfields(string.split('a  b c'), '+')
