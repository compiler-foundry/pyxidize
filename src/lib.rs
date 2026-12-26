//! # Pyxidize
//!
//! A library-first compiler from a deliberately restricted subset of
//! Python 1.0.1 to readable Rust and native binaries.
//!
//! The stages are separate and usable on their own:
//!
//! 1. [`parse`]: source text to a syntax tree ([`syntax::ast::Module`]);
//! 2. [`analyze`]: syntax tree to a typed representation
//!    ([`semantics::TypedModule`]) and diagnostics;
//! 3. [`generate`]: typed representation to a Cargo project description
//!    ([`codegen::GeneratedProject`]);
//! 4. building, through a host adapter ([`host::CargoBuildHost`]).
//!
//! Each stage reports its decisions to an [`events::Observer`].
//!
//! ```
//! use pyxidize::{SourceFile, bindings::BindingSet, events::NoopObserver};
//!
//! let src = SourceFile::new("hello.py", "def double(n):\n    return n * 2\nprint double(21)\n");
//! let mut obs = NoopObserver;
//! let module = pyxidize::parse(&src, &mut obs).unwrap();
//! let typed = pyxidize::analyze(&module, &BindingSet::new(), &mut obs).unwrap();
//! let project = pyxidize::generate(&typed, &src, &Default::default(), &mut obs);
//! assert!(project.main_rs().contains("fn double(cx: &mut Ctx, n: i64) -> PyResult<i64>"));
//! ```
//!
//! The supported language is described in the book: `docs/src/language/profile.md`.

#![doc(
    html_logo_url = "https://raw.githubusercontent.com/compiler-foundry/pyxidize/main/assets/pyxidize-logo-128.png"
)]

pub mod bindings;
pub mod codegen;
/// Shared with the runtime, which parses code for `exec` (0.14.0).
#[path = "runtime/diagnostics.rs"]
pub mod diagnostics;
pub mod events;
pub mod host;
pub mod linker;
pub mod profile;
pub mod semantics;
#[path = "runtime/source.rs"]
pub mod source;
pub mod syntax;

pub use codegen::{GenOptions, GeneratedProject, generate};
pub use diagnostics::{Diagnostic, Diagnostics, Severity};
pub use semantics::analyze;
pub use source::{SourceFile, Span};
pub use syntax::parse;

/// Runs parse, analyze and generate in sequence.
pub fn compile<O: events::Observer>(
    source: &SourceFile,
    bindings: &bindings::BindingSet,
    options: &GenOptions,
    observer: &mut O,
) -> Result<GeneratedProject, Diagnostics> {
    compile_with(source, bindings, semantics::Mode::Auto, options, observer)
}

/// Like [`compile`], in a chosen [`semantics::Mode`].
pub fn compile_with<O: events::Observer>(
    source: &SourceFile,
    bindings: &bindings::BindingSet,
    mode: semantics::Mode,
    options: &GenOptions,
    observer: &mut O,
) -> Result<GeneratedProject, Diagnostics> {
    compile_program(
        source,
        &linker::NoModules,
        bindings,
        mode,
        options,
        observer,
    )
}

/// Like [`compile_with`], for a program that imports modules of its own,
/// which `loader` finds (0.5.0).
pub fn compile_program<O: events::Observer>(
    source: &SourceFile,
    loader: &dyn linker::ModuleLoader,
    bindings: &bindings::BindingSet,
    mode: semantics::Mode,
    options: &GenOptions,
    observer: &mut O,
) -> Result<GeneratedProject, Diagnostics> {
    let typed = check_program(source, loader, bindings, mode, observer)?;
    Ok(generate(&typed, source, options, observer))
}

/// Like [`check`], in a chosen [`semantics::Mode`].
pub fn check_with<O: events::Observer>(
    source: &SourceFile,
    bindings: &bindings::BindingSet,
    mode: semantics::Mode,
    observer: &mut O,
) -> Result<semantics::TypedModule, Diagnostics> {
    check_program(source, &linker::NoModules, bindings, mode, observer)
}

/// Like [`check_with`], for a program that imports modules of its own.
pub fn check_program<O: events::Observer>(
    source: &SourceFile,
    loader: &dyn linker::ModuleLoader,
    bindings: &bindings::BindingSet,
    mode: semantics::Mode,
    observer: &mut O,
) -> Result<semantics::TypedModule, Diagnostics> {
    let module = parse(source, observer)?;
    let module = linker::link(module, loader)?;
    semantics::analyze_with(&module, bindings, mode, observer)
}

/// Parses and analyzes without generating code.
pub fn check<O: events::Observer>(
    source: &SourceFile,
    bindings: &bindings::BindingSet,
    observer: &mut O,
) -> Result<semantics::TypedModule, Diagnostics> {
    check_with(source, bindings, semantics::Mode::Auto, observer)
}
