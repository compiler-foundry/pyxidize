//! Rust generation: from the typed representation to a Cargo project.
//!
//! The result is plain data ([`GeneratedProject`]); writing it to disk and
//! running Cargo are host operations (see [`crate::host`]). Generation is
//! deterministic: the same input always gives byte-identical files.

mod dynamic;
mod numvars;
mod writer;

use std::collections::HashSet;

use serde::Serialize;

use crate::events::{CompilerEvent, Observer};
use crate::profile::Profile;
use crate::semantics::tir::{
    Builtin, ExprKind, ForIter, Function, GlobalStorage, ListMethod, Stmt, StmtKind, Target,
    TypedModule, VarRef,
};
use crate::semantics::{ValueType, tir};
use crate::source::SourceFile;
use crate::syntax::ast::{BinOp, BoolOp, CmpOp, UnaryOp};

use writer::Writer;

/// The runtime support module copied into every generated project.
pub const RUNTIME_SOURCE: &str = include_str!("../runtime/lib.rs");

/// The runtime's dynamic-value module (0.3.0).
pub const RUNTIME_VALUE_SOURCE: &str = include_str!("../runtime/value.rs");

/// Every source file of the runtime crate, by its name under `src/`.
pub const RUNTIME_FILES: &[(&str, &str)] = &[
    ("lib.rs", RUNTIME_SOURCE),
    ("value.rs", RUNTIME_VALUE_SOURCE),
    ("long.rs", include_str!("../runtime/long.rs")),
    ("fmt.rs", include_str!("../runtime/fmt.rs")),
    ("func.rs", include_str!("../runtime/func.rs")),
    ("modules.rs", include_str!("../runtime/modules.rs")),
    ("files.rs", include_str!("../runtime/files.rs")),
    ("os.rs", include_str!("../runtime/os.rs")),
    ("regex.rs", include_str!("../runtime/regex.rs")),
    ("binary.rs", include_str!("../runtime/binary.rs")),
    ("eval.rs", include_str!("../runtime/eval.rs")),
    ("instances.rs", include_str!("../runtime/instances.rs")),
    ("access.rs", include_str!("../runtime/access.rs")),
    ("interp.rs", include_str!("../runtime/interp.rs")),
    ("members.rs", include_str!("../runtime/members.rs")),
    ("native.rs", include_str!("../runtime/native.rs")),
    ("cmods.rs", include_str!("../runtime/cmods.rs")),
    ("unixmods.rs", include_str!("../runtime/unixmods.rs")),
    ("dbm.rs", include_str!("../runtime/dbm.rs")),
    ("mpz.rs", include_str!("../runtime/mpz.rs")),
    ("source.rs", include_str!("../runtime/source.rs")),
    ("diagnostics.rs", include_str!("../runtime/diagnostics.rs")),
    ("syntax/mod.rs", include_str!("../runtime/syntax/mod.rs")),
    ("syntax/ast.rs", include_str!("../runtime/syntax/ast.rs")),
    ("syntax/lexer.rs", include_str!("../runtime/syntax/lexer.rs")),
    ("syntax/parser.rs", include_str!("../runtime/syntax/parser.rs")),
    ("syntax/token.rs", include_str!("../runtime/syntax/token.rs")),
];

/// The version of the `pyxidize-runtime` crate whose source is embedded
/// (kept equal to `runtime/Cargo.toml` by a test).
pub const RUNTIME_VERSION: &str = "0.14.0";

/// Where generated projects keep their copy of the runtime crate.
pub const RUNTIME_DIR: &str = "pyxidize-runtime";

/// The file that marks a directory as written by pyxidize.
pub const MARKER_FILE: &str = ".pyxidize-generated";

/// Options for generation.
#[derive(Clone, Debug, Default)]
pub struct GenOptions {
    /// Cargo package name; derived from the source file name when `None`.
    pub package: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GeneratedFile {
    /// Path relative to the project directory, with `/` separators.
    pub path: String,
    pub contents: String,
}

/// One line of the source map: a generated Rust line and the Python
/// location it came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MapEntry {
    pub rust_line: usize,
    pub py_line: u32,
    pub py_column: u32,
    /// `function` or `statement`.
    pub kind: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SourceMap {
    pub source: String,
    pub generated: String,
    pub entries: Vec<MapEntry>,
}

/// A complete Cargo project description.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GeneratedProject {
    pub package: String,
    /// The analyzer's warnings, for the caller to show.
    pub warnings: Vec<crate::diagnostics::Diagnostic>,
    pub files: Vec<GeneratedFile>,
    pub source_map: SourceMap,
    /// Crates from the registry that the project needs (D56): when there
    /// are any, the first build needs the network.
    pub registry_crates: Vec<String>,
}

impl GeneratedProject {
    pub fn file(&self, path: &str) -> Option<&str> {
        self.files
            .iter()
            .find(|f| f.path == path)
            .map(|f| f.contents.as_str())
    }

    pub fn main_rs(&self) -> &str {
        self.file("src/main.rs").unwrap_or_default()
    }
}

/// Derives a Cargo package name from a source file name: `fib.py` → `fib`.
pub fn package_name(file: &str) -> String {
    let stem = file
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file)
        .trim_end_matches(".py");
    let mut name: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    name = name.trim_matches('-').to_string();
    if name.is_empty() || !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        name = format!("py-{name}");
    }
    name.trim_end_matches('-').to_string()
}

/// Generates the Cargo project for a typed module.
pub fn generate<O: Observer>(
    module: &TypedModule,
    source: &SourceFile,
    options: &GenOptions,
    observer: &mut O,
) -> GeneratedProject {
    let package = options
        .package
        .clone()
        .unwrap_or_else(|| package_name(&module.file));
    let mut g = Gen {
        module,
        source,
        w: Writer::new(),
        temp: 0,
        loops: Vec::new(),
        labels: 0,
        returns: ValueType::None,
        map: Vec::new(),
        dynamic: module.mode == tir::Mode::Dynamic,
        checked: HashSet::new(),
        num_vars: std::collections::HashMap::new(),
        scope_vars: Vec::new(),
        global_vars: Vec::new(),
        try_frames: Vec::new(),
        in_function: false,
        fn_module: "__main__".to_string(),
        module_scope: true,
        exec_locals: false,
        has_classes: has_class(&module.body)
            || module.functions.iter().any(|f| has_class(&f.body)),
    };
    OPERATOR_HOOKS.with(|h| h.set(g.has_classes));
    MODULE_HOOKS.with(|h| h.set(g.dynamic && !own_modules(module).is_empty()));
    g.emit_main();
    OPERATOR_HOOKS.with(|h| h.set(false));
    MODULE_HOOKS.with(|h| h.set(false));
    let main_rs = if g.dynamic {
        borrow_locals(&g.w.finish())
    } else {
        g.w.finish()
    };
    let cargo = cargo_manifest(&package, module);
    let files = vec![
        GeneratedFile {
            path: MARKER_FILE.to_string(),
            contents: format!(
                "Generated by pyxidize {} from {}. Files listed in pyxidize-map.json and this marker may be overwritten by `pyxidize emit`.\n",
                env!("CARGO_PKG_VERSION"),
                module.file
            ),
        },
        GeneratedFile {
            path: "Cargo.toml".to_string(),
            contents: cargo,
        },
        GeneratedFile {
            path: "src/main.rs".to_string(),
            contents: main_rs,
        },
        GeneratedFile {
            path: format!("{RUNTIME_DIR}/Cargo.toml"),
            contents: runtime_manifest(&crate_modules(module)),
        },
    ];
    let mut files = files;
    for (name, contents) in RUNTIME_FILES {
        files.push(GeneratedFile {
            path: format!("{RUNTIME_DIR}/src/{name}"),
            contents: contents.to_string(),
        });
    }
    let source_map = SourceMap {
        source: module.file.clone(),
        generated: "src/main.rs".to_string(),
        entries: g.map,
    };
    files.push(GeneratedFile {
        path: "pyxidize-map.json".to_string(),
        contents: serde_json::to_string_pretty(&source_map).expect("map serializes") + "\n",
    });
    let rust_lines = files
        .iter()
        .find(|f| f.path == "src/main.rs")
        .map(|f| f.contents.lines().count())
        .unwrap_or(0);
    observer.on_event(CompilerEvent::GenerationCompleted {
        package: package.clone(),
        files: files.iter().map(|f| f.path.clone()).collect(),
        rust_lines,
        mapped_statements: source_map.entries.len(),
    });
    GeneratedProject {
        package,
        warnings: module.warnings.clone(),
        files,
        source_map,
        registry_crates: MODULE_CRATES
            .iter()
            .filter(|(m, _)| crate_modules(module).contains(m))
            .flat_map(|(_, cs)| cs.iter().map(|(c, _)| c.to_string()))
            .collect(),
    }
}

fn cargo_manifest(package: &str, module: &TypedModule) -> String {
    let mut s = String::new();
    s.push_str("# Generated by pyxidize. Do not edit; regenerate instead.\n");
    s.push_str("[package]\n");
    s.push_str(&format!("name = \"{package}\"\n"));
    s.push_str("version = \"0.1.0\"\n");
    s.push_str("edition = \"2024\"\n");
    s.push_str("publish = false\n\n");
    s.push_str("[dependencies]\n");
    s.push_str(&format!(
        "pyxidize-runtime = {{ path = {} }}\n",
        toml_string(RUNTIME_DIR)
    ));
    for c in &module.crates {
        s.push_str(&format!(
            "{} = {{ path = {} }}\n",
            c.package,
            toml_string(&c.path)
        ));
    }
    s.push_str("\n# A standalone workspace, so the project builds wherever it is written.\n");
    s.push_str("[workspace]\n");
    s
}

/// The crates that each module needing a C library gets in its place
/// (D56): `(module, [(crate, version)])`.
pub const MODULE_CRATES: &[(&str, &[(&str, &str)])] = &[
    ("mpz", &[("num-bigint", "0.4"), ("num-integer", "0.1"), ("num-traits", "0.2")]),
    ("dbm", &[("redb", "5")]),
];

/// The modules of [`MODULE_CRATES`] that the program imports.
pub fn crate_modules(module: &TypedModule) -> Vec<&'static str> {
    MODULE_CRATES
        .iter()
        .map(|(m, _)| *m)
        .filter(|m| module.imported_modules.iter().any(|x| x == m))
        .collect()
}

/// The manifest of the vendored runtime crate (decision D26). A module
/// that needs a crate (D56) turns on its feature, with the crate as a
/// dependency, only when the program imports it, so that other programs
/// still build offline.
fn runtime_manifest(used: &[&str]) -> String {
    let mut s = String::new();
    s.push_str("# Generated by pyxidize: a copy of the pyxidize-runtime crate, so the\n");
    s.push_str("# project builds offline. Do not edit; regenerate instead.\n");
    s.push_str("[package]\n");
    s.push_str("name = \"pyxidize-runtime\"\n");
    s.push_str(&format!("version = \"{RUNTIME_VERSION}\"\n"));
    s.push_str("edition = \"2024\"\n");
    s.push_str("license = \"MIT\"\n");
    s.push_str("publish = false\n\n");
    s.push_str("[lib]\n");
    s.push_str("name = \"pyxidize_runtime\"\n");
    s.push_str("path = \"src/lib.rs\"\n\n");
    s.push_str("[features]\n");
    let defaults: Vec<String> = used.iter().map(|m| format!("{m:?}")).collect();
    s.push_str(&format!("default = [{}]\n", defaults.join(", ")));
    for (m, crates) in MODULE_CRATES {
        if used.contains(m) {
            let deps: Vec<String> = crates.iter().map(|(c, _)| format!("\"dep:{c}\"")).collect();
            s.push_str(&format!("{m} = [{}]\n", deps.join(", ")));
        } else {
            s.push_str(&format!("{m} = []\n"));
        }
    }
    s.push('\n');
    if !used.is_empty() {
        s.push_str("[dependencies]\n");
        for (m, crates) in MODULE_CRATES {
            if used.contains(m) {
                for (c, v) in *crates {
                    s.push_str(&format!("{c} = {{ version = \"{v}\", optional = true }}\n"));
                }
            }
        }
        s.push('\n');
    }
    s.push_str("[lints.rust]\n");
    s.push_str("unexpected_cfgs = { level = \"warn\", check-cfg = ['cfg(feature, values(\"tree-serde\"))'] }\n");
    s
}

/// A number variable's declaration (D48).
fn num_decl(name: &str, num: numvars::Num) -> String {
    match num {
        numvars::Num::Int => format!("let mut {}: i64 = 0;", rust_ident(name)),
        numvars::Num::Float => format!("let mut {}: f64 = 0.0;", rust_ident(name)),
    }
}

/// A local variable's declaration; a checked one (dynamic mode) starts as
/// `None` and is read through `pv::local`.
fn local_decl(name: &str, ty: &ValueType, mutable: bool, checked: bool, dynamic: bool) -> String {
    if dynamic && !checked {
        // Initialised, so that `try` bodies (closures) can capture it.
        return format!("let mut {}: Value = Value::None;", rust_ident(name));
    }
    if checked {
        format!(
            "let mut {}: Option<{}> = None;",
            rust_ident(name),
            ty.rust_type()
        )
    } else {
        format!(
            "let {}{}: {};",
            if mutable { "mut " } else { "" },
            rust_ident(name),
            ty.rust_type()
        )
    }
}

fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// ---------------------------------------------------------------------------
// Identifiers

const RESERVED: &[&str] = &[
    // Rust keywords (strict and reserved).
    "as",
    "async",
    "await",
    "break",
    "const",
    "continue",
    "crate",
    "dyn",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "gen",
    "if",
    "impl",
    "in",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "pub",
    "ref",
    "return",
    "self",
    "Self",
    "static",
    "struct",
    "super",
    "trait",
    "true",
    "type",
    "unsafe",
    "use",
    "where",
    "while",
    "abstract",
    "become",
    "box",
    "do",
    "final",
    "macro",
    "override",
    "priv",
    "typeof",
    "unsized",
    "virtual",
    "yield",
    "try",
    "union",
    // Names the generated program itself uses.
    "cx",
    "run",
    "main",
    "Ctx",
    "Globals",
    "Out",
    "PyErr",
    "PyResult",
    "SOURCE_FILE",
    "pyxidize_rt",
    "std",
    "core",
    "alloc",
    "Ok",
    "Err",
    "Some",
    "None",
    "Option",
    "String",
    "Result",
    "i64",
    "str",
    "bool",
    "Default",
    "Box",
    "Vec",
    "pv",
    "Value",
];

/// The Rust name for a Python name. Reserved names, and names that already
/// end in `_py`, get a `_py` suffix, which keeps the mapping one-to-one.
/// Whether a block defines a class, in blocks inside it too.
fn has_class(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::ClassDef { .. } => true,
        StmtKind::If { branches, orelse } => {
            branches.iter().any(|(_, b)| has_class(b)) || orelse.as_deref().is_some_and(has_class)
        }
        StmtKind::While { body, orelse, .. } | StmtKind::For { body, orelse, .. } => {
            has_class(body) || orelse.as_deref().is_some_and(has_class)
        }
        StmtKind::Try {
            body,
            handlers,
            finally,
        } => {
            has_class(body)
                || handlers.iter().any(|h| has_class(&h.body))
                || finally.as_deref().is_some_and(has_class)
        }
        _ => false,
    })
}

/// The Python name of a variable: a class namespace's hidden variable
/// `N:name` (0.11.0) is `name`.
pub fn py_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

pub fn rust_ident(name: &str) -> String {
    if name.contains('.') {
        // A name from a module of the program (`m.x`, see the linker).
        return format!("pyx_v_{}", name.replace('.', "_dot_").replace(':', "_k_"));
    }
    if name.contains(':') {
        // A class namespace's hidden variable, `N:name`.
        return format!("pyx_k{}", name.replace(':', "_"));
    }
    if RESERVED.contains(&name) || name.ends_with("_py") || name.starts_with("pyx_") {
        format!("{name}_py")
    } else {
        name.to_string()
    }
}

// ---------------------------------------------------------------------------
// Generator

struct Gen<'a> {
    module: &'a TypedModule,
    source: &'a SourceFile,
    w: Writer,
    temp: usize,
    /// For each enclosing loop, the label `break` must use (for `while`
    /// loops with an `else`), innermost last.
    loops: Vec<Option<String>>,
    labels: usize,
    returns: ValueType,
    map: Vec<MapEntry>,
    /// Dynamic mode (decision D27).
    dynamic: bool,
    /// Dynamic mode: variables of the current scope stored as checked
    /// `Option`s.
    checked: HashSet<String>,
    /// Dynamic-mode locals kept as `i64` or `f64` (D48).
    num_vars: std::collections::HashMap<String, numvars::Num>,
    /// Dynamic mode: the current scope's variables for `dir()` and
    /// `eval()`: each name, the Rust place that holds it, and whether that
    /// place is an `Option` (checked or shared).
    scope_vars: Vec<(String, String, bool)>,
    /// Dynamic mode, in a function: the shared module variables, which
    /// `eval()` also sees.
    global_vars: Vec<(String, String, bool)>,
    /// Dynamic mode: for each enclosing `try` body (a closure), how many
    /// loops were open when it started.
    try_frames: Vec<usize>,
    /// Inside a function (not the module body).
    in_function: bool,
    /// The module whose code is being generated: `__main__`, or one of the
    /// program's own modules (0.13.0, for `access`).
    fn_module: String,
    /// Generating a module's top-level code: the program's body or a
    /// module's `m.__body__` (0.13.0, for `access`).
    module_scope: bool,
    /// The function keeps the names `exec` creates in `pyx_xl` (0.14.0).
    exec_locals: bool,
    /// The module defines classes: values are printed through
    /// `pyx_repr`, which calls `__repr__`.
    has_classes: bool,
}

/// `os.path.walk` (or `posixpath.walk`), which calls a function value.
pub fn is_walk(name: &str) -> bool {
    name == "os.path.walk" || name == "posixpath.walk"
}

/// Rewrites `&name.clone()` to `&name`: in dynamic code a variable read is
/// `name.clone()`, and where the value is only borrowed the copy (and its
/// reference count update) is not needed.
fn borrow_locals(src: &str) -> String {
    let mut out: Vec<u8> = Vec::with_capacity(src.len());
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&' && !(i > 0 && b[i - 1] == b'&') {
            let start = i + 1;
            let mut j = start;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                j += 1;
            }
            let ident_ok = j > start && !b[start].is_ascii_digit();
            if ident_ok && src[j..].starts_with(".clone()") {
                let before_ok = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
                if before_ok {
                    out.push(b'&');
                    out.extend_from_slice(&b[start..j]);
                    i = j + ".clone()".len();
                    continue;
                }
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).expect("only ASCII was rewritten")
}

thread_local! {
    /// Set while generating a program with classes, where operators,
    /// truth tests, indexing and some built-ins call instance methods
    /// through the context (D47).
    static OPERATOR_HOOKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The program has modules of its own (0.12.0): attribute access goes
    /// through the generated module hooks, which need `cx`.
    static MODULE_HOOKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether evaluating the expression touches the execution context
/// (calls a Python function or reads a shared global).
/// Whether attribute access goes through the generated module hooks.
fn module_hooks() -> bool {
    MODULE_HOOKS.with(|h| h.get())
}

/// The program's own modules: the linker's `m.__import__` functions, and
/// `__main__` when the program imports it.
fn own_modules(module: &TypedModule) -> Vec<String> {
    let mut mods: Vec<String> = module
        .functions
        .iter()
        .filter_map(|f| f.name.strip_suffix(".__import__").map(str::to_string))
        .collect();
    if module.main_imported {
        mods.push("__main__".to_string());
    }
    mods
}

fn uses_cx(e: &tir::Expr) -> bool {
    if module_hooks()
        && matches!(
            e.kind,
            ExprKind::Attr { .. }
                | ExprKind::CallBuiltin {
                    builtin: Builtin::Getattr | Builtin::Hasattr | Builtin::Setattr | Builtin::Dir,
                    ..
                }
        )
    {
        return true;
    }
    if OPERATOR_HOOKS.with(|h| h.get())
        && matches!(
            e.kind,
            ExprKind::Binary { .. }
                | ExprKind::Unary { .. }
                | ExprKind::Compare { .. }
                | ExprKind::Not { .. }
                | ExprKind::BoolOp { .. }
                | ExprKind::Index { .. }
                | ExprKind::Slice { .. }
                | ExprKind::CallBuiltin { .. }
        )
    {
        return true;
    }
    match &e.kind {
        // os.path.walk calls the function it is given.
        ExprKind::ModuleCall { name, .. } if is_walk(name) || name == "select.select" => true,
        ExprKind::CallFunction { .. }
        | ExprKind::CallValue { .. }
        | ExprKind::CallMethod { .. }
        // map, filter, reduce and apply call function values.
        | ExprKind::CallBuiltin {
            builtin: Builtin::Map | Builtin::Filter | Builtin::Reduce | Builtin::Apply,
            ..
        }
        // May call `__repr__` in a program with classes.
        | ExprKind::Repr { .. }
        | ExprKind::CallBuiltin {
            builtin: Builtin::Str,
            ..
        } => true,
        ExprKind::Var {
            var: VarRef::Shared { .. },
        } => true,
        ExprKind::DirScope { .. } | ExprKind::Eval { .. } | ExprKind::Exec { .. } => true,
        // In a program with `exec` it reads the module (0.14.0).
        ExprKind::NameError { .. } => true,
        _ => e.children().into_iter().any(uses_cx),
    }
}

/// The Rust name of a generated function: a method `C.m` becomes
/// `pyx_m_C__m`, which no Python name can clash with.
fn fn_ident(f: &Function) -> String {
    if f.qual_name != f.name {
        format!("pyx_m_{}", f.qual_name.replace('.', "_dot_"))
    } else {
        rust_ident(&f.name)
    }
}

/// `Some(v)` or `None` for an optional slice bound.
fn opt(v: Option<String>) -> String {
    match v {
        Some(v) => format!("Some({v})"),
        None => "None".to_string(),
    }
}

impl<'a> Gen<'a> {
    fn tmp(&mut self, prefix: &str) -> String {
        self.temp += 1;
        format!("pyx_{prefix}{}", self.temp)
    }

    fn shared_globals(&self) -> Vec<&'a tir::GlobalVar> {
        let module: &'a TypedModule = self.module;
        module
            .globals
            .iter()
            .filter(|g| g.storage == GlobalStorage::Shared)
            .collect()
    }

    fn comment_for(&mut self, span: crate::source::Span, kind: &'static str) {
        let text = self.source.line_text(span.line).trim();
        let text: String = text.chars().take(100).collect();
        self.w.line(&format!("// py {}: {}", span.line, text));
        self.map.push(MapEntry {
            rust_line: self.w.next_line(),
            py_line: span.line,
            py_column: span.column,
            kind,
        });
    }

    fn emit_main(&mut self) {
        let m = self.module;
        self.w.line(&format!(
            "// Generated by pyxidize {} from {} (profile {}, Python {} baseline).",
            env!("CARGO_PKG_VERSION"),
            m.file,
            Profile::CURRENT.name,
            Profile::CURRENT.python
        ));
        self.w
            .line("// Do not edit: regenerate with `pyxidize emit`. `// py N` comments give source lines.");
        self.w.line(
            "#![allow(non_snake_case, unused_variables, unused_assignments, unused_mut, unreachable_code, dead_code)]",
        );
        self.w.line(
            "#![allow(clippy::all)] // generated code mirrors the Python source, not Rust idiom",
        );
        self.w.blank();
        self.w.line("use pyxidize_runtime as pyxidize_rt;");
        self.w.blank();
        self.w.line("use pyxidize_rt::{Out, PyResult};");
        if self.dynamic {
            self.w.line("use pyxidize_rt::value::{self as pv, Value};");
        }
        self.w.blank();
        self.w.line(&format!(
            "const SOURCE_FILE: &str = {:?};",
            self.source_file_name()
        ));
        self.w.blank();
        let shared = self.shared_globals();
        let has_globals = !shared.is_empty();
        if has_globals {
            self.w
                .line("/// Module variables that functions use (unassigned until the module assigns them).");
            self.w.line("#[derive(Default)]");
            self.w.open("struct Globals {");
            let fields: Vec<String> = shared
                .iter()
                .map(|g| format!("{}: Option<{}>,", rust_ident(&g.name), g.ty.rust_type()))
                .collect();
            for f in fields {
                self.w.line(&f);
            }
            self.w.close("}");
            self.w.blank();
        }
        self.w
            .line("/// Execution context: shared module variables and standard output.");
        self.w.open("struct Ctx {");
        if has_globals {
            self.w.line("g: Globals,");
        }
        self.w.line("out: Out,");
        self.w.close("}");
        for f in &m.functions {
            self.w.blank();
            self.emit_function(f);
        }
        self.w.blank();
        self.emit_run();
        if self.dynamic {
            self.w.blank();
            self.d_helpers();
        }
        self.w.blank();
        self.w.open("fn main() {");
        if has_globals {
            self.w
                .line("let mut cx = Ctx { g: Globals::default(), out: Out::new() };");
        } else {
            self.w.line("let mut cx = Ctx { out: Out::new() };");
        }
        self.w.line("let result = run(&mut cx);");
        self.w.line("cx.out.finish();");
        self.w.open("if let Err(err) = result {");
        self.w.line("std::process::exit(err.report(SOURCE_FILE));");
        self.w.close("}");
        self.w.close("}");
    }

    fn source_file_name(&self) -> String {
        self.module
            .file
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.module.file)
            .to_string()
    }

    fn emit_function(&mut self, f: &Function) {
        self.returns = f.returns.clone();
        self.temp = 0;
        self.labels = 0;
        self.comment_for(f.span, "function");
        let mut params = vec!["cx: &mut Ctx".to_string()];
        for p in &f.params {
            params.push(format!(
                "{}{}: {}",
                if p.mutable { "mut " } else { "" },
                rust_ident(&p.name),
                p.ty.rust_type()
            ));
        }
        self.w.open(&format!(
            "fn {}({}) -> PyResult<{}> {{",
            fn_ident(f),
            params.join(", "),
            f.returns.rust_type()
        ));
        self.checked = f
            .locals
            .iter()
            .chain(f.params.iter())
            .filter(|l| l.checked)
            .map(|l| l.name.clone())
            .collect();
        self.scope_vars = f
            .params
            .iter()
            .chain(f.locals.iter())
            .map(|l| (l.name.clone(), rust_ident(&l.name), l.checked))
            .collect();
        self.global_vars = self
            .module
            .globals
            .iter()
            .filter(|g| g.storage == GlobalStorage::Shared)
            .map(|g| {
                (
                    g.name.clone(),
                    format!("cx.g.{}", rust_ident(&g.name)),
                    true,
                )
            })
            .collect();
        self.in_function = true;
        let mods = own_modules(self.module);
        self.fn_module = f
            .qual_name
            .split('.')
            .next()
            .filter(|m| mods.iter().any(|x| x == m))
            .unwrap_or("__main__")
            .to_string();
        self.module_scope = f.name.ends_with(".__body__");
        self.exec_locals = f.exec_locals && !self.module_scope;
        if self.exec_locals {
            // [1.0.1] A function that runs `exec` keeps its locals in a
            // dictionary; names the code creates stay there (0.14.0).
            self.w.line("let mut pyx_xl = pv::Dict::new();");
        }
        if self.dynamic
            && let Some(m) = f.name.strip_suffix(".__import__")
        {
            // The module is in `sys.modules` once imported (0.14.0).
            self.w.line(&format!("pyxidize_rt::modules::note_imported(&[{m:?}]);"));
        }
        if self.module.uses_access {
            // The function runs with its module, and with the class it was
            // found in when called as a method (0.13.0).
            self.w.line(&format!(
                "let _pyx_frame = pyxidize_rt::access::enter({:?});",
                self.fn_module
            ));
            if self.module_scope {
                self.w.line("let mut pyx_dm: i64 = 0;");
            }
        }
        for p in f.params.iter().filter(|p| p.checked) {
            // A parameter that `del` may unassign (dynamic mode).
            let id = rust_ident(&p.name);
            self.w
                .line(&format!("let mut {id}: Option<Value> = Some({id});"));
        }
        self.num_vars = if self.dynamic {
            let candidates = f
                .locals
                .iter()
                .filter(|l| !l.checked)
                .map(|l| l.name.clone())
                .collect();
            numvars::number_vars(&f.body, &candidates)
        } else {
            std::collections::HashMap::new()
        };
        for l in &f.locals {
            let decl = if let Some(num) = self.num_vars.get(&l.name) {
                num_decl(&l.name, *num)
            } else {
                local_decl(&l.name, &l.ty, l.mutable, l.checked, self.dynamic)
            };
            self.w.line(&decl);
        }
        self.emit_block(&f.body);
        if self.dynamic {
            // Always present: rustc cannot see that a `try` whose every
            // path returns does not fall through.
            self.w.line("Ok(Value::None)");
        } else if f.falls_off_end {
            self.w.line("Ok(())");
        }
        self.w.close("}");
    }

    fn emit_run(&mut self) {
        self.returns = ValueType::None;
        self.temp = 0;
        self.labels = 0;
        self.w.line("/// The module body.");
        self.in_function = false;
        self.fn_module = "__main__".to_string();
        self.module_scope = true;
        self.exec_locals = false;
        self.w.open("fn run(cx: &mut Ctx) -> PyResult<()> {");
        if self.dynamic && !self.module.imported_modules.is_empty() {
            let names: Vec<String> = self.module.imported_modules.iter().map(|m| format!("{m:?}")).collect();
            self.w.line(&format!("pyxidize_rt::modules::note_imported(&[{}]);", names.join(", ")));
        }
        if self.module.uses_access {
            self.w.line("pyxidize_rt::access::enable();");
            self.w.line("let mut pyx_dm: i64 = 0;");
        }
        let module_locals: Vec<&tir::GlobalVar> = self
            .module
            .globals
            .iter()
            .filter(|g| g.storage == GlobalStorage::ModuleLocal)
            .collect();
        self.checked = module_locals
            .iter()
            .filter(|g| g.checked)
            .map(|g| g.name.clone())
            .collect();
        self.num_vars = if self.dynamic {
            let candidates = module_locals
                .iter()
                .filter(|g| !g.checked)
                .map(|g| g.name.clone())
                .collect();
            numvars::number_vars(&self.module.body, &candidates)
        } else {
            std::collections::HashMap::new()
        };
        let locals: Vec<String> = module_locals
            .iter()
            .map(|g| {
                if let Some(num) = self.num_vars.get(&g.name) {
                    num_decl(&g.name, *num)
                } else {
                    local_decl(&g.name, &g.ty, g.mutable, g.checked, self.dynamic)
                }
            })
            .collect();
        self.scope_vars = self
            .module
            .globals
            .iter()
            .map(|g| {
                if g.storage == GlobalStorage::Shared {
                    (
                        g.name.clone(),
                        format!("cx.g.{}", rust_ident(&g.name)),
                        true,
                    )
                } else {
                    (g.name.clone(), rust_ident(&g.name), g.checked)
                }
            })
            .collect();
        self.global_vars = Vec::new();
        for l in locals {
            self.w.line(&l);
        }
        let body = &self.module.body;
        self.emit_block(body);
        self.w.line("Ok(())");
        self.w.close("}");
    }

    fn emit_block(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.emit_stmt(s);
        }
    }

    fn emit_stmt(&mut self, s: &Stmt) {
        if self.dynamic {
            return self.d_stmt(s);
        }
        let line = s.span.line;
        match &s.kind {
            StmtKind::If { .. } | StmtKind::While { .. } | StmtKind::For { .. } => {}
            _ => self.comment_for(s.span, "statement"),
        }
        match &s.kind {
            StmtKind::Pass => {}
            StmtKind::Access { .. } => unreachable!("`access` needs dynamic mode"),
            StmtKind::Raise { .. }
            | StmtKind::Try { .. }
            | StmtKind::ClassDef { .. }
            | StmtKind::Del { .. } => {
                unreachable!("`raise` and `try` compile in dynamic mode only (D27)")
            }
            StmtKind::Expr { value } => match value.ty {
                ValueType::None => {
                    if !matches!(value.kind, ExprKind::NoneValue) {
                        let v = self.value(value);
                        self.w.line(&format!("{v};"));
                    }
                }
                ValueType::Int => {
                    let v = self.out_arg(value);
                    self.w.line(&format!("cx.out.expr_int({v});"));
                }
                ValueType::Str => {
                    let v = self.out_arg(value);
                    self.w.line(&format!("cx.out.expr_str({v});"));
                }
                ValueType::List(_) => {
                    let v = self.out_arg(value);
                    self.w.line(&format!("cx.out.expr_repr({v});"));
                }
                ValueType::Value => unreachable!("dynamic values use the dynamic generator"),
            },
            StmtKind::Assign { targets, value } => {
                if let [Target::Var { var }] = targets.as_slice() {
                    let v = if matches!(var, VarRef::Shared { .. }) {
                        self.hoisted(value)
                    } else {
                        self.value(value)
                    };
                    let assign = self.assign_to(var, v);
                    self.w.line(&assign);
                } else {
                    // The value is evaluated first, then each target from
                    // left to right, as in 1.0.1.
                    let t = self.tmp("v");
                    let v = self.value(value);
                    self.w.line(&format!("let {t} = {v};"));
                    let n = targets.len();
                    for (i, target) in targets.iter().enumerate() {
                        let val = if i + 1 < n && value.ty.is_cloned() {
                            format!("{t}.clone()")
                        } else {
                            t.clone()
                        };
                        self.emit_target(target, val, line);
                    }
                }
            }
            StmtKind::Print {
                items,
                trailing_comma,
            } => {
                for item in items {
                    let v = self.out_arg(item);
                    match item.ty {
                        ValueType::Str => self.w.line(&format!("cx.out.item_str({v});")),
                        ValueType::List(_) => self.w.line(&format!("cx.out.item_repr({v});")),
                        _ => self.w.line(&format!("cx.out.item_int({v});")),
                    }
                }
                if !trailing_comma {
                    self.w.line("cx.out.newline();");
                }
            }
            StmtKind::Break => match self.loops.last().cloned().flatten() {
                Some(label) => self.w.line(&format!("break '{label};")),
                None => self.w.line("break;"),
            },
            StmtKind::Continue => self.w.line("continue;"),
            StmtKind::Return { value } => match value {
                Some(v) if !matches!(v.ty, ValueType::None) => {
                    let v = self.value(v);
                    self.w.line(&format!("return Ok({v});"));
                }
                Some(v) => {
                    if !matches!(v.kind, ExprKind::NoneValue) {
                        let v = self.value(v);
                        self.w.line(&format!("{v};"));
                    }
                    self.w.line("return Ok(());");
                }
                None => self.w.line("return Ok(());"),
            },
            StmtKind::If { branches, orelse } => {
                for (i, (test, body)) in branches.iter().enumerate() {
                    self.comment_for(if i == 0 { s.span } else { test.span }, "statement");
                    let c = self.cond(test);
                    if i == 0 {
                        self.w.open(&format!("if {c} {{"));
                    } else {
                        self.w.reopen(&format!("}} else if {c} {{"));
                    }
                    self.emit_block(body);
                }
                if let Some(body) = orelse {
                    self.w.reopen("} else {");
                    self.emit_block(body);
                }
                self.w.close("}");
            }
            StmtKind::While {
                test,
                body,
                orelse,
                infinite,
            } => {
                self.comment_for(s.span, "statement");
                if *infinite {
                    self.loops.push(None);
                    self.w.open("loop {");
                    self.emit_block(body);
                    self.w.close("}");
                    self.loops.pop();
                } else if let Some(orelse) = orelse {
                    self.labels += 1;
                    let label = format!("pyx_while_{}", self.labels);
                    self.w.open(&format!("'{label}: {{"));
                    let c = self.cond(test);
                    self.loops.push(Some(label));
                    self.w.open(&format!("while {c} {{"));
                    self.emit_block(body);
                    self.w.close("}");
                    self.loops.pop();
                    self.w
                        .line("// else: runs when the loop ends without `break`");
                    self.emit_block(orelse);
                    self.w.close("}");
                } else {
                    let c = self.cond(test);
                    self.loops.push(None);
                    self.w.open(&format!("while {c} {{"));
                    self.emit_block(body);
                    self.w.close("}");
                    self.loops.pop();
                }
            }
            StmtKind::For {
                target,
                iter,
                body,
                orelse,
            } => {
                self.comment_for(s.span, "statement");
                let label = if orelse.is_some() {
                    self.labels += 1;
                    let label = format!("pyx_for_{}", self.labels);
                    self.w.open(&format!("'{label}: {{"));
                    Some(label)
                } else {
                    None
                };
                let x = self.tmp("x");
                match iter {
                    ForIter::Range { start, stop, step } => {
                        let a = self.value(start);
                        let b = self.value(stop);
                        let c = self.value(step);
                        self.w.open(&format!(
                            "for {x} in pyxidize_rt::range({a}, {b}, {c}, {line})? {{"
                        ));
                    }
                    ForIter::Seq { seq } => {
                        let st = self.tmp("s");
                        let v = self.value(seq);
                        self.w.line(&format!("let {st} = {v};"));
                        if seq.ty == ValueType::Str {
                            self.w
                                .open(&format!("for {x} in pyxidize_rt::str_items(&{st}) {{"));
                        } else {
                            // By index, like 1.0.1's FOR_LOOP: items added
                            // during the loop are visited too.
                            let n = self.tmp("n");
                            self.w.line(&format!("let mut {n} = 0;"));
                            self.w
                                .open(&format!("while let Some({x}) = {st}.item({n}) {{"));
                            self.w.line(&format!("{n} += 1;"));
                        }
                    }
                }
                let Target::Var { var } = target else {
                    unreachable!("tuple targets compile in dynamic mode only (D27)")
                };
                let assign = self.assign_to(var, x);
                self.w.line(&assign);
                self.loops.push(label);
                self.emit_block(body);
                self.loops.pop();
                self.w.close("}");
                if let Some(orelse) = orelse {
                    self.w
                        .line("// else: runs when the loop ends without `break`");
                    self.emit_block(orelse);
                    self.w.close("}");
                }
            }
        }
        let _ = line;
    }

    /// Assigns `value` (an evaluated temporary) to an assignment target.
    fn emit_target(&mut self, target: &Target, value: String, line: u32) {
        match target {
            Target::Var { var } => {
                let assign = self.assign_to(var, value);
                self.w.line(&assign);
            }
            Target::Attr { .. }
            | Target::ModuleAttr { .. }
            | Target::Tuple { .. }
            | Target::List { .. } => {
                unreachable!("attributes and unpacking compile in dynamic mode only (D27)")
            }
            Target::Item { seq, index } => {
                let l = self.list_operand(seq);
                let i = self.value(index);
                self.w.line(&format!("{l}.set({i}, {value}, {line})?;"));
            }
            Target::Slice { seq, lower, upper } => {
                let l = self.list_operand(seq);
                let lo = lower.as_ref().map(|e| self.value(e));
                let hi = upper.as_ref().map(|e| self.value(e));
                self.w.line(&format!(
                    "{l}.set_slice({}, {}, &{value});",
                    opt(lo),
                    opt(hi)
                ));
            }
        }
    }

    /// A list for a method call or operator: a local variable as is (no
    /// clone needed), anything else as a temporary handle. Never emits
    /// statements, so it is safe inside loop conditions.
    fn list_operand(&mut self, e: &tir::Expr) -> String {
        match &e.kind {
            ExprKind::Var {
                var: VarRef::Local { name } | VarRef::ModuleLocal { name },
            } => rust_ident(name),
            _ => {
                let v = self.value(e);
                paren(&v)
            }
        }
    }

    fn assign_to(&self, target: &VarRef, value: String) -> String {
        match target {
            VarRef::Local { name } | VarRef::ModuleLocal { name } => {
                format!("{} = {value};", rust_ident(name))
            }
            VarRef::Shared { name } => format!("cx.g.{} = Some({value});", rust_ident(name)),
        }
    }

    /// Evaluates into a temporary when the expression uses the context, so
    /// that the following statement can borrow `cx` mutably.
    fn hoisted(&mut self, e: &tir::Expr) -> String {
        let v = self.value(e);
        if uses_cx(e) {
            let t = self.tmp("v");
            self.w.line(&format!("let {t} = {v};"));
            t
        } else {
            v
        }
    }

    /// An argument for an `Out` method: an `i64`, or a `&str` for strings.
    /// Values that use the context are evaluated into a temporary first.
    fn out_arg(&mut self, e: &tir::Expr) -> String {
        if uses_cx(e) {
            let v = self.hoisted(e);
            if e.ty.is_cloned() { format!("&{v}") } else { v }
        } else {
            match e.ty {
                ValueType::Str => self.str_ref(e),
                ValueType::List(_) => format!("&{}", self.list_operand(e)),
                _ => self.value(e),
            }
        }
    }

    fn line_of(e: &tir::Expr) -> u32 {
        e.span.line
    }

    /// An owned value: `i64`, `String`, or `()`.
    fn value(&mut self, e: &tir::Expr) -> String {
        let line = Self::line_of(e);
        match &e.kind {
            ExprKind::Int { value } => {
                if *value < 0 {
                    format!("({value})")
                } else {
                    value.to_string()
                }
            }
            ExprKind::Str { value } => format!("String::from({value:?})"),
            ExprKind::Attr { .. }
            | ExprKind::ModuleCall { .. }
            | ExprKind::ModuleAttr { .. }
            | ExprKind::CallValue { .. }
            | ExprKind::CallMethod { .. }
            | ExprKind::FuncRef { .. }
            | ExprKind::BuiltinRef { .. }
            | ExprKind::NameError { .. } => {
                unreachable!("objects and function values compile in dynamic mode only (D27)")
            }
            ExprKind::Float { .. } | ExprKind::Long { .. } => {
                unreachable!("floats and longs compile in dynamic mode only (D27)")
            }
            ExprKind::NoneValue => "()".to_string(),
            ExprKind::DirScope { .. }
            | ExprKind::Eval { .. }
            | ExprKind::Exec { .. }
            | ExprKind::ModuleValue { .. } => {
                unreachable!("dir(), eval(), exec and modules compile in dynamic mode only (D27)")
            }
            ExprKind::Var { var } => match var {
                VarRef::Local { name } | VarRef::ModuleLocal { name } => {
                    if e.ty.is_cloned() {
                        format!("{}.clone()", rust_ident(name))
                    } else {
                        rust_ident(name)
                    }
                }
                VarRef::Shared { name } => format!(
                    "pyxidize_rt::global(&cx.g.{}, {name:?}, {line})?",
                    rust_ident(name)
                ),
            },
            ExprKind::Unary { op, operand } => {
                let v = self.value(operand);
                match op {
                    UnaryOp::Neg => format!("pyxidize_rt::neg({v}, {line})?"),
                    UnaryOp::Pos => v,
                    UnaryOp::Invert => format!("(!{})", paren(&v)),
                }
            }
            ExprKind::Binary { op, left, right } => self.binary(*op, left, right, line),
            ExprKind::Compare { .. } => {
                let c = self.cond(e);
                format!("i64::from({c})")
            }
            ExprKind::Not { operand } => {
                let c = self.cond(operand);
                format!("i64::from(!{})", paren(&c))
            }
            ExprKind::BoolOp { op, left, right } => {
                let t = self.tmp("b");
                let l = self.value(left);
                let r = self.value(right);
                let truthy = truth_of(&t, &left.ty);
                match op {
                    BoolOp::And => {
                        format!("{{ let {t} = {l}; if {truthy} {{ {r} }} else {{ {t} }} }}")
                    }
                    BoolOp::Or => {
                        format!("{{ let {t} = {l}; if {truthy} {{ {t} }} else {{ {r} }} }}")
                    }
                }
            }
            ExprKind::CallFunction { name, args } => {
                let call_args: Vec<String> = args.iter().map(|a| self.value(a)).collect();
                if args.iter().any(uses_cx) {
                    let mut lets = String::new();
                    let mut names = Vec::new();
                    for v in call_args {
                        let t = self.tmp("a");
                        lets.push_str(&format!("let {t} = {v}; "));
                        names.push(t);
                    }
                    format!(
                        "{{ {lets}{}(cx, {}).map_err(|pyx_e| pyx_e.called_from({}))? }}",
                        rust_ident(name),
                        names.join(", "),
                        e.span.line
                    )
                } else {
                    let mut all = vec!["cx".to_string()];
                    all.extend(call_args);
                    format!(
                        "{}({}).map_err(|pyx_e| pyx_e.called_from({}))?",
                        rust_ident(name),
                        all.join(", "),
                        e.span.line
                    )
                }
            }
            ExprKind::CallBinding {
                rust_path, args, ..
            } => {
                let call_args: Vec<String> = args
                    .iter()
                    .map(|a| {
                        if matches!(a.ty, ValueType::Str) {
                            self.str_ref(a)
                        } else {
                            self.value(a)
                        }
                    })
                    .collect();
                let call = format!("{rust_path}({})", call_args.join(", "));
                if matches!(e.ty, ValueType::Str) {
                    format!("String::from({call})")
                } else {
                    call
                }
            }
            ExprKind::CallBuiltin { builtin, args } => {
                let arg = &args[0];
                match builtin {
                    Builtin::Len => match arg.ty {
                        ValueType::List(_) => format!("{}.len_py()", self.list_operand(arg)),
                        _ => format!("pyxidize_rt::len({})", self.str_ref(arg)),
                    },
                    Builtin::Abs => {
                        let v = self.value(arg);
                        format!("pyxidize_rt::abs({v}, {line})?")
                    }
                    Builtin::Str => match arg.ty {
                        ValueType::Str => self.value(arg),
                        ValueType::List(_) => {
                            format!("pyxidize_rt::repr(&{})", self.list_operand(arg))
                        }
                        _ => {
                            let v = self.value(arg);
                            format!("{}.to_string()", paren(&v))
                        }
                    },
                    Builtin::Ord => format!("pyxidize_rt::ord({}, {line})?", self.str_ref(arg)),
                    Builtin::Chr => {
                        let v = self.value(arg);
                        format!("pyxidize_rt::chr({v}, {line})?")
                    }
                    Builtin::Range => {
                        let mut vals: Vec<String> = args.iter().map(|a| self.value(a)).collect();
                        let (a, b, c) = match vals.len() {
                            1 => ("0".to_string(), vals.remove(0), "1".to_string()),
                            2 => {
                                let b = vals.remove(1);
                                (vals.remove(0), b, "1".to_string())
                            }
                            _ => {
                                let c = vals.remove(2);
                                let b = vals.remove(1);
                                (vals.remove(0), b, c)
                            }
                        };
                        format!("pyxidize_rt::range_list({a}, {b}, {c}, {line})?")
                    }
                    _ => unreachable!("number built-ins compile in dynamic mode only (D27)"),
                }
            }
            ExprKind::List { items } => {
                if items.is_empty() {
                    format!("{}::new()", list_path(&e.ty))
                } else {
                    let vals: Vec<String> = items.iter().map(|i| self.value(i)).collect();
                    format!("pyxidize_rt::List::from_vec(vec![{}])", vals.join(", "))
                }
            }
            ExprKind::Index { seq, index } => match seq.ty {
                ValueType::Str => {
                    let s = self.str_ref(seq);
                    let i = self.value(index);
                    format!("pyxidize_rt::str_index({s}, {i}, {line})?")
                }
                _ => {
                    let l = self.list_operand(seq);
                    let i = self.value(index);
                    format!("{l}.get({i}, {line})?")
                }
            },
            ExprKind::Slice { seq, lower, upper } => {
                let target = match seq.ty {
                    ValueType::Str => self.str_ref(seq),
                    _ => self.list_operand(seq),
                };
                let lo = lower.as_ref().map(|e| self.value(e));
                let hi = upper.as_ref().map(|e| self.value(e));
                match seq.ty {
                    ValueType::Str => {
                        format!("pyxidize_rt::str_slice({target}, {}, {})", opt(lo), opt(hi))
                    }
                    _ => format!("{target}.slice({}, {})", opt(lo), opt(hi)),
                }
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => self.method_call(receiver, *method, args, line),
            ExprKind::Tuple { .. } | ExprKind::Dict { .. } => {
                unreachable!("tuples and dictionaries are compiled in dynamic mode")
            }
            ExprKind::Repr { value } => match value.ty {
                ValueType::Str => format!("pyxidize_rt::repr_str({})", self.str_ref(value)),
                ValueType::List(_) => format!("pyxidize_rt::repr(&{})", self.list_operand(value)),
                _ => {
                    let v = self.value(value);
                    format!("{}.to_string()", paren(&v))
                }
            },
        }
    }

    fn method_call(
        &mut self,
        receiver: &tir::Expr,
        method: ListMethod,
        args: &[tir::Expr],
        line: u32,
    ) -> String {
        // The list is evaluated before the arguments, as in 1.0.1; when an
        // argument uses the context, both go into temporaries first.
        let hoist = args.iter().any(uses_cx);
        let mut lets = String::new();
        let recv = if hoist {
            let v = self.value(receiver);
            let t = self.tmp("r");
            lets.push_str(&format!("let {t} = {v}; "));
            t
        } else {
            self.list_operand(receiver)
        };
        let mut vals = Vec::new();
        for a in args {
            let v = self.value(a);
            if hoist {
                let t = self.tmp("a");
                lets.push_str(&format!("let {t} = {v}; "));
                vals.push(t);
            } else {
                vals.push(v);
            }
        }
        let call = match method {
            ListMethod::Append => format!("{recv}.append({})", vals[0]),
            ListMethod::Insert => format!("{recv}.insert({}, {})", vals[0], vals[1]),
            ListMethod::Remove => format!("{recv}.remove(&{}, {line})?", vals[0]),
            ListMethod::Index => format!("{recv}.index(&{}, {line})?", vals[0]),
            ListMethod::Count => format!("{recv}.count(&{})", vals[0]),
            ListMethod::Reverse => format!("{recv}.reverse()"),
            ListMethod::Sort => format!("{recv}.sort()"),
            ListMethod::Keys | ListMethod::Values | ListMethod::Items | ListMethod::HasKey => {
                unreachable!("dictionary methods are compiled in dynamic mode")
            }
        };
        if lets.is_empty() {
            call
        } else {
            format!("{{ {lets}{call} }}")
        }
    }

    fn binary(&mut self, op: BinOp, left: &tir::Expr, right: &tir::Expr, line: u32) -> String {
        match (op, &left.ty, &right.ty) {
            (BinOp::Add, ValueType::List(_), _) => {
                self.pair_op(left, right, |l, r| format!("{l}.concat(&{r})"))
            }
            (BinOp::Mul, ValueType::List(_), _) => {
                self.pair_op(left, right, |l, r| format!("{l}.repeat({r}, {line})?"))
            }
            (BinOp::Mul, _, ValueType::List(_)) => self.pair_op(left, right, |l, r| {
                format!("pyxidize_rt::List::repeat_count_first({l}, &{r}, {line})?")
            }),
            (BinOp::Add, ValueType::Str, _) => {
                let l = self.str_ref(left);
                let r = self.str_ref(right);
                format!("pyxidize_rt::concat({l}, {r})")
            }
            (BinOp::Mul, ValueType::Str, _) => {
                let l = self.str_ref(left);
                let r = self.value(right);
                format!("pyxidize_rt::repeat({l}, {r}, {line})?")
            }
            (BinOp::Mul, _, ValueType::Str) => {
                let l = self.value(left);
                let r = self.str_ref(right);
                format!("pyxidize_rt::repeat_count_first({l}, {r}, {line})?")
            }
            (BinOp::BitOr | BinOp::BitXor | BinOp::BitAnd | BinOp::Shl | BinOp::Shr, _, _) => {
                let l = self.value(left);
                let r = self.value(right);
                format!("pyxidize_rt::bitop({:?}, {l}, {r}, {line})?", op.symbol())
            }
            _ => {
                let f = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    BinOp::Mul => "mul",
                    BinOp::Div => "div",
                    _ => "rem",
                };
                let l = self.value(left);
                let r = self.value(right);
                format!("pyxidize_rt::{f}({l}, {r}, {line})?")
            }
        }
    }

    /// An operation on two operands evaluated left to right. When either
    /// uses the context, both go into temporaries inside a block; otherwise
    /// list operands are borrowed directly.
    fn pair_op(
        &mut self,
        left: &tir::Expr,
        right: &tir::Expr,
        op: impl Fn(&str, &str) -> String,
    ) -> String {
        if uses_cx(left) || uses_cx(right) {
            let l = self.value(left);
            let tl = self.tmp("v");
            let r = self.value(right);
            let tr = self.tmp("v");
            format!("{{ let {tl} = {l}; let {tr} = {r}; {} }}", op(&tl, &tr))
        } else {
            let l = match left.ty {
                ValueType::List(_) => self.list_operand(left),
                _ => paren(&self.value(left)),
            };
            let r = match right.ty {
                ValueType::List(_) => self.list_operand(right),
                _ => paren(&self.value(right)),
            };
            op(&l, &r)
        }
    }

    /// A `&str` for a str-typed expression.
    fn str_ref(&mut self, e: &tir::Expr) -> String {
        match &e.kind {
            ExprKind::Str { value } => format!("{value:?}"),
            ExprKind::Var {
                var: VarRef::Local { name } | VarRef::ModuleLocal { name },
            } => format!("{}.as_str()", rust_ident(name)),
            _ => {
                let v = self.value(e);
                format!("{}.as_str()", paren(&v))
            }
        }
    }

    /// A `bool` for a condition.
    fn cond(&mut self, e: &tir::Expr) -> String {
        match &e.kind {
            ExprKind::Compare { first, rest } => self.compare(first, rest),
            ExprKind::Not { operand } => {
                let c = self.cond(operand);
                format!("!{}", paren(&c))
            }
            ExprKind::BoolOp { op, left, right } => {
                let l = self.cond(left);
                let r = self.cond(right);
                let sym = match op {
                    BoolOp::And => "&&",
                    BoolOp::Or => "||",
                };
                format!("{} {sym} {}", paren(&l), paren(&r))
            }
            ExprKind::Int { value } => (*value != 0).to_string(),
            _ => match e.ty {
                ValueType::Str => {
                    let s = self.str_ref(e);
                    format!("!{s}.is_empty()")
                }
                ValueType::List(_) => {
                    let l = self.list_operand(e);
                    format!("!{l}.is_empty()")
                }
                _ => {
                    let v = self.value(e);
                    format!("{} != 0", paren(&v))
                }
            },
        }
    }

    fn compare(
        &mut self,
        first: &tir::Expr,
        rest: &[(crate::syntax::ast::CmpOp, tir::Expr)],
    ) -> String {
        let line = first.span.line;
        if rest.iter().any(|(op, _)| op.is_membership()) {
            // Membership needs both operands evaluated, left to right,
            // before the test.
            let mut out = String::from("{ ");
            let mut closers = String::new();
            let t0 = self.tmp("c");
            let v0 = self.value(first);
            out.push_str(&format!("let {t0} = {v0}; "));
            let mut prev = (t0, first.ty.clone());
            for (i, (op, operand)) in rest.iter().enumerate() {
                let t = self.tmp("c");
                let v = self.value(operand);
                out.push_str(&format!("let {t} = {v}; "));
                let test = pair_test(*op, &prev.0, &t, &operand.ty, line);
                if i + 1 == rest.len() {
                    out.push_str(&test);
                } else {
                    out.push_str(&format!("if {test} {{ "));
                    closers.push_str(" } else { false }");
                }
                prev = (t, operand.ty.clone());
            }
            out.push_str(&closers);
            out.push_str(" }");
            return out;
        }
        if rest.len() == 1 {
            let (op, right) = &rest[0];
            let sym = op.rust_symbol();
            if first.ty == ValueType::Str {
                let l = self.str_ref(first);
                let r = self.str_ref(right);
                return format!("{l} {sym} {r}");
            }
            let l = self.value(first);
            let r = self.value(right);
            return format!("{} {sym} {}", paren(&l), paren(&r));
        }
        // A chain: each operand evaluated once, left to right, stopping at
        // the first false comparison.
        let mut names = Vec::new();
        let first_t = self.tmp("c");
        let first_v = self.value(first);
        names.push(first_t.clone());
        let mut out = format!("{{ let {first_t} = {first_v}; ");
        let mut closers = String::new();
        let mut prev = first_t;
        for (i, (op, operand)) in rest.iter().enumerate() {
            let t = self.tmp("c");
            let v = self.value(operand);
            let sym = op.rust_symbol();
            out.push_str(&format!("let {t} = {v}; "));
            if i + 1 == rest.len() {
                out.push_str(&format!("{prev} {sym} {t}"));
            } else {
                out.push_str(&format!("if {prev} {sym} {t} {{ "));
                closers.push_str(" } else { false }");
            }
            prev = t;
        }
        out.push_str(&closers);
        out.push_str(" }");
        out
    }
}

fn truth_of(name: &str, ty: &ValueType) -> String {
    match ty {
        ValueType::Str | ValueType::List(_) => format!("!{name}.is_empty()"),
        _ => format!("{name} != 0"),
    }
}

/// One comparison of two evaluated temporaries.
fn pair_test(op: CmpOp, left: &str, right: &str, right_ty: &ValueType, line: u32) -> String {
    let test = |l: &str, r: &str| match right_ty {
        ValueType::Str => format!("pyxidize_rt::str_contains(&{l}, &{r}, {line})?"),
        _ => format!("{r}.contains(&{l})"),
    };
    match op {
        CmpOp::In => test(left, right),
        CmpOp::NotIn => format!("!{}", test(left, right)),
        other => format!("{left} {} {right}", other.rust_symbol()),
    }
}

/// The Rust path of a list type, for `List::<T>::new()`.
fn list_path(ty: &ValueType) -> String {
    match ty {
        ValueType::List(item) => format!("pyxidize_rt::List::<{}>", item.rust_type()),
        other => other.rust_type(),
    }
}

/// Wraps an expression in parentheses unless it is a simple token.
fn paren(s: &str) -> String {
    let simple = s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        || (s.starts_with('(') && s.ends_with(')') && balanced_outer(s));
    if simple {
        s.to_string()
    } else {
        format!("({s})")
    }
}

fn balanced_outer(s: &str) -> bool {
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 && i != s.len() - 1 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_version_matches_its_manifest() {
        let manifest = include_str!("../../runtime/Cargo.toml");
        assert!(
            manifest.contains(&format!("version = \"{RUNTIME_VERSION}\"")),
            "update RUNTIME_VERSION to match runtime/Cargo.toml"
        );
    }

    #[test]
    fn package_names() {
        assert_eq!(package_name("examples/fib.py"), "fib");
        assert_eq!(package_name("My Prog.py"), "my-prog");
        assert_eq!(package_name("1st.py"), "py-1st");
    }

    #[test]
    fn identifiers_are_injective() {
        assert_eq!(rust_ident("x"), "x");
        assert_eq!(rust_ident("type"), "type_py");
        assert_eq!(rust_ident("type_py"), "type_py_py");
        assert_eq!(rust_ident("cx"), "cx_py");
    }

    #[test]
    fn paren_wraps_complex() {
        assert_eq!(paren("x"), "x");
        assert_eq!(paren("a + b"), "(a + b)");
        assert_eq!(paren("(a) + (b)"), "((a) + (b))");
    }
}
