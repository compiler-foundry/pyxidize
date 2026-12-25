d = {}
def integrate(steps):
    x = 0.0
    v = 1.0
    dt = 0.001
    i = 0
    while i < steps:
        a = -x
        v = v + a * dt
        x = x + v * dt
        i = i + 1
    return x
print integrate(5000000)
