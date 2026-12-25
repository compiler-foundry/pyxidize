//! The `pyxidize` command: a thin layer over the library.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pyxidize::bindings::{BindingManifest, BindingSet};
use pyxidize::events::{CompilerEvent, JsonLinesObserver, Observer};
use pyxidize::host::{BuildProfile, CargoBuildHost, FsProjectWriter, ProjectSink, write_and_build};
use pyxidize::{GenOptions, SourceFile};

const USAGE: &str = "\
pyxidize 0.10.0: compile a restricted subset of Python 1.0.1 to Rust

USAGE:
    pyxidize check SOURCE [OPTIONS]
    pyxidize emit  SOURCE --out-dir DIR [OPTIONS]
    pyxidize build SOURCE --out-dir DIR [OPTIONS]

COMMANDS:
    check    Parse and type-check SOURCE; report diagnostics
    emit     Write a Cargo project for SOURCE into DIR
    build    Like emit, then run `cargo build` in DIR and print the binary path

OPTIONS:
    --out-dir DIR      Project directory (emit, build). Created if missing; must be
                       empty or a directory pyxidize wrote before. Generated files in
                       it are replaced; anything else in it is left alone.
    --bindings FILE    JSON file declaring Rust functions the program may call
    --events FILE      Write compiler decisions as JSON Lines to FILE (`-` for
                       standard output). An existing FILE is never overwritten.
    --package NAME     Cargo package and binary name (default: from SOURCE)
    --path DIR         Also look for imported modules in DIR (after SOURCE's own
                       directory); may be given more than once, like PYTHONPATH
    --mode MODE        auto (default): typed when every name has one type, else
                       dynamic; typed: type problems are errors; dynamic: every
                       value is checked at run time
    --debug            build: build without optimisations
    -h, --help         Show this help
    -V, --version      Show the version

EXIT STATUS:
    0 success, 1 diagnostics in the program, 2 usage error, 3 file or build error
";

#[derive(Default)]
struct Args {
    command: String,
    source: Option<PathBuf>,
    out_dir: Option<PathBuf>,
    bindings: Option<PathBuf>,
    events: Option<String>,
    package: Option<String>,
    path: Vec<PathBuf>,
    debug: bool,
    mode: pyxidize::semantics::Mode,
}

enum CliError {
    Usage(String),
    Program,
    Host(String),
}

/// Events go nowhere or to a JSON Lines writer.
enum CliObserver {
    Off,
    Json(JsonLinesObserver<Box<dyn Write>>),
}

impl Observer for CliObserver {
    fn on_event(&mut self, event: CompilerEvent) {
        if let CliObserver::Json(o) = self {
            o.on_event(event);
        }
    }
}

fn parse_args(argv: Vec<String>) -> Result<Args, CliError> {
    let mut args = Args::default();
    let mut it = argv.into_iter();
    let mut positional = Vec::new();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .ok_or_else(|| CliError::Usage(format!("{name} needs a value")))
        };
        match a.as_str() {
            "-h" | "--help" => {
                args.command = "help".into();
                return Ok(args);
            }
            "-V" | "--version" => {
                args.command = "version".into();
                return Ok(args);
            }
            "--out-dir" => args.out_dir = Some(PathBuf::from(value("--out-dir")?)),
            "--bindings" => args.bindings = Some(PathBuf::from(value("--bindings")?)),
            "--events" => args.events = Some(value("--events")?),
            "--package" => args.package = Some(value("--package")?),
            "--path" => args.path.push(PathBuf::from(value("--path")?)),
            "--debug" => args.debug = true,
            "--mode" => {
                args.mode = match value("--mode")?.as_str() {
                    "auto" => pyxidize::semantics::Mode::Auto,
                    "typed" => pyxidize::semantics::Mode::Typed,
                    "dynamic" => pyxidize::semantics::Mode::Dynamic,
                    other => {
                        return Err(CliError::Usage(format!(
                            "unknown mode `{other}` (use auto, typed or dynamic)"
                        )));
                    }
                }
            }
            other if other.starts_with('-') && other != "-" => {
                return Err(CliError::Usage(format!("unknown option `{other}`")));
            }
            _ => positional.push(a),
        }
    }
    let mut pos = positional.into_iter();
    args.command = pos
        .next()
        .ok_or_else(|| CliError::Usage("missing command".into()))?;
    args.source = pos.next().map(PathBuf::from);
    if let Some(extra) = pos.next() {
        return Err(CliError::Usage(format!("unexpected argument `{extra}`")));
    }
    Ok(args)
}

fn load_bindings(path: &Path) -> Result<BindingSet, CliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| CliError::Host(format!("{}: {e}", path.display())))?;
    let manifest = BindingManifest::from_json(&text)
        .map_err(|e| CliError::Host(format!("{}: {e}", path.display())))?;
    let base = path.parent().unwrap_or(Path::new(".")).to_path_buf();
    manifest
        .into_set(|p| {
            let joined = base.join(p);
            let resolved = std::fs::canonicalize(&joined).unwrap_or(joined);
            resolved.to_string_lossy().into_owned()
        })
        .map_err(|e| CliError::Host(format!("{}: {e}", path.display())))
}

fn open_events(spec: &Option<String>) -> Result<CliObserver, CliError> {
    match spec.as_deref() {
        None => Ok(CliObserver::Off),
        Some("-") => Ok(CliObserver::Json(JsonLinesObserver::new(Box::new(
            std::io::stdout(),
        )))),
        Some(path) => {
            let file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map_err(|e| {
                    if e.kind() == std::io::ErrorKind::AlreadyExists {
                        CliError::Host(format!(
                            "refusing to overwrite existing events file {path}; remove it or choose another name"
                        ))
                    } else {
                        CliError::Host(format!("{path}: {e}"))
                    }
                })?;
            Ok(CliObserver::Json(JsonLinesObserver::new(Box::new(
                std::io::BufWriter::new(file),
            ))))
        }
    }
}

fn finish_events(observer: CliObserver) -> Result<(), CliError> {
    if let CliObserver::Json(o) = observer {
        o.finish()
            .map_err(|e| CliError::Host(format!("writing events: {e}")))?;
    }
    Ok(())
}

fn run(args: Args) -> Result<(), CliError> {
    match args.command.as_str() {
        "help" => {
            print!("{USAGE}");
            return Ok(());
        }
        "version" => {
            println!("pyxidize {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "check" | "emit" | "build" => {}
        other => return Err(CliError::Usage(format!("unknown command `{other}`"))),
    }
    let source_path = args
        .source
        .clone()
        .ok_or_else(|| CliError::Usage("missing SOURCE".into()))?;
    let out_dir = if args.command == "check" {
        None
    } else {
        Some(
            args.out_dir
                .clone()
                .ok_or_else(|| CliError::Usage(format!("{} needs --out-dir", args.command)))?,
        )
    };
    let text = std::fs::read_to_string(&source_path)
        .map_err(|e| CliError::Host(format!("{}: {e}", source_path.display())))?;
    let source = SourceFile::new(source_path.to_string_lossy(), text);
    let loader = pyxidize::host::FsModuleLoader {
        dir: source_path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default(),
        path: args.path.clone(),
    };
    let bindings = match &args.bindings {
        Some(p) => load_bindings(p)?,
        None => BindingSet::new(),
    };
    // Check the destination before compiling, so a refusal costs nothing.
    if let Some(dir) = &out_dir {
        FsProjectWriter::check_destination(dir).map_err(|e| CliError::Host(e.to_string()))?;
    }
    let mut observer = open_events(&args.events)?;
    let status_to_stderr = args.events.as_deref() == Some("-");
    let say = |msg: String| {
        if status_to_stderr {
            eprintln!("{msg}");
        } else {
            println!("{msg}");
        }
    };

    if args.command == "check" {
        let result = pyxidize::check_program(&source, &loader, &bindings, args.mode, &mut observer);
        finish_events(observer)?;
        return match result {
            Ok(typed) => {
                for w in &typed.warnings {
                    eprint!("{}", w.render(&source));
                }
                let mode = match typed.mode {
                    pyxidize::semantics::Mode::Dynamic => "dynamic",
                    _ => "typed",
                };
                say(format!(
                    "ok: {} ({mode} mode, {} function{}, {} module variable{})",
                    source.name(),
                    typed.functions.len(),
                    if typed.functions.len() == 1 { "" } else { "s" },
                    typed.globals.len(),
                    if typed.globals.len() == 1 { "" } else { "s" },
                ));
                Ok(())
            }
            Err(d) => {
                eprint!("{}", d.render(&source));
                Err(CliError::Program)
            }
        };
    }

    let options = GenOptions {
        package: args.package.clone(),
    };
    let project = match pyxidize::compile_program(
        &source,
        &loader,
        &bindings,
        args.mode,
        &options,
        &mut observer,
    ) {
        Ok(p) => {
            for w in &p.warnings {
                eprint!("{}", w.render(&source));
            }
            p
        }
        Err(d) => {
            finish_events(observer)?;
            eprint!("{}", d.render(&source));
            return Err(CliError::Program);
        }
    };
    finish_events(observer)?;
    let dir = out_dir.expect("emit and build have an out dir");
    if args.command == "emit" {
        FsProjectWriter
            .write_project(&project, &dir)
            .map_err(|e| CliError::Host(e.to_string()))?;
        say(format!(
            "wrote Cargo project `{}` to {}",
            project.package,
            dir.display()
        ));
        return Ok(());
    }
    let profile = if args.debug {
        BuildProfile::Debug
    } else {
        BuildProfile::Release
    };
    let output = write_and_build(
        &project,
        &dir,
        &mut FsProjectWriter,
        &mut CargoBuildHost::default(),
        profile,
    )
    .map_err(|e| CliError::Host(e.to_string()))?;
    say(output.binary.display().to_string());
    Ok(())
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let result = parse_args(argv).and_then(run);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(CliError::Usage(msg)) => {
            eprintln!("error: {msg}\n");
            eprint!("{USAGE}");
            ExitCode::from(2)
        }
        Err(CliError::Program) => ExitCode::from(1),
        Err(CliError::Host(msg)) => {
            eprintln!("error: {msg}");
            ExitCode::from(3)
        }
    }
}
