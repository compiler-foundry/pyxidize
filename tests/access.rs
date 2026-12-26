//! The `access` statement (0.13.0): the programs in `conformance/access`
//! print what a real Python 1.0.1 printed for them (their `.out` files,
//! standard output then standard error), plus the compile-time parts.

mod common;
use common::{codes, repo_root};

use std::path::Path;
use std::process::Command;

use pyxidize::bindings::BindingSet;
use pyxidize::events::NoopObserver;
use pyxidize::host::{
    BuildProfile, CargoBuildHost, FsModuleLoader, FsProjectWriter, write_and_build,
};
use pyxidize::{GenOptions, SourceFile};

fn run(path: &Path) -> String {
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let source = SourceFile::new(
        path.to_string_lossy().into_owned(),
        std::fs::read_to_string(path).unwrap(),
    );
    let loader = FsModuleLoader {
        dir: path.parent().unwrap().to_path_buf(),
        path: Vec::new(),
    };
    let project = pyxidize::compile_program(
        &source,
        &loader,
        &BindingSet::new(),
        pyxidize::semantics::Mode::Auto,
        &GenOptions::default(),
        &mut NoopObserver,
    )
    .unwrap_or_else(|d| panic!("{name}: rejected: {:?}", d.iter().map(|d| d.code).collect::<Vec<_>>()));
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("access").join(&name);
    let out = write_and_build(
        &project,
        &dir,
        &mut FsProjectWriter,
        &mut CargoBuildHost::default(),
        BuildProfile::Debug,
    )
    .unwrap_or_else(|e| panic!("{name}: build failed: {e}"));
    // Run where the source is, so that tracebacks show its lines.
    let output = Command::new(&out.binary)
        .current_dir(path.parent().unwrap())
        .output()
        .expect("run binary");
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

fn check(program: &str) {
    let path = repo_root().join("conformance/access").join(program);
    let expected = std::fs::read_to_string(path.with_extension("out")).unwrap();
    let got = run(&path);
    if got != expected {
        let first = expected
            .lines()
            .zip(got.lines())
            .find(|(a, b)| a != b)
            .map(|(a, b)| format!("1.0.1:    {a}\npyxidize: {b}"))
            .unwrap_or_else(|| format!("lengths differ:\n{got}"));
        panic!("{program}: {first}");
    }
}

#[test]
fn class_and_instance_attributes_match_python_1_0_1() {
    check("classes.py");
}

#[test]
fn module_variables_and_names_match_python_1_0_1() {
    check("modules.py");
}

#[test]
fn access_parses_and_needs_dynamic_mode() {
    let src = "access x, y: private, public read\naccess *: protected\nx = 1\n";
    let m = pyxidize::parse(&SourceFile::new("t.py", src), &mut NoopObserver).unwrap();
    assert_eq!(m.body.len(), 3);
    // Typed mode cannot hold access objects: auto mode compiles it in
    // dynamic mode.
    assert!(codes(src).contains(&"E410"));
    let auto = common::check_auto(src).expect("compiles in dynamic mode");
    assert!(auto.uses_access);
}

#[test]
fn a_bad_access_type_is_a_warning() {
    let src = "class C:\n    access x: privat\n";
    let m = common::check_auto(src).expect("compiles");
    let w: Vec<_> = m.warnings.iter().map(|d| (d.code, d.message.clone())).collect();
    assert_eq!(w, vec![("W310", "bad access type `privat`".to_string())]);
}

#[test]
fn access_needs_a_colon_and_names() {
    assert!(!codes("access x\n").is_empty());
    assert!(!codes("access : private\n").is_empty());
    assert!(!codes("access x: \n").is_empty());
    // `access` is a keyword in 1.0.1.
    assert!(!codes("access = 1\n").is_empty());
}
