# Valid Python 1.0.1 that is outside the 0.14.0 profile: eval and input
# can be called, but not passed around as values.
f = eval
print f('1 + 2')
