//! Tokenizer and parser behaviour: indentation, syntax errors and
//! constructs outside the profile.

mod common;
use common::*;

use pyxidize::SourceFile;
use pyxidize::events::{CollectingObserver, CompilerEvent};

#[test]
fn inconsistent_dedent() {
    assert_code("if 1:\n        x = 1\n    y = 2\n", "E104");
}

#[test]
fn missing_indented_block() {
    assert_code("if 1:\nx = 1\n", "E209");
}

#[test]
fn unexpected_indent() {
    assert_code("x = 1\n    y = 2\n", "E206");
}

#[test]
fn tabs_and_spaces_follow_tabsize_eight() {
    // Python 1.0.1: a tab moves to the next multiple of 8, so a tab and
    // eight spaces are the same indentation.
    ok("if 1:\n\tx = 1\n        y = 2\n");
}

#[test]
fn blank_and_comment_lines_are_ignored() {
    ok("# header\n\nx = 1  # trailing\n\n    # indented comment\nprint x\n");
}

#[test]
fn backslash_and_brackets_join_lines() {
    ok("x = 1 + \\\n    2\ny = (x +\n     3)\nprint x, y\n");
}

#[test]
fn semicolons_separate_statements() {
    ok("x = 1; y = 2; print x + y;\n");
}

#[test]
fn single_line_suites() {
    ok("x = 3\nif x > 2: print 'big'\nelse: print 'small'\n");
}

#[test]
fn syntax_error_has_location() {
    let src = "x = (1 +\n";
    let source = SourceFile::new("t.py", src);
    let err = pyxidize::check(
        &source,
        &pyxidize::bindings::BindingSet::new(),
        &mut pyxidize::events::NoopObserver,
    )
    .unwrap_err();
    let first = err.iter().next().unwrap();
    assert!(first.span.line >= 1);
    assert!(err.render(&source).contains("t.py:"));
}

#[test]
fn modern_syntax_is_not_python_1() {
    assert_code("x = 2 ** 3\n", "E204");
    assert_code("x = 1\nx += 1\n", "E203");
    assert_code("print 'a' 'b'\n", "E210");
}

#[test]
fn unsupported_constructs_are_named() {
    assert_code("class C:\n    pass\n", "E410");
    // Classes need dynamic mode, which runs any class body anywhere (0.11.0).
    assert_code("class C:\n    print 1\n", "E410");
    assert_code("def f():\n    class C:\n        pass\n", "E410");
    assert_code("try:\n    pass\nexcept:\n    pass\n", "E410");
    assert_code("import sys\n", "E410");
    // A module found nowhere is ImportError at run time (0.14.0, W311).
    assert_code("import mymodule\n", "E410");
    assert_code("def f():\n    import sys\n", "E410");
    assert_code("raise 'oops'\n", "E410");
    assert_code(
        "try:\n    pass\nexcept:\n    pass\nexcept E:\n    pass\n",
        "E213",
    );
    assert_code("x = 1, 2\n", "E410");
    assert_code("a, b = 1, 2\n", "E410");
    assert_code("x = 1.5\n", "E410");
    assert_code("x = 10L\n", "E410");
    assert_code("x = 1.0\nprint 1 | 2\n", "E410");
    assert_code("f = lambda x: x\n", "E410");
    assert_code("x = 1\ny = x.real\n", "E410");
    assert_code("if 1 is 2: pass\n", "E410");
    assert_code("x = []\nfor i, j in x:\n    pass\n", "E410");
    // Any `for` target since 0.11.0; typed mode asks for dynamic mode.
    assert_code("x = [0]\ny = [1]\nfor x[0] in y:\n    pass\n", "E410");
    assert_code("x = 1\ndel x\n", "E410");
    assert_code("exec 'x = 1'\n", "E410");
    assert_code("def f(*args):\n    pass\n", "E410");
    assert_code("def f((a, b)):\n    pass\n", "E410");
    assert_code("f = len\n", "E410");
    assert_code("x = map(len, [])\n", "E410");
    // map is a value since 0.11.0 (dynamic mode); eval still is not.
    assert_code("y = map\n", "E410");
    assert_code("y = input\n", "E524");
}

#[test]
fn several_errors_are_reported_in_one_run() {
    let found = codes("x = 2 ** 3\nx += 1\nprint 09\n");
    assert!(found.contains(&"E204"));
    assert!(found.contains(&"E203"));
    assert!(found.contains(&"E503"));
}

#[test]
fn unsupported_constructs_produce_events() {
    // Every 1.0.1 statement parses since 0.14.0 (`access` since 0.13.0,
    // `exec` since 0.14.0); what is left is refused by analysis.
    let source = SourceFile::new("t.py", "access x: public\nexec 'y' in {}, {}\n");
    let mut obs = CollectingObserver::new();
    let _ = pyxidize::parse(&source, &mut obs);
    assert_eq!(obs.of_kind("unsupported_construct").count(), 0);
    let source = SourceFile::new("t.py", "f = eval\n");
    let mut obs = CollectingObserver::new();
    let _ = pyxidize::check(&source, &pyxidize::bindings::BindingSet::new(), &mut obs);
    let events: Vec<&CompilerEvent> = obs.of_kind("unsupported_construct").collect();
    assert_eq!(events.len(), 1);
    match events[0] {
        CompilerEvent::UnsupportedConstruct { location, .. } => {
            assert_eq!((location.line, location.column), (1, 5));
        }
        _ => unreachable!(),
    }
}

#[test]
fn integer_literals() {
    ok("print 0x7fffffffffffffff, 0777, 9223372036854775807\n");
    assert_code("print 9223372036854775808\n", "E106");
    // [1.0.1] parsenumber reads 0-literals with strtoul: they wrap (0.14.0).
    ok("print 0xffffffffffffffff, 01777777777777777777777\n");
    assert_code("print 09\n", "E503");
}

#[test]
fn parse_tree_is_inspectable() {
    let source = SourceFile::new("t.py", "def f(a, b):\n    return a + b\n");
    let module = pyxidize::parse(&source, &mut pyxidize::events::NoopObserver).unwrap();
    let f = module.functions().next().unwrap();
    assert_eq!(f.name.id, "f");
    assert_eq!(f.params.len(), 2);
    let json = serde_json::to_string(&module).unwrap();
    assert!(json.contains("\"kind\":\"return\""));
}

#[test]
fn sequences_and_for_loops_parse() {
    for src in [
        "x = [1, 2, 3,]\n",
        "x = []\nx.append(1)\n",
        "s = 'abc'\nprint s[0], s[-1], s[1:], s[:2], s[:], s[1:2]\n",
        "x = [1]\nx[0] = 2\nx[1:] = [3]\nx[:] = []\n",
        "x = [1]\nx.append(2)\nprint x.index(2)\n",
        "for i in range(3):\n    print i\nelse:\n    print 'done'\n",
        "for c in 'abc': print c\n",
        "print `1 + 2`\n",
        "print 1 in [1], 2 not in [1]\n",
        "g = [[1]]\nprint g[0][0]\n",
    ] {
        ok(src);
    }
}

#[test]
fn sequence_syntax_errors() {
    assert_code("x = [1]\nx.append = 2\n", "E410");
    assert_code("x = [1]\nx.append(1) = 2\n", "E208");
    assert_code("for i in range(3) print i\n", "E205");
    assert_code("for i range(3):\n    pass\n", "E205");
    assert_code("x = [1]\nprint x[1, 2]\n", "E205");
}

#[test]
fn backquote_after_a_comma() {
    // [1.0.1] Grammar: a backquote after a comma starts the next item
    // (Demo/cwilib/form.py: `(type, `detail`)`).
    assert!(check_auto("x = 3\nprint '%d %s' % (x, `x`)\nt = 5, `6`\n").is_ok());
}
