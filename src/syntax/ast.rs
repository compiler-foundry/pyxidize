//! Syntax tree for the supported subset of Python 1.0.1.
//!
//! The tree records what was written, with spans, and nothing more: no
//! types, no name resolution. Constructs outside the 0.1.0 profile are
//! rejected by the parser with an `E5xx` diagnostic and do not appear here.

use serde::Serialize;

use crate::source::Span;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Module {
    pub file: String,
    pub body: Vec<Stmt>,
}

impl Module {
    /// Module-level function definitions, in source order.
    pub fn functions(&self) -> impl Iterator<Item = &FuncDef> {
        self.body.iter().filter_map(|s| match &s.kind {
            StmtKind::FuncDef(f) => Some(f),
            _ => None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Name {
    pub id: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StmtKind {
    /// An expression evaluated for its effect (and, in 1.0.1, printed if
    /// its value is not `None`).
    Expr {
        value: Expr,
    },
    /// `a = b = value`: one or more name targets.
    Assign {
        targets: Vec<Name>,
        value: Expr,
    },
    /// `print a, b` — `trailing_comma` suppresses the final newline.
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
    Global {
        names: Vec<Name>,
    },
    /// `if`/`elif` branches in order, then the optional `else` suite.
    If {
        branches: Vec<(Expr, Vec<Stmt>)>,
        orelse: Option<Vec<Stmt>>,
    },
    While {
        test: Expr,
        body: Vec<Stmt>,
        orelse: Option<Vec<Stmt>>,
    },
    FuncDef(FuncDef),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FuncDef {
    pub name: Name,
    pub params: Vec<Name>,
    pub body: Vec<Stmt>,
    /// Span of the `def name(params):` header.
    pub header: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnaryOp {
    Neg,
    Pos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CmpOp {
    Lt,
    Gt,
    Eq,
    /// Both `!=` and `<>`.
    Ne,
    Le,
    Ge,
}

impl CmpOp {
    pub fn rust_symbol(self) -> &'static str {
        match self {
            CmpOp::Lt => "<",
            CmpOp::Gt => ">",
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Le => "<=",
            CmpOp::Ge => ">=",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BoolOp {
    And,
    Or,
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
    Name {
        id: String,
    },
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `a < b <= c`: the first operand and each (operator, operand) pair.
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
    /// A call of a plain name: `f(a, b)`.
    Call {
        func: Name,
        args: Vec<Expr>,
    },
}
