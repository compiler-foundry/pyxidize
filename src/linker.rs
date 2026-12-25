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
    let mut done = HashSet::new();
    let body = l.expand(body, &mut done);
    Ok(ast::Module { body, ..module })
}

fn is_user_module(name: &str) -> bool {
    !modules::is_builtin_module(name)
}

/// Moves imports of the program's own modules found inside functions and
/// blocks to the top of the body (D43): the module's code then runs when
/// the importing module starts, where 1.0.1 runs it when the import
/// statement is first reached.
fn hoist_nested_imports(mut body: Vec<Stmt>) -> Vec<Stmt> {
    fn walk(stmts: &mut [Stmt], out: &mut Vec<Stmt>) {
        for s in stmts.iter_mut() {
            match &mut s.kind {
                StmtKind::Import { names } if names.iter().any(|n| is_user_module(&n.id)) => {
                    let (user, builtin): (Vec<_>, Vec<_>) =
                        names.drain(..).partition(|n| is_user_module(&n.id));
                    out.push(Stmt {
                        kind: StmtKind::Import { names: user },
                        span: s.span,
                    });
                    if builtin.is_empty() {
                        s.kind = StmtKind::Pass;
                    } else {
                        *names = builtin;
                    }
                }
                StmtKind::FromImport { module, .. } if is_user_module(&module.id) => {
                    let kind = std::mem::replace(&mut s.kind, StmtKind::Pass);
                    out.push(Stmt { kind, span: s.span });
                }
                _ => nested(s, out),
            }
        }
    }
    fn nested(s: &mut Stmt, out: &mut Vec<Stmt>) {
        match &mut s.kind {
            StmtKind::FuncDef(def) => walk(&mut def.body, out),
            StmtKind::ClassDef(class) => walk(&mut class.body, out),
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
                    walk(&mut h.body, out);
                }
                if let Some(b) = finally {
                    walk(b, out);
                }
            }
            _ => {}
        }
    }
    let mut hoisted = Vec::new();
    for s in body.iter_mut() {
        nested(s, &mut hoisted);
    }
    if hoisted.is_empty() {
        return body;
    }
    hoisted.extend(body);
    hoisted
}

impl Linker<'_> {
    /// Loads the modules a body imports and renames its names: its own
    /// top-level names when it is the module `own`, and the importer's view
    /// of each imported module.
    fn link_body(&mut self, body: Vec<Stmt>, own: Option<&str>) -> Vec<Stmt> {
        let body = hoist_nested_imports(body);
        // 1. Load every imported module of our own.
        let mut aliases: HashSet<String> = HashSet::new();
        let mut names: HashMap<String, String> = HashMap::new();
        for s in &body {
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

    /// Replaces each import of a module of our own with the module's code,
    /// the first time it is imported (as 1.0.1 runs a module once).
    fn expand(&self, body: Vec<Stmt>, done: &mut HashSet<String>) -> Vec<Stmt> {
        let mut out = Vec::new();
        for s in body {
            let mods: Vec<String> = match &s.kind {
                StmtKind::Import { names } => names
                    .iter()
                    .filter(|n| is_user_module(&n.id))
                    .map(|n| n.id.clone())
                    .collect(),
                StmtKind::FromImport { module, .. } if is_user_module(&module.id) => {
                    vec![module.id.clone()]
                }
                _ => {
                    out.push(s);
                    continue;
                }
            };
            for m in mods {
                if done.insert(m.clone())
                    && let Some(b) = self.cache.get(&m)
                {
                    let code = self.expand(b.clone(), done);
                    out.extend(code);
                }
            }
            // Built-in modules in the same statement stay.
            if let StmtKind::Import { names } = &s.kind {
                let builtin: Vec<ast::Name> = names
                    .iter()
                    .filter(|n| !is_user_module(&n.id))
                    .cloned()
                    .collect();
                if !builtin.is_empty() {
                    out.push(Stmt {
                        kind: StmtKind::Import { names: builtin },
                        span: s.span,
                    });
                }
            }
        }
        out
    }

    /// Loads, checks and links module `name`; false when it cannot be used.
    fn load(&mut self, name: &str, at: Span) -> bool {
        if self.cache.contains_key(name) {
            return true;
        }
        if self.stack.iter().any(|m| m == name) {
            self.diags.push(
                Diagnostic::error(
                    "E530",
                    format!("module `{name}` imports itself (an import cycle)"),
                    at,
                )
                .with_note(format!(
                    "import chain: {} -> {name}",
                    self.stack.join(" -> ")
                )),
            );
            return false;
        }
        let Some(source) = self.loader.load(name) else {
            self.diags.push(
                Diagnostic::error("E528", format!("module `{name}` not found"), at).with_note(
                    format!("pyxidize looks for {name}.py next to the program; the built-in modules are string, math and sys"),
                ),
            );
            return false;
        };
        let parsed = match crate::syntax::parse(&source, &mut NoopObserver) {
            Ok(m) => m,
            Err(d) => {
                self.module_errors(name, &source, &d, at);
                return false;
            }
        };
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
            body: self.expand(linked, &mut HashSet::new()),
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
        let mut exported = Vec::new();
        top_level_names(&parsed.body, &mut exported);
        self.exports.insert(name.to_string(), exported);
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
                if let Some(m) = module_of(object) {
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
