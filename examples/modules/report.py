# The program of the modules example: pyxidize build examples/modules/report.py
import geometry
from geometry import Rect

shapes = [Rect(3, 4), geometry.Circle(2), Rect(1, 1)]
total = 0
for s in shapes:
    print '%-12s %8.2f' % (s.name(), s.area())
    total = total + s.area()
print '%-12s %8.2f' % ('total', total)
print geometry.shapes_made, 'shapes made'
