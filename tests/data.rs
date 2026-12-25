//! End to end for 0.8.0: `regex`, `regsub` and `regex_syntax` (a port of
//! 1.0.1's `regexpr.c`), `struct` and `array` (dynamic mode, D27).
//!
//! - [1.0.1] behaviour read from the Python 1.0.1 sources;
//! - [profile] a choice of pyxidize (docs/src/language/profile.md).

mod common;
use common::*;

fn ok_io(name: &str, src: &str, args: &[&str], stdin: &str) -> String {
    let (r, _) = build_and_run_io(name, src, args, stdin);
    assert_eq!(r.code, Some(0), "stderr: {}", r.stderr);
    r.stdout
}

#[test]
fn regex_match_search_and_groups() {
    // [1.0.1] regexmodule.c: match gives the length or -1, search the
    // position; regs holds the 100 registers of the last success, group()
    // their text, None for a group that did not take part.
    let out = run_ok(
        "data_regex",
        "import regex\n\
         print regex.match('ab*', 'abbbc'), regex.search('b+', 'aabbbcc'), regex.search('x', 'abc')\n\
         p = regex.compile('\\\\(a+\\\\)\\\\(b*\\\\)c')\n\
         print p.search('xxaabbbc'), p.regs[0], p.regs[1], p.regs[2], p.regs[3], len(p.regs)\n\
         print p.group(0), p.group(1), p.group(1, 2), p.group(3), p.last\n\
         print p.search('nothing'), p.regs, p.last\n\
         print p.search('aac', 1), p.match('xac', 1)\n\
         print regex.match('a\\\\|b', 'b'), regex.match('^abc$', 'abc'), regex.match('[^a-c]', 'd')\n\
         print regex.match('[]a]*', ']a]b'), regex.match('a*a', 'aaaa'), regex.match('x\\\\1', 'x')\n\
         print regex.search('\\\\<w', 'a wow'), regex.search('o\\\\>', 'foo bar'), regex.search('o\\\\b', 'foo bar')\n\
         print regex.search('\\\\w+', '  word'), regex.search('\\\\W', 'ab c'), regex.search('x\\\\\\'', 'axx')\n\
         c = regex.compile('hello', regex.casefold)\n\
         print c.search('Say HELLO'), c.translate == regex.casefold\n",
    );
    assert_eq!(
        out,
        "4 2 -1\n2 (2, 8) (2, 4) (4, 7) (-1, -1) 100\naabbbc aa ('aa', 'bbb') None xxaabbbc\n-1 None None\n1 2\n1 3 1\n3 4 -1\n2 2 2\n2 2 2\n4 1\n"
    );
}

#[test]
fn regex_errors_and_limits() {
    // [1.0.1] re_compile_pattern's messages; more than 4100 failure points
    // is "match failure"; group() needs a successful match.
    let out = run_ok(
        "data_regex_errors",
        "import regex\n\
         for pat in ['\\\\(a', 'a\\\\)', 'a\\\\', '[abc', '\\\\0']:\n    try:\n        regex.compile(pat)\n    except regex.error, msg:\n        print msg\n\
         print regex.match('a*', 'a' * 10000), regex.match('\\\\(ab\\\\)*', 'ab' * 3000)\n\
         try:\n    regex.match('\\\\(a\\\\|b\\\\)*', 'ab' * 3000)\nexcept regex.error, msg:\n    print msg\n\
         p = regex.compile('a')\n\
         try:\n    p.group(0)\nexcept regex.error, msg:\n    print msg\n\
         try:\n    p.search('a', 5)\nexcept regex.error, msg:\n    print msg\n",
    );
    assert_eq!(
        out,
        "Badly placed parenthesis\nBadly placed parenthesis\nRegular expression ends prematurely\nRegular expression ends prematurely\nBad match register number\n10000 6000\nmatch failure\ngroup() only valid after successful match/search\nsearch offset out of range\n"
    );
}

#[test]
fn regex_syntax_flags() {
    // [1.0.1] regex.set_syntax switches the Emacs syntax to awk's or
    // grep's, as regex_syntax names them.
    let out = run_ok(
        "data_regex_syntax",
        "import regex\nfrom regex_syntax import *\n\
         print regex.match('(a|b)+', 'abba')\n\
         old = regex.set_syntax(RE_SYNTAX_AWK)\n\
         print old, regex.match('(a|b)+', 'abba'), regex.compile('(x)(y)').match('xy')\n\
         regex.set_syntax(RE_SYNTAX_GREP)\n\
         print regex.match('a+', 'aa'), regex.match('a\\\\+', 'aa')\n\
         regex.set_syntax(old)\nprint regex.match('a+', 'aa')\n",
    );
    // An expression statement prints its value (D4): set_syntax gives
    // the old flags.
    assert_eq!(out, "-1\n0 4 2\n35\n-1 2\n20\n2\n");
}

#[test]
fn regsub_functions() {
    // [1.0.1] Lib/regsub.py: \digit in the replacement is a group, \\ a
    // backslash; gsub skips an empty match next to the last one; split
    // ignores empty matches.
    let out = run_ok(
        "data_regsub",
        "import regsub, regex\n\
         print regsub.sub('a', 'A', 'banana'), regsub.gsub('a', 'A', 'banana'), regsub.sub('x', 'y', 'abc')\n\
         print regsub.gsub('\\\\([a-z]+\\\\)@\\\\([a-z]+\\\\)', '\\\\2 at \\\\1', 'me@home you@work')\n\
         print regsub.gsub('', '-', 'abc'), regsub.gsub('x*', '-', 'abc'), regsub.gsub('o', '\\\\\\\\', 'foo')\n\
         print regsub.split('a,b;;c', '[,;]'), regsub.split('abc', ''), regsub.split('  two  words ', '[ ]+')\n\
         print regsub.sub(regex.compile('[0-9]+'), '#', 'room 101'), regsub.gsub('b', '\\\\q', 'abc')\n",
    );
    assert_eq!(
        out,
        "bAnana bAnAnA abc\nhome at me work at you\n-a-b-c- -a-b-c- f\\\\\\\\\n['a', 'b', '', 'c'] ['abc'] ['', 'two', 'words', '']\nroom # a\\\\qc\n"
            .replace("\\\\", "\\")
    );
}

#[test]
fn struct_pack_and_unpack() {
    // [1.0.1] structmodule.c: native sizes and alignment; ints for b h i l,
    // a one-character string for c, floats only for f and d.
    let out = run_ok(
        "data_struct",
        "import struct\n\
         print struct.calcsize('h'), struct.calcsize('hh'), struct.calcsize('ch'), struct.calcsize('3c'), struct.calcsize('cd')\n\
         s = struct.pack('hhi', 1, -2, 70000)\n\
         print len(s), struct.unpack('hhi', s)\n\
         print struct.unpack('4b', struct.pack('4b', 1, -2, 255, 128)), struct.unpack('h', struct.pack('h', 65537))\n\
         print struct.unpack('cxd', struct.pack('cxd', 'z', 2.5)), struct.unpack('f', struct.pack('f', 0.1))\n\
         for args in [('h', 1.5), ('ii', 1), ('i', 1, 2), ('q', 1), ('c', 'ab'), ('d', 1)]:\n    try:\n        apply(struct.pack, args)\n    except struct.error, msg:\n        print msg\n\
         try:\n    struct.unpack('i', 'ab')\nexcept struct.error, msg:\n    print msg\n",
    );
    assert_eq!(
        out,
        "2 4 4 3 16\n8 (1, -2, 70000)\n(1, -2, -1, -128) (1,)\n('z', 2.5) (0.10000000149,)\nbad argument type to pack\ninsufficient arguments to pack\ntoo many arguments for pack fmt\nbad char in fmt\nbad argument type to pack\nbad argument type to pack\nunpack str size does not match fmt\n"
    );
}

#[test]
fn arrays() {
    // [1.0.1] arraymodule.c: typed items, the sequence operations, and
    // the methods append insert reverse byteswap tolist tostring fromlist
    // fromstring tofile fromfile.
    let out = ok_io(
        "data_array",
        "import array\n\
         a = array.array('i', [1, 2, 3])\na.append(4)\na.insert(0, 0)\n\
         print a, len(a), a[1], a[-1], a[1:3], a.typecode, 3 in a\n\
         a[0] = 10\ndel a[1]\nprint a, a.tolist()\n\
         for x in a:\n    print x,\nprint\n\
         b = array.array('c', 'hello')\n\
         print b, b.tostring(), b[1], b + array.array('c', '!'), b * 2, array.array('d')\n\
         d = array.array('d')\nd.fromlist([1.5, 2])\nd.fromstring(d.tostring())\nprint d\n\
         print array.array('h', [1, 2]) == array.array('h', [1, 2]), array.array('b') < array.array('b', [1])\n\
         e = array.array('h', [1, 256])\ne.byteswap()\nprint e, array.array('b', [200])\n\
         f = array.array('l', [7, 8, 9])\nf[1:2] = array.array('l', [0, 0])\ndel f[:1]\nf.reverse()\nprint f\n\
         array.array('i', [5, 6, 7]).tofile(open('n.bin', 'w'))\n\
         g = array.array('i')\ng.fromfile(open('n.bin', 'r'), 3)\nprint g\n\
         try:\n    g.fromfile(open('n.bin', 'r'), 4)\nexcept EOFError, msg:\n    print msg, len(g)\n\
         try:\n    array.array('i', [1.5])\nexcept TypeError, msg:\n    print msg\n\
         try:\n    array.array('q')\nexcept ValueError, msg:\n    print msg\n\
         try:\n    a + b\nexcept TypeError, msg:\n    print msg\n\
         try:\n    a[9]\nexcept IndexError, msg:\n    print msg\n",
        &[],
        "",
    );
    assert_eq!(
        out,
        "array('i', [0, 1, 2, 3, 4]) 5 1 4 array('i', [1, 2]) i 1\n\
         array('i', [10, 2, 3, 4]) [10, 2, 3, 4]\n\
         10 2 3 4\n\
         array('c', 'hello') hello e array('c', 'hello!') array('c', 'hellohello') array('d')\n\
         array('d', [1.5, 2.0, 1.5, 2.0])\n\
         1 1\n\
         array('h', [256, 1]) array('b', [-56])\n\
         array('l', [9, 0, 0])\n\
         array('i', [5, 6, 7])\n\
         not enough items in file 6\n\
         array item must be integer\n\
         bad typecode (must be c, b, h, l, f or d)\n\
         illegal argument type for built-in operation\n\
         array index out of range\n"
    );
}

#[test]
fn the_grep_example() {
    // examples/cli/grep.py: regex, casefold, getopt and files.
    let src = std::fs::read_to_string(repo_root().join("examples/cli/grep.py")).unwrap();
    let (r, _) = build_and_run_io(
        "example-grep",
        &src,
        &["-in", "hello"],
        "Hello\nworld\nHELLO there\n",
    );
    assert_eq!(r.stdout, "1:Hello\n3:HELLO there\n");
    assert_eq!(r.code, Some(0));
    let bin = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("e2e/example-grep/target/debug/example-grep");
    let out = std::process::Command::new(&bin)
        .args(["-v", "\\(o\\|e\\)"])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let out = std::process::Command::new(&bin)
        .arg("\\(")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        "grep: bad pattern: Badly placed parenthesis\n"
    );
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn checked_at_compile_time() {
    assert_code("import regex\nprint regex.match('a')\n", "E406");
    assert_code("import regsub\nprint regsub.sub('a', 'b')\n", "E406");
    assert_code("import struct\nprint struct.pack()\n", "E406");
    assert_code("import array\nx = array.array('i')\n", "E410");
    assert!(check_auto("import regex\np = regex.compile('a')\nprint p.search('ba')\n").is_ok());
}
