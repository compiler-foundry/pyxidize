import rotor
r = rotor.newrotor('key')
c = r.encrypt('Hello, rotor world! \377\000\001')
print `c`
print `r.decrypt(c)`
r2 = rotor.newrotor('another key \350', 3)
a = r2.encrypt('abc')
b = r2.encryptmore('def')
print `a`, `b`
print `r2.decrypt(a)`, `r2.decryptmore(b)`
r2.setkey('zz')
print `r2.encrypt('same text')`, `rotor.newrotor('zz', 3).encrypt('same text')`
r2.setkey(5)
print `rotor.newrotor('').encrypt('x' * 20)`
print `rotor.newrotor('a\000b').encrypt('nul')`, `rotor.newrotor('a').encrypt('nul')`
print type(r), r.__methods__
long = rotor.newrotor('long', 12)
t = ''
for i in range(256): t = t + chr(i)
e = long.encrypt(t)
print `e[:40]`, long.decrypt(e) == t
