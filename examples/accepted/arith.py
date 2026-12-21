# Integer arithmetic as Python 1.0.1 defines it: floor division and a
# remainder that takes the sign of the divisor.
print 7 / 2, 7 % 2
print -7 / 2, -7 % 2
print 7 / -2, 7 % -2
print -7 / -2, -7 % -2
print 0x1F, 017, -(3)
x = 1 < 2 < 3
print x, 3 < 2, not 0, not 5
print 0 or 7, 4 and 0, 2 and 9
if 1 <> 2 and 2 != 3:
    print 'not equal'
