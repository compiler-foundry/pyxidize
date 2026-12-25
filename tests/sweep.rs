//! The operator sweep (0.11.0): about 12,000 small Python 1.0.1 programs'
//! worth of cases, every operator and many built-ins applied to every pair
//! of sample values, compared with the output of a real 1.0.1.
//!
//! `conformance/sweep/*.py` and their `.out` files are written by
//! `tools/sweep/gen.py` and by running them with the 1.0.1 interpreter that
//! `tools/build-python-1.0.1.sh` builds. Building 55 programs takes a while,
//! so the test is ignored by default:
//!
//! ```text
//! cargo test --test sweep -- --ignored
//! ```

mod common;
use common::repo_root;

use std::path::Path;
use std::process::Command;

use pyxidize::bindings::BindingSet;
use pyxidize::events::NoopObserver;
use pyxidize::host::{
    BuildProfile, CargoBuildHost, FsModuleLoader, FsProjectWriter, write_and_build,
};
use pyxidize::{GenOptions, SourceFile};

fn run(path: &Path) -> Result<String, String> {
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
    .map_err(|d| format!("{name}: rejected: {:?}", d.iter().map(|d| d.code).collect::<Vec<_>>()))?;
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sweep").join(&name);
    let out = write_and_build(
        &project,
        &dir,
        &mut FsProjectWriter,
        &mut CargoBuildHost::default(),
        BuildProfile::Debug,
    )
    .map_err(|e| format!("{name}: build failed: {e}"))?;
    let output = Command::new(&out.binary).output().expect("run binary");
    let _ = std::fs::remove_dir_all(&dir);
    Ok(String::from_utf8_lossy(&output.stdout).into_owned()
        + &String::from_utf8_lossy(&output.stderr))
}

#[test]
#[ignore = "builds 55 programs; run with --ignored"]
fn operator_sweep_matches_python_1_0_1() {
    let dir = repo_root().join("conformance/sweep");
    let mut programs: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "py"))
        .collect();
    programs.sort();
    let mut problems = Vec::new();
    for p in &programs {
        let expected = std::fs::read_to_string(p.with_extension("out")).unwrap();
        match run(p) {
            Ok(got) if got == expected => {}
            Ok(got) => {
                let first = expected
                    .lines()
                    .zip(got.lines())
                    .find(|(a, b)| a != b)
                    .map(|(a, b)| format!("1.0.1:    {a}\npyxidize: {b}"))
                    .unwrap_or_else(|| "lengths differ".to_string());
                problems.push(format!("{}: {first}", p.display()));
            }
            Err(e) => problems.push(e),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}
