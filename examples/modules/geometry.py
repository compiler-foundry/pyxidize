# A module of the modules example: shapes and their areas.
import math

shapes_made = 0

class Rect:
    def __init__(self, w, h):
        global shapes_made
        shapes_made = shapes_made + 1
        self.w = w
        self.h = h
    def area(self):
        return self.w * self.h
    def name(self):
        return 'rect %dx%d' % (self.w, self.h)

class Circle:
    def __init__(self, r):
        global shapes_made
        shapes_made = shapes_made + 1
        self.r = r
    def area(self):
        return math.pi * self.r * self.r
    def name(self):
        return 'circle r=%d' % self.r
