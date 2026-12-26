//! The first wave of 1.0.1's C modules (0.15.0, D56): the programs in
//! `conformance/cmods` print what a Python 1.0.1 built with those
//! modules printed for them (their `.out` files, standard output then
//! standard error). The `mpz` and `dbm` programs pull their crates from
//! crates.io, so their tests are ignored unless asked for
//! (`cargo test --test cmods -- --ignored`).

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
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cmods").join(&name);
    let out = write_and_build(
        &project,
        &dir,
        &mut FsProjectWriter,
        &mut CargoBuildHost::default(),
        BuildProfile::Debug,
    )
    .unwrap_or_else(|e| panic!("{name}: build failed: {e}"));
    let output = Command::new(&out.binary)
        .current_dir(path.parent().unwrap())
        .output()
        .expect("run binary");
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

fn check(program: &str) {
    let path = repo_root().join("conformance/cmods").join(program);
    let expected = std::fs::read_to_string(path.with_extension("out")).unwrap();
    assert_eq!(run(&path), expected, "{program}");
}

#[test]
fn strop_marshal_and_md5() {
    check("strings_marshal_md5.py");
}

#[test]
fn rotor() {
    check("rotor_cipher.py");
}

#[cfg(unix)]
#[test]
fn pwd_grp_socket_select_and_fcntl() {
    check("unix_sockets.py");
}

#[cfg(unix)]
#[test]
fn posix_file_descriptors_and_processes() {
    check("posix_process.py");
}

#[test]
#[ignore = "pulls num-bigint from crates.io"]
fn mpz_on_num_bigint() {
    check("bignums.py");
}

#[test]
#[ignore = "pulls redb from crates.io"]
fn dbm_on_redb() {
    check("databases.py");
}
