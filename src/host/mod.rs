//! Host adapters: writing generated projects to disk and running Cargo.
//!
//! These are the only parts of the library that touch the filesystem or
//! start processes. The domain stages (parse, analyze, generate) never call
//! them; callers combine the stages with an adapter. The two ports are
//! [`ProjectSink`] and [`BuildHost`]; tests can supply their own.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::codegen::{GeneratedProject, MARKER_FILE};

/// Errors from host operations.
#[derive(Debug)]
pub enum HostError {
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
    /// The operation would overwrite something pyxidize did not create.
    Refused(String),
    CargoNotFound(String),
    BuildFailed {
        status: Option<i32>,
        output: String,
    },
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HostError::Io { path, error } => write!(f, "{}: {error}", path.display()),
            HostError::Refused(msg) => f.write_str(msg),
            HostError::CargoNotFound(msg) => write!(f, "could not run cargo: {msg}"),
            HostError::BuildFailed { status, output } => {
                write!(f, "cargo build failed")?;
                if let Some(code) = status {
                    write!(f, " (exit status {code})")?;
                }
                write!(f, "\n{output}")
            }
        }
    }
}

impl std::error::Error for HostError {}

fn io_err(path: &Path, error: std::io::Error) -> HostError {
    HostError::Io {
        path: path.to_path_buf(),
        error,
    }
}

/// Where generated projects go.
pub trait ProjectSink {
    /// Writes every file of the project under `dir`.
    fn write_project(&mut self, project: &GeneratedProject, dir: &Path) -> Result<(), HostError>;
}

/// Finds a program's own modules as `name.py` files in the program's
/// directory, then in the `--path` directories in order, as 1.0.1 finds
/// them on `sys.path` starting with the script's directory.
pub struct FsModuleLoader {
    pub dir: PathBuf,
    pub path: Vec<PathBuf>,
}

impl crate::linker::ModuleLoader for FsModuleLoader {
    fn load(&self, name: &str) -> Option<crate::source::SourceFile> {
        std::iter::once(&self.dir)
            .chain(self.path.iter())
            .find_map(|dir| {
                let path = dir.join(format!("{name}.py"));
                let text = std::fs::read_to_string(&path).ok()?;
                Some(crate::source::SourceFile::new(
                    path.to_string_lossy().into_owned(),
                    text,
                ))
            })
    }
}

/// Writes projects to the local filesystem.
///
/// Overwrite policy: the directory may be missing (it is created), empty,
/// or a directory pyxidize wrote before (it holds `.pyxidize-generated`).
/// Anything else is refused. In a directory written before, only the
/// generated files are replaced; other files, such as `target/`, are kept.
#[derive(Clone, Copy, Debug, Default)]
pub struct FsProjectWriter;

impl FsProjectWriter {
    /// Checks the overwrite policy without writing anything.
    pub fn check_destination(dir: &Path) -> Result<(), HostError> {
        if !dir.exists() {
            return Ok(());
        }
        if !dir.is_dir() {
            return Err(HostError::Refused(format!(
                "refusing to write to {}: it exists and is not a directory",
                dir.display()
            )));
        }
        let mut entries = std::fs::read_dir(dir).map_err(|e| io_err(dir, e))?;
        if entries.next().is_none() || dir.join(MARKER_FILE).is_file() {
            return Ok(());
        }
        Err(HostError::Refused(format!(
            "refusing to write to {}: the directory is not empty and was not created by pyxidize (no {MARKER_FILE} file). Choose an empty or new directory.",
            dir.display()
        )))
    }
}

impl ProjectSink for FsProjectWriter {
    fn write_project(&mut self, project: &GeneratedProject, dir: &Path) -> Result<(), HostError> {
        Self::check_destination(dir)?;
        for file in &project.files {
            let path = dir.join(&file.path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
            }
            std::fs::write(&path, &file.contents).map_err(|e| io_err(&path, e))?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BuildProfile {
    Debug,
    #[default]
    Release,
}

impl BuildProfile {
    pub fn dir_name(self) -> &'static str {
        match self {
            BuildProfile::Debug => "debug",
            BuildProfile::Release => "release",
        }
    }
}

/// The result of a successful build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildOutput {
    pub binary: PathBuf,
}

/// Builds a project directory into an executable.
pub trait BuildHost {
    fn build(
        &mut self,
        project: &GeneratedProject,
        dir: &Path,
        profile: BuildProfile,
    ) -> Result<BuildOutput, HostError>;
}

/// Runs `cargo build` in the project directory.
///
/// The build uses `<dir>/target` as its target directory (whatever
/// `CARGO_TARGET_DIR` says), runs with `--offline` (generated projects only
/// have path dependencies) unless the project needs registry crates (D56),
/// and installs nothing.
#[derive(Clone, Debug)]
pub struct CargoBuildHost {
    pub cargo: PathBuf,
}

impl Default for CargoBuildHost {
    fn default() -> Self {
        let cargo = std::env::var_os("CARGO")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("cargo"));
        CargoBuildHost { cargo }
    }
}

impl BuildHost for CargoBuildHost {
    fn build(
        &mut self,
        project: &GeneratedProject,
        dir: &Path,
        profile: BuildProfile,
    ) -> Result<BuildOutput, HostError> {
        // Absolute paths, so that the manifest path and the target directory
        // do not depend on the directory Cargo runs in.
        let given = dir;
        let dir = std::path::absolute(dir).map_err(|e| io_err(dir, e))?;
        let target = dir.join("target");
        let mut cmd = Command::new(&self.cargo);
        cmd.arg("build").arg("--quiet");
        if project.registry_crates.is_empty() {
            cmd.arg("--offline");
        }
        cmd.arg("--manifest-path")
            .arg(dir.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", &target)
            .current_dir(&dir);
        if profile == BuildProfile::Release {
            cmd.arg("--release");
        }
        let output = cmd
            .output()
            .map_err(|e| HostError::CargoNotFound(format!("{}: {e}", self.cargo.display())))?;
        if !output.status.success() {
            let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stdout));
            return Err(HostError::BuildFailed {
                status: output.status.code(),
                output: text,
            });
        }
        // Report the binary under the directory as the caller named it.
        let mut binary = given
            .join("target")
            .join(profile.dir_name())
            .join(&project.package);
        if cfg!(windows) {
            binary.set_extension("exe");
        }
        Ok(BuildOutput { binary })
    }
}

/// Writes a project and builds it.
pub fn write_and_build<S: ProjectSink, B: BuildHost>(
    project: &GeneratedProject,
    dir: &Path,
    sink: &mut S,
    host: &mut B,
    profile: BuildProfile,
) -> Result<BuildOutput, HostError> {
    sink.write_project(project, dir)?;
    host.build(project, dir, profile)
}
