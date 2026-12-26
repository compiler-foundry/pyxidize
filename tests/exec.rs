//! `exec`, `execfile` and `compile` (0.14.0, D55): the programs in
//! `conformance/exec` print what a real Python 1.0.1 printed for them
//! (their `.out` files, standard output then standard error).

mod common;
use common::{assert_code, check_auto, repo_root, run_ok};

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
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("exec").join(&name);
    let out = write_and_build(
        &project,
        &dir,
        &mut FsProjectWriter,
        &mut CargoBuildHost::default(),
        BuildProfile::Debug,
    )
    .unwrap_or_else(|e| panic!("{name}: build failed: {e}"));
    // Run where the source is: execfile reads helper.py from there.
    let output = Command::new(&out.binary)
        .current_dir(path.parent().unwrap())
        .output()
        .expect("run binary");
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

fn check(program: &str) {
    let path = repo_root().join("conformance/exec").join(program);
    let expected = std::fs::read_to_string(path.with_extension("out")).unwrap();
    assert_eq!(run(&path), expected, "{program}");
}

#[test]
fn exec_in_the_program_and_in_functions() {
    // Module and function namespaces, def and class in exec'd code,
    // dictionaries, eval, compile, SyntaxError.
    check("basics.py");
}

#[test]
fn execfile_compile_and_run_time_imports() {
    // execfile, compile modes, names exec creates in a function, errors
    // raised in exec'd code, ImportError for a missing module, sys.modules.
    check("files.py");
}

#[test]
fn a_missing_module_is_found_at_run_time() {
    // [1.0.1] import.c: ImportError when the import runs (W311), so
    // `try: import m` / `except ImportError` works; typed mode refuses it.
    let src = "try:\n    import nosuch\nexcept ImportError, v:\n    print v\n";
    assert!(check_auto(src).is_ok());
    assert_code(src, "E410");
    assert_eq!(run_ok("exec_missing", src), "No module named nosuch\n");
}

#[test]
fn exec_needs_the_dynamic_runtime() {
    assert_code("exec 'x = 1'\n", "E410");
    assert!(check_auto("exec 'x = 1' in {}\n").is_ok());
}
