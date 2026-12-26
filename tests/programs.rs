//! End to end for 0.5.0: classes, the program's own modules, and the
//! built-in modules `string`, `math` and `sys` (dynamic mode, D27).
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of pyxidize (docs/src/language/profile.md).

mod common;
use common::*;

use pyxidize::bindings::BindingSet;

#[test]
fn classes_methods_and_inheritance() {
    // [1.0.1] classobject.c: instance attributes first, then the class and
    // its bases depth first; `__init__` runs on instantiation; `__repr__`
    // is used by print and backquotes.
    let out = run_ok(
        "cls_basic",
        "class Animal:\n    kind = 'animal'\n    def __init__(self, name, sound):\n        self.name = name\n        self.sound = sound\n    def speak(self):\n        return self.name + ' says ' + self.sound\n    def __repr__(self):\n        return '<' + self.kind + ' ' + self.name + '>'\n\
         class Dog(Animal):\n    kind = 'dog'\n    def __init__(self, name):\n        Animal.__init__(self, name, 'woof')\n        self.tricks = []\n    def add(self, t):\n        self.tricks.append(t)\n\
         a = Animal('cat', 'meow')\nd = Dog('rex')\nd.add('sit')\n\
         print a.speak(), '/', d.speak(), d.kind, Animal.kind\n\
         print d.tricks, d, [a, d], `d`, str(a)\n\
         f = a.speak\nprint f(), d.__class__.__name__, a == a, a == d\n\
         Animal.kind = 'beast'\nprint a\n",
    );
    assert_eq!(
        out,
        "cat says meow / rex says woof dog animal\n['sit'] <dog rex> [<animal cat>, <dog rex>] <dog rex> <animal cat>\ncat says meow Dog 1 0\n<beast cat>\n"
    );
}

#[test]
fn class_errors() {
    // [1.0.1] AttributeError with the name; a class with no `__init__`
    // takes no arguments; calling a non-function.
    let out = run_ok(
        "cls_errors",
        "class C:\n    pass\nc = C()\ntry:\n    c.missing\nexcept AttributeError, m:\n    print 'no attribute', m\n\
         try:\n    C(1)\nexcept TypeError, m:\n    print m\n\
         try:\n    x = 3\n    x()\nexcept TypeError, m:\n    print m\n\
         class Bad:\n    def __init__(self):\n        return 1\ntry:\n    Bad()\nexcept TypeError, m:\n    print m\n",
    );
    assert_eq!(
        out,
        "no attribute missing\nthis classobject() takes no arguments\ncall of non-function\n__init__() should return None\n"
    );
}

#[test]
fn functions_as_values() {
    let out = run_ok(
        "fn_values",
        "def twice(fn, x):\n    return fn(fn(x))\ndef inc(n):\n    return n + 1\nops = [inc, twice]\nf = ops[0]\nprint twice(inc, 5), f(1)\n",
    );
    assert_eq!(out, "7 2\n");
}

#[test]
fn own_modules() {
    // [1.0.1] a module's code runs at its first import; `m.x` reads and
    // writes the module's variable; `from m import f` binds the name.
    let shapes = "import math\nunit = 'cm'\ncount = 0\n\
        class Circle:\n    def __init__(self, r):\n        global count\n        count = count + 1\n        self.r = r\n    def area(self):\n        return math.pi * self.r * self.r\n\
        def describe(c):\n    return '%.2f %s2' % (c.area(), unit)\nprint 'shapes loaded'\n";
    let util = "import shapes\ndef biggest(items):\n    best = items[0]\n    for x in items:\n        if x.area() > best.area():\n            best = x\n    return best\n";
    let main = "import shapes\nfrom util import biggest\nimport shapes\n\
        cs = [shapes.Circle(1), shapes.Circle(3)]\nprint shapes.describe(biggest(cs))\n\
        print shapes.count, shapes.unit\nshapes.unit = 'mm'\nprint shapes.describe(cs[0])\n";
    let r = build_and_run_with_modules(
        "mod_own",
        main,
        &[("shapes", shapes), ("util", util)],
        &BindingSet::new(),
    );
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(r.stdout, "shapes loaded\n28.27 cm2\n2 cm\n3.14 mm2\n");
}

#[test]
fn module_errors_are_reported() {
    use pyxidize::events::NoopObserver;
    use pyxidize::{GenOptions, SourceFile};
    let compile = |main: &str, modules: Vec<(&str, &str)>| {
        let source = SourceFile::new("main.py", main);
        let loader = MapLoader(
            modules
                .into_iter()
                .map(|(n, t)| (n.to_string(), t.to_string()))
                .collect(),
        );
        pyxidize::compile_program(
            &source,
            &loader,
            &BindingSet::new(),
            pyxidize::semantics::Mode::Auto,
            &GenOptions::default(),
            &mut NoopObserver,
        )
        .err()
        .map(|d| d.iter().map(|x| x.code).collect::<Vec<_>>())
        .unwrap_or_default()
    };
    // [1.0.1] a module found nowhere is ImportError when the import runs
    // (0.14.0, W311; E528 retired).
    assert!(compile("import nothere\n", vec![]).is_empty());
    // [1.0.1] an import cycle is allowed: the importer sees the part of the
    // module already run (0.12.0, E530 retired).
    assert!(compile("import a\n", vec![("a", "import b\n"), ("b", "import a\n")]).is_empty());
    assert!(compile("import bad\n", vec![("bad", "x = = 1\n")]).contains(&"E531"));
    assert!(compile("from a import zz\n", vec![("a", "x = 1\n")]).contains(&"E529"));
}

#[test]
fn string_module() {
    // [1.0.1] Lib/string.py with the strop replacements.
    let out = run_ok(
        "mod_string",
        "import string\nfrom string import atoi, digits\nw = string.split('  the quick  fox ')\n\
         print w, string.join(w), string.joinfields(w, '-'), string.splitfields('a::b', ':')\n\
         print string.upper('abc'), string.strip('  x  '), atoi('042') + 1, string.atof('2.5'), string.atol('9')\n\
         print string.find('hello', 'l'), string.rfind('hello', 'l'), string.find('hello', 'z'), digits\n\
         print string.zfill('7', 3), string.center('hi', 6) + '|', string.rjust('a', 3), string.ljust('a', 3) + '|'\n\
         try:\n    string.atoi('12x')\nexcept string.atoi_error, v:\n    print 'bad:', v\n\
         try:\n    string.index('abc', 'z')\nexcept ValueError, m:\n    print m\n",
    );
    assert_eq!(
        out,
        "['the', 'quick', 'fox'] the quick fox the-quick-fox ['a', '', 'b']\nABC x 43 2.5 9L\n2 3 -1 0123456789\n007   hi  |   a a  |\nbad: 12x\nsubstring not found\n"
    );
}

#[test]
fn math_and_sys() {
    // [1.0.1] mathmodule.c: domain and range errors; sysmodule.c.
    let out = run_ok(
        "mod_math",
        "import math, sys\nprint math.sqrt(2), math.pi, math.e, math.floor(-2.5), math.frexp(10.0), math.pow(2, 10)\n\
         try:\n    math.log(-1)\nexcept ValueError, m:\n    print m\n\
         try:\n    math.exp(1000)\nexcept OverflowError, m:\n    print m\n\
         print sys.argv[0], len(sys.argv)\n",
    );
    assert_eq!(
        out,
        "1.41421356237 3.14159265359 2.71828182846 -3.0 (0.625, 4) 1024.0\nmath domain error\nmath range error\nmod_math.py 1\n"
    );
    let r = build_and_run(
        "mod_exit",
        "import sys\nprint 'bye'\nsys.exit(2)\n",
        &BindingSet::new(),
    );
    assert_eq!((r.code, r.stdout.as_str()), (Some(2), "bye\n"));
}

#[test]
fn modules_example_matches_expected_output() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/modules");
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    let r = build_and_run_with_modules(
        "example-report",
        &read("report.py"),
        &[("geometry", &read("geometry.py"))],
        &BindingSet::new(),
    );
    assert_eq!(r.code, Some(0), "{}", r.stderr);
    assert_eq!(r.stdout, read("report.expected"));
}
