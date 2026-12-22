//! The command-line interface: exit codes, output locations and the
//! overwrite policy.

use std::path::{Path, PathBuf};
use std::process::Command;

fn pyxidize() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pyxidize"))
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cli")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn check_reports_success_and_failure() {
    let ok = pyxidize()
        .arg("check")
        .arg(root().join("examples/accepted/fib.py"))
        .output()
        .unwrap();
    assert_eq!(ok.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&ok.stdout).starts_with("ok:"));

    let bad = pyxidize()
        .arg("check")
        .arg(root().join("examples/rejected/type_conflict.py"))
        .arg("--mode")
        .arg("typed")
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("error[E401]"));

    // The default, auto mode, compiles the same program dynamically.
    let auto = pyxidize()
        .arg("check")
        .arg(root().join("examples/rejected/type_conflict.py"))
        .output()
        .unwrap();
    assert_eq!(auto.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&auto.stdout).contains("dynamic mode"));
}

#[test]
fn usage_errors_exit_with_two() {
    let out = pyxidize().arg("frobnicate").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let out = pyxidize().arg("emit").arg("x.py").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn emit_writes_project_and_refuses_foreign_directories() {
    let dir = scratch("emit");
    let out_dir = dir.join("proj");
    let out = pyxidize()
        .arg("emit")
        .arg(root().join("examples/accepted/arith.py"))
        .arg("--out-dir")
        .arg(&out_dir)
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for f in [
        ".pyxidize-generated",
        "Cargo.toml",
        "src/main.rs",
        "pyxidize-runtime/Cargo.toml",
        "pyxidize-runtime/src/lib.rs",
        "pyxidize-map.json",
    ] {
        assert!(out_dir.join(f).is_file(), "missing {f}");
    }
    // Emitting again into the same directory is allowed and keeps other files.
    std::fs::write(out_dir.join("notes.txt"), "mine").unwrap();
    let again = pyxidize()
        .arg("emit")
        .arg(root().join("examples/accepted/arith.py"))
        .arg("--out-dir")
        .arg(&out_dir)
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(0));
    assert_eq!(
        std::fs::read_to_string(out_dir.join("notes.txt")).unwrap(),
        "mine"
    );

    // A non-empty directory pyxidize did not create is refused untouched.
    let foreign = dir.join("foreign");
    std::fs::create_dir_all(&foreign).unwrap();
    std::fs::write(foreign.join("Cargo.toml"), "precious").unwrap();
    let refused = pyxidize()
        .arg("emit")
        .arg(root().join("examples/accepted/arith.py"))
        .arg("--out-dir")
        .arg(&foreign)
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("refusing"));
    assert_eq!(
        std::fs::read_to_string(foreign.join("Cargo.toml")).unwrap(),
        "precious"
    );
}

#[test]
fn events_file_is_json_lines_and_never_overwritten() {
    let dir = scratch("events");
    let events = dir.join("events.jsonl");
    let out = pyxidize()
        .arg("check")
        .arg(root().join("examples/accepted/globals.py"))
        .arg("--events")
        .arg(&events)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = std::fs::read_to_string(&events).unwrap();
    for line in text.lines() {
        let v: serde_json::Value = serde_json::from_str(line).unwrap();
        assert!(v.get("event").is_some());
    }
    let again = pyxidize()
        .arg("check")
        .arg(root().join("examples/accepted/globals.py"))
        .arg("--events")
        .arg(&events)
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(3));
}

#[test]
fn build_with_bindings_produces_a_runnable_binary() {
    let dir = scratch("build");
    let out = pyxidize()
        .arg("build")
        .arg(root().join("examples/accepted/gcd_binding.py"))
        .arg("--out-dir")
        .arg(dir.join("gcd"))
        .arg("--bindings")
        .arg(root().join("examples/bindings.json"))
        .arg("--debug")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let binary = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert!(binary.ends_with("gcd-binding"), "{binary}");
    let run = Command::new(&binary).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "gcd(1071, 462) = 21\nlcm(4, 6) = 12\n"
    );
}

#[test]
fn relative_out_dir_works() {
    let dir = scratch("relative");
    let out = pyxidize()
        .current_dir(&dir)
        .arg("build")
        .arg(root().join("examples/accepted/arith.py"))
        .arg("--out-dir")
        .arg("out/arith")
        .arg("--debug")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(dir.join("out/arith/target/debug/arith").is_file());
}
