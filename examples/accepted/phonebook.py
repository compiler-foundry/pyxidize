# Dictionaries, tuples and None: compiled in dynamic mode (0.3.0).
book = {}
def add(name, phone, city):
    book[name] = (phone, city)

def lookup(name):
    if book.has_key(name):
        return book[name]
    return None

add('ann', '555-0101', 'Lima')
add('bob', '555-0102', 'Cusco')
add('cy', '555-0103', 'Lima')

print lookup('bob')
print lookup('zed')
r = lookup('ann')
if r != None:
    print 'ann lives in', r[1]

by_city = {}
for name in book.keys():
    city = book[name][1]
    if not by_city.has_key(city):
        by_city[city] = []
    by_city[city].append(name)
print by_city

count = 0
for entry in book.items():
    count = count + 1
print count, 'entries; first is', book.items()[0]
x = len(book)
x = `x` + ' people'
print x
