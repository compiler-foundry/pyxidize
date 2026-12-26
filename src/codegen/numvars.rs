//! Number specialization in dynamic mode (0.10.0, D48).
//!
//! A local variable that is always assigned before it is read, and whose
//! every binding is an assignment of an int expression (or the counter of
//! a `for ... in range(...)` loop), holds an int for its whole life; one
//! whose every binding is a float expression holds a float. Such variables
//! are kept as Rust `i64` or `f64` instead of a `Value`, and arithmetic and
//! comparisons on them use the same checked operations as the runtime, so
//! behaviour does not change: only the boxing goes away.

use std::collections::{HashMap, HashSet};

use crate::semantics::tir::{self, ExprKind, ForIter, Stmt, StmtKind, Target, VarRef};
use crate::syntax::ast::{BinOp, UnaryOp};

/// The kind of number an expression gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Num {
    Int,
    Float,
}

/// What the analysis knows about a variable or an expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Not known yet (only bound from variables not settled yet).
    Unknown,
    Is(Num),
    /// Not always the same kind of number, or not a number.
    Mixed,
}

fn join(a: Kind, b: Kind) -> Kind {
    match (a, b) {
        (Kind::Unknown, k) | (k, Kind::Unknown) => k,
        (Kind::Is(x), Kind::Is(y)) if x == y => Kind::Is(x),
        _ => Kind::Mixed,
    }
}

/// How a variable gets a value at one place in the scope.
enum Binding<'a> {
    /// `name = expr` (possibly one of several targets).
    Assign(&'a tir::Expr),
    /// The counter of a `for` over `range(...)`.
    RangeCounter,
    /// Anything else: unpacking, `del`, `except E, name`, a class, a `for`
    /// over a sequence.
    Other,
}

/// The variables of a scope that can be kept as `i64` or `f64`.
/// `candidates` are the scope's own unchecked, non-parameter locals.
pub(super) fn number_vars(body: &[Stmt], candidates: &HashSet<String>) -> HashMap<String, Num> {
    let mut bindings: HashMap<String, Vec<Binding<'_>>> = HashMap::new();
    collect(body, &mut bindings);
    let mut env: HashMap<String, Kind> = candidates
        .iter()
        .filter(|n| bindings.contains_key(*n))
        .map(|n| (n.clone(), Kind::Unknown))
        .collect();
    loop {
        let mut changed = false;
        let names: Vec<String> = env.keys().cloned().collect();
        for n in names {
            let mut k = Kind::Unknown;
            for b in &bindings[&n] {
                k = join(
                    k,
                    match b {
                        Binding::Assign(e) => kind(e, &env),
                        Binding::RangeCounter => Kind::Is(Num::Int),
                        Binding::Other => Kind::Mixed,
                    },
                );
            }
            if env[&n] != k {
                env.insert(n, k);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    env.into_iter()
        .filter_map(|(n, k)| match k {
            Kind::Is(num) => Some((n, num)),
            _ => None,
        })
        .collect()
}

fn kind(e: &tir::Expr, env: &HashMap<String, Kind>) -> Kind {
    match &e.kind {
        ExprKind::Int { .. } => Kind::Is(Num::Int),
        ExprKind::Float { .. } => Kind::Is(Num::Float),
        ExprKind::Var {
            var: VarRef::Local { name } | VarRef::ModuleLocal { name },
        } => env.get(name).copied().unwrap_or(Kind::Mixed),
        ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod,
            left,
            right,
        } => match (kind(left, env), kind(right, env)) {
            (Kind::Mixed, _) | (_, Kind::Mixed) => Kind::Mixed,
            (Kind::Is(Num::Float), _) | (_, Kind::Is(Num::Float)) => Kind::Is(Num::Float),
            (Kind::Is(Num::Int), Kind::Is(Num::Int)) => Kind::Is(Num::Int),
            _ => Kind::Unknown,
        },
        ExprKind::Unary {
            op: UnaryOp::Neg | UnaryOp::Pos,
            operand,
        } => kind(operand, env),
        _ => Kind::Mixed,
    }
}

/// The kind of number the expression always gives, given the number
/// variables, or None.
pub(super) fn num_of(e: &tir::Expr, vars: &HashMap<String, Num>) -> Option<Num> {
    match &e.kind {
        ExprKind::Int { .. } => Some(Num::Int),
        ExprKind::Float { .. } => Some(Num::Float),
        ExprKind::Var {
            var: VarRef::Local { name } | VarRef::ModuleLocal { name },
        } => vars.get(name).copied(),
        ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod,
            left,
            right,
        } => match (num_of(left, vars)?, num_of(right, vars)?) {
            (Num::Int, Num::Int) => Some(Num::Int),
            _ => Some(Num::Float),
        },
        ExprKind::Unary {
            op: UnaryOp::Neg | UnaryOp::Pos,
            operand,
        } => num_of(operand, vars),
        _ => None,
    }
}

fn local_name(var: &VarRef) -> Option<&str> {
    match var {
        VarRef::Local { name } | VarRef::ModuleLocal { name } => Some(name),
        VarRef::Shared { .. } => None,
    }
}

fn other<'a>(t: &Target, out: &mut HashMap<String, Vec<Binding<'a>>>) {
    match t {
        Target::Var { var } => {
            if let Some(n) = local_name(var) {
                out.entry(n.to_string()).or_default().push(Binding::Other);
            }
        }
        Target::Tuple { items } | Target::List { items } => {
            for t in items {
                other(t, out);
            }
        }
        _ => {}
    }
}

fn collect<'a>(stmts: &'a [Stmt], out: &mut HashMap<String, Vec<Binding<'a>>>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Assign { targets, value } => {
                for t in targets {
                    match t {
                        Target::Var { var } => {
                            if let Some(n) = local_name(var) {
                                out.entry(n.to_string())
                                    .or_default()
                                    .push(Binding::Assign(value));
                            }
                        }
                        t => other(t, out),
                    }
                }
            }
            StmtKind::For {
                target,
                iter,
                body,
                orelse,
            } => {
                match (target, iter) {
                    (Target::Var { var }, ForIter::Range { .. }) => {
                        if let Some(n) = local_name(var) {
                            out.entry(n.to_string())
                                .or_default()
                                .push(Binding::RangeCounter);
                        }
                    }
                    (t, _) => other(t, out),
                }
                collect(body, out);
                if let Some(o) = orelse {
                    collect(o, out);
                }
            }
            StmtKind::Del { targets } => {
                for t in targets {
                    other(t, out);
                }
            }
            StmtKind::ClassDef { target, body, .. } => {
                collect(body, out);
                if let Some(n) = local_name(target) {
                    out.entry(n.to_string()).or_default().push(Binding::Other);
                }
            }
            StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    collect(b, out);
                }
                if let Some(o) = orelse {
                    collect(o, out);
                }
            }
            StmtKind::While { body, orelse, .. } => {
                collect(body, out);
                if let Some(o) = orelse {
                    collect(o, out);
                }
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                collect(body, out);
                for h in handlers {
                    if let Some(t) = &h.target {
                        other(t, out);
                    }
                    collect(&h.body, out);
                }
                if let Some(f) = finally {
                    collect(f, out);
                }
            }
            StmtKind::Expr { .. }
            | StmtKind::Print { .. }
            | StmtKind::Pass
            | StmtKind::Access { .. }
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Return { .. }
            | StmtKind::Raise { .. } => {}
        }
    }
}
