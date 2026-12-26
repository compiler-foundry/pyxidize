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

/// How the program is compiled (decision D27).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Use the typed profile when the program fits it, otherwise dynamic.
    #[default]
    Auto,
    /// Every name has one inferred type; plain Rust types.
    Typed,
    /// Every value is a run-time checked `Value`.
    Dynamic,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TypedModule {
    pub file: String,
    /// `Typed` or `Dynamic` (never `Auto`).
    pub mode: Mode,
    /// Module-level variables, in order of first appearance.
    pub globals: Vec<GlobalVar>,
    pub functions: Vec<Function>,
    /// Module body without the function definitions.
    pub body: Vec<Stmt>,
    /// Bindings the program calls, in order of first use.
    pub bindings: Vec<Binding>,
    /// Crates providing the bindings that are used.
    pub crates: Vec<ExternalCrate>,
    /// The program imports `__main__` (0.12.0): its module variables are
    /// attributes of a module object.
    pub main_imported: bool,
    /// The program has an `access` statement (0.13.0): names and
    /// attributes may hold access objects.
    pub uses_access: bool,
    /// The program has `exec` or `execfile` (0.14.0): it carries the
    /// interpreter, and every module variable is shared with it.
    pub uses_exec: bool,
    /// The built-in modules the program imports, for `sys.modules`
    /// (0.14.0).
    pub imported_modules: Vec<String>,
    /// Warnings about a program that compiled (W308, W309).
    pub warnings: Vec<crate::diagnostics::Diagnostic>,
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
    /// Dynamic mode: may be read before assignment, so it is stored as an
    /// `Option` and a read checks it (`NameError`, as in 1.0.1).
    pub checked: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LocalVar {
    pub name: String,
    pub ty: ValueType,
    pub mutable: bool,
    /// Dynamic mode: may be read before assignment (see [`GlobalVar`]).
    pub checked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Function {
    pub name: String,
    /// `Class.method` for a method, otherwise the name.
    pub qual_name: String,
    pub params: Vec<LocalVar>,
    /// Locals other than parameters, in order of first assignment.
    pub locals: Vec<LocalVar>,
    pub returns: ValueType,
    pub body: Vec<Stmt>,
    pub span: Span,
    /// Whether control can reach the end of the body (an implicit
    /// `return None`).
    pub falls_off_end: bool,
    /// `def f(a, *rest)`: the last parameter takes the remaining arguments
    /// as a tuple (dynamic mode).
    pub varargs: bool,
    /// The function runs `exec` or `execfile` (0.14.0): names that code
    /// creates live in a dictionary of extra locals.
    pub exec_locals: bool,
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
        targets: Vec<Target>,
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
    /// `for target in iter:`. Like 1.0.1's `FOR_LOOP`, a sequence is read
    /// item by item by index, so items appended during the loop are seen.
    For {
        target: Target,
        iter: ForIter,
        body: Vec<Stmt>,
        orelse: Option<Vec<Stmt>>,
    },
    /// `del a, b[i], c.x` (dynamic mode), left to right.
    Del {
        targets: Vec<Target>,
    },
    /// `raise exc [, value]` (dynamic mode).
    Raise {
        exc: Expr,
        value: Option<Expr>,
    },
    /// `class Name(bases):` (dynamic mode): builds the class object and
    /// assigns it to `target`.
    /// `access a, b: mode` or `access *: mode` (0.13.0). `mode` is 1.0.1's
    /// mode bits (`AC_R_PRIVATE` ...); `defmode` names the generated
    /// variable that holds the scope's mode for new names (`access *`),
    /// `None` in a function, where 1.0.1 ignores it.
    Access {
        star: bool,
        vars: Vec<VarRef>,
        mode: i64,
        defmode: Option<String>,
    },
    ClassDef {
        target: VarRef,
        name: String,
        bases: Vec<Expr>,
        /// The class body, run in the enclosing scope with each name it
        /// binds kept in a hidden variable (0.11.0).
        body: Vec<Stmt>,
        /// The names the body may bind and their hidden variables, in
        /// order: the bound ones become the class's attributes.
        namespace: Vec<(String, VarRef)>,
    },
    /// `try` with handlers, or with a `finally` suite (dynamic mode).
    Try {
        body: Vec<Stmt>,
        handlers: Vec<Handler>,
        finally: Option<Vec<Stmt>>,
    },
}

/// `except [spec [, target]]:`; no `spec` catches everything.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Handler {
    pub spec: Option<Expr>,
    pub target: Option<Target>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

/// What a `for` loop iterates over.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ForIter {
    /// `range(...)` used directly: the list it would build is invisible to
    /// the program, so the loop counts without building it.
    Range {
        start: Box<Expr>,
        stop: Box<Expr>,
        step: Box<Expr>,
    },
    /// A list or a string.
    Seq { seq: Box<Expr> },
}

/// The target of an assignment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Var {
        var: VarRef,
    },
    /// `object.name = value` (dynamic mode).
    Attr {
        object: Expr,
        name: String,
    },
    /// `seq[index] = value` on a list.
    Item {
        seq: Expr,
        index: Expr,
    },
    /// `sys.stdout = f` (0.7.0): an assignable built-in module attribute.
    ModuleAttr {
        name: String,
    },
    /// `seq[lower:upper] = value` on a list.
    Slice {
        seq: Expr,
        lower: Option<Expr>,
        upper: Option<Expr>,
    },
    /// `a, b = value`: unpacks a tuple (dynamic mode).
    Tuple {
        items: Vec<Target>,
    },
    /// `[a, b] = value`: unpacks a list (dynamic mode).
    List {
        items: Vec<Target>,
    },
}

impl Target {
    /// Expressions the target evaluates, in order.
    pub fn exprs(&self) -> Vec<&Expr> {
        match self {
            Target::Var { .. } | Target::ModuleAttr { .. } => Vec::new(),
            Target::Attr { object, .. } => vec![object],
            Target::Item { seq, index } => vec![seq, index],
            Target::Slice { seq, lower, upper } => {
                let mut v = vec![seq];
                v.extend(lower.iter());
                v.extend(upper.iter());
                v
            }
            Target::Tuple { items } | Target::List { items } => {
                items.iter().flat_map(|t| t.exprs()).collect()
            }
        }
    }

    /// The variables the target assigns, through any nesting.
    pub fn vars(&self) -> Vec<&VarRef> {
        match self {
            Target::Var { var } => vec![var],
            Target::Tuple { items } | Target::List { items } => {
                items.iter().flat_map(|t| t.vars()).collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn exprs_mut(&mut self) -> Vec<&mut Expr> {
        match self {
            Target::Var { .. } | Target::ModuleAttr { .. } => Vec::new(),
            Target::Attr { object, .. } => vec![object],
            Target::Item { seq, index } => vec![seq, index],
            Target::Slice { seq, lower, upper } => {
                let mut v = vec![seq];
                v.extend(lower.iter_mut());
                v.extend(upper.iter_mut());
                v
            }
            Target::Tuple { items } | Target::List { items } => {
                items.iter_mut().flat_map(|t| t.exprs_mut()).collect()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Builtin {
    Len,
    Abs,
    Str,
    Ord,
    Chr,
    /// `range(stop)`, `range(start, stop)` or `range(start, stop, step)`;
    /// the generated call always gets all three.
    Range,
    // Numbers (0.4.0, dynamic mode only).
    Float,
    Int,
    Long,
    Divmod,
    Pow,
    /// `round(x)` or `round(x, n)`.
    Round,
    Hex,
    Oct,
    // Functions of functions (0.6.0, dynamic mode only).
    /// `map(f, s1, ..., sn)`.
    Map,
    Filter,
    /// `reduce(f, s)` or `reduce(f, s, initial)`.
    Reduce,
    Apply,
    // Files (0.7.0, dynamic mode only).
    /// `open(name, mode)`: 1.0.1 needs both.
    Open,
    /// `raw_input()` or `raw_input(prompt)`.
    RawInput,
    // Dynamic features (0.9.0, dynamic mode only).
    Getattr,
    Setattr,
    Hasattr,
    /// `dir(object)`; `dir()` lowers to `ExprKind::DirScope`.
    Dir,
    /// `eval(s)`, `eval(s, globals)` or `eval(s, globals, locals)`; lowers
    /// to `ExprKind::Eval`.
    Eval,
    /// `input()` or `input(prompt)`; lowers to `ExprKind::Eval`.
    Input,
    // More built-ins (0.10.0, dynamic mode only; `repr` lowers to
    // `ExprKind::Repr`).
    Type,
    Cmp,
    Min,
    Max,
    Repr,
    Xrange,
    Hash,
    Id,
    Coerce,
}

impl Builtin {
    pub fn from_name(name: &str) -> Option<Builtin> {
        match name {
            "len" => Some(Builtin::Len),
            "abs" => Some(Builtin::Abs),
            "str" => Some(Builtin::Str),
            "ord" => Some(Builtin::Ord),
            "chr" => Some(Builtin::Chr),
            "range" => Some(Builtin::Range),
            "float" => Some(Builtin::Float),
            "int" => Some(Builtin::Int),
            "long" => Some(Builtin::Long),
            "divmod" => Some(Builtin::Divmod),
            "pow" => Some(Builtin::Pow),
            "round" => Some(Builtin::Round),
            "hex" => Some(Builtin::Hex),
            "oct" => Some(Builtin::Oct),
            "map" => Some(Builtin::Map),
            "filter" => Some(Builtin::Filter),
            "reduce" => Some(Builtin::Reduce),
            "apply" => Some(Builtin::Apply),
            "open" => Some(Builtin::Open),
            "raw_input" => Some(Builtin::RawInput),
            "getattr" => Some(Builtin::Getattr),
            "setattr" => Some(Builtin::Setattr),
            "hasattr" => Some(Builtin::Hasattr),
            "dir" => Some(Builtin::Dir),
            "eval" => Some(Builtin::Eval),
            "input" => Some(Builtin::Input),
            "type" => Some(Builtin::Type),
            "cmp" => Some(Builtin::Cmp),
            "min" => Some(Builtin::Min),
            "max" => Some(Builtin::Max),
            "repr" => Some(Builtin::Repr),
            "xrange" => Some(Builtin::Xrange),
            "hash" => Some(Builtin::Hash),
            "id" => Some(Builtin::Id),
            "coerce" => Some(Builtin::Coerce),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Builtin::Len => "len",
            Builtin::Abs => "abs",
            Builtin::Str => "str",
            Builtin::Ord => "ord",
            Builtin::Chr => "chr",
            Builtin::Range => "range",
            Builtin::Float => "float",
            Builtin::Int => "int",
            Builtin::Long => "long",
            Builtin::Divmod => "divmod",
            Builtin::Pow => "pow",
            Builtin::Round => "round",
            Builtin::Hex => "hex",
            Builtin::Oct => "oct",
            Builtin::Map => "map",
            Builtin::Filter => "filter",
            Builtin::Reduce => "reduce",
            Builtin::Apply => "apply",
            Builtin::Open => "open",
            Builtin::RawInput => "raw_input",
            Builtin::Getattr => "getattr",
            Builtin::Setattr => "setattr",
            Builtin::Hasattr => "hasattr",
            Builtin::Dir => "dir",
            Builtin::Eval => "eval",
            Builtin::Input => "input",
            Builtin::Type => "type",
            Builtin::Cmp => "cmp",
            Builtin::Min => "min",
            Builtin::Max => "max",
            Builtin::Repr => "repr",
            Builtin::Xrange => "xrange",
            Builtin::Hash => "hash",
            Builtin::Id => "id",
            Builtin::Coerce => "coerce",
        }
    }

    /// Built-ins that call a function they are given; they cannot be
    /// values themselves.
    pub fn calls_functions(self) -> bool {
        matches!(
            self,
            Builtin::Map
                | Builtin::Filter
                | Builtin::Reduce
                | Builtin::Apply
                | Builtin::Eval
                | Builtin::Input
        )
    }

    /// Built-ins that only dynamic mode compiles (D27).
    pub fn is_dynamic_only(self) -> bool {
        !matches!(
            self,
            Builtin::Len
                | Builtin::Abs
                | Builtin::Str
                | Builtin::Ord
                | Builtin::Chr
                | Builtin::Range
        )
    }

    /// The numbers of arguments it takes.
    pub fn arity(self) -> std::ops::RangeInclusive<usize> {
        match self {
            Builtin::Range => 1..=3,
            Builtin::Round => 1..=2,
            Builtin::Divmod | Builtin::Pow | Builtin::Filter | Builtin::Apply | Builtin::Open => {
                2..=2
            }
            Builtin::RawInput | Builtin::Dir | Builtin::Input => 0..=1,
            Builtin::Eval => 1..=3,
            Builtin::Cmp | Builtin::Coerce => 2..=2,
            Builtin::Min | Builtin::Max => 1..=usize::MAX,
            Builtin::Xrange => 1..=3,
            Builtin::Getattr | Builtin::Hasattr => 2..=2,
            Builtin::Setattr => 3..=3,
            Builtin::Reduce => 2..=3,
            Builtin::Map => 2..=usize::MAX,
            _ => 1..=1,
        }
    }
}

/// The methods of a list in Python 1.0.1 (`Objects/listobject.c`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ListMethod {
    Append,
    Insert,
    Remove,
    Index,
    Count,
    Reverse,
    Sort,
    /// Dictionary methods (dynamic mode only).
    Keys,
    Values,
    Items,
    HasKey,
}

impl ListMethod {
    /// The dictionary methods of 1.0.1 (`Objects/mappingobject.c`).
    pub const DICT: [ListMethod; 4] = [
        ListMethod::HasKey,
        ListMethod::Items,
        ListMethod::Keys,
        ListMethod::Values,
    ];

    pub fn is_dict_method(self) -> bool {
        ListMethod::DICT.contains(&self)
    }

    /// The number of arguments the method takes.
    pub fn arity(self) -> usize {
        match self {
            ListMethod::Insert => 2,
            ListMethod::Reverse
            | ListMethod::Sort
            | ListMethod::Keys
            | ListMethod::Values
            | ListMethod::Items => 0,
            _ => 1,
        }
    }

    pub const ALL: [ListMethod; 7] = [
        ListMethod::Append,
        ListMethod::Count,
        ListMethod::Index,
        ListMethod::Insert,
        ListMethod::Remove,
        ListMethod::Reverse,
        ListMethod::Sort,
    ];

    pub fn from_name(name: &str) -> Option<ListMethod> {
        ListMethod::ALL
            .into_iter()
            .chain(ListMethod::DICT)
            .find(|m| m.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            ListMethod::Append => "append",
            ListMethod::Insert => "insert",
            ListMethod::Remove => "remove",
            ListMethod::Index => "index",
            ListMethod::Count => "count",
            ListMethod::Reverse => "reverse",
            ListMethod::Sort => "sort",
            ListMethod::Keys => "keys",
            ListMethod::Values => "values",
            ListMethod::Items => "items",
            ListMethod::HasKey => "has_key",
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
    /// A float literal (dynamic mode), as written.
    Float {
        text: String,
    },
    /// A long integer literal (dynamic mode), as written.
    Long {
        text: String,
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
    /// `eval(args)` or, with `input`, `input(args)` (dynamic mode, D39):
    /// the evaluator sees the current scope's variables, which the code
    /// generator lists, then `names`, which are functions and names from
    /// `from ... import`, and the imported built-in `modules`.
    Eval {
        input: bool,
        args: Vec<Expr>,
        names: Vec<(String, Expr)>,
        modules: Vec<String>,
    },
    /// In a program with `exec` (0.14.0, D55): `exec code in g, l`,
    /// `execfile(...)`, `eval(...)` and `input(...)`, run by the interpreter
    /// in the current scope's namespaces (or the dictionaries given).
    Exec {
        mode: ExecMode,
        args: Vec<Expr>,
    },
    /// A built-in module as a value (dynamic mode, 0.10.0).
    ModuleValue {
        name: String,
    },
    /// `dir()` with no argument (dynamic mode): the sorted names bound in
    /// the current scope. `fixed` holds names that are always bound there
    /// but are not variables: `__name__`, functions and imported names.
    DirScope {
        fixed: Vec<String>,
    },
    /// A list display.
    List {
        items: Vec<Expr>,
    },
    /// `seq[index]` on a list or a string.
    Index {
        seq: Box<Expr>,
        index: Box<Expr>,
    },
    /// `seq[lower:upper]` on a list or a string.
    Slice {
        seq: Box<Expr>,
        lower: Option<Box<Expr>>,
        upper: Option<Box<Expr>>,
    },
    /// `object.name` (dynamic mode).
    Attr {
        object: Box<Expr>,
        name: String,
    },
    /// Calling a value: a class, a function value or a bound method
    /// (dynamic mode).
    CallValue {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `receiver.name(args)` checked at run time (dynamic mode): list and
    /// dictionary methods, or methods of an instance.
    CallMethod {
        receiver: Box<Expr>,
        name: String,
        args: Vec<Expr>,
    },
    /// A function used as a value (dynamic mode); a lambda's name is
    /// empty.
    FuncRef {
        index: usize,
        name: String,
    },
    /// A built-in function used as a value (dynamic mode): `len`, or a
    /// built-in module's function, `string.upper`.
    BuiltinRef {
        name: String,
    },
    /// Dynamic mode: a name that is never bound where it is read, or a
    /// function called before its `def` runs; evaluating it raises
    /// `NameError`, as in 1.0.1.
    NameError {
        name: String,
    },
    /// A built-in module's function, by qualified name (`string.atoi`).
    ModuleCall {
        name: String,
        args: Vec<Expr>,
    },
    /// A built-in module's constant (`string.digits`, `sys.argv`).
    ModuleAttr {
        name: String,
    },
    MethodCall {
        receiver: Box<Expr>,
        method: ListMethod,
        args: Vec<Expr>,
    },
    /// Backquotes: the value's string representation.
    Repr {
        value: Box<Expr>,
    },
    /// A tuple display (dynamic mode only).
    Tuple {
        items: Vec<Expr>,
    },
    /// A dictionary display (dynamic mode only).
    Dict {
        pairs: Vec<(Expr, Expr)>,
    },
}

impl Expr {
    /// The direct subexpressions, in evaluation order.
    pub fn children(&self) -> Vec<&Expr> {
        match &self.kind {
            ExprKind::Int { .. }
            | ExprKind::Float { .. }
            | ExprKind::Long { .. }
            | ExprKind::FuncRef { .. }
            | ExprKind::BuiltinRef { .. }
            | ExprKind::NameError { .. }
            | ExprKind::ModuleAttr { .. }
            | ExprKind::Str { .. }
            | ExprKind::NoneValue
            | ExprKind::DirScope { .. }
            | ExprKind::ModuleValue { .. }
            | ExprKind::Var { .. } => Vec::new(),
            ExprKind::Unary { operand, .. }
            | ExprKind::Not { operand }
            | ExprKind::Attr {
                object: operand, ..
            }
            | ExprKind::Repr { value: operand } => vec![operand],
            ExprKind::CallValue {
                callee: first,
                args,
            }
            | ExprKind::CallMethod {
                receiver: first,
                args,
                ..
            } => {
                let mut v = vec![&**first];
                v.extend(args.iter());
                v
            }
            ExprKind::Binary { left, right, .. } | ExprKind::BoolOp { left, right, .. } => {
                vec![left, right]
            }
            ExprKind::Compare { first, rest } => {
                let mut v = vec![first.as_ref()];
                v.extend(rest.iter().map(|(_, e)| e));
                v
            }
            ExprKind::CallFunction { args, .. }
            | ExprKind::ModuleCall { args, .. }
            | ExprKind::CallBinding { args, .. }
            | ExprKind::CallBuiltin { args, .. }
            | ExprKind::List { items: args }
            | ExprKind::Tuple { items: args } => args.iter().collect(),
            ExprKind::Eval { args, names, .. } => {
                args.iter().chain(names.iter().map(|(_, e)| e)).collect()
            }
            ExprKind::Exec { args, .. } => args.iter().collect(),
            ExprKind::Dict { pairs } => pairs.iter().flat_map(|(k, v)| [k, v]).collect(),
            ExprKind::Index { seq, index } => vec![seq, index],
            ExprKind::Slice { seq, lower, upper } => {
                let mut v = vec![seq.as_ref()];
                v.extend(lower.iter().map(|e| e.as_ref()));
                v.extend(upper.iter().map(|e| e.as_ref()));
                v
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                let mut v = vec![receiver.as_ref()];
                v.extend(args.iter());
                v
            }
        }
    }

    pub fn children_mut(&mut self) -> Vec<&mut Expr> {
        match &mut self.kind {
            ExprKind::Int { .. }
            | ExprKind::Float { .. }
            | ExprKind::Long { .. }
            | ExprKind::FuncRef { .. }
            | ExprKind::BuiltinRef { .. }
            | ExprKind::NameError { .. }
            | ExprKind::ModuleAttr { .. }
            | ExprKind::Str { .. }
            | ExprKind::NoneValue
            | ExprKind::DirScope { .. }
            | ExprKind::ModuleValue { .. }
            | ExprKind::Var { .. } => Vec::new(),
            ExprKind::Unary { operand, .. }
            | ExprKind::Not { operand }
            | ExprKind::Attr {
                object: operand, ..
            }
            | ExprKind::Repr { value: operand } => vec![operand],
            ExprKind::CallValue {
                callee: first,
                args,
            }
            | ExprKind::CallMethod {
                receiver: first,
                args,
                ..
            } => {
                let mut v = vec![&mut **first];
                v.extend(args.iter_mut());
                v
            }
            ExprKind::Binary { left, right, .. } | ExprKind::BoolOp { left, right, .. } => {
                vec![left, right]
            }
            ExprKind::Compare { first, rest } => {
                let mut v = vec![first.as_mut()];
                v.extend(rest.iter_mut().map(|(_, e)| e));
                v
            }
            ExprKind::CallFunction { args, .. }
            | ExprKind::ModuleCall { args, .. }
            | ExprKind::CallBinding { args, .. }
            | ExprKind::CallBuiltin { args, .. }
            | ExprKind::List { items: args }
            | ExprKind::Tuple { items: args } => args.iter_mut().collect(),
            ExprKind::Eval { args, names, .. } => args
                .iter_mut()
                .chain(names.iter_mut().map(|(_, e)| e))
                .collect(),
            ExprKind::Exec { args, .. } => args.iter_mut().collect(),
            ExprKind::Dict { pairs } => pairs.iter_mut().flat_map(|(k, v)| [k, v]).collect(),
            ExprKind::Index { seq, index } => vec![seq, index],
            ExprKind::Slice { seq, lower, upper } => {
                let mut v = vec![seq.as_mut()];
                v.extend(lower.iter_mut().map(|e| e.as_mut()));
                v.extend(upper.iter_mut().map(|e| e.as_mut()));
                v
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                let mut v = vec![receiver.as_mut()];
                v.extend(args.iter_mut());
                v
            }
        }
    }
}

/// What an [`ExprKind::Exec`] runs (0.14.0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecMode {
    /// The `exec` statement: code, then optional globals and locals.
    Exec,
    /// `execfile(name, globals, locals)`.
    File,
    /// `eval(code, globals, locals)`.
    Eval,
    /// `input(prompt)`.
    Input,
}
