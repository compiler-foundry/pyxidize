//! Generation is deterministic and keeps a map back to the source.

mod common;
use common::*;

use pyxidize::events::{CollectingObserver, NoopObserver};
use pyxidize::{GenOptions, SourceFile};

const PROGRAM: &str = "\
total = 0
def add(a, b):
    global total
    total = total + a
    return a + b
def shout(s):
    return s * 2
x = add(1, 2)
print x, shout('hey'), total
";

#[test]
fn same_input_gives_identical_files() {
    let source = SourceFile::new("det.py", PROGRAM);
    let bindings = fixture_bindings();
    let a = pyxidize::compile(
        &source,
        &bindings,
        &GenOptions::default(),
        &mut NoopObserver,
    )
    .unwrap();
    let mut obs = CollectingObserver::new();
    let b = pyxidize::compile(&source, &bindings, &GenOptions::default(), &mut obs).unwrap();
    assert_eq!(a, b);
    assert!(!obs.events.is_empty());
}

#[test]
fn source_map_points_back_to_python_lines() {
    let source = SourceFile::new("det.py", PROGRAM);
    let p = pyxidize::compile(
        &source,
        &Default::default(),
        &GenOptions::default(),
        &mut NoopObserver,
    )
    .unwrap();
    let main = p.main_rs();
    let lines: Vec<&str> = main.lines().collect();
    for e in &p.source_map.entries {
        // The line before each mapped line is the `// py N:` comment.
        let comment = lines[e.rust_line - 2];
        assert!(
            comment
                .trim_start()
                .starts_with(&format!("// py {}:", e.py_line)),
            "{comment}"
        );
    }
    assert!(p.source_map.entries.iter().any(|e| e.kind == "function"));
    let json = p.file("pyxidize-map.json").unwrap();
    assert!(json.contains("\"py_line\""));
}

#[test]
fn generated_rust_is_readable() {
    let source = SourceFile::new("det.py", PROGRAM);
    let p = pyxidize::compile(
        &source,
        &Default::default(),
        &GenOptions::default(),
        &mut NoopObserver,
    )
    .unwrap();
    let main = p.main_rs();
    assert!(main.contains("fn add(cx: &mut Ctx, a: i64, b: i64) -> PyResult<i64> {"));
    assert!(main.contains("fn shout(cx: &mut Ctx, s: String) -> PyResult<String> {"));
    assert!(main.contains("total: Option<i64>,"));
    assert!(main.contains("// py 4: total = total + a"));
    assert_eq!(p.package, "det");
    assert!(p.file("Cargo.toml").unwrap().contains("name = \"det\""));
}

#[test]
fn events_cover_every_stage() {
    let source = SourceFile::new("det.py", "print gcd(4, 6)\n");
    let mut obs = CollectingObserver::new();
    pyxidize::compile(
        &source,
        &fixture_bindings(),
        &GenOptions::default(),
        &mut obs,
    )
    .unwrap();
    for kind in [
        "parsing_completed",
        "binding_resolved",
        "representation_selected",
        "generation_completed",
    ] {
        assert!(obs.of_kind(kind).next().is_some(), "missing {kind}");
    }
    let source = SourceFile::new("det.py", PROGRAM);
    let mut obs = CollectingObserver::new();
    pyxidize::compile(
        &source,
        &Default::default(),
        &GenOptions::default(),
        &mut obs,
    )
    .unwrap();
    for kind in ["type_resolved", "function_analysis_completed"] {
        assert!(obs.of_kind(kind).next().is_some(), "missing {kind}");
    }
}
