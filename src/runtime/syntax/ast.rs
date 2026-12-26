//! Syntax tree for the supported subset of Python 1.0.1.
//!
//! The tree records what was written, with spans, and nothing more: no
//! types, no name resolution. Constructs outside the typed profile are
//! rejected by the parser with an `E5xx` diagnostic and do not appear here.


use crate::source::Span;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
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

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
pub struct Name {
    pub id: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
#[cfg_attr(feature = "tree-serde", serde(tag = "kind", rename_all = "snake_case"))]
pub enum StmtKind {
    /// An expression evaluated for its effect (and, in 1.0.1, printed if
    /// its value is not `None`).
    Expr {
        value: Expr,
    },
    /// `a = b[i] = value`: one or more targets, assigned left to right.
    Assign {
        targets: Vec<Target>,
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
    /// `exec code in globals, locals` (0.14.0): runs a string, an open
    /// file or a code object.
    Exec {
        code: Expr,
        globals: Option<Expr>,
        locals: Option<Expr>,
    },
    /// `access a, b: private, public read` (0.13.0): `names` is `None` for
    /// `access *:`, which sets the mode of names that the scope binds
    /// later. Each access type is its words (`public`, `protected`,
    /// `private`, `read`, `write`); the compiler works out the mode.
    Access {
        names: Option<Vec<Name>>,
        types: Vec<Vec<Name>>,
    },
    /// `del a, b[i], c.x`: each target is deleted, left to right.
    Del {
        targets: Vec<Target>,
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
    /// `for target in iter:` with an optional `else` suite.
    For {
        target: Box<Target>,
        iter: Expr,
        body: Vec<Stmt>,
        orelse: Option<Vec<Stmt>>,
    },
    FuncDef(FuncDef),
    /// `class Name(bases):` with its body (methods and class attributes).
    ClassDef(ClassDef),
    /// `import a, b`.
    Import {
        names: Vec<Name>,
    },
    /// `from m import a, b`, or `from m import *` (no names).
    FromImport {
        module: Name,
        names: Option<Vec<Name>>,
    },
    /// `raise exc` or `raise exc, value` (exceptions are strings in 1.0.1).
    Raise {
        exc: Expr,
        value: Option<Expr>,
    },
    /// `try` with `except` handlers, or with a `finally` suite (never both
    /// in 1.0.1).
    Try {
        body: Vec<Stmt>,
        handlers: Vec<Handler>,
        finally: Option<Vec<Stmt>>,
    },
}

/// `except [spec [, target]]: body`; no `spec` catches every exception.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
pub struct Handler {
    pub spec: Option<Expr>,
    pub target: Option<Target>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// The target of an assignment.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
#[cfg_attr(feature = "tree-serde", serde(tag = "kind", rename_all = "snake_case"))]
pub enum Target {
    Name {
        name: Name,
    },
    /// `object.name = value` (dynamic mode).
    Attr {
        object: Expr,
        name: Name,
        span: Span,
    },
    /// `seq[index] = value`.
    Item {
        seq: Expr,
        index: Expr,
        span: Span,
    },
    /// `seq[lower:upper] = value`.
    Slice {
        seq: Expr,
        lower: Option<Expr>,
        upper: Option<Expr>,
        span: Span,
    },
    /// `a, b = value` or `(a, b) = value`: unpacks a tuple.
    Tuple {
        items: Vec<Target>,
        span: Span,
    },
    /// `[a, b] = value`: unpacks a list.
    List {
        items: Vec<Target>,
        span: Span,
    },
}

impl Target {
    pub fn span(&self) -> Span {
        match self {
            Target::Name { name } => name.span,
            Target::Attr { span, .. }
            | Target::Item { span, .. }
            | Target::Slice { span, .. }
            | Target::Tuple { span, .. }
            | Target::List { span, .. } => *span,
        }
    }

    /// The names the target assigns, left to right, through any nesting.
    pub fn names(&self) -> Vec<&Name> {
        match self {
            Target::Name { name } => vec![name],
            Target::Tuple { items, .. } | Target::List { items, .. } => {
                items.iter().flat_map(|t| t.names()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// A plain name, the one target the typed profile allows everywhere.
    pub fn as_name(&self) -> Option<&Name> {
        match self {
            Target::Name { name } => Some(name),
            _ => None,
        }
    }

    /// Expressions the target evaluates (the sequence and indices).
    pub fn exprs(&self) -> Vec<&Expr> {
        match self {
            Target::Name { .. } => Vec::new(),
            Target::Attr { object, .. } => vec![object],
            Target::Item { seq, index, .. } => vec![seq, index],
            Target::Slice {
                seq, lower, upper, ..
            } => {
                let mut v = vec![seq];
                v.extend(lower.iter());
                v.extend(upper.iter());
                v
            }
            Target::Tuple { items, .. } | Target::List { items, .. } => {
                items.iter().flat_map(|t| t.exprs()).collect()
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
pub struct ClassDef {
    pub name: Name,
    pub bases: Vec<Expr>,
    pub body: Vec<Stmt>,
    /// Span of the `class Name(bases):` header.
    pub header: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
pub struct FuncDef {
    pub name: Name,
    /// The parameters. A tuple parameter `(a, b)` is a hidden name
    /// (`.0`, `.1`, ...) unpacked by an assignment at the top of the body,
    /// as 1.0.1 does with `UNPACK_TUPLE`.
    pub params: Vec<Name>,
    /// `def f(a, *rest):` the last parameter takes the remaining
    /// arguments as a tuple.
    pub varargs: bool,
    pub body: Vec<Stmt>,
    /// Span of the `def name(params):` header.
    pub header: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
#[cfg_attr(feature = "tree-serde", serde(rename_all = "snake_case"))]
pub enum UnaryOp {
    Neg,
    Pos,
    /// `~x` (0.10.0, dynamic mode).
    Invert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
#[cfg_attr(feature = "tree-serde", serde(rename_all = "snake_case"))]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    // Bitwise operators and shifts (0.10.0, dynamic mode).
    BitOr,
    BitXor,
    BitAnd,
    Shl,
    Shr,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::BitOr => "|",
            BinOp::BitXor => "^",
            BinOp::BitAnd => "&",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
#[cfg_attr(feature = "tree-serde", serde(rename_all = "snake_case"))]
pub enum CmpOp {
    Lt,
    Gt,
    Eq,
    /// Both `!=` and `<>`.
    Ne,
    Le,
    Ge,
    /// Membership: `x in seq`.
    In,
    NotIn,
    /// Identity: `x is y` and `x is not y` (0.10.0, dynamic mode).
    Is,
    IsNot,
}

impl CmpOp {
    /// The Rust operator for an ordering comparison; `in` and `not in`
    /// have none (they become runtime calls).
    pub fn rust_symbol(self) -> &'static str {
        match self {
            CmpOp::Lt => "<",
            CmpOp::Gt => ">",
            CmpOp::Eq => "==",
            CmpOp::Ne => "!=",
            CmpOp::Le => "<=",
            CmpOp::Ge => ">=",
            CmpOp::In | CmpOp::NotIn | CmpOp::Is | CmpOp::IsNot => "",
        }
    }

    pub fn is_membership(self) -> bool {
        matches!(self, CmpOp::In | CmpOp::NotIn)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
#[cfg_attr(feature = "tree-serde", serde(rename_all = "snake_case"))]
pub enum BoolOp {
    And,
    Or,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
#[cfg_attr(feature = "tree-serde", serde(tag = "kind", rename_all = "snake_case"))]
pub enum ExprKind {
    Int {
        value: i64,
    },
    /// A float literal as written.
    Float {
        text: String,
    },
    /// A long integer literal as written (`10L`).
    Long {
        text: String,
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
    /// A list display: `[a, b, c]`.
    List {
        items: Vec<Expr>,
    },
    /// `seq[index]`.
    Index {
        seq: Box<Expr>,
        index: Box<Expr>,
    },
    /// `seq[lower:upper]`; either bound may be left out.
    Slice {
        seq: Box<Expr>,
        lower: Option<Box<Expr>>,
        upper: Option<Box<Expr>>,
    },
    /// A method call: `items.append(x)`.
    /// `object.name` (dynamic mode).
    Attr {
        object: Box<Expr>,
        name: Name,
    },
    MethodCall {
        receiver: Box<Expr>,
        method: Name,
        args: Vec<Expr>,
    },
    /// Backquote string conversion: `` `x` ``.
    Repr {
        value: Box<Expr>,
    },
    /// A tuple: `(a, b)`, `a, b`, `()` or `(a,)`.
    Tuple {
        items: Vec<Expr>,
    },
    /// A dictionary display: `{k: v, ...}`.
    Dict {
        pairs: Vec<(Expr, Expr)>,
    },
    /// `lambda params: expr`, held as a function whose body returns the
    /// expression. Its body is a scope of its own (no nested scopes, as in
    /// 1.0.1), so [`Expr::children`] does not look inside it.
    Lambda {
        def: Box<FuncDef>,
    },
    /// A call of something other than a plain name or a method:
    /// `f(1)(2)`, `ops[0](x)`, `(lambda x: x)(3)`.
    CallExpr {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
}

impl Expr {
    /// The direct subexpressions, in evaluation order.
    pub fn children(&self) -> Vec<&Expr> {
        match &self.kind {
            ExprKind::Int { .. }
            | ExprKind::Float { .. }
            | ExprKind::Long { .. }
            | ExprKind::Str { .. }
            | ExprKind::Lambda { .. }
            | ExprKind::Name { .. } => Vec::new(),
            ExprKind::CallExpr { callee, args } => {
                let mut v = vec![callee.as_ref()];
                v.extend(args.iter());
                v
            }
            ExprKind::Unary { operand, .. }
            | ExprKind::Not { operand }
            | ExprKind::Repr { value: operand } => vec![operand],
            ExprKind::Binary { left, right, .. } | ExprKind::BoolOp { left, right, .. } => {
                vec![left, right]
            }
            ExprKind::Compare { first, rest } => {
                let mut v = vec![first.as_ref()];
                v.extend(rest.iter().map(|(_, e)| e));
                v
            }
            ExprKind::Call { args, .. }
            | ExprKind::List { items: args }
            | ExprKind::Tuple { items: args } => args.iter().collect(),
            ExprKind::Dict { pairs } => pairs.iter().flat_map(|(k, v)| [k, v]).collect(),
            ExprKind::Index { seq, index } => vec![seq, index],
            ExprKind::Slice { seq, lower, upper } => {
                let mut v = vec![seq.as_ref()];
                v.extend(lower.iter().map(|e| e.as_ref()));
                v.extend(upper.iter().map(|e| e.as_ref()));
                v
            }
            ExprKind::Attr { object, .. } => vec![object],
            ExprKind::MethodCall { receiver, args, .. } => {
                let mut v = vec![receiver.as_ref()];
                v.extend(args.iter());
                v
            }
        }
    }
}

/// Whether a body has an `access` statement outside its functions and
/// classes (0.13.0): such a scope keeps every `def` as code that binds a
/// variable.
pub fn has_access(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Access { .. } => true,
        StmtKind::If { branches, orelse } => {
            branches.iter().any(|(_, b)| has_access(b)) || orelse.as_deref().is_some_and(has_access)
        }
        StmtKind::While { body, orelse, .. } | StmtKind::For { body, orelse, .. } => {
            has_access(body) || orelse.as_deref().is_some_and(has_access)
        }
        StmtKind::Try {
            body,
            handlers,
            finally,
        } => {
            has_access(body)
                || handlers.iter().any(|h| has_access(&h.body))
                || finally.as_deref().is_some_and(has_access)
        }
        _ => false,
    })
}

/// Whether a body runs code from strings or files at run time: an `exec`
/// statement or a call of `execfile` or `compile`, anywhere in it (0.14.0).
pub fn uses_exec(stmts: &[Stmt]) -> bool {
    fn expr(e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Call { func, .. } if func.id == "execfile" || func.id == "compile" => true,
            ExprKind::Lambda { def } => uses_exec(&def.body),
            _ => e.children().into_iter().any(expr),
        }
    }
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Exec { .. } => true,
        StmtKind::Expr { value } => expr(value),
        StmtKind::Assign { targets, value } => {
            expr(value) || targets.iter().any(|t| t.exprs().into_iter().any(expr))
        }
        StmtKind::Print { items, .. } => items.iter().any(expr),
        StmtKind::Return { value: Some(v) } => expr(v),
        StmtKind::Raise { exc, value } => expr(exc) || value.as_ref().is_some_and(expr),
        StmtKind::Del { targets } => targets.iter().any(|t| t.exprs().into_iter().any(expr)),
        StmtKind::If { branches, orelse } => {
            branches.iter().any(|(t, b)| expr(t) || uses_exec(b)) || orelse.as_deref().is_some_and(uses_exec)
        }
        StmtKind::While { test, body, orelse } => {
            expr(test) || uses_exec(body) || orelse.as_deref().is_some_and(uses_exec)
        }
        StmtKind::For {
            iter, body, orelse, ..
        } => expr(iter) || uses_exec(body) || orelse.as_deref().is_some_and(uses_exec),
        StmtKind::Try {
            body,
            handlers,
            finally,
        } => {
            uses_exec(body)
                || handlers.iter().any(|h| uses_exec(&h.body))
                || finally.as_deref().is_some_and(uses_exec)
        }
        StmtKind::FuncDef(d) => uses_exec(&d.body),
        StmtKind::ClassDef(c) => c.bases.iter().any(expr) || uses_exec(&c.body),
        _ => false,
    })
}
