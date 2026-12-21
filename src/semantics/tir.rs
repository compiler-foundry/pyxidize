//! The typed representation: the analyzed program, ready for generation.
//!
//! Every name is resolved to a storage location, every expression has a
//! type, and every representation decision is explicit, so the generator
//! makes no semantic choices of its own.

use serde::Serialize;

use crate::bindings::{Binding, ExternalCrate};
use crate::source::Span;
use crate::syntax::ast::{BinOp, BoolOp, CmpOp, UnaryOp};

use super::ValueType;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TypedModule {
    pub file: String,
    /// Module-level variables, in order of first appearance.
    pub globals: Vec<GlobalVar>,
    pub functions: Vec<Function>,
    /// Module body without the function definitions.
    pub body: Vec<Stmt>,
    /// Bindings the program calls, in order of first use.
    pub bindings: Vec<Binding>,
    /// Crates providing the bindings that are used.
    pub crates: Vec<ExternalCrate>,
}

/// How a module-level variable is stored in the generated program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalStorage {
    /// Only module-level code uses it: a plain Rust local in `run`, checked
    /// for definite assignment at compile time.
    ModuleLocal,
    /// A function uses it: an `Option` field of the `Globals` struct,
    /// checked at run time (a `NameError` if read before assignment, as in
    /// Python 1.0.1).
    Shared,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GlobalVar {
    pub name: String,
    pub ty: ValueType,
    pub storage: GlobalStorage,
    pub mutable: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalVar {
    pub name: String,
    pub ty: ValueType,
    pub mutable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Function {
    pub name: String,
    pub params: Vec<LocalVar>,
    /// Locals other than parameters, in order of first assignment.
    pub locals: Vec<LocalVar>,
    pub returns: ValueType,
    pub body: Vec<Stmt>,
    pub span: Span,
    /// Whether control can reach the end of the body (an implicit
    /// `return None`).
    pub falls_off_end: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VarRef {
    /// A function parameter or local.
    Local { name: String },
    /// A module variable stored as a plain local of `run`.
    ModuleLocal { name: String },
    /// A module variable stored in the shared `Globals` struct.
    Shared { name: String },
}

impl VarRef {
    pub fn name(&self) -> &str {
        match self {
            VarRef::Local { name } | VarRef::ModuleLocal { name } | VarRef::Shared { name } => name,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StmtKind {
    /// Evaluate; when `ty` is not None, print the value's representation on
    /// a line of its own (Python 1.0.1 expression statements).
    Expr {
        value: Expr,
    },
    Assign {
        targets: Vec<VarRef>,
        value: Expr,
    },
    Print {
        items: Vec<Expr>,
        trailing_comma: bool,
    },
    Pass,
    Break,
    Continue,
    Return {
        value: Option<Expr>,
    },
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        orelse: Option<Vec<Stmt>>,
    },
    While {
        test: Expr,
        body: Vec<Stmt>,
        orelse: Option<Vec<Stmt>>,
        /// The test is a true constant, so the loop only ends by `break`
        /// or `return`.
        infinite: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Builtin {
    Len,
    Abs,
    Str,
}

impl Builtin {
    pub fn from_name(name: &str) -> Option<Builtin> {
        match name {
            "len" => Some(Builtin::Len),
            "abs" => Some(Builtin::Abs),
            "str" => Some(Builtin::Str),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Len => "len",
            Builtin::Abs => "abs",
            Builtin::Str => "str",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: ValueType,
    pub span: Span,
    /// Inference slot; meaningful only during analysis.
    #[serde(skip)]
    pub(crate) slot: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ExprKind {
    Int {
        value: i64,
    },
    Str {
        value: String,
    },
    /// The built-in name `None`; only allowed where a None value is.
    NoneValue,
    Var {
        var: VarRef,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    /// The operation follows the operand types: `+` on str concatenates,
    /// `*` with one str operand repeats.
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Compare {
        first: Box<Expr>,
        rest: Vec<(CmpOp, Expr)>,
    },
    BoolOp {
        op: BoolOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Not {
        operand: Box<Expr>,
    },
    CallFunction {
        name: String,
        args: Vec<Expr>,
    },
    CallBinding {
        name: String,
        rust_path: String,
        args: Vec<Expr>,
    },
    CallBuiltin {
        builtin: Builtin,
        args: Vec<Expr>,
    },
}
