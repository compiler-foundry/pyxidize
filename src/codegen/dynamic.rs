//! Code generation for dynamic mode (decision D27): every Python value is a
//! `pyxidize_rt::value::Value` (written `Value`, with the runtime module as
//! `pv`), and every operation is a runtime call that checks types and raises
//! 1.0.1's errors.

use crate::semantics::ValueType;
use crate::semantics::tir::{
    self, Builtin, ExprKind, ForIter, ListMethod, Stmt, StmtKind, Target, VarRef,
};
use crate::syntax::ast::{BinOp, BoolOp, CmpOp, UnaryOp};

use super::numvars::{Num, num_of};
use super::{Gen, paren, rust_ident, uses_cx};

impl<'a> Gen<'a> {
    pub(super) fn d_stmt(&mut self, s: &Stmt) {
        let line = s.span.line;
        match &s.kind {
            StmtKind::If { .. } | StmtKind::While { .. } | StmtKind::For { .. } => {}
            _ => self.comment_for(s.span, "statement"),
        }
        match &s.kind {
            StmtKind::Pass => {}
            StmtKind::Expr { value } => {
                if matches!(value.kind, ExprKind::NoneValue) {
                    return;
                }
                let v = self.d_hoisted(value);
                if self.has_classes {
                    self.w.line(&format!(
                        // One evaluation: the value may come from a call
                        // with effects (fixed in 0.15.0).
                        "{{ let pyx_e = {v}; if pv::has_xrange(&pyx_e) {{ cx.out.expr_value(&pyx_e); }} else if !matches!(pyx_e, Value::None) {{ let r = pyx_repr(cx, &pyx_e, {line})?; cx.out.expr_repr_text(&r); }} }}"
                    ));
                } else {
                    self.w.line(&format!("cx.out.expr_value(&{v});"));
                }
            }
            StmtKind::Assign { targets, value }
                if targets.iter().any(|t| self.is_num_target(t)) =>
            {
                let num = num_of(value, &self.num_vars).expect("a number variable gets a number");
                let v = self.d_num(value).expect("a number expression");
                if let [target] = targets.as_slice() {
                    self.d_target(target, v, line);
                } else {
                    let t = self.tmp("i");
                    self.w.line(&format!("let {t} = {v};"));
                    for target in targets {
                        if self.is_num_target(target) {
                            self.d_target(target, t.clone(), line);
                        } else {
                            self.d_target(target, num_value(num, &t), line);
                        }
                    }
                }
            }
            StmtKind::Assign { targets, value } => {
                if let [Target::Var { var }] = targets.as_slice() {
                    let v = if matches!(var, VarRef::Shared { .. }) {
                        self.d_hoisted(value)
                    } else {
                        self.d_value(value)
                    };
                    let assign = self.d_assign_var(var, v, line);
                    self.w.line(&assign);
                } else {
                    let t = self.tmp("v");
                    let v = self.d_value(value);
                    self.w.line(&format!("let {t} = {v};"));
                    let n = targets.len();
                    for (i, target) in targets.iter().enumerate() {
                        let val = if i + 1 < n {
                            format!("{t}.clone()")
                        } else {
                            t.clone()
                        };
                        self.d_target(target, val, line);
                    }
                }
            }
            StmtKind::Print {
                items,
                trailing_comma,
            } => {
                for item in items {
                    let v = self.d_hoisted(item);
                    if self.has_classes {
                        self.w.line(&format!(
                            "{{ let pyx_e = {v}; if let Value::Str(s) = &pyx_e {{ cx.out.item_str(s); }} else if pv::has_xrange(&pyx_e) {{ cx.out.item_value(&pyx_e); }} else {{ let r = pyx_repr(cx, &pyx_e, {line})?; cx.out.item_repr_text(&r); }} }}"
                        ));
                    } else {
                        self.w.line(&format!("cx.out.item_value(&{v});"));
                    }
                }
                if !trailing_comma {
                    self.w.line("cx.out.newline();");
                }
            }
            StmtKind::Break => {
                let b = self.d_break();
                self.w.line(&b);
            }
            StmtKind::Continue => {
                let c = self.d_continue();
                self.w.line(&c);
            }
            StmtKind::Return { value } => {
                let v = match value {
                    Some(v) if !matches!(v.kind, ExprKind::NoneValue) => self.d_value(v),
                    _ => "Value::None".to_string(),
                };
                let r = self.d_return(&v);
                self.w.line(&r);
            }
            StmtKind::Raise { exc, value } => {
                let e = self.d_value(exc);
                let v = match value {
                    Some(v) => format!("Some({})", self.d_value(v)),
                    None => "None".to_string(),
                };
                self.w
                    .line(&format!("return Err(pv::raise(&{e}, {v}, {line}));"));
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => self.d_try(body, handlers, finally.as_deref(), line),
            StmtKind::Del { targets } => {
                for t in targets {
                    self.d_del(t, line);
                }
            }
            // [1.0.1] ceval.c ACCESS_MODE (0.13.0).
            StmtKind::Access {
                star,
                vars,
                mode,
                defmode,
            } => {
                if *star {
                    if let Some(dm) = defmode {
                        self.w.line(&format!("{dm} = {mode};"));
                    }
                }
                for var in vars {
                    let owner = match var {
                        VarRef::Local { .. } => "pyxidize_rt::access::Owner::Scope",
                        _ if var.name().contains(':') => "pyxidize_rt::access::Owner::Scope",
                        _ => "pyxidize_rt::access::module_owner()",
                    };
                    self.w.line(&format!(
                        "pyxidize_rt::access::declare(&mut {}, {mode}, {owner}, {line})?;",
                        Self::slot(var)
                    ));
                }
            }
            StmtKind::ClassDef {
                target,
                name,
                bases,
                body,
                namespace,
            } => {
                // [1.0.1] compile.c com_classdef: the bases are evaluated,
                // then the body runs in a fresh namespace, whose names
                // become the class's attributes.
                let bases: Vec<String> = bases.iter().map(|b| self.d_hoisted(b)).collect();
                let b = self.tmp("bases");
                self.w.line(&format!("let {b}: Vec<Value> = vec![{}];", bases.join(", ")));
                if self.module.uses_access
                    && let Some((_, var)) = namespace.first()
                    && let Some((n, _)) = var.name().split_once(':')
                {
                    // The class body's mode for new names (`access *`).
                    let n = n.rsplit('.').next().unwrap_or(n);
                    self.w.line(&format!("let mut pyx_dm_k{n}: i64 = 0;"));
                }
                for (_, var) in namespace {
                    let clear = match var {
                        VarRef::Shared { name } => format!("cx.g.{} = None;", rust_ident(name)),
                        VarRef::Local { name } | VarRef::ModuleLocal { name } => {
                            format!("{} = None;", rust_ident(name))
                        }
                    };
                    self.w.line(&clear);
                }
                // [1.0.1] The body runs as a call (com_classdef makes it a
                // function), so an error in it passes out of a frame at
                // the `class` line (0.13.0).
                let c = self.tmp("c");
                self.w
                    .open(&format!("let {c} = (|| -> PyResult<pv::Flow> {{"));
                self.try_frames.push(self.loops.len());
                self.d_block(body);
                self.try_frames.pop();
                self.w.line("Ok(pv::Flow::Next)");
                self.w.close("})();");
                self.w
                    .line(&format!("{c}.map_err(|pyx_e| pyx_e.called_from({line}))?;"));
                let e = self.tmp("ns");
                self.w.line(&format!("let mut {e}: Vec<(&str, Value)> = Vec::new();"));
                for (a, var) in namespace {
                    let slot = match var {
                        VarRef::Shared { name } => format!("cx.g.{}", rust_ident(name)),
                        VarRef::Local { name } | VarRef::ModuleLocal { name } => rust_ident(name),
                    };
                    self.w.line(&format!(
                        "if let Some(pyx_a) = &{slot} {{ {e}.push(({a:?}, pyx_a.clone())); }}"
                    ));
                }
                let t = self.tmp("class");
                self.w.line(&format!(
                    "let {t} = pv::new_class({name:?}, {b}, {e}, {line})?;"
                ));
                let assign = self.d_assign_var(target, t, line);
                self.w.line(&assign);
            }
            StmtKind::If { branches, orelse } => {
                for (i, (test, body)) in branches.iter().enumerate() {
                    self.comment_for(if i == 0 { s.span } else { test.span }, "statement");
                    let c = self.d_cond(test);
                    if i == 0 {
                        self.w.open(&format!("if {c} {{"));
                    } else {
                        self.w.reopen(&format!("}} else if {c} {{"));
                    }
                    self.d_block(body);
                }
                if let Some(body) = orelse {
                    self.w.reopen("} else {");
                    self.d_block(body);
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
                    self.d_block(body);
                    self.w.close("}");
                    self.loops.pop();
                } else {
                    let label = orelse.as_ref().map(|_| {
                        self.labels += 1;
                        format!("pyx_while_{}", self.labels)
                    });
                    if let Some(l) = &label {
                        self.w.open(&format!("'{l}: {{"));
                    }
                    let c = self.d_cond(test);
                    self.loops.push(label.clone());
                    self.w.open(&format!("while {c} {{"));
                    self.d_block(body);
                    self.w.close("}");
                    self.loops.pop();
                    if let Some(orelse) = orelse {
                        self.w
                            .line("// else: runs when the loop ends without `break`");
                        self.d_block(orelse);
                        self.w.close("}");
                    }
                }
            }
            StmtKind::For {
                target,
                iter,
                body,
                orelse,
            } => {
                self.comment_for(s.span, "statement");
                let label = orelse.as_ref().map(|_| {
                    self.labels += 1;
                    format!("pyx_for_{}", self.labels)
                });
                if let Some(l) = &label {
                    self.w.open(&format!("'{l}: {{"));
                }
                let x = self.tmp("x");
                let item = match iter {
                    ForIter::Range { start, stop, step } => {
                        let a = self.d_value(start);
                        let b = self.d_value(stop);
                        let c = self.d_value(step);
                        self.w.open(&format!(
                            "for {x} in pv::range_iter(&[{a}, {b}, {c}], {line})? {{"
                        ));
                        if self.is_num_target(target) {
                            x.clone()
                        } else {
                            format!("Value::Int({x})")
                        }
                    }
                    ForIter::Seq { seq } => {
                        let st = self.tmp("s");
                        let n = self.tmp("n");
                        let v = self.d_value(seq);
                        self.w.line(&format!("let {st} = {v};"));
                        self.w.line(&format!("let mut {n} = 0;"));
                        self.w.open(&format!(
                            "while let Some({x}) = {}? {{",
                            if self.has_classes {
                                format!("{{ let pyx_li = pyxidize_rt::instances::loop_item(&{st}, {n}, &mut pyx_ops(cx, {line}), {line}); pyx_li }}")
                            } else {
                                format!("pv::loop_item(&{st}, {n}, {line})")
                            }
                        ));
                        self.w.line(&format!("{n} += 1;"));
                        x.clone()
                    }
                };
                self.d_target(target, item, line);
                self.loops.push(label.clone());
                self.d_block(body);
                self.loops.pop();
                self.w.close("}");
                if let Some(orelse) = orelse {
                    self.w
                        .line("// else: runs when the loop ends without `break`");
                    self.d_block(orelse);
                    self.w.close("}");
                }
            }
        }
    }

    /// `break`, or leaving the enclosing `try` body when the loop is
    /// outside it.
    fn d_break(&self) -> String {
        if let Some(&base) = self.try_frames.last()
            && self.loops.len() <= base
        {
            return "return Ok(pv::Flow::Break);".to_string();
        }
        if self.loops.is_empty() {
            return "unreachable!()".to_string();
        }
        match self.loops.last().cloned().flatten() {
            Some(label) => format!("break '{label};"),
            None => "break;".to_string(),
        }
    }

    fn d_continue(&self) -> String {
        if let Some(&base) = self.try_frames.last()
            && self.loops.len() <= base
        {
            return "return Ok(pv::Flow::Continue);".to_string();
        }
        if self.loops.is_empty() {
            return "unreachable!()".to_string();
        }
        "continue;".to_string()
    }

    fn d_return(&self, v: &str) -> String {
        if !self.try_frames.is_empty() {
            format!("return Ok(pv::Flow::Return({v}));")
        } else if self.in_function {
            format!("return Ok({v});")
        } else {
            "unreachable!()".to_string()
        }
    }

    /// `try`: the body runs in a closure so that an error it raises can be
    /// caught; `return`, `break` and `continue` leave the closure as a
    /// [`pv::Flow`] and take effect after it.
    fn d_try(
        &mut self,
        body: &[Stmt],
        handlers: &[tir::Handler],
        finally: Option<&[Stmt]>,
        line: u32,
    ) {
        let _ = line;
        let t = self.tmp("t");
        let f = self.tmp("f");
        self.w
            .open(&format!("let {t} = (|| -> PyResult<pv::Flow> {{"));
        self.try_frames.push(self.loops.len());
        self.d_block(body);
        self.try_frames.pop();
        self.w.line("Ok(pv::Flow::Next)");
        self.w.close("})();");
        match finally {
            Some(fin) => {
                self.w
                    .line("// finally: runs whether or not the body raised");
                self.d_block(fin);
                self.w.line(&format!("let {f} = {t}?;"));
            }
            None => {
                let e = self.tmp("e");
                self.w.open(&format!("let {f} = match {t} {{"));
                self.w.line("Ok(flow) => flow,");
                self.w.open(&format!("Err({e}) => {{"));
                let mut opened = 0;
                let mut caught_all = false;
                for h in handlers {
                    self.comment_for(h.span, "statement");
                    match &h.spec {
                        Some(spec) => {
                            let s = self.d_hoisted(spec);
                            self.w.open(&format!("if pv::exc_matches(&{e}, &{s}) {{"));
                            self.d_handler(h, &e);
                            self.w.reopen("} else {");
                            opened += 1;
                        }
                        None => {
                            self.d_handler(h, &e);
                            caught_all = true;
                            break;
                        }
                    }
                }
                if !caught_all {
                    self.w.line(&format!("return Err({e});"));
                }
                for _ in 0..opened {
                    self.w.close("}");
                }
                self.w.line("pv::Flow::Next");
                self.w.close("}");
                self.w.close("};");
            }
        }
        let ret = self.d_return("v");
        let brk = self.d_break();
        let cont = self.d_continue();
        self.w.open(&format!("match {f} {{"));
        self.w.line("pv::Flow::Next => {}");
        self.w.line(&format!("pv::Flow::Return(v) => {{ {ret} }}"));
        self.w.line(&format!("pv::Flow::Break => {{ {brk} }}"));
        self.w.line(&format!("pv::Flow::Continue => {{ {cont} }}"));
        self.w.close("}");
    }

    fn d_handler(&mut self, h: &tir::Handler, e: &str) {
        // [1.0.1] ceval.c: entering the handler sets sys.exc_* (0.12.0).
        self.w.line(&format!("pyxidize_rt::set_exc_info(&{e});"));
        if let Some(target) = &h.target {
            self.d_target(target, format!("pv::exc_value(&{e})"), h.span.line);
        }
        self.d_block(&h.body);
    }

    /// Dynamic mode's call machinery: functions by index, calls of values
    /// (functions, bound methods, classes), method calls, and `repr` with
    /// `__repr__`.
    pub(super) fn d_helpers(&mut self) {
        let module = self.module;
        if self.has_classes {
            self.w
                .line("/// Calls a program function for an operator method of an instance (D47).");
            self.w.open(
                "fn pyx_ops(cx: &mut Ctx, line: u32) -> impl FnMut(&Value, Vec<Value>) -> PyResult<Value> + '_ {",
            );
            self.w
                .line("move |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, line)");
            self.w.close("}");
            self.w.blank();
        }
        self.w
            .line("/// Calls the program function with this index.");
        self.w.open(
            "fn pyx_call_func(cx: &mut Ctx, id: usize, args: Vec<Value>, line: u32) -> PyResult<Value> {",
        );
        self.w.line("let mut a = args.into_iter();");
        self.w.open("match id {");
        for (i, f) in module.functions.iter().enumerate() {
            let n = f.params.len();
            if f.varargs {
                // UNPACK_VARARG: at least the fixed parameters, the rest
                // as a tuple.
                let fixed = n - 1;
                let mut params: Vec<String> = (0..fixed)
                    .map(|_| "a.next().expect(\"counted\")".to_string())
                    .collect();
                params.push("Value::tuple(a.collect())".to_string());
                self.w.line(&format!(
                    "{i} => {{ if a.len() < {fixed} {{ return Err(pv::not_enough_arguments(line)); }} {}(cx, {}).map_err(|e| e.called_from(line)) }}",
                    super::fn_ident(f),
                    params.join(", ")
                ));
                continue;
            }
            let params: Vec<String> = (0..n)
                .map(|_| "a.next().expect(\"counted\")".to_string())
                .collect();
            self.w.line(&format!(
                "{i} => {{ if a.len() != {n} {{ return Err(pv::arg_count_mismatch(line)); }} {}(cx{}{}).map_err(|e| e.called_from(line)) }}",
                super::fn_ident(f),
                if n > 0 { ", " } else { "" },
                params.join(", ")
            ));
        }
        self.w
            .line("_ => unreachable!(\"no function has this index\"),");
        self.w.close("}");
        self.w.close("}");
        self.w.blank();
        self.w
            .line("/// Calls a function value, a bound method or a class.");
        self.w.open(
            "fn pyx_call_value(cx: &mut Ctx, f: &Value, args: Vec<Value>, line: u32) -> PyResult<Value> {",
        );
        self.w.open("match pv::callee(f, args, line)? {");
        if self.module.uses_exec {
            self.w.line(
                "pv::Callee::Interp(f, args) => pyxidize_rt::interp::call(&f, args, &mut |pyx_h| pyx_host(cx, pyx_h, line), line),",
            );
        } else {
            self.w.line("pv::Callee::Interp(..) => unreachable!(\"the program has no exec\"),");
        }
        if self.module.uses_access {
            // A method runs with the class it was found in (0.13.0).
            self.w.line(
                "pv::Callee::Func(id, args) => { pyxidize_rt::access::set_pending(f); let r = pyx_call_func(cx, id, args, line); pyxidize_rt::access::clear_pending(); r }",
            );
        } else {
            self.w
                .line("pv::Callee::Func(id, args) => pyx_call_func(cx, id, args, line),");
        }
        if self.has_classes {
            // `str` of an instance calls its `__repr__`.
            self.w.line(
                "pv::Callee::Builtin(name, args) if (&*name == \"str\" || &*name == \"repr\") && args.len() == 1 && matches!(args[0], Value::Instance(_)) => Ok(Value::from(pyx_repr(cx, &args[0], line)?)),",
            );
        }
        // map, filter, reduce and apply as values (0.11.0) call back into
        // the program.
        self.w.line(
            "pv::Callee::Builtin(name, args) if &*name == \"map\" => pyxidize_rt::func::map(&args, &mut |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, line), line),",
        );
        self.w.line(
            "pv::Callee::Builtin(name, args) if &*name == \"reduce\" => pyxidize_rt::func::reduce(&args, &mut |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, line), line),",
        );
        self.w.line(
            "pv::Callee::Builtin(name, args) if &*name == \"filter\" || &*name == \"apply\" => match args.as_slice() { [a, b] => if &*name == \"filter\" { pyxidize_rt::func::filter(a, b, &mut |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, line), line) } else { pyxidize_rt::func::apply(a, b, &mut |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, line), line) }, _ => Err(pv::bad_format(\"(OO)\", line)) },",
        );
        // reload (0.12.0): runs one of the program's modules again.
        self.w.line(
            "pv::Callee::Builtin(name, args) if &*name == \"reload\" => pyx_reload(cx, args, line),",
        );
        self.w.line(
            "pv::Callee::Builtin(name, args) => pyxidize_rt::func::call_builtin(&name, args, line),",
        );
        self.w.line(
            "pv::Callee::BoundBuiltin(recv, name, args) => pyx_call_method(cx, &recv, &name, args, line),",
        );
        self.w.open("pv::Callee::Class(class, args) => {");
        self.w.line("let inst = pv::new_instance(&class, line)?;");
        self.w.open("match pv::init_method(&inst) {");
        self.w.open("Some(init) => {");
        self.w
            .line("let r = pyx_call_value(cx, &init, args, line)?;");
        self.w.line("pv::check_init(r, line)?;");
        self.w.close("}");
        self.w
            .line("None if !args.is_empty() => return Err(pv::no_init_args(line)),");
        self.w.line("None => {}");
        self.w.close("}");
        self.w.line("Ok(inst)");
        self.w.close("}");
        self.w.close("}");
        self.w.close("}");
        self.w.blank();
        if super::module_hooks() {
            self.emit_module_hooks();
        }
        if self.module.uses_exec {
            self.emit_exec_host();
        }
        self.emit_reload();
        self.w
            .line("/// `receiver.name(args)`: an instance's method, or a built-in one.");
        self.w.open(
            "fn pyx_call_method(cx: &mut Ctx, recv: &Value, name: &str, args: Vec<Value>, line: u32) -> PyResult<Value> {",
        );
        self.w.open("match recv {");
        if super::module_hooks() {
            self.w.line(
                "Value::Module(m) if pyx_is_own(m) => { let f = pyx_getattr(cx, recv, name, line)?; pyx_call_value(cx, &f, args, line) }",
            );
        }
        self.w.open("Value::Instance(_) | Value::Class(_) => {");
        self.w.line("let m = pv::getattr(recv, name, line)?;");
        self.w.line("pyx_call_value(cx, &m, args, line)");
        self.w.close("}");
        self.w.line(
            "Value::List(l) if name == \"sort\" && args.len() == 1 => { pyxidize_rt::func::sort(l, &args[0], &mut |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, line), line)?; Ok(Value::None) }",
        );
        if self.has_classes {
            self.w.line(
                "Value::List(l) if name == \"sort\" && args.is_empty() => pyxidize_rt::instances::sort(l, &mut pyx_ops(cx, line), line),",
            );
        }
        self.w
            .line("_ => pv::call_method(recv, name, &args, line),");
        self.w.close("}");
        self.w.close("}");
        self.w.blank();
        self.w
            .line("/// `repr()`, calling `__repr__` for instances that define it.");
        self.w
            .open("fn pyx_repr(cx: &mut Ctx, v: &Value, line: u32) -> PyResult<String> {");
        self.w
            .open("pv::repr_with(v, &mut |inst| match pv::getattr(inst, \"__repr__\", line) {");
        self.w.open("Ok(m) => {");
        self.w
            .line("let r = pyx_call_value(cx, &m, Vec::new(), line)?;");
        self.w.line("Ok(Some(pv::to_str(&r)))");
        self.w.close("}");
        self.w.line("Err(_) => Ok(None),");
        self.w.close("})");
        self.w.close("}");
    }

    fn d_block(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            self.d_stmt(s);
        }
    }

    fn is_checked(&self, var: &VarRef) -> bool {
        match var {
            VarRef::Local { name } | VarRef::ModuleLocal { name } => self.checked.contains(name),
            VarRef::Shared { .. } => false,
        }
    }

    /// A target that is a number variable (D48); its value is `i64` or
    /// `f64` code of the variable's kind.
    fn is_num_target(&self, t: &Target) -> bool {
        match t {
            Target::Var {
                var: VarRef::Local { name } | VarRef::ModuleLocal { name },
            } => self.num_vars.contains_key(name),
            _ => false,
        }
    }

    /// `f64` code for a number expression (D48).
    fn d_float(&mut self, e: &tir::Expr) -> Option<String> {
        match num_of(e, &self.num_vars)? {
            Num::Int => Some(format!("({} as f64)", self.d_int(e)?)),
            Num::Float => self.d_num(e),
        }
    }

    /// Code for a number expression in its own kind: `i64` for an int,
    /// `f64` for a float.
    fn d_num(&mut self, e: &tir::Expr) -> Option<String> {
        let num = num_of(e, &self.num_vars)?;
        if num == Num::Int {
            return self.d_int(e);
        }
        let line = e.span.line;
        Some(match &e.kind {
            ExprKind::Float { text } => {
                let x: f64 = text.parse().expect("the lexer checked the literal");
                format!("{x:?}f64")
            }
            ExprKind::Var {
                var: VarRef::Local { name } | VarRef::ModuleLocal { name },
            } => rust_ident(name),
            ExprKind::Binary { op, left, right } => {
                let l = self.d_float(left)?;
                let r = self.d_float(right)?;
                match op {
                    BinOp::Add => format!("({l} + {r})"),
                    BinOp::Sub => format!("({l} - {r})"),
                    BinOp::Mul => format!("({l} * {r})"),
                    BinOp::Div => format!("pv::float_div({l}, {r}, {line})?"),
                    _ => format!("pv::float_rem({l}, {r}, {line})?"),
                }
            }
            ExprKind::Unary { op, operand } => {
                let v = self.d_num(operand)?;
                match op {
                    UnaryOp::Neg => format!("(-{v})"),
                    _ => v,
                }
            }
            _ => return None,
        })
    }

    /// `i64` code for an int expression (D48), with the runtime's own
    /// checked operations, or None when the expression may not be an int.
    fn d_int(&mut self, e: &tir::Expr) -> Option<String> {
        if num_of(e, &self.num_vars) != Some(Num::Int) {
            return None;
        }
        let line = e.span.line;
        Some(match &e.kind {
            ExprKind::Int { value } => format!("{value}i64"),
            ExprKind::Var {
                var: VarRef::Local { name } | VarRef::ModuleLocal { name },
            } => rust_ident(name),
            ExprKind::Binary { op, left, right } => {
                let f = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    BinOp::Mul => "mul",
                    BinOp::Div => "div",
                    _ => "rem",
                };
                let l = self.d_int(left)?;
                let r = self.d_int(right)?;
                format!("pyxidize_rt::{f}({l}, {r}, {line})?")
            }
            ExprKind::Unary { op, operand } => {
                let v = self.d_int(operand)?;
                match op {
                    UnaryOp::Neg => format!("pyxidize_rt::neg({v}, {line})?"),
                    _ => v,
                }
            }
            _ => return None,
        })
    }

    /// The Rust place of a checked or shared variable.
    fn slot(var: &VarRef) -> String {
        match var {
            VarRef::Shared { name } => format!("cx.g.{}", rust_ident(name)),
            VarRef::Local { name } | VarRef::ModuleLocal { name } => rust_ident(name),
        }
    }

    /// Who asks when a variable is read (0.13.0): a function's own locals
    /// are the owner's (`LOAD_FAST`); module variables and a class body's
    /// names are read as the module (`LOAD_NAME` and `LOAD_GLOBAL` pass
    /// `f_globals`).
    fn load_caller(var: &VarRef) -> &'static str {
        match var {
            VarRef::Local { name } if !name.contains(':') => "pyxidize_rt::access::Caller::Local",
            _ => "pyxidize_rt::access::Caller::Module",
        }
    }

    /// A `global` variable assigned or deleted inside a function: 1.0.1's
    /// `STORE_GLOBAL` and `DELETE_GLOBAL` look for an access object in the
    /// function's own locals, find none, and replace the variable.
    fn global_from_function(&self, var: &VarRef) -> bool {
        // `m.x = v` on another module of the program (the linker's `m.x`)
        // is `module_setattr`, not `STORE_GLOBAL`.
        let module = var.name().rsplit_once('.').map(|(m, _)| m).unwrap_or("__main__");
        matches!(var, VarRef::Shared { .. })
            && self.in_function
            && !self.module_scope
            && module == self.fn_module
    }

    /// After `__privileged__` is assigned or deleted at a module's top
    /// level: whether the module's code is privileged (0.13.0).
    fn privileged_hook(&self, var: &VarRef) -> String {
        let name = var.name();
        if !self.module.uses_access || super::py_name(name) != "__privileged__" || name.contains(':') {
            return String::new();
        }
        let module = name.rsplit_once('.').map(|(m, _)| m).unwrap_or("__main__");
        if !matches!(var, VarRef::Shared { .. }) && self.in_function && !self.module_scope {
            return String::new();
        }
        format!(
            " pyxidize_rt::access::set_privileged({module:?}, {}.is_some());",
            Self::slot(var)
        )
    }

    /// `x = value` through any access object of the variable (0.13.0):
    /// `STORE_NAME` at a module's top level and in a class body, where a
    /// new name under `access *` gets one, and `STORE_FAST` in functions.
    fn d_access_store(&self, var: &VarRef, value: String, line: u32) -> String {
        let slot = Self::slot(var);
        if self.global_from_function(var) {
            return format!("{slot} = Some({value});{}", self.privileged_hook(var));
        }
        let name = var.name();
        let (caller, defmode, owner) = if let Some((n, _)) = name.split_once(':') {
            let n = n.rsplit('.').next().unwrap_or(n);
            ("Local", format!("pyx_dm_k{n}"), "pyxidize_rt::access::Owner::Scope")
        } else if matches!(var, VarRef::Local { .. }) {
            ("Local", "0".to_string(), "pyxidize_rt::access::Owner::Scope")
        } else if self.module_scope {
            ("Module", "pyx_dm".to_string(), "pyxidize_rt::access::module_owner()")
        } else {
            // `m.x = v` in a function: `module_setattr`, no `access *`.
            ("Module", "0".to_string(), "pyxidize_rt::access::module_owner()")
        };
        // The value first: it may read the variable.
        format!(
            "{{ let pyx_sv = {value}; pyxidize_rt::access::store(&mut {slot}, pyx_sv, pyxidize_rt::access::Caller::{caller}, {defmode}, {owner}, {line})?; }}{}",
            self.privileged_hook(var)
        )
    }

    fn d_assign_var(&self, var: &VarRef, value: String, line: u32) -> String {
        if self.module.uses_access {
            return self.d_access_store(var, value, line);
        }
        match var {
            VarRef::Shared { name } => format!("cx.g.{} = Some({value});", rust_ident(name)),
            VarRef::Local { name } | VarRef::ModuleLocal { name } => {
                if self.is_checked(var) {
                    format!("{} = Some({value});", rust_ident(name))
                } else {
                    format!("{} = {value};", rust_ident(name))
                }
            }
        }
    }

    fn d_target(&mut self, target: &Target, value: String, line: u32) {
        match target {
            Target::Var { var } => {
                let assign = self.d_assign_var(var, value, line);
                self.w.line(&assign);
            }
            Target::Attr { object, name } => {
                let o = self.d_value(object);
                if super::module_hooks() {
                    self.w.line(&format!(
                        "{{ let pyx_o = {o}; let pyx_x = {value}; pyx_setattr(cx, &pyx_o, {name:?}, pyx_x, {line})?; }}"
                    ));
                    return;
                }
                self.w
                    .line(&format!("pv::setattr(&{o}, {name:?}, {value}, {line})?;"));
            }
            Target::ModuleAttr { name } => {
                self.w.line(&format!(
                    "pyxidize_rt::modules::set_attr({name:?}, {value}, {line})?;"
                ));
            }
            Target::Item { seq, index } => {
                let s = self.d_value(seq);
                let i = self.d_value(index);
                if self.has_classes {
                    self.w.line(&format!(
                        "{{ let pyx_s = {s}; let pyx_i = {i}; let pyx_v = {value}; pyxidize_rt::instances::setitem(&pyx_s, &pyx_i, pyx_v, &mut pyx_ops(cx, {line}), {line})?; }}"
                    ));
                    return;
                }
                self.w
                    .line(&format!("pv::setitem(&{s}, &{i}, {value}, {line})?;"));
            }
            Target::Slice { seq, lower, upper } => {
                let s = self.d_value(seq);
                let lo = self.d_bound(lower.as_ref());
                let hi = self.d_bound(upper.as_ref());
                if self.has_classes {
                    let lo = self.d_bound_owned(lower.as_ref());
                    let hi = self.d_bound_owned(upper.as_ref());
                    self.w.line(&format!(
                        "{{ let pyx_s = {s}; let pyx_lo = {lo}; let pyx_hi = {hi}; let pyx_v = {value}; pyxidize_rt::instances::setslice(&pyx_s, pyx_lo.as_ref(), pyx_hi.as_ref(), &pyx_v, &mut pyx_ops(cx, {line}), {line})?; }}"
                    ));
                    return;
                }
                self.w.line(&format!(
                    "pv::setslice(&{s}, {lo}, {hi}, &{value}, {line})?;"
                ));
            }
            Target::Tuple { items } | Target::List { items } => {
                // UNPACK_TUPLE / UNPACK_LIST, then the items left to right.
                let f = if matches!(target, Target::Tuple { .. }) {
                    "unpack_tuple"
                } else {
                    "unpack_list"
                };
                let it = self.tmp("it");
                self.w.line(&format!(
                    "let mut {it} = pv::{f}({value}, {}, {line})?.into_iter();",
                    items.len()
                ));
                for t in items {
                    self.d_target(t, format!("{it}.next().expect(\"unpacked\")"), line);
                }
            }
        }
    }

    /// `del target` (DELETE_NAME, DELETE_SUBSCR, DELETE_SLICE, DELETE_ATTR).
    fn d_del(&mut self, target: &Target, line: u32) {
        match target {
            // [1.0.1] ceval.c DELETE_FAST tests a stale variable, not the
            // local's access object, so `del` of a function's local removes
            // it, access object and all; DELETE_GLOBAL in a function also
            // removes the variable (see `global_from_function`).
            Target::Var { var }
                if self.module.uses_access
                    && !self.global_from_function(var)
                    && !matches!(var, VarRef::Local { name } if !name.contains(':')) =>
            {
                let name = var.name();
                let (py, caller) = match var {
                    VarRef::Local { .. } if !name.contains(':') => ("undefined local variable", "Local"),
                    VarRef::Local { .. } => (super::py_name(name), "Local"),
                    _ if name.contains(':') => (super::py_name(name), "Local"),
                    _ => (super::py_name(name), "Module"),
                };
                self.w.line(&format!(
                    "pyxidize_rt::access::del(&mut {}, {py:?}, pyxidize_rt::access::Caller::{caller}, {line})?;{}",
                    Self::slot(var),
                    self.privileged_hook(var)
                ));
            }
            Target::Var { var } => match var {
                VarRef::Shared { name } => self.w.line(&format!(
                    "pv::del_checked(&mut cx.g.{}, {:?}, {line})?;",
                    rust_ident(name),
                    super::py_name(name)
                )),
                VarRef::Local { name } | VarRef::ModuleLocal { name } => {
                    if self.is_checked(var) {
                        // [1.0.1] ceval.c DELETE_FAST, as for LOAD_FAST.
                        let py = match var {
                            VarRef::Local { .. } if !name.contains(':') => {
                                "undefined local variable"
                            }
                            _ => super::py_name(name),
                        };
                        self.w.line(&format!(
                            "pv::del_checked(&mut {}, {py:?}, {line})?;",
                            rust_ident(name)
                        ));
                    } else {
                        // Assigned on every path, and never read again
                        // before a new assignment: only the value goes.
                        self.w.line(&format!("{} = Value::None;", rust_ident(name)));
                    }
                }
            },
            Target::ModuleAttr { .. } => unreachable!("`del` of a module attribute is rejected"),
            Target::Attr { object, name } => {
                let o = self.d_value(object);
                if super::module_hooks() {
                    self.w.line(&format!(
                        "{{ let pyx_o = {o}; pyx_delattr(cx, &pyx_o, {name:?}, {line})?; }}"
                    ));
                    return;
                }
                self.w
                    .line(&format!("pv::delattr(&{o}, {name:?}, {line})?;"));
            }
            Target::Item { seq, index } => {
                let s = self.d_value(seq);
                let i = self.d_value(index);
                if self.has_classes {
                    self.w.line(&format!(
                        "{{ let pyx_s = {s}; let pyx_i = {i}; pyxidize_rt::instances::delitem(&pyx_s, &pyx_i, &mut pyx_ops(cx, {line}), {line})?; }}"
                    ));
                    return;
                }
                self.w.line(&format!("pv::delitem(&{s}, &{i}, {line})?;"));
            }
            Target::Slice { seq, lower, upper } => {
                let s = self.d_value(seq);
                let lo = self.d_bound(lower.as_ref());
                let hi = self.d_bound(upper.as_ref());
                if self.has_classes {
                    let lo = self.d_bound_owned(lower.as_ref());
                    let hi = self.d_bound_owned(upper.as_ref());
                    self.w.line(&format!(
                        "{{ let pyx_s = {s}; let pyx_lo = {lo}; let pyx_hi = {hi}; pyxidize_rt::instances::delslice(&pyx_s, pyx_lo.as_ref(), pyx_hi.as_ref(), &mut pyx_ops(cx, {line}), {line})?; }}"
                    ));
                    return;
                }
                self.w
                    .line(&format!("pv::delslice(&{s}, {lo}, {hi}, {line})?;"));
            }
            Target::Tuple { items } | Target::List { items } => {
                for t in items {
                    self.d_del(t, line);
                }
            }
        }
    }

    /// A built-in that looks at an instance's operator methods (D47), in a
    /// program with classes.
    fn instance_builtin(&mut self, b: Builtin, vals: &[String], line: u32) -> Option<String> {
        let h = format!("&mut pyx_ops(cx, {line})");
        let mut lets = String::new();
        let mut names = Vec::new();
        for v in vals {
            let t = self.tmp("ib");
            lets.push_str(&format!("let {t} = {v}; "));
            names.push(t);
        }
        let n = |i: usize| names[i].clone();
        let call = match b {
            Builtin::Len => format!("pyxidize_rt::instances::len(&{}, {h}, {line})?", n(0)),
            Builtin::Abs
            | Builtin::Int
            | Builtin::Long
            | Builtin::Float
            | Builtin::Hex
            | Builtin::Oct => {
                format!(
                    "pyxidize_rt::instances::unop({:?}, &{}, {h}, {line})?",
                    b.name(),
                    n(0)
                )
            }
            Builtin::Divmod | Builtin::Pow => format!(
                "pyxidize_rt::instances::binop({:?}, &{}, &{}, {h}, {line})?",
                b.name(),
                n(0),
                n(1)
            ),
            Builtin::Cmp => format!(
                "pyxidize_rt::instances::cmp(&{}, &{}, {h}, {line})?",
                n(0),
                n(1)
            ),
            Builtin::Hash => format!("pyxidize_rt::instances::hash(&{}, {h}, {line})?", n(0)),
            Builtin::Min | Builtin::Max => {
                let arg = if names.len() == 1 {
                    n(0)
                } else {
                    format!("Value::tuple(vec![{}])", names.join(", "))
                };
                let sign = if b == Builtin::Min { -1 } else { 1 };
                format!("pyxidize_rt::instances::min_max(&{arg}, {sign}, {h}, {line})?")
            }
            _ => return None,
        };
        Some(format!("{{ {lets}{call} }}"))
    }

    /// A slice bound as an owned `Option<Value>`.
    fn d_bound_owned(&mut self, b: Option<&tir::Expr>) -> String {
        match b {
            Some(e) => format!("Some({})", self.d_value(e)),
            None => "None::<Value>".to_string(),
        }
    }

    /// The truth of the value in the variable `t`.
    fn truth_of(&self, t: &str, line: u32) -> String {
        if self.has_classes {
            format!("pyxidize_rt::instances::truth(&{t}, &mut pyx_ops(cx, {line}), {line})?")
        } else {
            format!("{t}.truth()")
        }
    }

    fn d_bound(&mut self, b: Option<&tir::Expr>) -> String {
        match b {
            Some(e) => format!("Some(&{})", self.d_value(e)),
            None => "None".to_string(),
        }
    }

    /// `reload(m)` (0.12.0): [1.0.1] import.c reload_module runs a module's
    /// code again in its namespace; a built-in module stays as it is. It
    /// gives None.
    fn emit_reload(&mut self) {
        let bodies: Vec<(String, usize)> = self
            .module
            .functions
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.name.strip_suffix(".__body__").map(|m| (m.to_string(), i)))
            .collect();
        self.w.open("fn pyx_reload(cx: &mut Ctx, args: Vec<Value>, line: u32) -> PyResult<Value> {");
        self.w.line("let _ = &cx;");
        self.w.open("match args.as_slice() {");
        for (m, i) in &bodies {
            self.w.line(&format!(
                "[Value::Module(m)] if &**m == {m:?} => {{ pyx_call_func(cx, {i}, Vec::new(), line)?; Ok(Value::None) }}"
            ));
        }
        // [1.0.1] reload() gives None, as the oracle shows.
        self.w.line("[Value::Module(_)] => Ok(Value::None),");
        self.w.line("[_] => Err(pyxidize_rt::PyErr::new(pyxidize_rt::ErrorKind::TypeError, \"reload() argument must be module\", line)),");
        self.w.line("_ => Err(pv::bad_format(\"O\", line)),");
        self.w.close("}");
        self.w.close("}");
        self.w.blank();
    }

    /// The program's own modules as objects (0.12.0): reading, setting and
    /// deleting their attributes by name, and listing them, as 1.0.1's
    /// moduleobject.c does with the module's dictionary.
    /// What the interpreter asks of the program (0.14.0, D55).
    fn emit_exec_host(&mut self) {
        let own: Vec<(String, String)> = self
            .module
            .functions
            .iter()
            .filter_map(|f| {
                f.name
                    .strip_suffix(".__import__")
                    .map(|m| (m.to_string(), super::fn_ident(f)))
            })
            .collect();
        self.w.line("/// Runs what the interpreter asks for (exec, execfile, eval).");
        self.w.open("fn pyx_host(cx: &mut Ctx, h: pyxidize_rt::interp::HostCall<'_>, line: u32) -> PyResult<Option<Value>> {");
        self.w.line("use pyxidize_rt::interp::HostCall as H;");
        self.w.open("Ok(match h {");
        self.w.line("H::Call(f, a) => Some(pyx_call_value(cx, f, a, line)?),");
        self.w.line("H::Method(r, n, a) => Some(pyx_call_method(cx, r, n, a, line)?),");
        self.w.line("H::GetAttr(o, n) => Some(pyx_getattr(cx, o, n, line)?),");
        self.w.line("H::SetAttr(o, n, v) => { pyx_setattr(cx, o, n, v, line)?; None }");
        self.w.line("H::DelAttr(o, n) => { pyx_delattr(cx, o, n, line)?; None }");
        self.w.line("H::Dir(o) => Some(pyx_dir(cx, o, line)?),");
        self.w.line("H::Repr(v) => Some(Value::from(pyx_repr(cx, v, line)?)),");
        self.w.line(
            "H::PrintItem(v) => { if let Value::Str(s) = v { cx.out.item_str(s); } else if pv::has_xrange(v) { cx.out.item_value(v); } else { let r = pyx_repr(cx, v, line)?; cx.out.item_repr_text(&r); } None }",
        );
        self.w.line("H::PrintNewline => { cx.out.newline(); None }");
        self.w.line(
            "H::PrintExpr(v) => { if pv::has_xrange(v) { cx.out.expr_value(v); } else { let r = pyx_repr(cx, v, line)?; cx.out.expr_repr_text(&r); } None }",
        );
        self.w.line("H::ModGet(m, n) => pyx_mod_get(cx, m, n),");
        self.w.line(
            "H::ModSet(m, n, v) => { pyx_setattr(cx, &Value::Module(std::rc::Rc::from(m)), n, v, line)?; None }",
        );
        self.w.line(
            "H::ModDel(m, n) => { if pyx_mod_get(cx, m, n).is_some() { pyx_delattr(cx, &Value::Module(std::rc::Rc::from(m)), n, line)?; Some(Value::None) } else { None } }",
        );
        self.w.open("H::Import(n) => match n {");
        for (m, f) in &own {
            self.w.line(&format!(
                "{m:?} => {{ {f}(cx).map_err(|pyx_e| pyx_e.called_from(line))?; Some(Value::Module(std::rc::Rc::from(n))) }}"
            ));
        }
        let builtins: Vec<String> = crate::semantics::modules::MODULES
            .iter()
            .map(|m| format!("{m:?}"))
            .collect();
        self.w.line(&format!(
            "\"__main__\" | {} => Some(Value::Module(std::rc::Rc::from(n))),",
            builtins.join(" | ")
        ));
        self.w.line("_ => None,");
        self.w.close("},");
        self.w.close("})");
        self.w.close("}");
        self.w.blank();
    }

    fn emit_module_hooks(&mut self) {
        let mods = super::own_modules(self.module);
        // Each module's variables (shared globals) and plain functions.
        let mut vars: Vec<(String, String, String)> = Vec::new();
        for g in &self.module.globals {
            if g.name.contains(':') {
                continue;
            }
            if let Some((m, a)) = g.name.split_once('.')
                && mods.iter().any(|x| x == m)
                && a != "__loaded__"
                && !a.contains('.')
            {
                vars.push((m.to_string(), a.to_string(), rust_ident(&g.name)));
            } else if !g.name.contains('.') && self.module.main_imported {
                vars.push(("__main__".to_string(), g.name.clone(), rust_ident(&g.name)));
            }
        }
        let mut funcs: Vec<(String, String, usize)> = Vec::new();
        for (i, f) in self.module.functions.iter().enumerate() {
            if f.qual_name != f.name {
                continue;
            }
            if let Some((m, a)) = f.name.split_once('.')
                && mods.iter().any(|x| x == m)
                && a != "__body__"
                && a != "__import__"
                && !a.contains('.')
            {
                funcs.push((m.to_string(), a.to_string(), i));
            } else if !f.name.contains('.') && self.module.main_imported {
                funcs.push(("__main__".to_string(), f.name.clone(), i));
            }
        }
        let list: Vec<String> = mods.iter().map(|m| format!("{m:?}")).collect();
        self.w.line("/// Whether a module is one of the program's own.");
        self.w.open("fn pyx_is_own(m: &str) -> bool {");
        self.w.line(&format!("matches!(m, {})", list.join(" | ")));
        self.w.close("}");
        self.w.blank();
        self.w.line("/// An attribute of one of the program's own modules.");
        self.w.open("fn pyx_mod_get(cx: &mut Ctx, m: &str, name: &str) -> Option<Value> {");
        self.w.line("let _ = &cx;");
        self.w.open("match (m, name) {");
        for (m, a, id) in &vars {
            self.w.line(&format!("({m:?}, {a:?}) => cx.g.{id}.clone(),"));
        }
        for (m, a, i) in &funcs {
            self.w.line(&format!(
                "({m:?}, {a:?}) => Some(pyxidize_rt::modules::extra_get(m, name).unwrap_or_else(|| Value::Func(pv::FuncObj::new({i}, {a:?})))),"
            ));
        }
        self.w.line("(_, \"__name__\") => Some(Value::str(m)),");
        self.w.line("(_, \"__dict__\") => Some(pyx_mod_dict(cx, m)),");
        self.w.line("_ => pyxidize_rt::modules::extra_get(m, name),");
        self.w.close("}");
        self.w.close("}");
        self.w.blank();
        self.w.line("/// The bound names of one of the program's own modules, sorted.");
        self.w.open("fn pyx_mod_names(cx: &mut Ctx, m: &str) -> Vec<String> {");
        self.w.line("let _ = &cx;");
        self.w.line("let mut names = vec![String::from(\"__name__\")];");
        for (m, a, id) in &vars {
            self.w.line(&format!(
                "if m == {m:?} && cx.g.{id}.is_some() {{ names.push(String::from({a:?})); }}"
            ));
        }
        for (m, a, _) in &funcs {
            self.w.line(&format!("if m == {m:?} {{ names.push(String::from({a:?})); }}"));
        }
        self.w.open("for n in pyxidize_rt::modules::extra_names(m) {");
        self.w.line("if !names.contains(&n) { names.push(n); }");
        self.w.close("}");
        self.w.line("names.sort();");
        self.w.line("names");
        self.w.close("}");
        self.w.blank();
        self.w.line("/// `module.__dict__`: a new dictionary of its bound names.");
        self.w.open("fn pyx_mod_dict(cx: &mut Ctx, m: &str) -> Value {");
        self.w.line("let d = pv::Dict::new();");
        self.w.open("for n in pyx_mod_names(cx, m) {");
        self.w.line("if n == \"__dict__\" { continue; }");
        self.w.line("if let Some(v) = pyx_mod_get(cx, m, &n) { let _ = d.set(Value::from(n), v, 0); }");
        self.w.close("}");
        self.w.line("Value::Dict(d)");
        self.w.close("}");
        self.w.blank();
        self.w.line("/// `o.name`, for any value.");
        self.w.open("fn pyx_getattr(cx: &mut Ctx, o: &Value, name: &str, line: u32) -> PyResult<Value> {");
        self.w.open("if let Value::Module(m) = o && pyx_is_own(m) {");
        // [1.0.1] moduleobject.c module_getattr: an access object is read
        // as the running code's module (0.13.0).
        self.w.line("return pyx_mod_get(cx, m, name).ok_or_else(|| pyxidize_rt::PyErr::new(pyxidize_rt::ErrorKind::AttributeError, name, line)).and_then(|v| pyxidize_rt::access::unwrap(v, pyxidize_rt::access::Caller::Module, line));");
        self.w.close("}");
        self.w.line("pv::getattr(o, name, line)");
        self.w.close("}");
        self.w.blank();
        self.w.line("/// `o.name = v`, for any value.");
        self.w.open("fn pyx_setattr(cx: &mut Ctx, o: &Value, name: &str, v: Value, line: u32) -> PyResult<()> {");
        self.w.open("if let Value::Module(m) = o && pyx_is_own(m) {");
        self.w.open("match (&**m, name) {");
        for (m, a, id) in &vars {
            if self.module.uses_access {
                self.w.line(&format!(
                    "({m:?}, {a:?}) => match &cx.g.{id} {{ Some(Value::Access(pyx_a)) => return pyxidize_rt::access::set(pyx_a, pyxidize_rt::access::Caller::Module, Some(v), line), _ => cx.g.{id} = Some(v) }},"
                ));
            } else {
                self.w.line(&format!("({m:?}, {a:?}) => cx.g.{id} = Some(v),"));
            }
        }
        self.w.line("(_, \"__dict__\") => return Err(pyxidize_rt::PyErr::new(pyxidize_rt::ErrorKind::TypeError, \"read-only special attribute\", line)),");
        self.w.line("_ => pyxidize_rt::modules::extra_set(m, name, v),");
        self.w.close("}");
        self.w.line("return Ok(());");
        self.w.close("}");
        self.w.line("pv::setattr(o, name, v, line)");
        self.w.close("}");
        self.w.blank();
        self.w.line("/// `del o.name`, for any value.");
        self.w.open("fn pyx_delattr(cx: &mut Ctx, o: &Value, name: &str, line: u32) -> PyResult<()> {");
        self.w.open("if let Value::Module(m) = o && pyx_is_own(m) {");
        self.w.line("let missing = || pyxidize_rt::PyErr::new(pyxidize_rt::ErrorKind::AttributeError, \"delete non-existing module attribute\", line);");
        self.w.open("match (&**m, name) {");
        for (m, a, id) in &vars {
            if self.module.uses_access {
                self.w.line(&format!(
                    "({m:?}, {a:?}) => {{ if let Some(Value::Access(pyx_a)) = &cx.g.{id} {{ return pyxidize_rt::access::set(pyx_a, pyxidize_rt::access::Caller::Module, None, line); }} if cx.g.{id}.take().is_none() {{ return Err(missing()); }} }}"
                ));
            } else {
                self.w.line(&format!(
                    "({m:?}, {a:?}) => {{ if cx.g.{id}.take().is_none() {{ return Err(missing()); }} }}"
                ));
            }
        }
        self.w.line("_ => { if !pyxidize_rt::modules::extra_del(m, name) { return Err(missing()); } }");
        self.w.close("}");
        self.w.line("return Ok(());");
        self.w.close("}");
        self.w.line("pv::delattr(o, name, line)");
        self.w.close("}");
        self.w.blank();
        self.w.line("/// `dir(o)`, for any value.");
        self.w.open("fn pyx_dir(cx: &mut Ctx, o: &Value, line: u32) -> PyResult<Value> {");
        self.w.open("if let Value::Module(m) = o && pyx_is_own(m) {");
        self.w.line("return Ok(Value::list(pyx_mod_names(cx, m).into_iter().map(Value::from).collect()));");
        self.w.close("}");
        self.w.line("pv::dir(o, line)");
        self.w.close("}");
        self.w.blank();
        self.w.line("/// getattr, hasattr and setattr, for any value.");
        self.w.open("fn pyx_builtin_attr(cx: &mut Ctx, which: &str, args: &[Value], line: u32) -> PyResult<Value> {");
        self.w.open("if let (Some(o @ Value::Module(m)), Some(Value::Str(n))) = (args.first(), args.get(1)) && pyx_is_own(m) {");
        self.w.open("match (which, args.len()) {");
        self.w.line("(\"getattr\", 2) => return pyx_getattr(cx, o, n, line),");
        self.w.line("(\"hasattr\", 2) => return Ok(Value::from(pyx_getattr(cx, o, n, line).is_ok())),");
        self.w.line("(\"setattr\", 3) => { pyx_setattr(cx, o, n, args[2].clone(), line)?; return Ok(Value::None); }");
        self.w.line("_ => {}");
        self.w.close("}");
        self.w.close("}");
        self.w.open("match which {");
        self.w.line("\"getattr\" => pv::builtin_getattr(args, line),");
        self.w.line("\"hasattr\" => pv::builtin_hasattr(args, line),");
        self.w.line("_ => pv::builtin_setattr(args, line),");
        self.w.close("}");
        self.w.close("}");
        self.w.blank();
    }

    /// Evaluates into a temporary when the expression uses the context, so
    /// that the statement that follows can borrow `cx` mutably.
    fn d_hoisted(&mut self, e: &tir::Expr) -> String {
        let v = self.d_value(e);
        if uses_cx(e) {
            let t = self.tmp("v");
            self.w.line(&format!("let {t} = {v};"));
            t
        } else {
            v
        }
    }

    /// An owned `Value`.
    pub(super) fn d_value(&mut self, e: &tir::Expr) -> String {
        let line = e.span.line;
        match &e.kind {
            ExprKind::Int { value } => format!("Value::Int({value})"),
            ExprKind::Float { text } => {
                let x: f64 = text.parse().expect("the lexer checked the literal");
                format!("Value::Float({x:?})")
            }
            ExprKind::Long { text } => format!("pv::long_lit({text:?})"),
            ExprKind::Str { value } => format!("Value::str({value:?})"),
            ExprKind::NoneValue => "Value::None".to_string(),
            ExprKind::ModuleValue { name } => format!("Value::Module(std::rc::Rc::from({name:?}))"),
            // `dir()` at the top level of one of the program's modules: the
            // module's names (0.14.0).
            ExprKind::DirScope { .. }
                if self.in_function && self.module_scope && super::module_hooks() =>
            {
                format!(
                    "Value::list(pyx_mod_names(cx, {:?}).into_iter().map(Value::from).collect())",
                    self.fn_module
                )
            }
            ExprKind::DirScope { fixed } if self.exec_locals => {
                let mut items: Vec<String> =
                    fixed.iter().map(|n| format!("({n:?}, true)")).collect();
                for (n, place, option) in &self.scope_vars {
                    if !fixed.contains(n) && !n.contains(':') {
                        let test = if *option { format!("{place}.is_some()") } else { "true".to_string() };
                        items.push(format!("({n:?}, {test})"));
                    }
                }
                format!(
                    "{{ let pyx_ks: Vec<String> = pyx_xl.items_vec().into_iter().filter_map(|(k, _)| match k {{ Value::Str(s) => Some(s.to_string()), _ => None }}).collect(); let mut pyx_items: Vec<(&str, bool)> = vec![{}]; for k in &pyx_ks {{ pyx_items.push((k.as_str(), true)); }} pv::dir_scope(&pyx_items) }}",
                    items.join(", ")
                )
            }
            ExprKind::DirScope { fixed } => {
                let mut items: Vec<String> =
                    fixed.iter().map(|n| format!("({n:?}, true)")).collect();
                for (n, place, option) in &self.scope_vars {
                    if !fixed.contains(n) && !n.contains(':') {
                        let test = if *option {
                            format!("{place}.is_some()")
                        } else {
                            "true".to_string()
                        };
                        items.push(format!("({n:?}, {test})"));
                    }
                }
                format!("pv::dir_scope(&[{}])", items.join(", "))
            }
            ExprKind::Eval {
                input,
                args,
                names,
                modules,
            } => {
                let mut lets = String::new();
                let mut vals = Vec::new();
                for a in args {
                    let v = self.d_value(a);
                    let t = self.tmp("e");
                    lets.push_str(&format!("let {t} = {v}; "));
                    vals.push(t);
                }
                let mut vars = Vec::new();
                for (n, place, option) in self.scope_vars.iter().chain(self.global_vars.iter()) {
                    if *option && self.module.uses_access {
                        // eval reads names as the module (LOAD_NAME).
                        vars.push(format!("({n:?}, pyxidize_rt::access::for_eval(&{place}))"));
                    } else if *option {
                        vars.push(format!("({n:?}, {place}.clone())"));
                    } else {
                        vars.push(format!("({n:?}, Some({place}.clone()))"));
                    }
                }
                for (n, e) in names {
                    let v = self.d_value(e);
                    vars.push(format!("({n:?}, Some({v}))"));
                }
                let mods: Vec<String> = modules.iter().map(|m| format!("{m:?}")).collect();
                lets.push_str(&format!(
                    "let pyx_vars: Vec<(&str, Option<Value>)> = vec![{}]; let pyx_scope = pyxidize_rt::eval::Scope {{ vars: &pyx_vars, modules: &[{}], script: SOURCE_FILE }}; ",
                    vars.join(", "),
                    mods.join(", ")
                ));
                let host = format!(
                    "&mut |h: pyxidize_rt::eval::HostCall<'_>| match h {{ pyxidize_rt::eval::HostCall::Call(f, a) => pyx_call_value(cx, f, a, {line}), pyxidize_rt::eval::HostCall::Method(r, n, a) => pyx_call_method(cx, r, n, a, {line}), pyxidize_rt::eval::HostCall::Repr(v) => pyx_repr(cx, v, {line}).map(Value::from) }}"
                );
                let call = if *input {
                    let prompt = match vals.first() {
                        Some(p) => format!("Some(&{p})"),
                        None => "None".to_string(),
                    };
                    format!("pyxidize_rt::eval::input({prompt}, &pyx_scope, {host}, {line})?")
                } else {
                    let arg = if vals.len() == 1 {
                        vals[0].clone()
                    } else {
                        format!("Value::tuple(vec![{}])", vals.join(", "))
                    };
                    format!("pyxidize_rt::eval::eval_in(&{arg}, &pyx_scope, {host}, {line})?")
                };
                format!("{{ {lets}{call} }}")
            }
            ExprKind::Var {
                var: VarRef::Local { name } | VarRef::ModuleLocal { name },
            } if self.num_vars.contains_key(name) => {
                num_value(self.num_vars[name], &rust_ident(name))
            }
            ExprKind::Binary { .. } | ExprKind::Unary { .. }
                if num_of(e, &self.num_vars).is_some() =>
            {
                let num = num_of(e, &self.num_vars).expect("checked");
                let v = self.d_num(e).expect("a number expression");
                num_value(num, &v)
            }
            ExprKind::Var { var } if self.module.uses_access => {
                let name = var.name();
                let py = match var {
                    VarRef::Local { .. } if !name.contains(':') => "undefined local variable",
                    _ => super::py_name(name),
                };
                format!(
                    "pyxidize_rt::access::load(&{}, {py:?}, {}, {line})?",
                    Self::slot(var),
                    Self::load_caller(var)
                )
            }
            ExprKind::Var { var } => match var {
                VarRef::Local { name } | VarRef::ModuleLocal { name } => {
                    if self.is_checked(var) {
                        // [1.0.1] ceval.c LOAD_FAST: a function's unbound
                        // local is "undefined local variable"; elsewhere
                        // the message is the name.
                        let py = match var {
                            VarRef::Local { .. } if !name.contains(':') => {
                                "undefined local variable"
                            }
                            _ => super::py_name(name),
                        };
                        format!("pv::local(&{}, {py:?}, {line})?", rust_ident(name))
                    } else {
                        format!("{}.clone()", rust_ident(name))
                    }
                }
                VarRef::Shared { name } => format!(
                    "pyxidize_rt::global(&cx.g.{}, {:?}, {line})?",
                    rust_ident(name),
                    super::py_name(name)
                ),
            },
            ExprKind::Unary { op, operand } => {
                let v = self.d_value(operand);
                let f = match op {
                    UnaryOp::Neg => "neg",
                    UnaryOp::Pos => "pos",
                    UnaryOp::Invert => "invert",
                };
                if self.has_classes {
                    return format!(
                        "{{ let pyx_u = {v}; pyxidize_rt::instances::unop({f:?}, &pyx_u, &mut pyx_ops(cx, {line}), {line})? }}"
                    );
                }
                format!("pv::{f}(&{v}, {line})?")
            }
            ExprKind::Binary { op, left, right } if self.has_classes => {
                let f = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    BinOp::Mul => "mul",
                    BinOp::Div => "div",
                    BinOp::Mod => "rem",
                    _ => op.symbol(),
                };
                let l = self.d_value(left);
                let r = self.d_value(right);
                format!(
                    "{{ let pyx_l = {l}; let pyx_r = {r}; pyxidize_rt::instances::binop({f:?}, &pyx_l, &pyx_r, &mut pyx_ops(cx, {line}), {line})? }}"
                )
            }
            ExprKind::Binary { op, left, right } => {
                let f = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    BinOp::Mul => "mul",
                    BinOp::Div => "div",
                    BinOp::Mod => "rem",
                    _ => {
                        let l = self.d_value(left);
                        let r = self.d_value(right);
                        return format!("pv::bitop({:?}, &{l}, &{r}, {line})?", op.symbol());
                    }
                };
                let l = self.d_value(left);
                let r = self.d_value(right);
                format!("pv::{f}(&{l}, &{r}, {line})?")
            }
            ExprKind::Compare { .. } => {
                let c = self.d_cond(e);
                format!("Value::from({c})")
            }
            ExprKind::Not { operand } => {
                let c = self.d_cond(operand);
                format!("Value::from(!{})", paren(&c))
            }
            ExprKind::BoolOp { op, left, right } => {
                let t = self.tmp("b");
                let l = self.d_value(left);
                let r = self.d_value(right);
                match op {
                    BoolOp::And => {
                        let test = self.truth_of(&t, line);
                        format!("{{ let {t} = {l}; if {test} {{ {r} }} else {{ {t} }} }}")
                    }
                    BoolOp::Or => {
                        let test = self.truth_of(&t, line);
                        format!("{{ let {t} = {l}; if {test} {{ {t} }} else {{ {r} }} }}")
                    }
                }
            }
            ExprKind::CallFunction { name, args } => {
                let mut call_args: Vec<String> = args.iter().map(|a| self.d_value(a)).collect();
                // `def f(a, *rest)`: the extra arguments become a tuple.
                if let Some(f) = self
                    .module
                    .functions
                    .iter()
                    .find(|f| &f.qual_name == name && f.varargs)
                {
                    let fixed = f.params.len() - 1;
                    let rest = call_args.split_off(fixed.min(call_args.len()));
                    call_args.push(format!("Value::tuple(vec![{}])", rest.join(", ")));
                }
                if args.iter().any(uses_cx) {
                    let mut lets = String::new();
                    let mut names = Vec::new();
                    for v in call_args {
                        let t = self.tmp("a");
                        lets.push_str(&format!("let {t} = {v}; "));
                        names.push(t);
                    }
                    format!(
                        "{{ {lets}{}(cx, {}).map_err(|pyx_e| pyx_e.called_from({line}))? }}",
                        rust_ident(name),
                        names.join(", ")
                    )
                } else {
                    let mut all = vec!["cx".to_string()];
                    all.extend(call_args);
                    format!(
                        "{}({}).map_err(|pyx_e| pyx_e.called_from({line}))?",
                        rust_ident(name),
                        all.join(", ")
                    )
                }
            }
            ExprKind::CallBinding {
                name,
                rust_path,
                args,
            } => {
                let binding = self.module.bindings.iter().find(|b| &b.name == name);
                let params: Vec<ValueType> = binding.map(|b| b.params.clone()).unwrap_or_default();
                let mut lets = String::new();
                let mut vals = Vec::new();
                for (a, ty) in args.iter().zip(params.iter()) {
                    let v = self.d_value(a);
                    let t = self.tmp("a");
                    match ty {
                        ValueType::Str => {
                            lets.push_str(&format!("let {t} = pv::to_text(&{v}, {line})?; "));
                            vals.push(format!("&{t}"));
                        }
                        _ => {
                            lets.push_str(&format!("let {t} = pv::to_int(&{v}, {line})?; "));
                            vals.push(t);
                        }
                    }
                }
                let call = format!("{rust_path}({})", vals.join(", "));
                let returns = binding
                    .map(|b| b.returns.clone())
                    .unwrap_or(ValueType::None);
                let result = match returns {
                    ValueType::None => format!("{{ {call}; Value::None }}"),
                    ValueType::Str => format!("Value::from(String::from({call}))"),
                    _ => format!("Value::Int({call})"),
                };
                format!("{{ {lets}{result} }}")
            }
            ExprKind::CallBuiltin { builtin, args } => {
                let vals: Vec<String> = args.iter().map(|a| self.d_value(a)).collect();
                if self.has_classes
                    && let Some(call) = self.instance_builtin(*builtin, &vals, line)
                {
                    return call;
                }
                match builtin {
                    Builtin::Len => format!("pv::len(&{}, {line})?", vals[0]),
                    Builtin::Abs => format!("pv::abs(&{}, {line})?", vals[0]),
                    Builtin::Str if self.has_classes => format!(
                        "{{ let v = {}; match &v {{ Value::Str(_) => v.clone(), _ => Value::from(pyx_repr(cx, &v, {line})?) }} }}",
                        vals[0]
                    ),
                    Builtin::Str => format!("pv::str_value(&{})", vals[0]),
                    Builtin::Ord => format!("pv::ord(&{}, {line})?", vals[0]),
                    Builtin::Chr => format!("pv::chr(&{}, {line})?", vals[0]),
                    Builtin::Range => format!("pv::range(&[{}], {line})?", vals.join(", ")),
                    Builtin::Float => format!("pv::float(&{}, {line})?", vals[0]),
                    Builtin::Int => format!("pv::int(&{}, {line})?", vals[0]),
                    Builtin::Long => format!("pv::long(&{}, {line})?", vals[0]),
                    Builtin::Divmod => format!("pv::divmod(&{}, &{}, {line})?", vals[0], vals[1]),
                    Builtin::Pow => format!("pv::pow(&{}, &{}, {line})?", vals[0], vals[1]),
                    Builtin::Round => format!("pv::round(&[{}], {line})?", vals.join(", ")),
                    Builtin::Hex => format!("pv::hex_oct(&{}, 16, {line})?", vals[0]),
                    Builtin::Oct => format!("pv::hex_oct(&{}, 8, {line})?", vals[0]),
                    Builtin::Open => {
                        format!("pyxidize_rt::os::open(&{}, &{}, {line})?", vals[0], vals[1])
                    }
                    Builtin::Getattr => {
                        if super::module_hooks() {
                            return format!("{{ let pyx_a = [{}]; pyx_builtin_attr(cx, \"getattr\", &pyx_a, {line})? }}", vals.join(", "));
                        }
                        format!("pv::builtin_getattr(&[{}], {line})?", vals.join(", "))
                    }
                    Builtin::Hasattr => {
                        if super::module_hooks() {
                            return format!("{{ let pyx_a = [{}]; pyx_builtin_attr(cx, \"hasattr\", &pyx_a, {line})? }}", vals.join(", "));
                        }
                        format!("pv::builtin_hasattr(&[{}], {line})?", vals.join(", "))
                    }
                    Builtin::Setattr => {
                        if super::module_hooks() {
                            return format!("{{ let pyx_a = [{}]; pyx_builtin_attr(cx, \"setattr\", &pyx_a, {line})? }}", vals.join(", "));
                        }
                        format!("pv::builtin_setattr(&[{}], {line})?", vals.join(", "))
                    }
                    Builtin::Dir => {
                        if super::module_hooks() {
                            return format!("{{ let pyx_o = {}; pyx_dir(cx, &pyx_o, {line})? }}", vals[0]);
                        }
                        format!("pv::dir(&{}, {line})?", vals[0])
                    }
                    Builtin::Eval | Builtin::Input | Builtin::Repr => {
                        unreachable!("eval(), input() and repr() have their own expressions")
                    }
                    Builtin::Type => format!("pv::type_of(&{})", vals[0]),
                    Builtin::Cmp => format!("pv::cmp(&{}, &{})", vals[0], vals[1]),
                    Builtin::Min | Builtin::Max => {
                        let arg = if vals.len() == 1 {
                            vals[0].clone()
                        } else {
                            format!("Value::tuple(vec![{}])", vals.join(", "))
                        };
                        let sign = if *builtin == Builtin::Min { -1 } else { 1 };
                        format!("pv::min_max(&{arg}, {sign}, {line})?")
                    }
                    Builtin::Xrange => format!("pv::xrange(&[{}], {line})?", vals.join(", ")),
                    Builtin::Hash => format!("pv::hash(&{}, {line})?", vals[0]),
                    Builtin::Id => format!("pv::id(&{}, {line})?", vals[0]),
                    Builtin::Coerce => {
                        format!("pv::coerce_pair(&{}, &{}, {line})?", vals[0], vals[1])
                    }
                    Builtin::RawInput => match vals.first() {
                        Some(p) => format!("pyxidize_rt::os::raw_input(Some(&{p}), {line})?"),
                        None => format!("pyxidize_rt::os::raw_input(None, {line})?"),
                    },
                    Builtin::Map | Builtin::Filter | Builtin::Reduce | Builtin::Apply => {
                        // The arguments first, then the call, which lends
                        // `cx` to each call of the function value.
                        let mut lets = String::new();
                        let mut names = Vec::new();
                        for v in vals {
                            let t = self.tmp("a");
                            lets.push_str(&format!("let {t} = {v}; "));
                            names.push(t);
                        }
                        let call = format!(
                            "&mut |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, {line})"
                        );
                        let body = match builtin {
                            Builtin::Map => format!(
                                "pyxidize_rt::func::map(&[{}], {call}, {line})?",
                                names.join(", ")
                            ),
                            Builtin::Reduce => format!(
                                "pyxidize_rt::func::reduce(&[{}], {call}, {line})?",
                                names.join(", ")
                            ),
                            Builtin::Filter => format!(
                                "pyxidize_rt::func::filter(&{}, &{}, {call}, {line})?",
                                names[0], names[1]
                            ),
                            _ => format!(
                                "pyxidize_rt::func::apply(&{}, &{}, {call}, {line})?",
                                names[0], names[1]
                            ),
                        };
                        format!("{{ {lets}{body} }}")
                    }
                }
            }
            ExprKind::List { items } => {
                let vals: Vec<String> = items.iter().map(|i| self.d_value(i)).collect();
                format!("Value::list(vec![{}])", vals.join(", "))
            }
            ExprKind::Tuple { items } => {
                let vals: Vec<String> = items.iter().map(|i| self.d_value(i)).collect();
                format!("Value::tuple(vec![{}])", vals.join(", "))
            }
            ExprKind::Dict { pairs } => {
                let vals: Vec<String> = pairs
                    .iter()
                    .map(|(k, v)| {
                        let k = self.d_value(k);
                        let v = self.d_value(v);
                        format!("({k}, {v})")
                    })
                    .collect();
                format!(
                    "Value::Dict(pv::Dict::from_pairs(vec![{}], {line})?)",
                    vals.join(", ")
                )
            }
            ExprKind::Index { seq, index } => {
                let s = self.d_value(seq);
                let i = self.d_value(index);
                if self.has_classes {
                    return format!(
                        "{{ let pyx_s = {s}; let pyx_i = {i}; pyxidize_rt::instances::getitem(&pyx_s, &pyx_i, &mut pyx_ops(cx, {line}), {line})? }}"
                    );
                }
                format!("pv::getitem(&{s}, &{i}, {line})?")
            }
            ExprKind::Slice { seq, lower, upper } => {
                let s = self.d_value(seq);
                let lo = self.d_bound(lower.as_deref());
                let hi = self.d_bound(upper.as_deref());
                if self.has_classes {
                    let lo = self.d_bound_owned(lower.as_deref());
                    let hi = self.d_bound_owned(upper.as_deref());
                    return format!(
                        "{{ let pyx_s = {s}; let pyx_lo = {lo}; let pyx_hi = {hi}; pyxidize_rt::instances::getslice(&pyx_s, pyx_lo.as_ref(), pyx_hi.as_ref(), &mut pyx_ops(cx, {line}), {line})? }}"
                    );
                }
                format!("pv::getslice(&{s}, {lo}, {hi}, {line})?")
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                // The object is evaluated before the arguments, as in 1.0.1.
                let r = self.d_value(receiver);
                let vals: Vec<String> = args.iter().map(|a| self.d_value(a)).collect();
                let name = method_name(*method);
                if uses_cx(receiver) || args.iter().any(uses_cx) {
                    let tr = self.tmp("r");
                    let ta = self.tmp("a");
                    format!(
                        "{{ let {tr} = {r}; let {ta} = [{}]; pv::call_method(&{tr}, {name:?}, &{ta}, {line})? }}",
                        vals.join(", ")
                    )
                } else {
                    format!(
                        "pv::call_method(&{r}, {name:?}, &[{}], {line})?",
                        vals.join(", ")
                    )
                }
            }
            ExprKind::Repr { value } => {
                let v = self.d_value(value);
                if self.has_classes {
                    format!("{{ let v = {v}; Value::from(pyx_repr(cx, &v, {line})?) }}")
                } else {
                    format!("pv::repr_value(&{v})")
                }
            }
            ExprKind::Attr { object, name } => {
                let o = self.d_value(object);
                if super::module_hooks() {
                    return format!("{{ let pyx_o = {o}; pyx_getattr(cx, &pyx_o, {name:?}, {line})? }}");
                }
                format!("pv::getattr(&{o}, {name:?}, {line})?")
            }
            ExprKind::ModuleAttr { name } => {
                format!("pyxidize_rt::modules::attr({name:?}, SOURCE_FILE)")
            }
            ExprKind::ModuleCall { name, args } => {
                let mut lets = String::new();
                let mut names = Vec::new();
                for a in args {
                    let v = self.d_value(a);
                    let t = self.tmp("a");
                    lets.push_str(&format!("let {t} = {v}; "));
                    names.push(t);
                }
                if name == "select.select" {
                    // `select` calls objects' `fileno` methods (0.15.0).
                    return format!(
                        "{{ {lets}pyxidize_rt::unixmods::select(&[{}], &mut |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, {line}), {line})? }}",
                        names.join(", ")
                    );
                }
                if super::is_walk(name) {
                    return format!(
                        "{{ {lets}pyxidize_rt::os::walk(&{}, &{}, &{}, &mut |f: &Value, a: Vec<Value>| pyx_call_value(cx, f, a, {line}), {line})? }}",
                        names[0], names[1], names[2]
                    );
                }
                format!(
                    "{{ {lets}pyxidize_rt::modules::call({name:?}, &[{}], {line})? }}",
                    names.join(", ")
                )
            }
            ExprKind::FuncRef { index, name } => {
                format!("Value::Func(pv::FuncObj::new({index}, {name:?}))")
            }
            ExprKind::BuiltinRef { name } => format!("Value::builtin({name:?})"),
            // With `exec` in the program, the name may be one that `exec`
            // gave the module (0.14.0).
            ExprKind::NameError { name } if self.module.uses_exec && self.exec_locals => format!(
                "match pyx_xl.get_str({name:?}).or_else(|| pyx_mod_get(cx, {:?}, {name:?})) {{ Some(pyx_n) => pyx_n, None => pv::name_error({name:?}, {})? }}",
                self.fn_module,
                e.span.line
            ),
            ExprKind::NameError { name } if self.module.uses_exec => format!(
                "match pyx_mod_get(cx, {:?}, {name:?}) {{ Some(pyx_n) => pyx_n, None => pv::name_error({name:?}, {})? }}",
                self.fn_module,
                e.span.line
            ),
            ExprKind::NameError { name } => {
                format!("pv::name_error({name:?}, {})?", e.span.line)
            }
            // [1.0.1] exec, execfile, eval and input in a program with exec
            // (0.14.0, D55): the interpreter runs the code in this scope's
            // namespaces. A module's code uses the module's variables; a
            // function's locals are copied in and back.
            ExprKind::Exec { mode, args } => {
                let line = e.span.line;
                let mode = match mode {
                    tir::ExecMode::Exec => "exec",
                    tir::ExecMode::File => "file",
                    tir::ExecMode::Eval => "eval",
                    tir::ExecMode::Input => "input",
                };
                let mut lets = String::new();
                let mut vals = Vec::new();
                for a in args {
                    let v = self.d_value(a);
                    let t = self.tmp("x");
                    lets.push_str(&format!("let {t} = {v}; "));
                    vals.push(t);
                }
                let globals = format!("pyxidize_rt::interp::Ns::module({:?})", self.fn_module);
                let in_function = self.in_function && !self.module_scope;
                let mut copy_in = String::new();
                let mut copy_out = String::new();
                let locals = if in_function {
                    copy_in.push_str("let pyx_ld = pv::Dict::new(); ");
                    let mut known = Vec::new();
                    if self.exec_locals {
                        copy_in.push_str(
                            "for (pyx_k, pyx_v) in pyx_xl.items_vec() { let _ = pyx_ld.set(pyx_k, pyx_v, 0); } ",
                        );
                    }
                    for (n, place, option) in &self.scope_vars {
                        let py = super::py_name(n);
                        if n.contains(':') {
                            continue;
                        }
                        known.push(format!("{py:?}"));
                        if *option {
                            copy_in.push_str(&format!(
                                "if let Some(pyx_v) = &{place} {{ pyx_ld.set_str({py:?}, pyx_v.clone()); }} "
                            ));
                            copy_out.push_str(&format!("{place} = pyx_ld.get_str({py:?}); "));
                        } else {
                            copy_in.push_str(&format!("pyx_ld.set_str({py:?}, {place}.clone()); "));
                            copy_out.push_str(&format!(
                                "if let Some(pyx_v) = pyx_ld.get_str({py:?}) {{ {place} = pyx_v; }} "
                            ));
                        }
                    }
                    if self.exec_locals {
                        // The names the code made that are not the
                        // function's own variables (0.14.0).
                        copy_out.push_str(&format!(
                            "pyx_xl = pv::Dict::new(); for (pyx_k, pyx_v) in pyx_ld.items_vec() {{ if !matches!(&pyx_k, Value::Str(s) if [{}].contains(&&**s)) {{ let _ = pyx_xl.set(pyx_k, pyx_v, 0); }} }} ",
                            known.join(", ")
                        ));
                    }
                    "pyxidize_rt::interp::Ns::Dict(pyx_ld.clone())".to_string()
                } else {
                    globals.clone()
                };
                format!(
                    "{{ {lets}{copy_in}let pyx_r = pyxidize_rt::interp::run({mode:?}, vec![{}], {globals}, {locals}, &mut |pyx_h| pyx_host(cx, pyx_h, {line}), {line}); {copy_out}pyx_r? }}",
                    vals.join(", ")
                )
            }
            ExprKind::CallValue { callee, args } => {
                let f = self.d_value(callee);
                let mut lets = format!("let pyx_f = {f}; ");
                let mut names = Vec::new();
                for a in args {
                    let v = self.d_value(a);
                    let t = self.tmp("a");
                    lets.push_str(&format!("let {t} = {v}; "));
                    names.push(t);
                }
                format!(
                    "{{ {lets}pyx_call_value(cx, &pyx_f, vec![{}], {line})? }}",
                    names.join(", ")
                )
            }
            ExprKind::CallMethod {
                receiver,
                name,
                args,
            } => {
                let r = self.d_value(receiver);
                let mut lets = format!("let pyx_r = {r}; ");
                let mut names = Vec::new();
                for a in args {
                    let v = self.d_value(a);
                    let t = self.tmp("a");
                    lets.push_str(&format!("let {t} = {v}; "));
                    names.push(t);
                }
                format!(
                    "{{ {lets}pyx_call_method(cx, &pyx_r, {name:?}, vec![{}], {line})? }}",
                    names.join(", ")
                )
            }
        }
    }

    /// A `bool` for a condition.
    fn d_cond(&mut self, e: &tir::Expr) -> String {
        match &e.kind {
            ExprKind::Compare { first, rest } => self.d_compare(first, rest),
            ExprKind::Not { operand } => {
                let c = self.d_cond(operand);
                format!("!{}", paren(&c))
            }
            ExprKind::BoolOp { op, left, right } => {
                let l = self.d_cond(left);
                let r = self.d_cond(right);
                let sym = match op {
                    BoolOp::And => "&&",
                    BoolOp::Or => "||",
                };
                format!("{} {sym} {}", paren(&l), paren(&r))
            }
            ExprKind::Int { value } => (*value != 0).to_string(),
            _ if self.has_classes => {
                let v = self.d_value(e);
                format!(
                    "{{ let pyx_t = {v}; pyxidize_rt::instances::truth(&pyx_t, &mut pyx_ops(cx, {}), {})? }}",
                    e.span.line, e.span.line
                )
            }
            _ => {
                let v = self.d_value(e);
                format!("{}.truth()", paren(&v))
            }
        }
    }

    fn d_compare(&mut self, first: &tir::Expr, rest: &[(CmpOp, tir::Expr)]) -> String {
        let line = first.span.line;
        if let [(op, right)] = rest {
            let sym = match op {
                CmpOp::Lt => Some("<"),
                CmpOp::Le => Some("<="),
                CmpOp::Eq => Some("=="),
                CmpOp::Ne => Some("!="),
                CmpOp::Gt => Some(">"),
                CmpOp::Ge => Some(">="),
                _ => None,
            };
            if let Some(sym) = sym
                && let (Some(a), Some(b)) =
                    (num_of(first, &self.num_vars), num_of(right, &self.num_vars))
            {
                let (l, r) = if a == Num::Int && b == Num::Int {
                    (self.d_int(first), self.d_int(right))
                } else {
                    (self.d_float(first), self.d_float(right))
                };
                let l = l.expect("a number expression");
                let r = r.expect("a number expression");
                return format!("({l} {sym} {r})");
            }
            let l = self.d_value(first);
            let r = self.d_value(right);
            if self.has_classes {
                return format!(
                    "{{ let pyx_a = {l}; let pyx_b = {r}; {} }}",
                    pair(*op, "&pyx_a", "&pyx_b", line, true)
                );
            }
            return pair(*op, &format!("&{l}"), &format!("&{r}"), line, false);
        }
        // A chain: each operand evaluated once, left to right, stopping at
        // the first false comparison.
        let first_t = self.tmp("c");
        let first_v = self.d_value(first);
        let mut out = format!("{{ let {first_t} = {first_v}; ");
        let mut closers = String::new();
        let mut prev = first_t;
        for (i, (op, operand)) in rest.iter().enumerate() {
            let t = self.tmp("c");
            let v = self.d_value(operand);
            out.push_str(&format!("let {t} = {v}; "));
            let test = pair(
                *op,
                &format!("&{prev}"),
                &format!("&{t}"),
                line,
                self.has_classes,
            );
            if i + 1 == rest.len() {
                out.push_str(&test);
            } else {
                out.push_str(&format!("if {test} {{ "));
                closers.push_str(" } else { false }");
            }
            prev = t;
        }
        out.push_str(&closers);
        out.push_str(" }");
        out
    }
}

/// A number variable's or expression's code as a `Value`.
fn num_value(num: Num, code: &str) -> String {
    match num {
        Num::Int => format!("Value::Int({code})"),
        Num::Float => format!("Value::Float({code})"),
    }
}

/// One comparison of two `&Value` expressions; with `hooks`, through the
/// instances' operator methods (D47).
fn pair(op: CmpOp, l: &str, r: &str, line: u32, hooks: bool) -> String {
    if hooks {
        let h = format!("&mut pyx_ops(cx, {line})");
        let sym = match op {
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
            CmpOp::In => {
                return format!("pyxidize_rt::instances::contains({l}, {r}, {h}, {line})?");
            }
            CmpOp::NotIn => {
                return format!("!pyxidize_rt::instances::contains({l}, {r}, {h}, {line})?");
            }
            CmpOp::Is => return format!("pv::is({l}, {r})"),
            CmpOp::IsNot => return format!("!pv::is({l}, {r})"),
        };
        return format!("pyxidize_rt::instances::cmp_op({sym:?}, {l}, {r}, {h}, {line})?");
    }
    match op {
        CmpOp::Lt => format!("pv::lt({l}, {r})"),
        CmpOp::Le => format!("pv::le({l}, {r})"),
        CmpOp::Eq => format!("pv::eq({l}, {r})"),
        CmpOp::Ne => format!("pv::ne({l}, {r})"),
        CmpOp::Gt => format!("pv::gt({l}, {r})"),
        CmpOp::Ge => format!("pv::ge({l}, {r})"),
        CmpOp::In => format!("pv::contains({l}, {r}, {line})?"),
        CmpOp::NotIn => format!("!pv::contains({l}, {r}, {line})?"),
        CmpOp::Is => format!("pv::is({l}, {r})"),
        CmpOp::IsNot => format!("!pv::is({l}, {r})"),
    }
}

fn method_name(m: ListMethod) -> &'static str {
    m.name()
}
