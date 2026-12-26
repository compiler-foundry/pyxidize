# A module for modules.py (Pyxidize 0.13.0).
access secret: private
secret = 's'
access counter: public read, private
counter = 0
def bump():
	global counter
	counter = counter + 1
def peek(): return secret
access *: public read
shown = 'v'
def later(): return 'later'
