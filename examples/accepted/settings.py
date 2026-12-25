# Dynamic features (0.9.0): a settings object filled from 'name = value'
# lines, with getattr, setattr, hasattr, dir, __dict__ and eval.
import string

class Settings:
    def __init__(self):
        self.width = 80
        self.verbose = 0

    def show(self):
        for name in dir(self):
            print string.ljust(name, 10), `getattr(self, name)`

lines = [
    'width = 72',
    'title = \'Report\'',
    'margins = (2, 2)',
    'columns = width / 12',
    'verbose = width > 60 and 1',
    'oops = 1 +',
]

s = Settings()
for line in lines:
    i = string.index(line, '=')
    name = string.strip(line[:i])
    try:
        # The value may use the settings read so far.
        value = eval(line[i+1:], s.__dict__)
    except SyntaxError, msg:
        print 'skipped', `name` + ':', msg
        continue
    if not hasattr(s, name):
        print 'new setting:', name
    setattr(s, name, value)

s.show()
print len(s.__dict__), 'settings'
save = s.__dict__.items
print 'methods:', dir(Settings)
