#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use pyxidize::bindings::{BindingSet, ExternalCrate};
use pyxidize::events::NoopObserver;
use pyxidize::host::{BuildProfile, CargoBuildHost, FsProjectWriter, write_and_build};
use pyxidize::semantics::{TypedModule, ValueType};
use pyxidize::{Diagnostics, GenOptions, SourceFile};

/// Checks a program in typed mode, where type problems are errors.
pub fn check(src: &str) -> Result<TypedModule, Diagnostics> {
    let source = SourceFile::new("test.py", src);
    let module = pyxidize::parse(&source, &mut NoopObserver)?;
    pyxidize::semantics::analyze_with(
        &module,
        &BindingSet::new(),
        pyxidize::semantics::Mode::Typed,
        &mut NoopObserver,
    )
}

/// Checks a program in auto mode (the default).
pub fn check_auto(src: &str) -> Result<TypedModule, Diagnostics> {
    let source = SourceFile::new("test.py", src);
    pyxidize::check(&source, &BindingSet::new(), &mut NoopObserver)
}

/// Error codes for a program that must fail.
pub fn codes(src: &str) -> Vec<&'static str> {
    match check(src) {
        Ok(_) => panic!("expected diagnostics for:\n{src}"),
        Err(d) => d.iter().map(|d| d.code).collect(),
    }
}

pub fn assert_code(src: &str, code: &str) {
    let found = codes(src);
    assert!(
        found.contains(&code),
        "expected {code}, found {found:?} for:\n{src}"
    );
}

pub fn ok(src: &str) -> TypedModule {
    match check(src) {
        Ok(m) => m,
        Err(d) => panic!("unexpected diagnostics:\n{d}\nfor:\n{src}"),
    }
}

pub fn param_type(m: &TypedModule, func: &str, param: &str) -> ValueType {
    let f = m
        .functions
        .iter()
        .find(|f| f.name == func)
        .expect("function");
    f.params
        .iter()
        .find(|p| p.name == param)
        .expect("param")
        .ty
        .clone()
}

pub fn return_type(m: &TypedModule, func: &str) -> ValueType {
    m.functions
        .iter()
        .find(|f| f.name == func)
        .expect("function")
        .returns
        .clone()
}

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn fixture_bindings() -> BindingSet {
    let mut set = BindingSet::new();
    let path = repo_root().join("fixtures/fixture-math");
    set.add_crate(ExternalCrate::path(
        "fixture-math",
        path.to_string_lossy().into_owned(),
    ))
    .unwrap();
    set.bind(
        "gcd",
        "fixture_math::gcd",
        vec![ValueType::Int, ValueType::Int],
        ValueType::Int,
    )
    .unwrap();
    set
}

pub struct Run {
    pub stdout: String,
    /// The bytes written to standard output.
    pub raw: Vec<u8>,
    pub stderr: String,
    pub code: Option<i32>,
}

/// Compiles, builds (debug) and runs a program. `name` must be unique
/// across tests; it names the project directory and the package.
pub fn build_and_run(name: &str, src: &str, bindings: &BindingSet) -> Run {
    build_and_run_with_modules(name, src, &[], bindings)
}

/// Module sources by name, for programs that import their own modules.
pub struct MapLoader(pub Vec<(String, String)>);

impl pyxidize::linker::ModuleLoader for MapLoader {
    fn load(&self, name: &str) -> Option<SourceFile> {
        self.0
            .iter()
            .find(|(n, _)| n == name)
            .map(|(n, text)| SourceFile::new(format!("{n}.py"), text.clone()))
    }
}

/// Like [`build_and_run`], with modules the program can import.
pub fn build_and_run_with_modules(
    name: &str,
    src: &str,
    modules: &[(&str, &str)],
    bindings: &BindingSet,
) -> Run {
    let source = SourceFile::new(format!("{name}.py"), src);
    let loader = MapLoader(
        modules
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect(),
    );
    let project = pyxidize::compile_program(
        &source,
        &loader,
        bindings,
        pyxidize::semantics::Mode::Auto,
        &GenOptions::default(),
        &mut NoopObserver,
    )
    .unwrap_or_else(|d| panic!("compile failed:\n{}", d.render(&source)));
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("e2e")
        .join(name);
    // A previous run of the tests leaves a pyxidize-generated directory,
    // which the writer reuses.
    let out = write_and_build(
        &project,
        &dir,
        &mut FsProjectWriter,
        &mut CargoBuildHost::default(),
        BuildProfile::Debug,
    )
    .unwrap_or_else(|e| panic!("build failed: {e}\n--- main.rs ---\n{}", project.main_rs()));
    let output = Command::new(&out.binary).output().expect("run binary");
    run_of(output)
}

fn run_of(output: std::process::Output) -> Run {
    Run {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        raw: output.stdout.clone(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        code: output.status.code(),
    }
}

/// Builds a program and runs it in `dir` (created empty) with arguments
/// and standard input (0.7.0: files, `sys.argv`, `raw_input`).
pub fn build_and_run_io(name: &str, src: &str, args: &[&str], stdin: &str) -> (Run, PathBuf) {
    use std::io::Write;
    let source = SourceFile::new(format!("{name}.py"), src);
    let project = pyxidize::compile_program(
        &source,
        &MapLoader(Vec::new()),
        &BindingSet::new(),
        pyxidize::semantics::Mode::Auto,
        &GenOptions::default(),
        &mut NoopObserver,
    )
    .unwrap_or_else(|d| panic!("compile failed:\n{}", d.render(&source)));
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e");
    let out = write_and_build(
        &project,
        &root.join(name),
        &mut FsProjectWriter,
        &mut CargoBuildHost::default(),
        BuildProfile::Debug,
    )
    .unwrap_or_else(|e| panic!("build failed: {e}\n--- main.rs ---\n{}", project.main_rs()));
    let work = root.join(format!("{name}-work"));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let mut child = Command::new(&out.binary)
        .args(args)
        .current_dir(&work)
        .env("TZ", "UTC")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run binary");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    (run_of(child.wait_with_output().unwrap()), work)
}

pub fn run_ok(name: &str, src: &str) -> String {
    let r = build_and_run(name, src, &BindingSet::new());
    assert_eq!(r.code, Some(0), "stderr: {}", r.stderr);
    r.stdout
}
