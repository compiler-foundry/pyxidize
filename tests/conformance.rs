//! Conformance (0.10.0): Python 1.0.1's own regression tests, run through
//! Pyxidize and compared with 1.0.1's `testall.out`.
//!
//! The suite is `conformance/python-1.0.1/Lib/test/`, copied unchanged from
//! the 1.0.1 release. Each test that `testall.py` imports is compiled as a
//! program on its own (its imports, such as `test_support`, are found in
//! the same directory), built, run, and its output compared with its part
//! of `testall.out`. The table in docs/src/project/conformance.md records
//! the result for each release; this test keeps it true.

mod common;
use common::repo_root;

use std::path::{Path, PathBuf};
use std::process::Command;

use pyxidize::bindings::BindingSet;
use pyxidize::events::NoopObserver;
use pyxidize::host::{
    BuildProfile, CargoBuildHost, FsModuleLoader, FsProjectWriter, write_and_build,
};
use pyxidize::{GenOptions, SourceFile};

/// The tests in `testall.py`'s order.
const TESTS: &[&str] = &[
    "test_grammar",
    "test_opcodes",
    "test_operations",
    "test_builtin",
    "test_exceptions",
    "test_types",
];

fn suite() -> PathBuf {
    repo_root().join("conformance/python-1.0.1/Lib/test")
}

/// Each test's part of `testall.out`: the lines after its name, up to the
/// next test's name.
fn expected(test: &str) -> String {
    let out = std::fs::read_to_string(suite().join("testall.out")).unwrap();
    let lines: Vec<&str> = out.lines().collect();
    let start = lines.iter().position(|l| *l == test).unwrap() + 1;
    let end = lines[start..]
        .iter()
        .position(|l| TESTS.contains(l) || *l == "Passed all tests.")
        .map_or(lines.len(), |i| start + i);
    let mut s = lines[start..end].join("\n");
    s.push('\n');
    s
}

enum Outcome {
    /// Compiled, ran and printed exactly 1.0.1's output.
    Pass,
    /// Rejected at compile time, with these diagnostic codes.
    Rejected(Vec<&'static str>),
    /// Compiled but printed something else.
    Differs(String),
}

/// [profile] test_grammar's branch for 64-bit ints, which Pyxidize takes
/// (its `sys.maxint` is 2**63-1), has its minus sign on the wrong side:
/// `9223372036854775807-1 != -01000000000000000000000` raises
/// OverflowError on any 64-bit 1.0.1, since `-` of the most negative int
/// overflows. The test runs with the sign moved, as in the 32-bit branch
/// above it (0.14.0).
const GRAMMAR_FIX: (&str, &str) = (
    "if eval('9223372036854775807-1 != -01000000000000000000000'):",
    "if eval('-9223372036854775807-1 != 01000000000000000000000'):",
);

fn run(test: &str) -> Outcome {
    let path = suite().join(format!("{test}.py"));
    let mut text = std::fs::read_to_string(&path).unwrap();
    if test == "test_grammar" {
        assert!(text.contains(GRAMMAR_FIX.0));
        text = text.replace(GRAMMAR_FIX.0, GRAMMAR_FIX.1);
    }
    let source = SourceFile::new(path.to_string_lossy().into_owned(), text);
    let loader = FsModuleLoader {
        dir: suite(),
        path: Vec::new(),
    };
    let project = match pyxidize::compile_program(
        &source,
        &loader,
        &BindingSet::new(),
        pyxidize::semantics::Mode::Auto,
        &GenOptions::default(),
        &mut NoopObserver,
    ) {
        Ok(p) => p,
        Err(d) => {
            let mut codes: Vec<&'static str> = d.iter().map(|d| d.code).collect();
            codes.sort_unstable();
            codes.dedup();
            return Outcome::Rejected(codes);
        }
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("conformance")
        .join(test);
    let out = write_and_build(
        &project,
        &dir,
        &mut FsProjectWriter,
        &mut CargoBuildHost::default(),
        BuildProfile::Debug,
    )
    .unwrap_or_else(|e| panic!("{test}: build failed: {e}"));
    let work = dir.with_extension("work");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let output = Command::new(&out.binary)
        .current_dir(&work)
        .output()
        .expect("run binary");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() && stdout == expected(test) {
        Outcome::Pass
    } else {
        Outcome::Differs(format!(
            "stdout:\n{stdout}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

#[test]
fn python_1_0_1_regression_tests() {
    // [profile] The documented results of 0.14.0: all six tests print
    // exactly what 1.0.1 prints, test_grammar with the fix above.
    for test in TESTS {
        match run(test) {
            Outcome::Pass => {}
            Outcome::Rejected(codes) => panic!("{test} was rejected: {codes:?}"),
            Outcome::Differs(out) => panic!("{test} differs from testall.out:\n{out}"),
        }
    }
}
