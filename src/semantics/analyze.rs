//! Semantic analysis: name resolution, scopes, type inference and flow checks.
//!
//! # Inference strategy (bounded and documented)
//!
//! Python 1.0.1 has no type annotations, so every type is inferred.
//! Each variable, parameter, function result and expression gets an
//! inference slot. Slots are joined by unification (equality constraints)
//! from:
//!
//! - literals (`1` is int, `'a'` is str);
//! - operators (`-`, `/`, `%` and unary minus need ints; `+` needs both
//!   operands of the same type; comparisons need operands of the same type;
//!   `and`/`or` need operands of the same type and give that type);
//! - assignments (the variable and the value have one type);
//! - call sites (each argument and the matching parameter have one type;
//!   functions are monomorphic);
//! - `return` statements (all returns of a function have one type; a bare
//!   `return` or reaching the end gives None);
//! - built-ins and bindings (fixed signatures).
//!
//! `*` is the one overloaded operator (int × int, str × int, int × str): it
//! is kept as a deferred constraint and resolved once an operand or the
//! result is known. When the constraints are solved, any variable,
//! parameter or result still without a type is an error (`E402`): the
//! analyzer never picks a default.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::bindings::BindingSet;
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::events::{CompilerEvent, Observer};
use crate::source::Span;
use crate::syntax::ast;

use super::ValueType;
use super::tir::{self, Builtin, GlobalStorage, VarRef};

const MODULE_SCOPE: &str = "<module>";

/// Analyzes a parsed module.
pub fn analyze<O: Observer>(
    module: &ast::Module,
    bindings: &BindingSet,
    observer: &mut O,
) -> Result<tir::TypedModule, Diagnostics> {
    let mut a = Analyzer::new(module, bindings);
    a.collect();
    if a.diags.has_errors() {
        a.emit_unsupported(observer);
        return Err(a.diags.sorted());
    }
    let body = a.lower_module();
    let mut functions = Vec::new();
    for index in 0..a.funcs.len() {
        functions.push(a.lower_function(index));
    }
    a.solve();
    if !a.diags.has_errors() {
        // Unresolved types are only reported when nothing else went wrong,
        // since most of them are knock-on effects of earlier errors.
        a.check_unresolved();
    }
    a.emit_unsupported(observer);
    if a.diags.has_errors() {
        return Err(a.diags.sorted());
    }
    let mut body = body;
    a.finalize_block(&mut body);
    for f in &mut functions {
        a.finalize_block(&mut f.body);
    }
    a.check_definite_assignment(&body, &functions);
    if a.diags.has_errors() {
        return Err(a.diags.sorted());
    }
    let typed = a.build(body, functions);
    a.emit_events(&typed, observer);
    Ok(typed)
}

// ---------------------------------------------------------------------------
// Inference slots

#[derive(Clone, Debug)]
struct Slot {
    parent: usize,
    ty: Option<ValueType>,
    /// Why the slot has its type, for diagnostics and events.
    origin: String,
}

#[derive(Clone, Debug)]
enum Deferred {
    /// `left * right = result`.
    Mul {
        left: usize,
        right: usize,
        result: usize,
        span: Span,
    },
    /// The value must not be None (a procedure result).
    NotNone {
        slot: usize,
        span: Span,
        what: String,
    },
    /// `str()` needs to know its argument's type.
    Known {
        slot: usize,
        span: Span,
        what: String,
    },
}

// ---------------------------------------------------------------------------
// Collected scope information

struct FuncInfo<'m> {
    def: &'m ast::FuncDef,
    params: Vec<(String, usize)>,
    /// Non-parameter locals in order of first assignment.
    locals: Vec<(String, usize)>,
    local_index: HashMap<String, usize>,
    globals: HashSet<String>,
    ret: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    Module,
    Function(usize),
}

struct ModuleVar {
    name: String,
    slot: usize,
    span: Span,
}

struct Analyzer<'m> {
    module: &'m ast::Module,
    bindings: &'m BindingSet,
    diags: Diagnostics,
    slots: Vec<Slot>,
    deferred: Vec<Deferred>,
    funcs: Vec<FuncInfo<'m>>,
    func_index: HashMap<String, usize>,
    module_vars: Vec<ModuleVar>,
    module_var_index: HashMap<String, usize>,
    shared: HashSet<String>,
    /// (scope, name) -> number of assignment sites and whether any is in a loop.
    assignments: HashMap<(String, String), (usize, bool)>,
    used_bindings: Vec<String>,
    unsupported: Vec<(String, &'static str, Span)>,
    loop_depth: usize,
    defined_functions: HashSet<String>,
}

fn is_const_true(e: &tir::Expr) -> bool {
    match &e.kind {
        tir::ExprKind::Int { value } => *value != 0,
        tir::ExprKind::Str { value } => !value.is_empty(),
        _ => false,
    }
}

impl<'m> Analyzer<'m> {
    fn new(module: &'m ast::Module, bindings: &'m BindingSet) -> Self {
        Analyzer {
            module,
            bindings,
            diags: Diagnostics::new(),
            slots: Vec::new(),
            deferred: Vec::new(),
            funcs: Vec::new(),
            func_index: HashMap::new(),
            module_vars: Vec::new(),
            module_var_index: HashMap::new(),
            shared: HashSet::new(),
            assignments: HashMap::new(),
            used_bindings: Vec::new(),
            unsupported: Vec::new(),
            loop_depth: 0,
            defined_functions: HashSet::new(),
        }
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) {
        self.diags.push(Diagnostic::error(code, message, span));
    }

    fn unsupported(&mut self, construct: &str, code: &'static str, span: Span, note: &str) {
        let mut d = Diagnostic::error(
            code,
            format!("{construct}: valid Python 1.0.1, but outside the 0.1.0 profile"),
            span,
        );
        if !note.is_empty() {
            d = d.with_note(note);
        }
        self.diags.push(d);
        self.unsupported.push((construct.to_string(), code, span));
    }

    fn emit_unsupported<O: Observer>(&mut self, observer: &mut O) {
        for (construct, code, span) in self.unsupported.drain(..) {
            observer.on_event(CompilerEvent::UnsupportedConstruct {
                reason: format!("{construct}: valid Python 1.0.1, but outside the 0.1.0 profile"),
                construct,
                code: code.to_string(),
                location: span.into(),
            });
        }
    }

    // ----- slots -----------------------------------------------------------

    fn new_slot(&mut self) -> usize {
        let id = self.slots.len();
        self.slots.push(Slot {
            parent: id,
            ty: None,
            origin: String::new(),
        });
        id
    }

    fn concrete(&mut self, ty: ValueType, origin: String) -> usize {
        let id = self.new_slot();
        self.slots[id].ty = Some(ty);
        self.slots[id].origin = origin;
        id
    }

    fn find(&mut self, mut s: usize) -> usize {
        while self.slots[s].parent != s {
            let grand = self.slots[self.slots[s].parent].parent;
            self.slots[s].parent = grand;
            s = grand;
        }
        s
    }

    fn ty(&mut self, s: usize) -> Option<ValueType> {
        let r = self.find(s);
        self.slots[r].ty
    }

    fn origin(&mut self, s: usize) -> String {
        let r = self.find(s);
        self.slots[r].origin.clone()
    }

    /// Joins two slots. `context` describes where, for the error message.
    fn unify(&mut self, a: usize, b: usize, span: Span, context: &str) -> bool {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return true;
        }
        match (self.slots[ra].ty, self.slots[rb].ty) {
            (Some(ta), Some(tb)) if ta != tb => {
                let oa = self.slots[ra].origin.clone();
                let ob = self.slots[rb].origin.clone();
                let mut d = Diagnostic::error(
                    "E401",
                    format!("type conflict in {context}: {ta} and {tb} do not mix"),
                    span,
                );
                if !oa.is_empty() {
                    d = d.with_note(format!("{ta}: {oa}"));
                }
                if !ob.is_empty() {
                    d = d.with_note(format!("{tb}: {ob}"));
                }
                d = d.with_note(
                    "the 0.1.0 profile gives every variable, parameter and result exactly one type",
                );
                self.diags.push(d);
                false
            }
            (None, Some(_)) => {
                self.slots[ra].parent = rb;
                true
            }
            _ => {
                self.slots[rb].parent = ra;
                true
            }
        }
    }

    fn require(&mut self, slot: usize, ty: ValueType, origin: String, span: Span, context: &str) {
        let c = self.concrete(ty, origin);
        self.unify(slot, c, span, context);
    }

    // ----- phase 1: collect functions and scopes -----------------------------

    fn collect(&mut self) {
        let module = self.module;
        // Functions.
        for stmt in &module.body {
            match &stmt.kind {
                ast::StmtKind::FuncDef(def) => self.register_function(def),
                ast::StmtKind::If { .. } | ast::StmtKind::While { .. } => {
                    self.reject_nested_defs(std::slice::from_ref(stmt), true);
                }
                _ => {}
            }
        }
        for i in 0..self.funcs.len() {
            let body = &self.funcs[i].def.body;
            self.reject_nested_defs(body, false);
        }
        // Module variables: names assigned at module level, in order.
        let mut names = Vec::new();
        collect_assigned(&module.body, &mut names);
        for name in names {
            self.add_module_var(&name.id, name.span);
        }
        // Function scopes.
        for i in 0..self.funcs.len() {
            self.collect_function_scope(i);
        }
    }

    fn register_function(&mut self, def: &'m ast::FuncDef) {
        let name = &def.name.id;
        if self.func_index.contains_key(name) {
            self.error(
                "E301",
                format!("function `{name}` is defined twice"),
                def.name.span,
            );
            return;
        }
        if let Some(reason) = self.reserved_reason(name) {
            self.error(
                "E302",
                format!("cannot define a function named `{name}`: {reason}"),
                def.name.span,
            );
            return;
        }
        let mut params = Vec::new();
        let mut seen = HashSet::new();
        for p in &def.params {
            if !seen.insert(p.id.clone()) {
                self.error(
                    "E303",
                    format!("parameter `{}` appears twice", p.id),
                    p.span,
                );
            }
            if self.reserved_reason(&p.id).is_some() || self.bindings.get(&p.id).is_some() {
                self.error(
                    "E305",
                    format!("`{}` is a built-in name and cannot be a parameter", p.id),
                    p.span,
                );
            }
            let slot = self.new_slot();
            params.push((p.id.clone(), slot));
        }
        let ret = self.new_slot();
        let local_index = params
            .iter()
            .enumerate()
            .map(|(i, (n, _))| (n.clone(), i))
            .collect();
        self.func_index.insert(name.clone(), self.funcs.len());
        self.funcs.push(FuncInfo {
            def,
            params,
            locals: Vec::new(),
            local_index,
            globals: HashSet::new(),
            ret,
        });
    }

    /// Why a name cannot be defined or assigned, if it cannot.
    fn reserved_reason(&self, name: &str) -> Option<&'static str> {
        if name == "None" {
            Some("`None` is the built-in None value")
        } else if Builtin::from_name(name).is_some() {
            Some("it is a built-in function")
        } else if self.bindings.get(name).is_some() {
            Some("it is a declared Rust binding")
        } else {
            None
        }
    }

    fn reject_nested_defs(&mut self, stmts: &[ast::Stmt], conditional: bool) {
        for stmt in stmts {
            match &stmt.kind {
                ast::StmtKind::FuncDef(def) => {
                    if conditional {
                        self.unsupported(
                            "conditional function definitions",
                            "E522",
                            def.header,
                            "define functions at the top level of the module",
                        );
                    } else {
                        self.unsupported(
                            "nested function definitions",
                            "E523",
                            def.header,
                            "define functions at the top level of the module",
                        );
                    }
                }
                ast::StmtKind::If { branches, orelse } => {
                    for (_, body) in branches {
                        self.reject_nested_defs(body, conditional);
                    }
                    if let Some(body) = orelse {
                        self.reject_nested_defs(body, conditional);
                    }
                }
                ast::StmtKind::While { body, orelse, .. } => {
                    self.reject_nested_defs(body, conditional);
                    if let Some(body) = orelse {
                        self.reject_nested_defs(body, conditional);
                    }
                }
                _ => {}
            }
        }
    }

    fn add_module_var(&mut self, name: &str, span: Span) {
        if self.module_var_index.contains_key(name) {
            return;
        }
        if self.func_index.contains_key(name) {
            self.error(
                "E305",
                format!("cannot assign to `{name}`: it is a function"),
                span,
            );
            return;
        }
        if let Some(reason) = self.reserved_reason(name) {
            self.error("E305", format!("cannot assign to `{name}`: {reason}"), span);
            return;
        }
        let slot = self.new_slot();
        self.module_var_index
            .insert(name.to_string(), self.module_vars.len());
        self.module_vars.push(ModuleVar {
            name: name.to_string(),
            slot,
            span,
        });
    }

    fn collect_function_scope(&mut self, index: usize) {
        let def = self.funcs[index].def;
        // `global` declarations must come before any use of the name.
        let mut used: HashSet<String> = HashSet::new();
        let mut globals = HashSet::new();
        self.scan_globals(&def.body, &mut used, &mut globals);
        let params: HashSet<String> = def.params.iter().map(|p| p.id.clone()).collect();
        for g in &globals {
            if params.contains(g) {
                self.error(
                    "E306",
                    format!("`{g}` is a parameter and cannot also be declared global"),
                    def.header,
                );
            }
        }
        // Assigned names are locals unless declared global.
        let mut assigned = Vec::new();
        collect_assigned(&def.body, &mut assigned);
        for name in assigned {
            if globals.contains(&name.id) {
                self.add_module_var(&name.id, name.span);
                self.shared.insert(name.id.clone());
                continue;
            }
            if params.contains(&name.id) || self.funcs[index].local_index.contains_key(&name.id) {
                continue;
            }
            if self.func_index.contains_key(&name.id) {
                self.error(
                    "E305",
                    format!("cannot assign to `{}`: it is a function", name.id),
                    name.span,
                );
                continue;
            }
            if let Some(reason) = self.reserved_reason(&name.id) {
                self.error(
                    "E305",
                    format!("cannot assign to `{}`: {reason}", name.id),
                    name.span,
                );
                continue;
            }
            let slot = self.new_slot();
            let f = &mut self.funcs[index];
            let pos = f.params.len() + f.locals.len();
            f.local_index.insert(name.id.clone(), pos);
            f.locals.push((name.id.clone(), slot));
        }
        // Module variables read from this function are shared.
        let mut reads = Vec::new();
        collect_reads(&def.body, &mut reads);
        for r in reads {
            if !self.funcs[index].local_index.contains_key(&r) {
                self.shared.insert(r);
            }
        }
        self.funcs[index].globals = globals;
    }

    fn scan_globals(
        &mut self,
        stmts: &[ast::Stmt],
        used: &mut HashSet<String>,
        globals: &mut HashSet<String>,
    ) {
        for stmt in stmts {
            match &stmt.kind {
                ast::StmtKind::Global { names } => {
                    for n in names {
                        if used.contains(&n.id) {
                            self.error(
                                "E304",
                                format!(
                                    "`global {}` must come before any use of `{}` in the function",
                                    n.id, n.id
                                ),
                                n.span,
                            );
                        }
                        globals.insert(n.id.clone());
                    }
                }
                ast::StmtKind::If { branches, orelse } => {
                    for (test, body) in branches {
                        expr_names(test, used);
                        self.scan_globals(body, used, globals);
                    }
                    if let Some(body) = orelse {
                        self.scan_globals(body, used, globals);
                    }
                }
                ast::StmtKind::While { test, body, orelse } => {
                    expr_names(test, used);
                    self.scan_globals(body, used, globals);
                    if let Some(body) = orelse {
                        self.scan_globals(body, used, globals);
                    }
                }
                other => {
                    let mut names = Vec::new();
                    stmt_shallow_names(other, &mut names);
                    used.extend(names);
                }
            }
        }
    }

    // ----- phase 2: lowering with constraints ----------------------------------

    fn lower_module(&mut self) -> Vec<tir::Stmt> {
        let module = self.module;
        let mut out = Vec::new();
        for stmt in &module.body {
            if let ast::StmtKind::FuncDef(def) = &stmt.kind {
                self.defined_functions.insert(def.name.id.clone());
                continue;
            }
            if let Some(s) = self.lower_stmt(stmt, Ctx::Module) {
                out.push(s);
            }
        }
        out
    }

    fn lower_function(&mut self, index: usize) -> tir::Function {
        let def = self.funcs[index].def;
        let mut body = Vec::new();
        self.loop_depth = 0;
        for stmt in &def.body {
            if let Some(s) = self.lower_stmt(stmt, Ctx::Function(index)) {
                body.push(s);
            }
        }
        let falls_off_end = block_completes(&body);
        if falls_off_end {
            let ret = self.funcs[index].ret;
            let end = def.body.last().map(|s| s.span).unwrap_or(def.header);
            let context = format!(
                "the result of `{}`, which can reach the end of its body (an implicit `return None`)",
                def.name.id
            );
            let none = self.concrete(
                ValueType::None,
                format!(
                    "`{}` can reach the end of its body at line {}",
                    def.name.id, end.line
                ),
            );
            self.unify(ret, none, def.header, &context);
        }
        tir::Function {
            name: def.name.id.clone(),
            params: Vec::new(),
            locals: Vec::new(),
            returns: ValueType::None,
            body,
            span: def.header,
            falls_off_end,
        }
    }

    fn scope_name(&self, ctx: Ctx) -> String {
        match ctx {
            Ctx::Module => MODULE_SCOPE.to_string(),
            Ctx::Function(i) => self.funcs[i].def.name.id.clone(),
        }
    }

    fn note_assignment(&mut self, ctx: Ctx, var: &VarRef) {
        let scope = match var {
            VarRef::Shared { .. } | VarRef::ModuleLocal { .. } => MODULE_SCOPE.to_string(),
            VarRef::Local { .. } => self.scope_name(ctx),
        };
        let in_loop = self.loop_depth > 0;
        let entry = self
            .assignments
            .entry((scope, var.name().to_string()))
            .or_insert((0, false));
        entry.0 += 1;
        entry.1 |= in_loop;
    }

    /// Resolves a variable name for reading or writing.
    fn resolve_var(&mut self, name: &str, ctx: Ctx) -> Option<(VarRef, usize)> {
        if let Ctx::Function(i) = ctx {
            let f = &self.funcs[i];
            if !f.globals.contains(name)
                && let Some(&pos) = f.local_index.get(name)
            {
                let slot = if pos < f.params.len() {
                    f.params[pos].1
                } else {
                    f.locals[pos - f.params.len()].1
                };
                return Some((
                    VarRef::Local {
                        name: name.to_string(),
                    },
                    slot,
                ));
            }
        }
        let &idx = self.module_var_index.get(name)?;
        let slot = self.module_vars[idx].slot;
        let var = if self.shared.contains(name) {
            VarRef::Shared {
                name: name.to_string(),
            }
        } else {
            VarRef::ModuleLocal {
                name: name.to_string(),
            }
        };
        Some((var, slot))
    }

    fn lower_block(&mut self, stmts: &[ast::Stmt], ctx: Ctx) -> Vec<tir::Stmt> {
        stmts
            .iter()
            .filter_map(|s| self.lower_stmt(s, ctx))
            .collect()
    }

    fn not_none(&mut self, e: &tir::Expr, what: impl Into<String>) {
        self.deferred.push(Deferred::NotNone {
            slot: e.slot,
            span: e.span,
            what: what.into(),
        });
    }

    fn lower_stmt(&mut self, stmt: &ast::Stmt, ctx: Ctx) -> Option<tir::Stmt> {
        let span = stmt.span;
        let kind = match &stmt.kind {
            ast::StmtKind::Expr { value } => tir::StmtKind::Expr {
                value: self.lower_expr(value, ctx),
            },
            ast::StmtKind::Assign { targets, value } => {
                let value = self.lower_expr(value, ctx);
                self.not_none(&value, "an assigned value");
                let mut vars = Vec::new();
                for t in targets {
                    match self.resolve_var(&t.id, ctx) {
                        Some((var, slot)) => {
                            let context = format!("assignment to `{}`", t.id);
                            self.unify(slot, value.slot, t.span, &context);
                            self.note_assignment(ctx, &var);
                            vars.push(var);
                        }
                        None => {
                            // Already reported while collecting (reserved name).
                        }
                    }
                }
                tir::StmtKind::Assign {
                    targets: vars,
                    value,
                }
            }
            ast::StmtKind::Print {
                items,
                trailing_comma,
            } => {
                let items: Vec<tir::Expr> = items.iter().map(|e| self.lower_expr(e, ctx)).collect();
                for e in &items {
                    self.not_none(e, "a printed value");
                }
                tir::StmtKind::Print {
                    items,
                    trailing_comma: *trailing_comma,
                }
            }
            ast::StmtKind::Pass => tir::StmtKind::Pass,
            ast::StmtKind::Break | ast::StmtKind::Continue => {
                let word = if matches!(stmt.kind, ast::StmtKind::Break) {
                    "break"
                } else {
                    "continue"
                };
                if self.loop_depth == 0 {
                    self.error("E212", format!("`{word}` outside a loop"), span);
                }
                if word == "break" {
                    tir::StmtKind::Break
                } else {
                    tir::StmtKind::Continue
                }
            }
            ast::StmtKind::Return { value } => {
                let Ctx::Function(i) = ctx else {
                    self.error("E211", "`return` outside a function", span);
                    return None;
                };
                let ret = self.funcs[i].ret;
                let fname = self.funcs[i].def.name.id.clone();
                let value = match value {
                    Some(v) => {
                        let e = self.lower_expr(v, ctx);
                        let context = format!("the result of `{fname}`");
                        self.unify(ret, e.slot, e.span, &context);
                        Some(e)
                    }
                    None => {
                        let none = self.concrete(
                            ValueType::None,
                            format!("bare `return` at line {}", span.line),
                        );
                        let context = format!("the result of `{fname}`");
                        self.unify(ret, none, span, &context);
                        None
                    }
                };
                tir::StmtKind::Return { value }
            }
            ast::StmtKind::Global { .. } => return None,
            ast::StmtKind::If { branches, orelse } => {
                let mut out = Vec::new();
                for (test, body) in branches {
                    let test = self.lower_expr(test, ctx);
                    self.not_none(&test, "an `if` condition");
                    let body = self.lower_block(body, ctx);
                    out.push((test, body));
                }
                let orelse = orelse.as_ref().map(|b| self.lower_block(b, ctx));
                tir::StmtKind::If {
                    branches: out,
                    orelse,
                }
            }
            ast::StmtKind::While { test, body, orelse } => {
                let test = self.lower_expr(test, ctx);
                self.not_none(&test, "a `while` condition");
                self.loop_depth += 1;
                let body = self.lower_block(body, ctx);
                self.loop_depth -= 1;
                let orelse = orelse.as_ref().map(|b| self.lower_block(b, ctx));
                let infinite = is_const_true(&test);
                tir::StmtKind::While {
                    test,
                    body,
                    orelse,
                    infinite,
                }
            }
            ast::StmtKind::FuncDef(_) => return None,
        };
        Some(tir::Stmt { kind, span })
    }

    fn mk(&self, kind: tir::ExprKind, slot: usize, span: Span) -> tir::Expr {
        tir::Expr {
            kind,
            ty: ValueType::None,
            span,
            slot,
        }
    }

    fn lower_expr(&mut self, e: &ast::Expr, ctx: Ctx) -> tir::Expr {
        let span = e.span;
        let at = format!("line {}, column {}", span.line, span.column);
        match &e.kind {
            ast::ExprKind::Int { value } => {
                let slot = self.concrete(ValueType::Int, format!("integer literal at {at}"));
                self.mk(tir::ExprKind::Int { value: *value }, slot, span)
            }
            ast::ExprKind::Str { value } => {
                let slot = self.concrete(ValueType::Str, format!("string literal at {at}"));
                self.mk(
                    tir::ExprKind::Str {
                        value: value.clone(),
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::Name { id } => self.lower_name(id, span, ctx),
            ast::ExprKind::Unary { op, operand } => {
                let operand = self.lower_expr(operand, ctx);
                let sym = match op {
                    ast::UnaryOp::Neg => "-",
                    ast::UnaryOp::Pos => "+",
                };
                self.require(
                    operand.slot,
                    ValueType::Int,
                    format!("unary `{sym}` needs an int at {at}"),
                    operand.span,
                    &format!("the operand of unary `{sym}`"),
                );
                let slot = self.concrete(
                    ValueType::Int,
                    format!("unary `{sym}` gives an int at {at}"),
                );
                self.mk(
                    tir::ExprKind::Unary {
                        op: *op,
                        operand: Box::new(operand),
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::Binary { op, left, right } => {
                let left = self.lower_expr(left, ctx);
                let right = self.lower_expr(right, ctx);
                let sym = op.symbol();
                let slot = match op {
                    ast::BinOp::Add => {
                        let context = format!("the operands of `+` at {at}");
                        self.unify(left.slot, right.slot, span, &context);
                        self.not_none(&left, "an operand of `+`");
                        self.not_none(&right, "an operand of `+`");
                        left.slot
                    }
                    ast::BinOp::Mul => {
                        let result = self.new_slot();
                        self.not_none(&left, "an operand of `*`");
                        self.not_none(&right, "an operand of `*`");
                        self.deferred.push(Deferred::Mul {
                            left: left.slot,
                            right: right.slot,
                            result,
                            span,
                        });
                        result
                    }
                    _ => {
                        for side in [&left, &right] {
                            self.require(
                                side.slot,
                                ValueType::Int,
                                format!("`{sym}` needs ints at {at}"),
                                side.span,
                                &format!("an operand of `{sym}`"),
                            );
                        }
                        self.concrete(ValueType::Int, format!("`{sym}` gives an int at {at}"))
                    }
                };
                self.mk(
                    tir::ExprKind::Binary {
                        op: *op,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::Compare { first, rest } => {
                let first = self.lower_expr(first, ctx);
                self.not_none(&first, "a compared value");
                let mut prev = first.slot;
                let mut lowered = Vec::new();
                for (op, operand) in rest {
                    let operand = self.lower_expr(operand, ctx);
                    let context = format!("a comparison at {at}");
                    self.unify(prev, operand.slot, operand.span, &context);
                    prev = operand.slot;
                    lowered.push((*op, operand));
                }
                let slot = self.concrete(
                    ValueType::Int,
                    format!("comparisons give 1 or 0 (an int) at {at}"),
                );
                self.mk(
                    tir::ExprKind::Compare {
                        first: Box::new(first),
                        rest: lowered,
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::BoolOp { op, left, right } => {
                let left = self.lower_expr(left, ctx);
                let right = self.lower_expr(right, ctx);
                let word = match op {
                    ast::BoolOp::And => "and",
                    ast::BoolOp::Or => "or",
                };
                let context = format!(
                    "the operands of `{word}` at {at} (it returns one of them, so both need one type)"
                );
                self.unify(left.slot, right.slot, span, &context);
                self.not_none(&left, format!("an operand of `{word}`"));
                let slot = left.slot;
                self.mk(
                    tir::ExprKind::BoolOp {
                        op: *op,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::Not { operand } => {
                let operand = self.lower_expr(operand, ctx);
                self.not_none(&operand, "the operand of `not`");
                let slot = self.concrete(ValueType::Int, format!("`not` gives 1 or 0 at {at}"));
                self.mk(
                    tir::ExprKind::Not {
                        operand: Box::new(operand),
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::Call { func, args } => self.lower_call(func, args, span, ctx),
        }
    }

    fn lower_name(&mut self, id: &str, span: Span, ctx: Ctx) -> tir::Expr {
        if let Some((var, slot)) = self.resolve_var(id, ctx) {
            return self.mk(tir::ExprKind::Var { var }, slot, span);
        }
        let slot = self.new_slot();
        if id == "None" {
            let none = self.concrete(ValueType::None, "the built-in `None`".to_string());
            self.unify(slot, none, span, "`None`");
            return self.mk(tir::ExprKind::NoneValue, slot, span);
        }
        if self.func_index.contains_key(id)
            || Builtin::from_name(id).is_some()
            || self.bindings.get(id).is_some()
        {
            self.unsupported(
                "using a function as a value",
                "E524",
                span,
                "functions can only be called in the 0.1.0 profile",
            );
        } else {
            let mut d = Diagnostic::error("E308", format!("name `{id}` is not defined"), span);
            if id == "True" || id == "False" {
                d = d.with_note(
                    "Python 1.0.1 has no True or False; truth values are the ints 1 and 0",
                );
            }
            self.diags.push(d);
        }
        self.mk(tir::ExprKind::NoneValue, slot, span)
    }

    fn lower_call(
        &mut self,
        func: &ast::Name,
        args: &[ast::Expr],
        span: Span,
        ctx: Ctx,
    ) -> tir::Expr {
        let name = func.id.as_str();
        let at = format!("line {}, column {}", span.line, span.column);
        let lowered: Vec<tir::Expr> = args.iter().map(|a| self.lower_expr(a, ctx)).collect();
        for a in &lowered {
            self.not_none(a, "an argument");
        }
        let arity_error = |this: &mut Self, expected: usize| {
            this.error(
                "E406",
                format!(
                    "`{name}` takes {expected} argument{} but {} {} given",
                    if expected == 1 { "" } else { "s" },
                    lowered.len(),
                    if lowered.len() == 1 { "was" } else { "were" }
                ),
                span,
            );
        };
        let local_shadow = self.resolve_var(name, ctx).is_some();
        if local_shadow {
            self.unsupported(
                "calling a variable",
                "E524",
                func.span,
                "functions are not values in the 0.1.0 profile",
            );
            let slot = self.new_slot();
            return self.mk(tir::ExprKind::NoneValue, slot, span);
        }
        if let Some(&index) = self.func_index.get(name) {
            if ctx == Ctx::Module && !self.defined_functions.contains(name) {
                self.error(
                    "E309",
                    format!(
                        "`{name}` is called before its `def` statement runs (a NameError in Python 1.0.1)"
                    ),
                    func.span,
                );
            }
            let params: Vec<(String, usize)> = self.funcs[index].params.clone();
            if params.len() != lowered.len() {
                arity_error(self, params.len());
            } else {
                for (i, (arg, (pname, pslot))) in lowered.iter().zip(params.iter()).enumerate() {
                    let context = format!(
                        "argument {} of `{name}` (parameter `{pname}`) at {at}",
                        i + 1
                    );
                    self.unify(*pslot, arg.slot, arg.span, &context);
                }
            }
            let slot = self.funcs[index].ret;
            return self.mk(
                tir::ExprKind::CallFunction {
                    name: name.to_string(),
                    args: lowered,
                },
                slot,
                span,
            );
        }
        if let Some(binding) = self.bindings.get(name).cloned() {
            if binding.params.len() != lowered.len() {
                arity_error(self, binding.params.len());
            } else {
                for (i, (arg, ty)) in lowered.iter().zip(binding.params.iter()).enumerate() {
                    let context = format!("argument {} of binding `{name}`", i + 1);
                    self.require(
                        arg.slot,
                        *ty,
                        format!("parameter {} of binding `{name}` is {ty}", i + 1),
                        arg.span,
                        &context,
                    );
                }
            }
            if !self.used_bindings.contains(&binding.name) {
                self.used_bindings.push(binding.name.clone());
            }
            let slot = self.concrete(
                binding.returns,
                format!("binding `{name}` returns {}", binding.returns),
            );
            return self.mk(
                tir::ExprKind::CallBinding {
                    name: name.to_string(),
                    rust_path: binding.rust_path.clone(),
                    args: lowered,
                },
                slot,
                span,
            );
        }
        if let Some(builtin) = Builtin::from_name(name) {
            if lowered.len() != 1 {
                arity_error(self, 1);
            } else {
                let arg = &lowered[0];
                match builtin {
                    Builtin::Len => self.require(
                        arg.slot,
                        ValueType::Str,
                        "`len()` takes a str in the 0.1.0 profile".into(),
                        arg.span,
                        "the argument of `len()`",
                    ),
                    Builtin::Abs => self.require(
                        arg.slot,
                        ValueType::Int,
                        "`abs()` takes an int".into(),
                        arg.span,
                        "the argument of `abs()`",
                    ),
                    Builtin::Str => self.deferred.push(Deferred::Known {
                        slot: arg.slot,
                        span: arg.span,
                        what: "the argument of `str()`".into(),
                    }),
                }
            }
            let ty = match builtin {
                Builtin::Len | Builtin::Abs => ValueType::Int,
                Builtin::Str => ValueType::Str,
            };
            let slot = self.concrete(ty, format!("`{}()` returns {ty}", builtin.name()));
            return self.mk(
                tir::ExprKind::CallBuiltin {
                    builtin,
                    args: lowered,
                },
                slot,
                span,
            );
        }
        let mut d = Diagnostic::error(
            "E308",
            format!("function `{name}` is not defined"),
            func.span,
        );
        if !self.bindings.functions().is_empty() || name.contains('_') {
            d = d
                .with_note("Rust functions must be declared as bindings before they can be called");
        }
        self.diags.push(d);
        let slot = self.new_slot();
        self.mk(tir::ExprKind::NoneValue, slot, span)
    }

    // ----- phase 3: solving -----------------------------------------------------

    fn solve(&mut self) {
        loop {
            let mut progress = false;
            let deferred = self.deferred.clone();
            for d in &deferred {
                if let Deferred::Mul {
                    left,
                    right,
                    result,
                    span,
                } = d
                {
                    let (l, r, res) = (self.ty(*left), self.ty(*right), self.ty(*result));
                    let at = format!("line {}, column {}", span.line, span.column);
                    let int = ValueType::Int;
                    let s = ValueType::Str;
                    let plan: Option<[ValueType; 3]> = match (l, r, res) {
                        (Some(ValueType::Str), _, _) => Some([s, int, s]),
                        (_, Some(ValueType::Str), _) => Some([int, s, s]),
                        (Some(ValueType::Int), Some(ValueType::Int), _) => Some([int, int, int]),
                        (_, _, Some(ValueType::Int)) => Some([int, int, int]),
                        (Some(ValueType::Int), _, Some(ValueType::Str)) => Some([int, s, s]),
                        (_, Some(ValueType::Int), Some(ValueType::Str)) => Some([s, int, s]),
                        _ => None,
                    };
                    if let Some([tl, tr, tres]) = plan {
                        let before = (l, r, res);
                        let context = format!("`*` at {at} (int * int, str * int or int * str)");
                        self.require(*left, tl, format!("`*` operand at {at}"), *span, &context);
                        self.require(*right, tr, format!("`*` operand at {at}"), *span, &context);
                        self.require(
                            *result,
                            tres,
                            format!("`*` gives {tres} at {at}"),
                            *span,
                            &context,
                        );
                        let after = (self.ty(*left), self.ty(*right), self.ty(*result));
                        if before != after {
                            progress = true;
                        }
                    }
                }
            }
            if !progress {
                break;
            }
        }
        // Report what is still open or invalid.
        let deferred = std::mem::take(&mut self.deferred);
        let mut reported_spans = HashSet::new();
        for d in deferred {
            match d {
                Deferred::Mul {
                    left,
                    right,
                    result,
                    span,
                } => {
                    if self.ty(result).is_none() && reported_spans.insert(span) {
                        let _ = (left, right);
                        self.diags.push(
                            Diagnostic::error(
                                "E403",
                                "ambiguous `*`: neither operand's type is known, so it could be int * int, str * int or int * str",
                                span,
                            )
                            .with_note("use each operand somewhere that fixes its type"),
                        );
                    }
                }
                Deferred::NotNone { slot, span, what } => {
                    if self.ty(slot) == Some(ValueType::None) && reported_spans.insert(span) {
                        let origin = self.origin(slot);
                        let mut diag = Diagnostic::error(
                            "E404",
                            format!("this is None, but {what} needs a value"),
                            span,
                        );
                        if !origin.is_empty() {
                            diag = diag.with_note(format!("None: {origin}"));
                        }
                        self.diags.push(
                            diag.with_note("a procedure's result can only be used as a statement"),
                        );
                    }
                }
                Deferred::Known { slot, span, what } => {
                    if self.ty(slot).is_none() && reported_spans.insert(span) {
                        self.error("E402", format!("cannot infer the type of {what}"), span);
                    }
                }
            }
        }
    }

    fn check_unresolved(&mut self) {
        let mut any = false;
        for i in 0..self.module_vars.len() {
            let slot = self.module_vars[i].slot;
            if self.ty(slot).is_none() {
                any = true;
                let (name, span) = (self.module_vars[i].name.clone(), self.module_vars[i].span);
                self.diags.push(
                    Diagnostic::error(
                        "E402",
                        format!("cannot infer the type of module variable `{name}`"),
                        span,
                    )
                    .with_note("Pyxidize does not guess; nothing in the program fixes this type"),
                );
            }
        }
        for i in 0..self.funcs.len() {
            let fname = self.funcs[i].def.name.id.clone();
            let header = self.funcs[i].def.header;
            let params = self.funcs[i].params.clone();
            for (p, (pname, slot)) in params.iter().enumerate() {
                if self.ty(*slot).is_none() {
                    any = true;
                    let span = self.funcs[i].def.params[p].span;
                    self.diags.push(
                        Diagnostic::error(
                            "E402",
                            format!("cannot infer the type of parameter `{pname}` of `{fname}`"),
                            span,
                        )
                        .with_note(
                            "no operation inside the function and no call site fixes its type; Pyxidize does not guess",
                        ),
                    );
                }
            }
            let ret = self.funcs[i].ret;
            if self.ty(ret).is_none() {
                any = true;
                self.diags.push(Diagnostic::error(
                    "E402",
                    format!("cannot infer the result type of `{fname}`"),
                    header,
                ));
            }
            let locals = self.funcs[i].locals.clone();
            for (lname, slot) in locals {
                if self.ty(slot).is_none() {
                    any = true;
                    self.diags.push(Diagnostic::error(
                        "E402",
                        format!("cannot infer the type of local `{lname}` in `{fname}`"),
                        header,
                    ));
                }
            }
        }
        let _ = any;
    }

    // ----- phase 4: finalize -------------------------------------------------

    fn finalize_block(&mut self, stmts: &mut [tir::Stmt]) {
        for s in stmts {
            match &mut s.kind {
                tir::StmtKind::Expr { value } => self.finalize_expr(value),
                tir::StmtKind::Assign { value, .. } => self.finalize_expr(value),
                tir::StmtKind::Print { items, .. } => {
                    for e in items {
                        self.finalize_expr(e);
                    }
                }
                tir::StmtKind::Return { value } => {
                    if let Some(e) = value {
                        self.finalize_expr(e);
                    }
                }
                tir::StmtKind::If { branches, orelse } => {
                    for (t, b) in branches {
                        self.finalize_expr(t);
                        self.finalize_block(b);
                    }
                    if let Some(b) = orelse {
                        self.finalize_block(b);
                    }
                }
                tir::StmtKind::While {
                    test, body, orelse, ..
                } => {
                    self.finalize_expr(test);
                    self.finalize_block(body);
                    if let Some(b) = orelse {
                        self.finalize_block(b);
                    }
                }
                tir::StmtKind::Pass | tir::StmtKind::Break | tir::StmtKind::Continue => {}
            }
        }
    }

    fn finalize_expr(&mut self, e: &mut tir::Expr) {
        e.ty = self.ty(e.slot).unwrap_or(ValueType::None);
        match &mut e.kind {
            tir::ExprKind::Unary { operand, .. } | tir::ExprKind::Not { operand } => {
                self.finalize_expr(operand)
            }
            tir::ExprKind::Binary { left, right, .. }
            | tir::ExprKind::BoolOp { left, right, .. } => {
                self.finalize_expr(left);
                self.finalize_expr(right);
            }
            tir::ExprKind::Compare { first, rest } => {
                self.finalize_expr(first);
                for (_, r) in rest {
                    self.finalize_expr(r);
                }
            }
            tir::ExprKind::CallFunction { args, .. }
            | tir::ExprKind::CallBinding { args, .. }
            | tir::ExprKind::CallBuiltin { args, .. } => {
                for a in args {
                    self.finalize_expr(a);
                }
            }
            _ => {}
        }
    }

    fn mutable(&self, scope: &str, name: &str) -> bool {
        self.assignments
            .get(&(scope.to_string(), name.to_string()))
            .map(|(count, in_loop)| *count > 1 || *in_loop)
            .unwrap_or(false)
    }

    fn assigned(&self, scope: &str, name: &str) -> bool {
        self.assignments
            .contains_key(&(scope.to_string(), name.to_string()))
    }

    fn build(
        &mut self,
        body: Vec<tir::Stmt>,
        mut functions: Vec<tir::Function>,
    ) -> tir::TypedModule {
        let mut globals = Vec::new();
        for i in 0..self.module_vars.len() {
            let slot = self.module_vars[i].slot;
            let ty = self.ty(slot).unwrap_or(ValueType::None);
            let name = self.module_vars[i].name.clone();
            let storage = if self.shared.contains(&name) {
                GlobalStorage::Shared
            } else {
                GlobalStorage::ModuleLocal
            };
            globals.push(tir::GlobalVar {
                mutable: self.mutable(MODULE_SCOPE, &name),
                name,
                ty,
                storage,
                span: self.module_vars[i].span,
            });
        }
        for (i, f) in functions.iter_mut().enumerate() {
            let fname = f.name.clone();
            let params = self.funcs[i].params.clone();
            f.params = params
                .iter()
                .map(|(n, s)| tir::LocalVar {
                    name: n.clone(),
                    ty: self.ty(*s).unwrap_or(ValueType::None),
                    mutable: self.assigned(&fname, n),
                })
                .collect();
            let locals = self.funcs[i].locals.clone();
            f.locals = locals
                .iter()
                .map(|(n, s)| tir::LocalVar {
                    name: n.clone(),
                    ty: self.ty(*s).unwrap_or(ValueType::None),
                    mutable: self.mutable(&fname, n),
                })
                .collect();
            let ret = self.funcs[i].ret;
            f.returns = self.ty(ret).unwrap_or(ValueType::None);
        }
        let mut bindings = Vec::new();
        let mut crates = Vec::new();
        for name in &self.used_bindings {
            if let Some(b) = self.bindings.get(name) {
                let crate_name = b.rust_path.split("::").next().unwrap_or("").to_string();
                if let Some(c) = self
                    .bindings
                    .crates()
                    .iter()
                    .find(|c| c.rust_name() == crate_name)
                    && !crates.contains(c)
                {
                    crates.push(c.clone());
                }
                bindings.push(b.clone());
            }
        }
        tir::TypedModule {
            file: self.module.file.clone(),
            globals,
            functions,
            body,
            bindings,
            crates,
        }
    }

    // ----- definite assignment ----------------------------------------------

    fn check_definite_assignment(&mut self, body: &[tir::Stmt], functions: &[tir::Function]) {
        let mut reported = HashSet::new();
        let mut state = Some(BTreeSet::new());
        da_block(
            body,
            &mut state,
            &|v| matches!(v, VarRef::ModuleLocal { .. }),
            &mut |name, span| {
                if reported.insert((MODULE_SCOPE.to_string(), name.to_string())) {
                    Some((name.to_string(), span, MODULE_SCOPE.to_string()))
                } else {
                    None
                }
            },
            &mut self.diags,
        );
        for (i, f) in functions.iter().enumerate() {
            let params: BTreeSet<String> =
                self.funcs[i].params.iter().map(|p| p.0.clone()).collect();
            let mut state = Some(params);
            let scope = f.name.clone();
            da_block(
                &f.body,
                &mut state,
                &|v| matches!(v, VarRef::Local { .. }),
                &mut |name, span| {
                    if reported.insert((scope.clone(), name.to_string())) {
                        Some((name.to_string(), span, scope.clone()))
                    } else {
                        None
                    }
                },
                &mut self.diags,
            );
        }
    }

    // ----- events ----------------------------------------------------------------

    fn emit_events<O: Observer>(&mut self, m: &tir::TypedModule, observer: &mut O) {
        for g in &m.globals {
            let idx = self.module_var_index[&g.name];
            let slot = self.module_vars[idx].slot;
            observer.on_event(CompilerEvent::TypeResolved {
                subject: "global".into(),
                scope: MODULE_SCOPE.into(),
                name: g.name.clone(),
                ty: g.ty.name().into(),
                location: g.span.into(),
                reason: format!("inferred from {}", self.origin(slot)),
            });
        }
        for (i, f) in m.functions.iter().enumerate() {
            let info_params = self.funcs[i].params.clone();
            for (p, (_, slot)) in f.params.iter().zip(info_params.iter()) {
                let span = self.funcs[i]
                    .def
                    .params
                    .iter()
                    .find(|x| x.id == p.name)
                    .map(|x| x.span)
                    .unwrap_or(f.span);
                observer.on_event(CompilerEvent::TypeResolved {
                    subject: "parameter".into(),
                    scope: f.name.clone(),
                    name: p.name.clone(),
                    ty: p.ty.name().into(),
                    location: span.into(),
                    reason: format!("inferred from {}", self.origin(*slot)),
                });
            }
            let locals = self.funcs[i].locals.clone();
            for (l, (_, slot)) in f.locals.iter().zip(locals.iter()) {
                observer.on_event(CompilerEvent::TypeResolved {
                    subject: "variable".into(),
                    scope: f.name.clone(),
                    name: l.name.clone(),
                    ty: l.ty.name().into(),
                    location: f.span.into(),
                    reason: format!("inferred from {}", self.origin(*slot)),
                });
            }
            let ret = self.funcs[i].ret;
            observer.on_event(CompilerEvent::TypeResolved {
                subject: "return".into(),
                scope: f.name.clone(),
                name: f.name.clone(),
                ty: f.returns.name().into(),
                location: f.span.into(),
                reason: format!("inferred from {}", self.origin(ret)),
            });
            observer.on_event(CompilerEvent::FunctionAnalysisCompleted {
                name: f.name.clone(),
                params: f
                    .params
                    .iter()
                    .map(|p| format!("{}: {}", p.name, p.ty))
                    .collect(),
                returns: f.returns.name().into(),
                locals: f.locals.len(),
                location: f.span.into(),
            });
        }
        for b in &m.bindings {
            let span = first_call_span(self.module, &b.name).unwrap_or_default();
            observer.on_event(CompilerEvent::BindingResolved {
                name: b.name.clone(),
                rust_path: b.rust_path.clone(),
                signature: b.signature(),
                location: span.into(),
            });
        }
        let mut types = BTreeSet::new();
        for g in &m.globals {
            types.insert(g.ty);
        }
        for f in &m.functions {
            types.insert(f.returns);
            types.extend(f.params.iter().map(|p| p.ty));
            types.extend(f.locals.iter().map(|p| p.ty));
        }
        types.insert(ValueType::Int);
        for t in types {
            let (repr, reason) = match t {
                ValueType::Int => (
                    "i64 with checked arithmetic (pyxidize_rt::add/sub/mul/div/rem/neg)",
                    "profile: 64-bit integers; overflow raises OverflowError as in Python 1.0.1; truth values are the ints 1 and 0",
                ),
                ValueType::Str => (
                    "String, cloned when a variable is read",
                    "strings are immutable values in Python 1.0.1; cloning keeps value semantics without lifetimes",
                ),
                ValueType::None => (
                    "() (the function returns PyResult<()>)",
                    "procedures return None, which can only be used as a statement",
                ),
            };
            observer.on_event(CompilerEvent::RepresentationSelected {
                subject: t.name().to_string(),
                representation: repr.to_string(),
                reason: reason.to_string(),
                location: None,
            });
        }
        for g in &m.globals {
            let (repr, reason) = match g.storage {
                GlobalStorage::Shared => (
                    format!("Option<{}> field of Globals", g.ty.rust_type()),
                    "a function uses it, so it lives in shared state; reading it before assignment raises NameError at run time, as in Python 1.0.1",
                ),
                GlobalStorage::ModuleLocal => (
                    format!("local `{}` in run()", g.ty.rust_type()),
                    "only module-level code uses it, so it is a plain local checked for definite assignment at compile time",
                ),
            };
            observer.on_event(CompilerEvent::RepresentationSelected {
                subject: format!("global {}", g.name),
                representation: repr,
                reason: reason.to_string(),
                location: Some(g.span.into()),
            });
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers over the syntax tree

/// Names assigned in a block (not descending into function definitions),
/// in order of first appearance.
fn collect_assigned(stmts: &[ast::Stmt], out: &mut Vec<ast::Name>) {
    for s in stmts {
        match &s.kind {
            ast::StmtKind::Assign { targets, .. } => {
                for t in targets {
                    if !out.iter().any(|n| n.id == t.id) {
                        out.push(t.clone());
                    }
                }
            }
            ast::StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    collect_assigned(b, out);
                }
                if let Some(b) = orelse {
                    collect_assigned(b, out);
                }
            }
            ast::StmtKind::While { body, orelse, .. } => {
                collect_assigned(body, out);
                if let Some(b) = orelse {
                    collect_assigned(b, out);
                }
            }
            _ => {}
        }
    }
}

/// Every name read (not called) in a block.
fn collect_reads(stmts: &[ast::Stmt], out: &mut Vec<String>) {
    for s in stmts {
        let mut set = HashSet::new();
        match &s.kind {
            ast::StmtKind::If { branches, orelse } => {
                for (t, b) in branches {
                    expr_names(t, &mut set);
                    collect_reads(b, out);
                }
                if let Some(b) = orelse {
                    collect_reads(b, out);
                }
            }
            ast::StmtKind::While { test, body, orelse } => {
                expr_names(test, &mut set);
                collect_reads(body, out);
                if let Some(b) = orelse {
                    collect_reads(b, out);
                }
            }
            other => {
                let mut v = Vec::new();
                stmt_shallow_reads(other, &mut v);
                set.extend(v);
            }
        }
        let mut sorted: Vec<String> = set.into_iter().collect();
        sorted.sort();
        out.extend(sorted);
    }
}

fn stmt_shallow_reads(kind: &ast::StmtKind, out: &mut Vec<String>) {
    let mut set = HashSet::new();
    match kind {
        ast::StmtKind::Expr { value } => expr_names(value, &mut set),
        ast::StmtKind::Assign { value, .. } => expr_names(value, &mut set),
        ast::StmtKind::Print { items, .. } => {
            for e in items {
                expr_names(e, &mut set);
            }
        }
        ast::StmtKind::Return { value: Some(v) } => expr_names(v, &mut set),
        _ => {}
    }
    out.extend(set);
}

/// Names read or assigned by a simple statement.
fn stmt_shallow_names(kind: &ast::StmtKind, out: &mut Vec<String>) {
    stmt_shallow_reads(kind, out);
    if let ast::StmtKind::Assign { targets, .. } = kind {
        out.extend(targets.iter().map(|t| t.id.clone()));
    }
}

/// Names read in an expression (call targets excluded).
fn expr_names(e: &ast::Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ast::ExprKind::Name { id } => {
            out.insert(id.clone());
        }
        ast::ExprKind::Unary { operand, .. } | ast::ExprKind::Not { operand } => {
            expr_names(operand, out)
        }
        ast::ExprKind::Binary { left, right, .. } | ast::ExprKind::BoolOp { left, right, .. } => {
            expr_names(left, out);
            expr_names(right, out);
        }
        ast::ExprKind::Compare { first, rest } => {
            expr_names(first, out);
            for (_, r) in rest {
                expr_names(r, out);
            }
        }
        ast::ExprKind::Call { args, .. } => {
            for a in args {
                expr_names(a, out);
            }
        }
        ast::ExprKind::Int { .. } | ast::ExprKind::Str { .. } => {}
    }
}

fn first_call_span(module: &ast::Module, name: &str) -> Option<Span> {
    fn in_expr(e: &ast::Expr, name: &str) -> Option<Span> {
        match &e.kind {
            ast::ExprKind::Call { func, args } => {
                if func.id == name {
                    return Some(func.span);
                }
                args.iter().find_map(|a| in_expr(a, name))
            }
            ast::ExprKind::Unary { operand, .. } | ast::ExprKind::Not { operand } => {
                in_expr(operand, name)
            }
            ast::ExprKind::Binary { left, right, .. }
            | ast::ExprKind::BoolOp { left, right, .. } => {
                in_expr(left, name).or_else(|| in_expr(right, name))
            }
            ast::ExprKind::Compare { first, rest } => {
                in_expr(first, name).or_else(|| rest.iter().find_map(|(_, r)| in_expr(r, name)))
            }
            _ => None,
        }
    }
    fn in_block(stmts: &[ast::Stmt], name: &str) -> Option<Span> {
        stmts.iter().find_map(|s| match &s.kind {
            ast::StmtKind::Expr { value } | ast::StmtKind::Assign { value, .. } => {
                in_expr(value, name)
            }
            ast::StmtKind::Print { items, .. } => items.iter().find_map(|e| in_expr(e, name)),
            ast::StmtKind::Return { value: Some(v) } => in_expr(v, name),
            ast::StmtKind::If { branches, orelse } => branches
                .iter()
                .find_map(|(t, b)| in_expr(t, name).or_else(|| in_block(b, name)))
                .or_else(|| orelse.as_ref().and_then(|b| in_block(b, name))),
            ast::StmtKind::While { test, body, orelse } => in_expr(test, name)
                .or_else(|| in_block(body, name))
                .or_else(|| orelse.as_ref().and_then(|b| in_block(b, name))),
            ast::StmtKind::FuncDef(def) => in_block(&def.body, name),
            _ => None,
        })
    }
    in_block(&module.body, name)
}

// ---------------------------------------------------------------------------
// Flow analysis over the typed representation

/// Whether control can reach the end of the block.
pub(crate) fn block_completes(stmts: &[tir::Stmt]) -> bool {
    for s in stmts {
        if !stmt_completes(s) {
            return false;
        }
    }
    true
}

fn stmt_completes(s: &tir::Stmt) -> bool {
    match &s.kind {
        tir::StmtKind::Return { .. } | tir::StmtKind::Break | tir::StmtKind::Continue => false,
        tir::StmtKind::If { branches, orelse } => {
            let Some(orelse) = orelse else { return true };
            branches.iter().any(|(_, b)| block_completes(b)) || block_completes(orelse)
        }
        tir::StmtKind::While {
            body,
            orelse,
            infinite,
            ..
        } => {
            let breaks = contains_break(body);
            if *infinite {
                breaks
            } else {
                breaks || orelse.as_ref().map(|b| block_completes(b)).unwrap_or(true)
            }
        }
        _ => true,
    }
}

/// Whether a loop body has a `break` for this loop (not a nested one).
pub(crate) fn contains_break(stmts: &[tir::Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        tir::StmtKind::Break => true,
        tir::StmtKind::If { branches, orelse } => {
            branches.iter().any(|(_, b)| contains_break(b))
                || orelse.as_ref().map(|b| contains_break(b)).unwrap_or(false)
        }
        _ => false,
    })
}

type Reporter<'a> = dyn FnMut(&str, Span) -> Option<(String, Span, String)> + 'a;

/// Definite-assignment check. `state` is the set of assigned names, or
/// `None` when the point is unreachable.
fn da_block(
    stmts: &[tir::Stmt],
    state: &mut Option<BTreeSet<String>>,
    tracked: &dyn Fn(&VarRef) -> bool,
    report: &mut Reporter<'_>,
    diags: &mut Diagnostics,
) {
    for s in stmts {
        da_stmt(s, state, tracked, report, diags);
    }
}

fn da_reads(
    e: &tir::Expr,
    state: &Option<BTreeSet<String>>,
    tracked: &dyn Fn(&VarRef) -> bool,
    report: &mut Reporter<'_>,
    diags: &mut Diagnostics,
) {
    let Some(set) = state else { return };
    match &e.kind {
        tir::ExprKind::Var { var } => {
            if tracked(var)
                && !set.contains(var.name())
                && let Some((name, span, scope)) = report(var.name(), e.span)
            {
                let where_ = if scope == MODULE_SCOPE {
                    "at module level".to_string()
                } else {
                    format!("in `{scope}`")
                };
                diags.push(
                    Diagnostic::error(
                        "E310",
                        format!("`{name}` may be used before it is assigned {where_}"),
                        span,
                    )
                    .with_note("Python 1.0.1 would raise NameError here on some paths; the 0.1.0 profile rejects it at compile time"),
                );
            }
        }
        tir::ExprKind::Unary { operand, .. } | tir::ExprKind::Not { operand } => {
            da_reads(operand, state, tracked, report, diags)
        }
        tir::ExprKind::Binary { left, right, .. } | tir::ExprKind::BoolOp { left, right, .. } => {
            da_reads(left, state, tracked, report, diags);
            da_reads(right, state, tracked, report, diags);
        }
        tir::ExprKind::Compare { first, rest } => {
            da_reads(first, state, tracked, report, diags);
            for (_, r) in rest {
                da_reads(r, state, tracked, report, diags);
            }
        }
        tir::ExprKind::CallFunction { args, .. }
        | tir::ExprKind::CallBinding { args, .. }
        | tir::ExprKind::CallBuiltin { args, .. } => {
            for a in args {
                da_reads(a, state, tracked, report, diags);
            }
        }
        _ => {}
    }
}

fn join(a: Option<BTreeSet<String>>, b: Option<BTreeSet<String>>) -> Option<BTreeSet<String>> {
    match (a, b) {
        (None, x) | (x, None) => x,
        (Some(a), Some(b)) => Some(a.intersection(&b).cloned().collect()),
    }
}

fn da_stmt(
    s: &tir::Stmt,
    state: &mut Option<BTreeSet<String>>,
    tracked: &dyn Fn(&VarRef) -> bool,
    report: &mut Reporter<'_>,
    diags: &mut Diagnostics,
) {
    match &s.kind {
        tir::StmtKind::Expr { value } => da_reads(value, state, tracked, report, diags),
        tir::StmtKind::Assign { targets, value } => {
            da_reads(value, state, tracked, report, diags);
            if let Some(set) = state {
                for t in targets {
                    if tracked(t) {
                        set.insert(t.name().to_string());
                    }
                }
            }
        }
        tir::StmtKind::Print { items, .. } => {
            for e in items {
                da_reads(e, state, tracked, report, diags);
            }
        }
        tir::StmtKind::Return { value } => {
            if let Some(v) = value {
                da_reads(v, state, tracked, report, diags);
            }
            *state = None;
        }
        tir::StmtKind::Break | tir::StmtKind::Continue => *state = None,
        tir::StmtKind::Pass => {}
        tir::StmtKind::If { branches, orelse } => {
            let mut result: Option<BTreeSet<String>> = None;
            let current = state.clone();
            for (test, body) in branches {
                da_reads(test, &current, tracked, report, diags);
                let mut branch = current.clone();
                da_block(body, &mut branch, tracked, report, diags);
                result = join(result, branch);
            }
            match orelse {
                Some(body) => {
                    let mut branch = current.clone();
                    da_block(body, &mut branch, tracked, report, diags);
                    result = join(result, branch);
                }
                None => result = join(result, current),
            }
            // `join` treats None as "unreachable"; if every path is
            // unreachable the result stays None.
            *state = result;
        }
        tir::StmtKind::While {
            test,
            body,
            orelse,
            infinite,
        } => {
            da_reads(test, state, tracked, report, diags);
            let mut inner = state.clone();
            da_block(body, &mut inner, tracked, report, diags);
            if let Some(body) = orelse {
                let mut inner = state.clone();
                da_block(body, &mut inner, tracked, report, diags);
            }
            if *infinite && !contains_break(body) {
                *state = None;
            }
            // Otherwise assignments inside the loop are not counted
            // (conservative); the state after the loop is the state before.
        }
    }
}
