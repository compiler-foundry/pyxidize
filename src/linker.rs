//! Linking a program's own modules (0.5.0).
//!
//! `import m` and `from m import a` of a module `m.py` next to the program
//! are resolved before analysis, so the rest of the compiler sees one
//! module. Each module's top-level names are renamed to `m.name` (a dot
//! cannot appear in a Python name, so nothing clashes), its code is put
//! where it is first imported, as 1.0.1 runs a module's code on its first
//! import, and the importer's `m.name`, `m.f(...)` and imported names are
//! rewritten to those names.
//!
//! The loader is a port: the command line reads files next to the
//! program; a library user can supply sources from anywhere.

use std::collections::{HashMap, HashSet};

use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::events::NoopObserver;
use crate::semantics::modules;
use crate::source::{SourceFile, Span};
use crate::syntax::ast::{self, Expr, ExprKind, Stmt, StmtKind, Target};

/// Finds the source of a module by its name.
pub trait ModuleLoader {
    fn load(&self, name: &str) -> Option<SourceFile>;
}

/// A loader that finds nothing: programs without modules of their own.
pub struct NoModules;

impl ModuleLoader for NoModules {
    fn load(&self, _name: &str) -> Option<SourceFile> {
        None
    }
}

struct Linker<'a> {
    loader: &'a dyn ModuleLoader,
    /// Modules being linked, to detect import cycles.
    stack: Vec<String>,
    /// Linked and renamed bodies, by module name.
    cache: HashMap<String, Vec<Stmt>>,
    /// Public top-level names of each module.
    exports: HashMap<String, Vec<String>>,
    diags: Diagnostics,
}

/// Links `module`'s own imports into it.
pub fn link(module: ast::Module, loader: &dyn ModuleLoader) -> Result<ast::Module, Diagnostics> {
    MISSING.with(|m| m.borrow_mut().clear());
    let mut l = Linker {
        loader,
        stack: Vec::new(),
        cache: HashMap::new(),
        exports: HashMap::new(),
        diags: Diagnostics::new(),
    };
    let body = l.link_body(module.body, None);
    if l.diags.has_errors() {
        return Err(l.diags);
    }
    let body = l.assemble(body);
    Ok(ast::Module { body, ..module })
}

fn is_user_module(name: &str) -> bool {
    !modules::is_builtin_module(name) && !MISSING.with(|m| m.borrow().contains(name))
}

thread_local! {
    /// Modules found nowhere in this link (0.14.0): their imports stay
    /// import statements, for analysis to judge.
    static MISSING: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

/// Every import statement of a body, inside functions, classes and blocks
/// too: the modules they name are loaded, and their names are visible to
/// the whole module (D43). The statements stay where they are; each runs
/// its module's code when it is reached (0.12.0).
fn all_imports(body: &[Stmt]) -> Vec<Stmt> {
    fn walk(stmts: &[Stmt], out: &mut Vec<Stmt>) {
        for s in stmts {
            match &s.kind {
                StmtKind::Import { .. } | StmtKind::FromImport { .. } => out.push(s.clone()),
                StmtKind::FuncDef(def) => walk(&def.body, out),
                StmtKind::ClassDef(class) => walk(&class.body, out),
                StmtKind::If { branches, orelse } => {
                    for (_, b) in branches {
                        walk(b, out);
                    }
                    if let Some(b) = orelse {
                        walk(b, out);
                    }
                }
                StmtKind::While { body, orelse, .. } | StmtKind::For { body, orelse, .. } => {
                    walk(body, out);
                    if let Some(b) = orelse {
                        walk(b, out);
                    }
                }
                StmtKind::Try {
                    body,
                    handlers,
                    finally,
                } => {
                    walk(body, out);
                    for h in handlers {
                        walk(&h.body, out);
                    }
                    if let Some(b) = finally {
                        walk(b, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(body, &mut out);
    out
}

/// A name expression at a span.
fn name_expr(id: &str, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Name { id: id.to_string() },
        span,
    }
}

/// `m.__import__()` as a statement: runs module `m`'s code the first time.
fn import_call(m: &str, span: Span) -> Stmt {
    Stmt {
        kind: StmtKind::Expr {
            value: Expr {
                kind: ExprKind::Call {
                    func: ast::Name {
                        id: format!("{m}.__import__"),
                        span,
                    },
                    args: Vec::new(),
                },
                span,
            },
        },
        span,
    }
}

/// Replaces each import of a module of our own, anywhere in a body, with
/// the call that runs the module's code the first time it is reached.
fn replace_imports(stmts: Vec<Stmt>) -> Vec<Stmt> {
    let mut out = Vec::new();
    for mut s in stmts {
        match &mut s.kind {
            StmtKind::Import { names } if names.iter().any(|n| is_user_module(&n.id)) => {
                let (user, builtin): (Vec<_>, Vec<_>) =
                    names.drain(..).partition(|n| is_user_module(&n.id));
                for n in &user {
                    out.push(import_call(&n.id, s.span));
                }
                if !builtin.is_empty() {
                    out.push(Stmt {
                        kind: StmtKind::Import { names: builtin },
                        span: s.span,
                    });
                }
                continue;
            }
            StmtKind::FromImport { module, .. } if is_user_module(&module.id) => {
                out.push(import_call(&module.id, s.span));
                continue;
            }
            StmtKind::FuncDef(def) => def.body = replace_imports(std::mem::take(&mut def.body)),
            StmtKind::ClassDef(class) => {
                class.body = replace_imports(std::mem::take(&mut class.body))
            }
            StmtKind::If { branches, orelse } => {
                for (_, b) in branches.iter_mut() {
                    *b = replace_imports(std::mem::take(b));
                }
                if let Some(b) = orelse {
                    *b = replace_imports(std::mem::take(b));
                }
            }
            StmtKind::While { body, orelse, .. } | StmtKind::For { body, orelse, .. } => {
                *body = replace_imports(std::mem::take(body));
                if let Some(b) = orelse {
                    *b = replace_imports(std::mem::take(b));
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                *body = replace_imports(std::mem::take(body));
                for h in handlers.iter_mut() {
                    h.body = replace_imports(std::mem::take(&mut h.body));
                }
                if let Some(b) = finally {
                    *b = replace_imports(std::mem::take(b));
                }
            }
            _ => {}
        }
        out.push(s);
    }
    out
}

/// The names a module's top level binds (renamed, `m.x`), in blocks too.
fn bound_names(stmts: &[Stmt], out: &mut Vec<String>) {
    let add = |n: &str, out: &mut Vec<String>| {
        if !out.iter().any(|x| x == n) {
            out.push(n.to_string());
        }
    };
    for s in stmts {
        match &s.kind {
            StmtKind::Assign { targets, .. } | StmtKind::Del { targets } => {
                for t in targets {
                    for n in t.names() {
                        add(&n.id, out);
                    }
                }
            }
            StmtKind::FuncDef(def) => add(&def.name.id, out),
            StmtKind::ClassDef(c) => add(&c.name.id, out),
            // `access x: ...` binds `x` in the scope (0.13.0).
            StmtKind::Access {
                names: Some(names), ..
            } => {
                for n in names {
                    add(&n.id, out);
                }
            }
            StmtKind::For {
                target,
                body,
                orelse,
                ..
            } => {
                for n in target.names() {
                    add(&n.id, out);
                }
                bound_names(body, out);
                if let Some(b) = orelse {
                    bound_names(b, out);
                }
            }
            StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    bound_names(b, out);
                }
                if let Some(b) = orelse {
                    bound_names(b, out);
                }
            }
            StmtKind::While { body, orelse, .. } => {
                bound_names(body, out);
                if let Some(b) = orelse {
                    bound_names(b, out);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                bound_names(body, out);
                for h in handlers {
                    for n in h.target.iter().flat_map(|t| t.names()) {
                        add(&n.id, out);
                    }
                    bound_names(&h.body, out);
                }
                if let Some(b) = finally {
                    bound_names(b, out);
                }
            }
            _ => {}
        }
    }
}

/// Names declared `global` inside a body's functions.
fn declared_global(stmts: &[Stmt], out: &mut HashSet<String>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Global { names } => out.extend(names.iter().map(|n| n.id.clone())),
            StmtKind::FuncDef(def) => declared_global(&def.body, out),
            StmtKind::ClassDef(c) => declared_global(&c.body, out),
            StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    declared_global(b, out);
                }
                if let Some(b) = orelse {
                    declared_global(b, out);
                }
            }
            StmtKind::While { body, orelse, .. } | StmtKind::For { body, orelse, .. } => {
                declared_global(body, out);
                if let Some(b) = orelse {
                    declared_global(b, out);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                declared_global(body, out);
                for h in handlers {
                    declared_global(&h.body, out);
                }
                if let Some(b) = finally {
                    declared_global(b, out);
                }
            }
            _ => {}
        }
    }
}

impl Linker<'_> {
    /// Loads the modules a body imports and renames its names: its own
    /// top-level names when it is the module `own`, and the importer's view
    /// of each imported module.
    fn link_body(&mut self, body: Vec<Stmt>, own: Option<&str>) -> Vec<Stmt> {
        // 1. Load every imported module of our own.
        let mut aliases: HashSet<String> = HashSet::new();
        let mut names: HashMap<String, String> = HashMap::new();
        for s in &all_imports(&body) {
            match &s.kind {
                StmtKind::Import { names: ns } => {
                    for n in ns {
                        if is_user_module(&n.id) && self.load(&n.id, n.span) {
                            aliases.insert(n.id.clone());
                        }
                    }
                }
                StmtKind::FromImport { module, names: ns }
                    if is_user_module(&module.id) && self.load(&module.id, module.span) =>
                {
                    let exported = self.exports.get(&module.id).cloned().unwrap_or_default();
                    match ns {
                        Some(ns) => {
                            for n in ns {
                                if exported.contains(&n.id) {
                                    names.insert(n.id.clone(), format!("{}.{}", module.id, n.id));
                                } else {
                                    self.diags.push(Diagnostic::error(
                                        "E529",
                                        format!("module `{}` has no `{}`", module.id, n.id),
                                        n.span,
                                    ));
                                }
                            }
                        }
                        None => {
                            for e in exported.iter().filter(|e| !e.starts_with('_')) {
                                names.insert(e.clone(), format!("{}.{e}", module.id));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        // 2. Rename this module's own top-level names.
        if let Some(own) = own {
            let mut top = Vec::new();
            top_level_names(&body, &mut top);
            for n in top {
                names.insert(n.clone(), format!("{own}.{n}"));
            }
        }
        let mut body = body;
        let r = Renamer {
            names: &names,
            modules: &aliases,
            module_name: own.unwrap_or("__main__"),
        };
        r.block(&mut body, &HashSet::new(), false);
        // The imports stay, as markers that `expand` replaces with code.
        body
    }

    /// The whole program (0.12.0): for each module of our own, a flag
    /// `m.__loaded__`, its plain functions, its other top-level code as the
    /// function `m.__body__` (whose names are global), and `m.__import__`,
    /// which runs that code the first time; then the program, where each
    /// import of a module of our own calls `m.__import__()` when reached,
    /// as 1.0.1 runs a module's code at its first import. A module that
    /// imports itself, or one being imported, sees the part already run.
    fn assemble(&self, body: Vec<Stmt>) -> Vec<Stmt> {
        let mut prelude = Vec::new();
        let mut functions = Vec::new();
        let mut mods: Vec<&String> = self.cache.keys().collect();
        mods.sort();
        for m in mods {
            let mbody = self.cache[m].clone();
            let span = mbody.first().map(|s| s.span).unwrap_or_default();
            let flag = format!("{m}.__loaded__");
            prelude.push(Stmt {
                kind: StmtKind::Assign {
                    targets: vec![Target::Name {
                        name: ast::Name {
                            id: flag.clone(),
                            span,
                        },
                    }],
                    value: Expr {
                        kind: ExprKind::Int { value: 0 },
                        span,
                    },
                },
                span,
            });
            // A function defined once at the top level, whose name nothing
            // in the module assigns, stays a plain function.
            let mut all_defs: Vec<String> = Vec::new();
            fn defs(stmts: &[Stmt], out: &mut Vec<String>) {
                for s in stmts {
                    match &s.kind {
                        StmtKind::FuncDef(d) => out.push(d.name.id.clone()),
                        StmtKind::If { branches, orelse } => {
                            for (_, b) in branches {
                                defs(b, out);
                            }
                            if let Some(b) = orelse {
                                defs(b, out);
                            }
                        }
                        StmtKind::While { body, orelse, .. }
                        | StmtKind::For { body, orelse, .. } => {
                            defs(body, out);
                            if let Some(b) = orelse {
                                defs(b, out);
                            }
                        }
                        StmtKind::Try {
                            body,
                            handlers,
                            finally,
                        } => {
                            defs(body, out);
                            for h in handlers {
                                defs(&h.body, out);
                            }
                            if let Some(b) = finally {
                                defs(b, out);
                            }
                        }
                        _ => {}
                    }
                }
            }
            defs(&mbody, &mut all_defs);
            let mut declared = HashSet::new();
            declared_global(&mbody, &mut declared);
            let mut assigned = Vec::new();
            bound_names(
                &mbody
                    .iter()
                    .filter(|s| !matches!(s.kind, StmtKind::FuncDef(_)))
                    .cloned()
                    .collect::<Vec<_>>(),
                &mut assigned,
            );
            let mut rest = Vec::new();
            // A module with an `access` statement keeps every `def` as
            // code that binds a variable, which `access *` can protect.
            let has_access = crate::syntax::ast::has_access(&mbody);
            for s in mbody {
                if let StmtKind::FuncDef(d) = &s.kind {
                    let n = &d.name.id;
                    if !has_access && all_defs.iter().filter(|x| *x == n).count() == 1
                        && !assigned.contains(n)
                        && !declared.contains(n)
                    {
                        functions.push(s);
                        continue;
                    }
                }
                rest.push(s);
            }
            let mut names = Vec::new();
            bound_names(&rest, &mut names);
            let mut fbody = Vec::new();
            if !names.is_empty() {
                fbody.push(Stmt {
                    kind: StmtKind::Global {
                        names: names
                            .iter()
                            .map(|n| ast::Name {
                                id: n.clone(),
                                span,
                            })
                            .collect(),
                    },
                    span,
                });
            }
            fbody.extend(rest);
            if fbody.is_empty() {
                fbody.push(Stmt {
                    kind: StmtKind::Pass,
                    span,
                });
            }
            let def = |name: String, body: Vec<Stmt>| Stmt {
                kind: StmtKind::FuncDef(ast::FuncDef {
                    name: ast::Name { id: name, span },
                    params: Vec::new(),
                    varargs: false,
                    body,
                    header: span,
                }),
                span,
            };
            functions.push(def(format!("{m}.__body__"), fbody));
            let set = Stmt {
                kind: StmtKind::Assign {
                    targets: vec![Target::Name {
                        name: ast::Name {
                            id: flag.clone(),
                            span,
                        },
                    }],
                    value: Expr {
                        kind: ExprKind::Int { value: 1 },
                        span,
                    },
                },
                span,
            };
            let run = Stmt {
                kind: StmtKind::Expr {
                    value: Expr {
                        kind: ExprKind::Call {
                            func: ast::Name {
                                id: format!("{m}.__body__"),
                                span,
                            },
                            args: Vec::new(),
                        },
                        span,
                    },
                },
                span,
            };
            let guard = Stmt {
                kind: StmtKind::If {
                    branches: vec![(
                        Expr {
                            kind: ExprKind::Not {
                                operand: Box::new(name_expr(&flag, span)),
                            },
                            span,
                        },
                        vec![set, run],
                    )],
                    orelse: None,
                },
                span,
            };
            let global = Stmt {
                kind: StmtKind::Global {
                    names: vec![ast::Name { id: flag, span }],
                },
                span,
            };
            functions.push(def(format!("{m}.__import__"), vec![global, guard]));
        }
        let mut out = prelude;
        out.extend(replace_imports(functions));
        out.extend(replace_imports(body));
        out
    }

    /// Loads, checks and links module `name`; false when it cannot be used.
    fn load(&mut self, name: &str, at: Span) -> bool {
        if self.cache.contains_key(name) {
            return true;
        }
        // A module being imported: 1.0.1 gives the importer the part of
        // it already run (0.12.0; E530 retired).
        if self.stack.iter().any(|m| m == name) {
            return true;
        }
        // A module found nowhere stays an import of an unknown module:
        // analysis makes it ImportError at run time (W311) or E528 (0.14.0).
        let Some(source) = self.loader.load(name) else {
            MISSING.with(|m| m.borrow_mut().insert(name.to_string()));
            return false;
        };
        let parsed = match crate::syntax::parse(&source, &mut NoopObserver) {
            Ok(m) => m,
            Err(d) => {
                self.module_errors(name, &source, &d, at);
                return false;
            }
        };
        let mut exported = Vec::new();
        top_level_names(&parsed.body, &mut exported);
        self.exports.insert(name.to_string(), exported);
        self.stack.push(name.to_string());
        // Link the module's own imports, check it as a program on its own,
        // then rename it.
        let before = self.diags.len();
        let linked = self.link_body(parsed.body.clone(), None);
        if self.diags.len() > before {
            self.stack.pop();
            return false;
        }
        let standalone = ast::Module {
            body: self.assemble(linked),
            ..parsed.clone()
        };
        if let Err(d) = crate::semantics::analyze_with(
            &standalone,
            &crate::bindings::BindingSet::new(),
            crate::semantics::Mode::Auto,
            &mut NoopObserver,
        ) {
            self.stack.pop();
            self.module_errors(name, &source, &d, at);
            return false;
        }
        let body = self.link_body(parsed.body, Some(name));
        self.stack.pop();
        self.cache.insert(name.to_string(), body);
        true
    }

    fn module_errors(&mut self, name: &str, source: &SourceFile, d: &Diagnostics, at: Span) {
        let mut diag = Diagnostic::error(
            "E531",
            format!("module `{name}` ({}) has errors", source.name()),
            at,
        );
        for line in d.render(source).lines() {
            diag = diag.with_note(line.to_string());
        }
        self.diags.push(diag);
    }
}

/// Top-level names a module defines: assigned names, functions, classes
/// and `for` targets, in order.
fn top_level_names(body: &[Stmt], out: &mut Vec<String>) {
    let add = |n: &str, out: &mut Vec<String>| {
        if !out.iter().any(|x| x == n) && !n.contains('.') {
            out.push(n.to_string());
        }
    };
    for s in body {
        match &s.kind {
            StmtKind::Assign { targets, .. } | StmtKind::Del { targets } => {
                for t in targets {
                    for name in t.names() {
                        add(&name.id, out);
                    }
                }
            }
            StmtKind::FuncDef(def) => add(&def.name.id, out),
            StmtKind::ClassDef(c) => add(&c.name.id, out),
            StmtKind::Access {
                names: Some(names), ..
            } => {
                for n in names {
                    add(&n.id, out);
                }
            }
            StmtKind::For {
                target,
                body,
                orelse,
                ..
            } => {
                for name in target.names() {
                    add(&name.id, out);
                }
                top_level_names(body, out);
                if let Some(b) = orelse {
                    top_level_names(b, out);
                }
            }
            StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    top_level_names(b, out);
                }
                if let Some(b) = orelse {
                    top_level_names(b, out);
                }
            }
            StmtKind::While { body, orelse, .. } => {
                top_level_names(body, out);
                if let Some(b) = orelse {
                    top_level_names(b, out);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                top_level_names(body, out);
                for h in handlers {
                    for name in h.target.iter().flat_map(|t| t.names()) {
                        add(&name.id, out);
                    }
                    top_level_names(&h.body, out);
                }
                if let Some(b) = finally {
                    top_level_names(b, out);
                }
            }
            _ => {}
        }
    }
}

/// Names assigned in a function body (its locals before `global`).
fn assigned_in(body: &[Stmt], out: &mut HashSet<String>, globals: &mut HashSet<String>) {
    for s in body {
        match &s.kind {
            // A `def` or `class` statement binds its name (0.11.0).
            StmtKind::FuncDef(def) => {
                out.insert(def.name.id.clone());
            }
            StmtKind::ClassDef(class) => {
                out.insert(class.name.id.clone());
            }
            StmtKind::Assign { targets, .. } | StmtKind::Del { targets } => {
                for t in targets {
                    for name in t.names() {
                        out.insert(name.id.clone());
                    }
                }
            }
            StmtKind::Global { names } => {
                for n in names {
                    globals.insert(n.id.clone());
                }
            }
            StmtKind::Access {
                names: Some(names), ..
            } => {
                for n in names {
                    out.insert(n.id.clone());
                }
            }
            StmtKind::For {
                target,
                body,
                orelse,
                ..
            } => {
                for name in target.names() {
                    out.insert(name.id.clone());
                }
                assigned_in(body, out, globals);
                if let Some(b) = orelse {
                    assigned_in(b, out, globals);
                }
            }
            StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    assigned_in(b, out, globals);
                }
                if let Some(b) = orelse {
                    assigned_in(b, out, globals);
                }
            }
            StmtKind::While { body, orelse, .. } => {
                assigned_in(body, out, globals);
                if let Some(b) = orelse {
                    assigned_in(b, out, globals);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                assigned_in(body, out, globals);
                for h in handlers {
                    for name in h.target.iter().flat_map(|t| t.names()) {
                        out.insert(name.id.clone());
                    }
                    assigned_in(&h.body, out, globals);
                }
                if let Some(b) = finally {
                    assigned_in(b, out, globals);
                }
            }
            _ => {}
        }
    }
}

/// Rewrites names: `names` maps old names to new ones outside local
/// scopes; `modules` are aliases whose `m.x` becomes the name `m.x`.
struct Renamer<'a> {
    names: &'a HashMap<String, String>,
    modules: &'a HashSet<String>,
    /// The module's `__name__`: `__main__` for the program itself.
    module_name: &'a str,
}

impl Renamer<'_> {
    fn name(&self, id: &mut String, locals: &HashSet<String>) {
        if !locals.contains(id.as_str())
            && let Some(new) = self.names.get(id.as_str())
        {
            *id = new.clone();
        }
    }

    fn block(&self, stmts: &mut [Stmt], locals: &HashSet<String>, in_class: bool) {
        for s in stmts {
            self.stmt(s, locals, in_class);
        }
    }

    fn function(&self, def: &mut ast::FuncDef) {
        let mut assigned = HashSet::new();
        let mut globals = HashSet::new();
        assigned_in(&def.body, &mut assigned, &mut globals);
        let mut locals: HashSet<String> = def.params.iter().map(|p| p.id.clone()).collect();
        locals.extend(assigned.into_iter().filter(|n| !globals.contains(n)));
        self.block(&mut def.body, &locals, false);
    }

    fn stmt(&self, s: &mut Stmt, locals: &HashSet<String>, in_class: bool) {
        match &mut s.kind {
            StmtKind::Expr { value } => self.expr(value, locals),
            StmtKind::Assign { targets, value } => {
                self.expr(value, locals);
                for t in targets {
                    self.target(t, locals, in_class);
                }
            }
            StmtKind::Del { targets } => {
                for t in targets {
                    self.target(t, locals, in_class);
                }
            }
            StmtKind::Print { items, .. } => {
                for e in items {
                    self.expr(e, locals);
                }
            }
            StmtKind::Return { value: Some(v) } => self.expr(v, locals),
            StmtKind::Global { names } => {
                for n in names {
                    self.name(&mut n.id, &HashSet::new());
                }
            }
            // Class attributes keep their names, as for targets.
            StmtKind::Access {
                names: Some(names), ..
            } if !in_class => {
                for n in names {
                    self.name(&mut n.id, locals);
                }
            }
            StmtKind::If { branches, orelse } => {
                for (t, b) in branches {
                    self.expr(t, locals);
                    self.block(b, locals, in_class);
                }
                if let Some(b) = orelse {
                    self.block(b, locals, in_class);
                }
            }
            StmtKind::While { test, body, orelse } => {
                self.expr(test, locals);
                self.block(body, locals, in_class);
                if let Some(b) = orelse {
                    self.block(b, locals, in_class);
                }
            }
            StmtKind::For {
                target,
                iter,
                body,
                orelse,
            } => {
                self.expr(iter, locals);
                self.target(target, locals, in_class);
                self.block(body, locals, in_class);
                if let Some(b) = orelse {
                    self.block(b, locals, in_class);
                }
            }
            StmtKind::FuncDef(def) => {
                if !in_class {
                    self.name(&mut def.name.id, locals);
                }
                self.function(def);
            }
            StmtKind::ClassDef(class) => {
                self.name(&mut class.name.id, locals);
                for b in &mut class.bases {
                    self.expr(b, locals);
                }
                // The names the body binds are the class's own (0.11.0):
                // reads of them in the body stay unqualified.
                let mut assigned = HashSet::new();
                let mut globals = HashSet::new();
                assigned_in(&class.body, &mut assigned, &mut globals);
                let mut inner = locals.clone();
                inner.extend(assigned);
                self.block(&mut class.body, &inner, true);
            }
            StmtKind::Raise { exc, value } => {
                self.expr(exc, locals);
                if let Some(v) = value {
                    self.expr(v, locals);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                self.block(body, locals, in_class);
                for h in handlers {
                    if let Some(spec) = &mut h.spec {
                        self.expr(spec, locals);
                    }
                    if let Some(t) = &mut h.target {
                        self.target(t, locals, in_class);
                    }
                    self.block(&mut h.body, locals, in_class);
                }
                if let Some(b) = finally {
                    self.block(b, locals, in_class);
                }
            }
            _ => {}
        }
    }

    fn target(&self, t: &mut Target, locals: &HashSet<String>, in_class: bool) {
        match t {
            // Class attributes keep their names.
            Target::Name { .. } if in_class => {}
            Target::Name { name } => self.name(&mut name.id, locals),
            Target::Attr { object, name, .. } => {
                // `m.x = v` on a module alias assigns `m.x`.
                if let ExprKind::Name { id } = &object.kind
                    && self.modules.contains(id)
                    && !locals.contains(id)
                {
                    *t = Target::Name {
                        name: ast::Name {
                            id: format!("{id}.{}", name.id),
                            span: name.span,
                        },
                    };
                } else {
                    self.expr(object, locals);
                }
            }
            Target::Item { seq, index, .. } => {
                self.expr(seq, locals);
                self.expr(index, locals);
            }
            Target::Slice {
                seq, lower, upper, ..
            } => {
                self.expr(seq, locals);
                if let Some(e) = lower {
                    self.expr(e, locals);
                }
                if let Some(e) = upper {
                    self.expr(e, locals);
                }
            }
            Target::Tuple { items, .. } | Target::List { items, .. } => {
                for t in items {
                    self.target(t, locals, in_class);
                }
            }
        }
    }

    fn expr(&self, e: &mut Expr, locals: &HashSet<String>) {
        // `m.name` and `m.f(args)` on a module alias.
        let module_of = |x: &Expr| match &x.kind {
            ExprKind::Name { id } if self.modules.contains(id) && !locals.contains(id) => {
                Some(id.clone())
            }
            _ => None,
        };
        match &mut e.kind {
            ExprKind::Attr { object, name } => {
                // `m.__dict__` stays an attribute: the module object makes
                // the dictionary (0.13.0).
                if let Some(m) = module_of(object).filter(|_| name.id != "__dict__") {
                    e.kind = ExprKind::Name {
                        id: format!("{m}.{}", name.id),
                    };
                    return;
                }
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                if let Some(m) = module_of(receiver) {
                    let mut args = std::mem::take(args);
                    for a in &mut args {
                        self.expr(a, locals);
                    }
                    e.kind = ExprKind::Call {
                        func: ast::Name {
                            id: format!("{m}.{}", method.id),
                            span: method.span,
                        },
                        args,
                    };
                    return;
                }
            }
            // [1.0.1] import.c: each module's dictionary holds `__name__`.
            ExprKind::Name { id }
                if id == "__name__"
                    && !locals.contains(id.as_str())
                    && !self.names.contains_key("__name__") =>
            {
                e.kind = ExprKind::Str {
                    value: self.module_name.to_string(),
                };
                return;
            }
            ExprKind::Name { id } => {
                self.name(id, locals);
                return;
            }
            ExprKind::Call { func, .. } => self.name(&mut func.id, locals),
            // A lambda is a scope of its own: its parameters are local, any
            // other name is the module's (no nested scopes in 1.0.1).
            ExprKind::Lambda { def } => {
                self.function(def);
                return;
            }
            _ => {}
        }
        for c in children_mut(e) {
            self.expr(c, locals);
        }
    }
}

fn children_mut(e: &mut Expr) -> Vec<&mut Expr> {
    match &mut e.kind {
        ExprKind::Int { .. }
        | ExprKind::Float { .. }
        | ExprKind::Long { .. }
        | ExprKind::Str { .. }
        | ExprKind::Lambda { .. }
        | ExprKind::Name { .. } => Vec::new(),
        ExprKind::CallExpr { callee, args } => {
            let mut v = vec![&mut **callee];
            v.extend(args.iter_mut());
            v
        }
        ExprKind::Attr { object, .. } => vec![object],
        ExprKind::MethodCall { receiver, args, .. } => {
            let mut v = vec![&mut **receiver];
            v.extend(args.iter_mut());
            v
        }
        ExprKind::Call { args, .. }
        | ExprKind::List { items: args }
        | ExprKind::Tuple { items: args } => args.iter_mut().collect(),
        ExprKind::Dict { pairs } => pairs.iter_mut().flat_map(|(k, v)| [k, v]).collect(),
        ExprKind::Index { seq, index } => vec![seq, index],
        ExprKind::Slice { seq, lower, upper } => {
            let mut v = vec![&mut **seq];
            if let Some(x) = lower {
                v.push(x);
            }
            if let Some(x) = upper {
                v.push(x);
            }
            v
        }
        ExprKind::Unary { operand, .. }
        | ExprKind::Not { operand }
        | ExprKind::Repr { value: operand } => {
            vec![operand]
        }
        ExprKind::Binary { left, right, .. } | ExprKind::BoolOp { left, right, .. } => {
            vec![left, right]
        }
        ExprKind::Compare { first, rest } => {
            let mut v = vec![&mut **first];
            v.extend(rest.iter_mut().map(|(_, x)| x));
            v
        }
    }
}
