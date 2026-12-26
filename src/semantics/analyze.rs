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
//! - built-ins, list methods and bindings (fixed signatures);
//! - list displays (every item has the list's item type).
//!
//! Types are structural: a slot is `int`, `str`, `None` or `list of` another
//! slot, so `[]` gets a list type whose item type is filled in later, for
//! example by an `append`. Indexing, slicing, `len()`, `in` and `for` work
//! on both strings and lists; each is kept as a deferred constraint until
//! the sequence's type is known.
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
use super::modules;
use super::tir::{self, Builtin, GlobalStorage, ListMethod, VarRef};

const MODULE_SCOPE: &str = "<module>";

/// Analyzes a parsed module in [`tir::Mode::Auto`]: typed when the
/// program fits the typed profile, dynamic otherwise.
pub fn analyze<O: Observer>(
    module: &ast::Module,
    bindings: &BindingSet,
    observer: &mut O,
) -> Result<tir::TypedModule, Diagnostics> {
    analyze_with(module, bindings, tir::Mode::Auto, observer)
}

/// Diagnostics that only say the program does not fit the typed profile;
/// in auto mode they send the program to dynamic mode instead.
/// Python 1.0.1's built-in exceptions (`Python/bltinmodule.c`,
/// `initerrors`): string objects that hold their own names.
/// Methods of objects only dynamic mode has: files (`Objects/fileobject.c`),
/// regex objects (`Modules/regexmodule.c`) and arrays
/// (`Modules/arraymodule.c`).
const FILE_METHODS: &[&str] = &[
    "match",
    "search",
    "group",
    "byteswap",
    "fromfile",
    "fromlist",
    "fromstring",
    "tofile",
    "tolist",
    "tostring",
    "close",
    "flush",
    "fileno",
    "isatty",
    "read",
    "readline",
    "readlines",
    "seek",
    "tell",
    "write",
    "writelines",
];

pub const BUILTIN_EXCEPTIONS: &[&str] = &[
    "AccessError",
    "AttributeError",
    "ConflictError",
    "EOFError",
    "IOError",
    "ImportError",
    "IndexError",
    "KeyError",
    "KeyboardInterrupt",
    "MemoryError",
    "NameError",
    "OverflowError",
    "RuntimeError",
    "SyntaxError",
    "SystemError",
    "SystemExit",
    "TypeError",
    "ValueError",
    "ZeroDivisionError",
];

/// E308 and E309 are here because 1.0.1 raises `NameError` at run time,
/// which a program may catch: dynamic mode compiles them to that error,
/// with a warning.
const DYNAMIC_FALLBACK: &[&str] = &[
    "E401", "E402", "E403", "E404", "E405", "E310", "E410", "E308", "E309",
];

/// Analyzes a parsed module in the given mode (decision D27).
pub fn analyze_with<O: Observer>(
    module: &ast::Module,
    bindings: &BindingSet,
    mode: tir::Mode,
    observer: &mut O,
) -> Result<tir::TypedModule, Diagnostics> {
    match mode {
        tir::Mode::Typed => analyze_once(module, bindings, false, None, observer),
        tir::Mode::Dynamic => analyze_once(
            module,
            bindings,
            true,
            Some("dynamic mode was requested".to_string()),
            observer,
        ),
        tir::Mode::Auto => match analyze_once(module, bindings, false, None, observer) {
            Ok(m) => Ok(m),
            Err(d) if !d.is_empty() && d.iter().all(|x| DYNAMIC_FALLBACK.contains(&x.code)) => {
                let first = d.iter().next().expect("not empty");
                let reason = format!(
                    "the program does not fit the typed profile: {} (line {})",
                    first.message, first.span.line
                );
                analyze_once(module, bindings, true, Some(reason), observer)
            }
            // The program needs dynamic mode anyway: its real errors are
            // the ones dynamic mode finds, without typed mode's noise.
            Err(d) if d.iter().any(|x| x.code == "E410") => analyze_once(
                module,
                bindings,
                true,
                Some("the program needs the dynamic runtime".to_string()),
                observer,
            ),
            Err(d) => Err(d),
        },
    }
}

fn analyze_once<O: Observer>(
    module: &ast::Module,
    bindings: &BindingSet,
    dynamic: bool,
    reason: Option<String>,
    observer: &mut O,
) -> Result<tir::TypedModule, Diagnostics> {
    let mut a = Analyzer::new(module, bindings, dynamic);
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
    observer.on_event(CompilerEvent::RepresentationSelected {
        subject: "program".into(),
        representation: if dynamic {
            "dynamic mode: every value is a pyxidize_rt::value::Value checked at run time".into()
        } else {
            "typed mode: every name has one inferred Rust type".into()
        },
        reason: reason.unwrap_or_else(|| "every name has exactly one inferred type".into()),
        location: None,
    });
    a.emit_events(&typed, observer);
    Ok(typed)
}

// ---------------------------------------------------------------------------
// Inference slots

/// The outermost shape of a slot's type. A list's item type is another
/// slot, so list types are solved structurally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    Int,
    Str,
    None,
    List(usize),
    /// Dynamic mode: any value.
    Value,
}

impl Shape {
    fn same_kind(self, other: Shape) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

#[derive(Clone, Debug)]
struct Slot {
    parent: usize,
    ty: Option<Shape>,
    /// Why the slot has its type, for diagnostics and events.
    origin: String,
}

/// What a sequence constraint is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SeqRole {
    /// `seq[i]`: the item is a str for a str, the item type for a list.
    Index,
    /// `for x in seq`.
    Iter,
    /// `x in seq`: for a str, `x` must be a str (of length 1 at run time).
    Member,
    /// `len(seq)` and `seq[i:j]`: only needs a sequence.
    Any,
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
    /// The value must be a str or a list; `item` (if any) is linked to the
    /// sequence's item type once that is known.
    Seq {
        seq: usize,
        item: Option<usize>,
        role: SeqRole,
        span: Span,
        what: String,
    },
}

// ---------------------------------------------------------------------------
// Collected scope information

struct FuncInfo<'m> {
    def: &'m ast::FuncDef,
    /// `Class.method` for a method, otherwise the function's name.
    qual: String,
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
    /// Dynamic mode (decision D27): every slot is a `Value`.
    dynamic: bool,
    /// Dynamic mode: (scope, name) of variables that may be read before
    /// assignment, stored as checked `Option`s.
    maybe_unassigned: HashSet<(String, String)>,
    /// Scopes that call `dir()` with no argument: their variables are all
    /// stored as checked, so the call can see which are bound.
    dir_scopes: HashSet<String>,
    /// A function calls `eval` or `input`: every module variable is stored
    /// in the shared globals, so that the evaluator can see it.
    eval_in_function: bool,
    /// The module defines classes, so a method call or attribute may be on
    /// an instance.
    has_classes: bool,
    /// Built-in modules brought in by `import m`.
    module_aliases: HashSet<String>,
    /// Names brought in by `from m import name`: name -> `m.name`.
    from_names: HashMap<String, String>,
    /// Each `lambda` (by the address of its definition in the tree) and the
    /// index of the function it is registered as.
    lambda_index: HashMap<*const ast::FuncDef, usize>,
    /// Dynamic mode: a `def` that binds a variable when it runs (D50): a
    /// function defined twice, inside a block or inside a function, or
    /// whose name is also assigned. Registered as `name.defN`.
    lifted: HashMap<*const ast::FuncDef, usize>,
    /// Each class's namespace (0.11.0): the names its body binds, each kept
    /// in a hidden variable `N:name` of the enclosing scope until the class
    /// is made.
    class_ns: HashMap<*const ast::ClassDef, Vec<(String, String)>>,
    /// The namespaces of the class bodies being lowered, innermost last.
    class_frames: Vec<HashMap<String, String>>,
    /// While lowering a function: the names its `global` statements so far
    /// have declared.
    active_globals: HashSet<String>,
    /// The program's own modules (0.12.0), found from the linker's
    /// `m.__import__` functions: their names are module values.
    own_modules: HashSet<String>,
    /// The program imports `__main__` (0.12.0).
    main_imported: bool,
    /// The program has an `access` statement (0.13.0).
    uses_access: bool,
    /// The program has `exec` or `execfile` (0.14.0).
    uses_exec: bool,
    /// Modules imported but found nowhere (0.14.0, W311).
    missing_modules: HashSet<String>,
    /// Scopes that run `exec` or `execfile` (0.14.0).
    exec_scopes: HashSet<String>,
    /// Built-in modules imported anywhere (0.14.0, for `sys.modules`).
    imported_modules: std::collections::BTreeSet<String>,
    /// Imported names that the module also assigns (0.12.0): plain module
    /// variables, which the import statement sets.
    rebound_imports: HashMap<String, String>,
}

fn is_const_true(e: &tir::Expr) -> bool {
    match &e.kind {
        tir::ExprKind::Int { value } => *value != 0,
        tir::ExprKind::Str { value } => !value.is_empty(),
        _ => false,
    }
}

impl<'m> Analyzer<'m> {
    fn new(module: &'m ast::Module, bindings: &'m BindingSet, dynamic: bool) -> Self {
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
            dynamic,
            maybe_unassigned: HashSet::new(),
            dir_scopes: HashSet::new(),
            eval_in_function: false,
            has_classes: false,
            module_aliases: HashSet::new(),
            from_names: HashMap::new(),
            lambda_index: HashMap::new(),
            lifted: HashMap::new(),
            class_ns: HashMap::new(),
            class_frames: Vec::new(),
            active_globals: HashSet::new(),
            main_imported: false,
            uses_access: false,
            uses_exec: false,
            missing_modules: HashSet::new(),
            exec_scopes: HashSet::new(),
            imported_modules: std::collections::BTreeSet::new(),
            rebound_imports: HashMap::new(),
            own_modules: module
                .body
                .iter()
                .filter_map(|s| match &s.kind {
                    ast::StmtKind::FuncDef(d) => {
                        d.name.id.strip_suffix(".__import__").map(str::to_string)
                    }
                    _ => None,
                })
                .collect(),
        }
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) {
        self.diags.push(Diagnostic::error(code, message, span));
    }

    fn unsupported(&mut self, construct: &str, code: &'static str, span: Span, note: &str) {
        let mut d = Diagnostic::error(
            code,
            format!("{construct}: valid Python 1.0.1, but outside the Pyxidize profile"),
            span,
        );
        if !note.is_empty() {
            d = d.with_note(note);
        }
        self.diags.push(d);
        self.unsupported.push((construct.to_string(), code, span));
    }

    /// A construct that only dynamic mode compiles. In auto mode this sends
    /// the program to dynamic mode; in typed mode it is an error.
    /// [1.0.1] compile.c com_access_stmt: the mode bits of an `access`
    /// statement's types. A word other than `public`, `protected`,
    /// `private`, `read` and `write` is W310 (1.0.1 prints "bad access
    /// type" when it compiles) and counts as nothing.
    fn access_mode(&mut self, types: &[Vec<ast::Name>]) -> i64 {
        let mut mode = 0;
        for words in types {
            let (mut r, mut w, mut p) = (false, false, 0);
            for word in words {
                match word.id.as_str() {
                    "public" => p = 0,
                    "protected" => p = 1,
                    "private" => p = 2,
                    "read" => r = true,
                    "write" => w = true,
                    other => self.diags.push(
                        Diagnostic::warning("W310", format!("bad access type `{other}`"), word.span)
                            .with_note("Python 1.0.1 ignores it too: use public, protected, private, read and write"),
                    ),
                }
            }
            if !r && !w {
                r = true;
                w = true;
            }
            let shift = [0, 3, 6][p];
            if r {
                mode |= 0o4 << shift;
            }
            if w {
                mode |= 0o2 << shift;
            }
        }
        mode
    }

    fn needs_dynamic(&mut self, construct: &str, span: Span) {
        self.diags.push(
            Diagnostic::error(
                "E410",
                format!(
                    "the dynamic runtime is needed for {construct}, but typed mode was requested"
                ),
                span,
            )
            .with_note("compile in auto or dynamic mode (the default is auto)"),
        );
    }

    fn emit_unsupported<O: Observer>(&mut self, observer: &mut O) {
        for (construct, code, span) in self.unsupported.drain(..) {
            observer.on_event(CompilerEvent::UnsupportedConstruct {
                reason: format!("{construct}: valid Python 1.0.1, but outside the Pyxidize profile"),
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
            ty: if self.dynamic {
                Some(Shape::Value)
            } else {
                None
            },
            origin: String::new(),
        });
        id
    }

    fn concrete(&mut self, ty: ValueType, origin: String) -> usize {
        let shape = match ty {
            ValueType::Int => Shape::Int,
            ValueType::Str => Shape::Str,
            ValueType::None => Shape::None,
            ValueType::List(item) => Shape::List(self.concrete(*item, origin.clone())),
            ValueType::Value => Shape::Value,
        };
        self.with_shape(shape, origin)
    }

    fn with_shape(&mut self, shape: Shape, origin: String) -> usize {
        let shape = if self.dynamic { Shape::Value } else { shape };
        let id = self.new_slot();
        self.slots[id].ty = Some(shape);
        self.slots[id].origin = origin;
        id
    }

    /// A new slot holding a list whose items are in `item`.
    fn list_of(&mut self, item: usize, origin: String) -> usize {
        self.with_shape(Shape::List(item), origin)
    }

    fn find(&mut self, mut s: usize) -> usize {
        while self.slots[s].parent != s {
            let grand = self.slots[self.slots[s].parent].parent;
            self.slots[s].parent = grand;
            s = grand;
        }
        s
    }

    fn shape(&mut self, s: usize) -> Option<Shape> {
        let r = self.find(s);
        self.slots[r].ty
    }

    /// The complete type of a slot, or `None` while any part is unknown.
    fn ty(&mut self, s: usize) -> Option<ValueType> {
        self.ty_depth(s, 0)
    }

    fn ty_depth(&mut self, s: usize, depth: usize) -> Option<ValueType> {
        if depth > 64 {
            return None;
        }
        Some(match self.shape(s)? {
            Shape::Int => ValueType::Int,
            Shape::Str => ValueType::Str,
            Shape::None => ValueType::None,
            Shape::List(item) => ValueType::list(self.ty_depth(item, depth + 1)?),
            Shape::Value => ValueType::Value,
        })
    }

    /// How a slot's type reads in a diagnostic; `?` marks unknown parts.
    fn type_name(&mut self, s: usize) -> String {
        self.type_name_depth(s, 0)
    }

    fn type_name_depth(&mut self, s: usize, depth: usize) -> String {
        if depth > 64 {
            return "...".into();
        }
        match self.shape(s) {
            None => "?".into(),
            Some(Shape::Int) => "int".into(),
            Some(Shape::Str) => "str".into(),
            Some(Shape::None) => "None".into(),
            Some(Shape::List(item)) => format!("list of {}", self.type_name_depth(item, depth + 1)),
            Some(Shape::Value) => "value".into(),
        }
    }

    /// Whether the root `root` appears inside the type of `s`.
    fn occurs(&mut self, root: usize, s: usize) -> bool {
        let r = self.find(s);
        if r == root {
            return true;
        }
        match self.slots[r].ty {
            Some(Shape::List(item)) => self.occurs(root, item),
            _ => false,
        }
    }

    fn origin(&mut self, s: usize) -> String {
        let r = self.find(s);
        self.slots[r].origin.clone()
    }

    /// Joins two slots. `context` describes where, for the error message.
    fn unify(&mut self, a: usize, b: usize, span: Span, context: &str) -> bool {
        if self.dynamic {
            return true;
        }
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return true;
        }
        match (self.slots[ra].ty, self.slots[rb].ty) {
            (Some(Shape::List(ia)), Some(Shape::List(ib))) => {
                self.slots[rb].parent = ra;
                self.unify(ia, ib, span, context)
            }
            (Some(sa), Some(sb)) if !sa.same_kind(sb) => {
                let ta = self.type_name(ra);
                let tb = self.type_name(rb);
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
                    "typed mode gives every variable, parameter and result exactly one type",
                );
                self.diags.push(d);
                false
            }
            (None, Some(_)) => {
                if self.occurs(ra, rb) {
                    self.infinite_type(span, context);
                    return false;
                }
                self.slots[ra].parent = rb;
                true
            }
            (Some(_), None) => {
                if self.occurs(rb, ra) {
                    self.infinite_type(span, context);
                    return false;
                }
                self.slots[rb].parent = ra;
                true
            }
            _ => {
                self.slots[rb].parent = ra;
                true
            }
        }
    }

    fn infinite_type(&mut self, span: Span, context: &str) {
        self.diags.push(
            Diagnostic::error(
                "E401",
                format!("type conflict in {context}: a list cannot contain itself"),
                span,
            )
            .with_note("typed mode needs every list to hold values of one finite type"),
        );
    }

    fn require(&mut self, slot: usize, ty: ValueType, origin: String, span: Span, context: &str) {
        let c = self.concrete(ty, origin);
        self.unify(slot, c, span, context);
    }

    // ----- phase 1: collect functions and scopes -----------------------------

    fn collect(&mut self) {
        let module = self.module;
        // [1.0.1] exec'd code reads and writes the module's variables by
        // name: they are all shared, as for `import __main__` (0.14.0).
        if self.dynamic && ast::uses_exec(&module.body) {
            self.uses_exec = true;
            self.eval_in_function = true;
            self.main_imported = true;
        }
        // Dynamic mode: which module-level `def`s are plain functions and
        // which bind a variable (D50).
        let mut static_defs: HashSet<*const ast::FuncDef> = HashSet::new();
        if self.dynamic {
            let mut all = Vec::new();
            defs_in_block(&module.body, &mut all);
            let mut assigned = Vec::new();
            collect_assigned(&module.body, &mut assigned);
            let mut declared = HashSet::new();
            globals_declared(&module.body, &mut declared);
            // A module with an `access` statement keeps every `def` as code
            // that binds a variable (0.13.0).
            let has_access = ast::has_access(&module.body);
            for stmt in &module.body {
                if let ast::StmtKind::FuncDef(def) = &stmt.kind {
                    let name = &def.name.id;
                    // The linker's functions (`m.__body__`, a module's plain
                    // `m.f`) stay plain: the linker decided for them.
                    if (!has_access || name.contains('.'))
                        && all.iter().filter(|d| d.name.id == *name).count() == 1
                        && !assigned.iter().any(|n| n.id == *name)
                        && !declared.contains(name)
                    {
                        static_defs.insert(def as *const ast::FuncDef);
                    }
                }
            }
            for def in all {
                if !static_defs.contains(&(def as *const ast::FuncDef)) {
                    self.lift_def(def);
                }
            }
        }
        // Functions.
        for stmt in &module.body {
            match &stmt.kind {
                ast::StmtKind::FuncDef(def) if self.dynamic => {
                    if static_defs.contains(&(def as *const ast::FuncDef)) {
                        self.register_function(def);
                    }
                }
                ast::StmtKind::FuncDef(def) => self.register_function(def),
                ast::StmtKind::ClassDef(class) if !self.dynamic => self.register_class(class),
                ast::StmtKind::Import { .. } | ast::StmtKind::FromImport { .. } => {
                    self.register_import(stmt);
                }
                ast::StmtKind::If { .. }
                | ast::StmtKind::While { .. }
                | ast::StmtKind::For { .. }
                | ast::StmtKind::Try { .. } => {
                    self.reject_nested_defs(std::slice::from_ref(stmt), true);
                }
                _ => {}
            }
        }
        // Dynamic mode: classes anywhere in the module's code, in blocks
        // and inside other classes.
        if self.dynamic {
            let mut classes = Vec::new();
            classes_in_block(&module.body, &mut classes);
            for class in classes {
                self.register_class(class);
            }
        }
        // Inside functions (and the functions defined there, as they are
        // added): in dynamic mode every `def` binds a local variable.
        let mut i = 0;
        while i < self.funcs.len() {
            let body = &self.funcs[i].def.body;
            if self.dynamic {
                let mut inner = Vec::new();
                defs_in_block(body, &mut inner);
                for def in inner {
                    self.lift_def(def);
                }
                let mut classes = Vec::new();
                classes_in_block(body, &mut classes);
                for class in classes {
                    self.register_class(class);
                }
            }
            self.reject_nested_defs(body, false);
            i += 1;
        }
        // Lambdas, anywhere: each is a function of its own.
        let mut lambdas = Vec::new();
        lambdas_in_block(&module.body, &mut lambdas);
        for (n, def) in lambdas.into_iter().enumerate() {
            let index = self.funcs.len();
            self.register_def(def, None, Some(format!("lambda.{}", n + 1)));
            if self.funcs.len() > index {
                self.lambda_index.insert(def as *const ast::FuncDef, index);
            }
        }
        // Module variables: names assigned at module level, in order.
        let mut names = Vec::new();
        collect_assigned(&module.body, &mut names);
        // [1.0.1] `import m` binds the name `m` like an assignment: one the
        // module also assigns (`except ImportError: struct = None`) is an
        // ordinary variable in dynamic mode (0.12.0).
        if self.uses_exec {
            // exec'd code sees imported names as the module's variables
            // (0.14.0): every import binds one.
            let mut imported: Vec<String> = self
                .module_aliases
                .iter()
                .chain(self.from_names.keys())
                .cloned()
                .collect();
            imported.sort();
            for n in imported {
                if !names.iter().any(|x| x.id == n) {
                    names.push(ast::Name {
                        id: n,
                        span: Span::default(),
                    });
                }
            }
        }
        if self.dynamic {
            for n in &names {
                if self.module_aliases.remove(&n.id) {
                    self.rebound_imports.insert(n.id.clone(), n.id.clone());
                } else if let Some(q) = self.from_names.remove(&n.id) {
                    self.rebound_imports.insert(n.id.clone(), q);
                }
            }
        }
        self.add_lifted_names(&module.body, &mut names);
        for name in names {
            self.add_module_var(&name.id, name.span);
        }
        for (hidden, span) in self.hidden_names(&module.body) {
            self.add_module_var(&hidden, span);
        }
        // Function scopes.
        for i in 0..self.funcs.len() {
            self.collect_function_scope(i);
        }
        // A module of the program's own is an object whose attributes can
        // be read and set by name (0.12.0): its variables are shared.
        for mv in &self.module_vars {
            if let Some((m, _)) = mv.name.split_once('.')
                && self.own_modules.contains(m)
            {
                self.shared.insert(mv.name.clone());
            }
        }
    }

    fn register_class(&mut self, class: &'m ast::ClassDef) {
        self.has_classes = true;
        if self.dynamic {
            // 1.0.1 runs a class body as code with its own namespace: any
            // statement may appear, and every `def` in it, in blocks too,
            // binds a method name in that namespace.
            let mut defs = Vec::new();
            defs_in_block(&class.body, &mut defs);
            for def in defs {
                let index = self.funcs.len();
                let mut qual = format!("{}.{}", class.name.id, def.name.id);
                if self.func_index.contains_key(&qual) {
                    qual = format!("{qual}.def{}", self.lifted.len() + 1);
                }
                self.register_def(def, Some(&class.name.id), Some(qual));
                if self.funcs.len() > index {
                    self.lifted.insert(def as *const ast::FuncDef, index);
                }
            }
            let id = self.class_ns.len() + 1;
            let mut names = Vec::new();
            collect_assigned(&class.body, &mut names);
            let mut defs = Vec::new();
            defs_in_block(&class.body, &mut defs);
            for def in defs {
                if !names.iter().any(|n| n.id == def.name.id) {
                    names.push(def.name.clone());
                }
            }
            let ns = names
                .into_iter()
                .map(|n| {
                    let hidden = format!("{id}:{}", n.id);
                    (n.id, hidden)
                })
                .collect();
            self.class_ns.insert(class as *const ast::ClassDef, ns);
            return;
        }
        for s in &class.body {
            match &s.kind {
                ast::StmtKind::FuncDef(def) => self.register_def(def, Some(&class.name.id), None),
                ast::StmtKind::Assign { targets, .. }
                    if targets
                        .iter()
                        .all(|t| matches!(t, ast::Target::Name { .. })) => {}
                ast::StmtKind::Pass => {}
                ast::StmtKind::Expr { value }
                    if matches!(value.kind, ast::ExprKind::Str { .. }) => {}
                _ => self.needs_dynamic("statements in a class body", s.span),
            }
        }
    }

    /// The hidden variables that hold the namespaces of a block's classes,
    /// and of the classes inside them.
    fn hidden_names(&self, stmts: &'m [ast::Stmt]) -> Vec<(String, Span)> {
        let mut classes = Vec::new();
        classes_in_block(stmts, &mut classes);
        let mut out = Vec::new();
        for class in classes {
            if let Some(ns) = self.class_ns.get(&(class as *const ast::ClassDef)) {
                out.extend(ns.iter().map(|(_, h)| (h.clone(), class.name.span)));
            }
        }
        out
    }

    /// The names that a block's lifted `def`s bind, after its assigned names.
    fn add_lifted_names(&self, stmts: &'m [ast::Stmt], names: &mut Vec<ast::Name>) {
        let mut defs = Vec::new();
        defs_in_block(stmts, &mut defs);
        for def in defs {
            if self.lifted.contains_key(&(def as *const ast::FuncDef))
                && !names.iter().any(|n| n.id == def.name.id)
            {
                names.push(def.name.clone());
            }
        }
    }

    /// [1.0.1] import.c: a module found nowhere is `ImportError` when the
    /// import runs (0.14.0, W311), so `try: import m` / `except ImportError`
    /// works.
    fn missing_module(&mut self, name: &str, span: Span) {
        if !self.dynamic {
            self.needs_dynamic(&format!("importing `{name}`, a module found nowhere"), span);
            return;
        }
        if self.missing_modules.insert(name.to_string()) {
            self.diags.push(
                Diagnostic::warning("W311", format!("module `{name}` not found"), span)
                    .with_note("importing it raises ImportError at run time, as in Python 1.0.1 when a module is missing"),
            );
        }
    }

    /// `raise ImportError, 'No module named name'`.
    fn import_error(&mut self, name: &str, span: Span) -> tir::Stmt {
        let slot = self.concrete(ValueType::Str, "an exception".to_string());
        let exc = self.mk(
            tir::ExprKind::Str {
                value: "ImportError".to_string(),
            },
            slot,
            span,
        );
        let slot = self.concrete(ValueType::Str, "an exception value".to_string());
        let value = self.mk(
            tir::ExprKind::Str {
                value: format!("No module named {name}"),
            },
            slot,
            span,
        );
        tir::Stmt {
            kind: tir::StmtKind::Raise {
                exc,
                value: Some(value),
            },
            span,
        }
    }

    /// Statements run in order, as one statement.
    fn block_stmt(&mut self, stmts: Vec<tir::Stmt>, span: Span) -> tir::Stmt {
        let slot = self.concrete(ValueType::Int, "a block".to_string());
        let one = self.mk(tir::ExprKind::Int { value: 1 }, slot, span);
        tir::Stmt {
            kind: tir::StmtKind::If {
                branches: vec![(one, stmts)],
                orelse: None,
            },
            span,
        }
    }

    /// An import of names that are also assigned (0.12.0): it sets each
    /// one, to the module or to the module's member.
    fn bind_imports(&mut self, names: Vec<&ast::Name>, ctx: Ctx, span: Span) -> Option<tir::Stmt> {
        let mut stmts = Vec::new();
        for n in names {
            let q = self.rebound_imports[&n.id].clone();
            let slot = self.new_slot();
            let value = if q == n.id {
                self.mk(tir::ExprKind::ModuleValue { name: q }, slot, n.span)
            } else if matches!(modules::member(&q), Some(modules::Member::Const)) {
                self.mk(tir::ExprKind::ModuleAttr { name: q }, slot, n.span)
            } else {
                self.mk(tir::ExprKind::BuiltinRef { name: q }, slot, n.span)
            };
            let target = ast::Target::Name { name: n.clone() };
            if let Some(target) = self.lower_target(&target, &value, ctx) {
                stmts.push(tir::Stmt {
                    kind: tir::StmtKind::Assign {
                        targets: vec![target],
                        value,
                    },
                    span,
                });
            }
        }
        match stmts.len() {
            0 => None,
            1 => stmts.pop(),
            _ => {
                let slot = self.concrete(ValueType::Int, "an import".to_string());
                let one = self.mk(tir::ExprKind::Int { value: 1 }, slot, span);
                Some(tir::Stmt {
                    kind: tir::StmtKind::If {
                        branches: vec![(one, stmts)],
                        orelse: None,
                    },
                    span,
                })
            }
        }
    }

    /// A `def` that binds a variable when it runs (D50).
    fn lift_def(&mut self, def: &'m ast::FuncDef) {
        if self.lifted.contains_key(&(def as *const ast::FuncDef)) {
            return;
        }
        let index = self.funcs.len();
        let qual = format!("{}.def{}", def.name.id, self.lifted.len() + 1);
        self.register_def(def, None, Some(qual));
        if self.funcs.len() > index {
            self.lifted.insert(def as *const ast::FuncDef, index);
        }
    }

    fn register_function(&mut self, def: &'m ast::FuncDef) {
        self.register_def(def, None, None);
    }

    /// A function, or with `class` a method, which is registered under
    /// `Class.method` and so cannot be called by its bare name. A lambda
    /// comes with its own `lambda.N` name.
    fn register_def(&mut self, def: &'m ast::FuncDef, class: Option<&str>, lambda: Option<String>) {
        let qual = match (class, lambda) {
            (_, Some(q)) => q,
            (Some(c), None) => format!("{c}.{}", def.name.id),
            (None, None) => def.name.id.clone(),
        };
        let name = &qual;
        if self.func_index.contains_key(name) {
            if class.is_none() && !self.dynamic {
                self.needs_dynamic("a function defined twice", def.name.span);
            } else {
                self.error(
                    "E301",
                    format!("function `{name}` is defined twice"),
                    def.name.span,
                );
            }
            return;
        }
        if let Some(reason) = self.reserved_reason(name).filter(|_| class.is_none()) {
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
            qual: qual.clone(),
            params,
            locals: Vec::new(),
            local_index,
            globals: HashSet::new(),
            ret,
        });
    }

    /// Why a name cannot be defined or assigned, if it cannot. Built-in
    /// functions can be: a program's own `range` or `len` hides them, as in
    /// 1.0.1 (D44).
    fn reserved_reason(&self, name: &str) -> Option<&'static str> {
        // In dynamic mode an imported name is a variable like any other
        // (0.12.0).
        if !self.dynamic
            && (self.module_aliases.contains(name) || self.from_names.contains_key(name))
        {
            return Some("it is an imported name");
        }
        if name == "None" {
            Some("`None` is the built-in None value")
        } else if self.bindings.get(name).is_some() {
            Some("it is a declared Rust binding")
        } else {
            None
        }
    }

    /// `import m` and `from m import ...` of built-in modules: the names
    /// become visible to the whole module. An import inside a function or
    /// a block counts too (D43), though 1.0.1 binds it in that scope only.
    fn register_import(&mut self, stmt: &ast::Stmt) {
        match &stmt.kind {
            ast::StmtKind::Import { names } => {
                for n in names {
                    if n.id == "__main__" {
                        // The program's own names become attributes of a
                        // module object: every module variable is shared.
                        self.eval_in_function = true;
                        self.main_imported = true;
                    }
                    if modules::is_builtin_module(&n.id) {
                        self.imported_modules.insert(n.id.clone());
                        self.module_aliases.insert(n.id.clone());
                    } else {
                        self.missing_module(&n.id, n.span);
                    }
                }
            }
            ast::StmtKind::FromImport { module, names } => {
                if modules::is_builtin_module(&module.id) {
                    self.imported_modules.insert(module.id.clone());
                }
                if !modules::is_builtin_module(&module.id) {
                    self.missing_module(&module.id, module.span);
                } else {
                    match names {
                        Some(names) => {
                            for n in names {
                                let q = format!("{}.{}", module.id, n.id);
                                if modules::member(&q).is_some() {
                                    self.from_names.insert(n.id.clone(), q);
                                } else {
                                    self.error(
                                        "E529",
                                        format!("module `{}` has no `{}`", module.id, n.id),
                                        n.span,
                                    );
                                }
                            }
                        }
                        None => {
                            let prefix = format!("{}.", module.id);
                            for (q, _) in modules::MEMBERS {
                                if let Some(rest) = q.strip_prefix(&prefix) {
                                    self.from_names.insert(rest.to_string(), q.to_string());
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn reject_nested_defs(&mut self, stmts: &[ast::Stmt], conditional: bool) {
        for stmt in stmts {
            match &stmt.kind {
                // Dynamic mode lifts them (D50); typed mode cannot.
                ast::StmtKind::FuncDef(_) if self.dynamic => {}
                ast::StmtKind::FuncDef(def) => {
                    self.needs_dynamic(
                        if conditional {
                            "conditional function definitions"
                        } else {
                            "nested function definitions"
                        },
                        def.header,
                    );
                }
                ast::StmtKind::Import { .. } | ast::StmtKind::FromImport { .. } => {
                    self.register_import(stmt);
                }
                ast::StmtKind::ClassDef(_) if self.dynamic => {}
                ast::StmtKind::ClassDef(class) => {
                    self.needs_dynamic(
                        if conditional {
                            "conditional class definitions"
                        } else {
                            "classes defined inside functions"
                        },
                        class.header,
                    );
                }
                ast::StmtKind::If { branches, orelse } => {
                    for (_, body) in branches {
                        self.reject_nested_defs(body, conditional);
                    }
                    if let Some(body) = orelse {
                        self.reject_nested_defs(body, conditional);
                    }
                }
                ast::StmtKind::While { body, orelse, .. }
                | ast::StmtKind::For { body, orelse, .. } => {
                    self.reject_nested_defs(body, conditional);
                    if let Some(body) = orelse {
                        self.reject_nested_defs(body, conditional);
                    }
                }
                ast::StmtKind::Try {
                    body,
                    handlers,
                    finally,
                } => {
                    self.reject_nested_defs(body, conditional);
                    for h in handlers {
                        self.reject_nested_defs(&h.body, conditional);
                    }
                    if let Some(body) = finally {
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
            // Dynamic mode lifts a `def` whose name is assigned (D50).
            self.needs_dynamic("assigning to a function's name", span);
            return;
        }
        if !self.dynamic && (self.module_aliases.contains(name) || self.from_names.contains_key(name)) {
            self.needs_dynamic("assigning an imported name", span);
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
        // A name stored before its `global` statement is also a local.
        let mut early = HashSet::new();
        stored_before_global(&def.body, &mut HashSet::new(), &mut early);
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
        self.add_lifted_names(&def.body, &mut assigned);
        for (hidden, span) in self.hidden_names(&def.body) {
            assigned.push(ast::Name { id: hidden, span });
        }
        for name in assigned {
            // `m.x = v` and `del m.x` on one of the program's modules (the
            // linker's `m.x`) assign the module's variable, never a local.
            let member = name.id.contains('.') && !name.id.contains(':');
            if globals.contains(&name.id) || member {
                self.add_module_var(&name.id, name.span);
                self.shared.insert(name.id.clone());
                if member || !early.contains(&name.id) {
                    continue;
                }
            }
            if params.contains(&name.id) || self.funcs[index].local_index.contains_key(&name.id) {
                continue;
            }
            if self.func_index.contains_key(&name.id) && !self.dynamic {
                self.needs_dynamic("a local variable named like a function", name.span);
                continue;
            }
            if !self.dynamic
                && (self.module_aliases.contains(&name.id) || self.from_names.contains_key(&name.id))
            {
                self.needs_dynamic("assigning an imported name", name.span);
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
                if r == "eval" || r == "input" {
                    self.eval_in_function = true;
                }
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
                        // [1.0.1] compile.c: `global` applies from where it
                        // appears (see `stored_before_global`).
                        if used.contains(&n.id) && !self.dynamic {
                            self.needs_dynamic(
                                "a `global` statement after a use of the name",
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
                ast::StmtKind::For {
                    target,
                    iter,
                    body,
                    orelse,
                } => {
                    expr_names(iter, used);
                    for e in target.exprs() {
                        expr_names(e, used);
                    }
                    for n in target.names() {
                        used.insert(n.id.clone());
                    }
                    self.scan_globals(body, used, globals);
                    if let Some(body) = orelse {
                        self.scan_globals(body, used, globals);
                    }
                }
                ast::StmtKind::Try {
                    body,
                    handlers,
                    finally,
                } => {
                    self.scan_globals(body, used, globals);
                    for h in handlers {
                        if let Some(spec) = &h.spec {
                            expr_names(spec, used);
                        }
                        if let Some(t) = &h.target {
                            for e in t.exprs() {
                                expr_names(e, used);
                            }
                            for n in t.names() {
                                used.insert(n.id.clone());
                            }
                        }
                        self.scan_globals(&h.body, used, globals);
                    }
                    if let Some(body) = finally {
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
            if let ast::StmtKind::FuncDef(def) = &stmt.kind
                && !self.lifted.contains_key(&(def as *const ast::FuncDef))
            {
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
        if def.varargs && !self.dynamic {
            self.needs_dynamic("`*args` parameters", def.header);
        }
        let mut body = Vec::new();
        self.loop_depth = 0;
        self.active_globals.clear();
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
            qual_name: self.funcs[index].qual.clone(),
            params: Vec::new(),
            locals: Vec::new(),
            returns: ValueType::None,
            body,
            span: def.header,
            falls_off_end,
            varargs: def.varargs,
            exec_locals: false,
        }
    }

    fn scope_name(&self, ctx: Ctx) -> String {
        match ctx {
            Ctx::Module => MODULE_SCOPE.to_string(),
            Ctx::Function(i) => self.funcs[i].qual.clone(),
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
        if let Some(frame) = self.class_frames.last() {
            // A class body sees its own namespace, then the module's names
            // and the built-ins: not an enclosing function's locals.
            if let Some(hidden) = frame.get(name).cloned() {
                return self.resolve_scope_var(&hidden, ctx);
            }
            if let Ctx::Function(i) = ctx
                && self.funcs[i].local_index.contains_key(name)
                && !(self.funcs[i].globals.contains(name) && self.active_globals.contains(name))
            {
                return None;
            }
        }
        self.resolve_scope_var(name, ctx)
    }

    fn resolve_scope_var(&mut self, name: &str, ctx: Ctx) -> Option<(VarRef, usize)> {
        if let Ctx::Function(i) = ctx {
            let f = &self.funcs[i];
            if !(f.globals.contains(name) && self.active_globals.contains(name))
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
        let var = if self.shared.contains(name) || self.eval_in_function {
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
                let mut lowered = Vec::new();
                for t in targets {
                    if let Some(target) = self.lower_target(t, &value, ctx) {
                        lowered.push(target);
                    }
                }
                tir::StmtKind::Assign {
                    targets: lowered,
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
            ast::StmtKind::Global { names } => {
                if let Ctx::Function(_) = ctx {
                    self.active_globals.extend(names.iter().map(|n| n.id.clone()));
                }
                return None;
            }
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
            ast::StmtKind::For {
                target: for_target,
                iter,
                body,
                orelse,
            } if for_target.as_name().is_none() => {
                // `for a, b in pairs:` or `for x.attr in seq:` (dynamic mode).
                if !self.dynamic {
                    self.needs_dynamic(
                        "a `for` loop target other than a name",
                        for_target.span(),
                    );
                }
                let seq = self.lower_expr(iter, ctx);
                let slot = self.new_slot();
                let item = self.mk(tir::ExprKind::NoneValue, slot, seq.span);
                let target = self.lower_target(for_target, &item, ctx)?;
                self.loop_depth += 1;
                let body = self.lower_block(body, ctx);
                self.loop_depth -= 1;
                let orelse = orelse.as_ref().map(|b| self.lower_block(b, ctx));
                tir::StmtKind::For {
                    target,
                    iter: tir::ForIter::Seq { seq: Box::new(seq) },
                    body,
                    orelse,
                }
            }
            ast::StmtKind::For {
                target: for_target,
                iter,
                body,
                orelse,
            } => {
                let target = for_target.as_name().expect("checked above");
                let (var, slot) = self.resolve_var(&target.id, ctx)?;
                let at = format!("line {}, column {}", iter.span.line, iter.span.column);
                let iter = match self.range_args(iter) {
                    Some(args) => {
                        let mut bounds: Vec<tir::Expr> =
                            args.iter().map(|a| self.lower_expr(a, ctx)).collect();
                        for b in &bounds {
                            self.require(
                                b.slot,
                                ValueType::Int,
                                format!("`range()` takes ints at {at}"),
                                b.span,
                                "an argument of `range()`",
                            );
                        }
                        let context = format!("the loop variable `{}`", target.id);
                        self.require(
                            slot,
                            ValueType::Int,
                            format!("a `for` loop over `range()` at {at} gives ints"),
                            target.span,
                            &context,
                        );
                        let span = iter.span;
                        let int = |this: &mut Self, v: i64| {
                            let s = this.concrete(ValueType::Int, format!("`range()` at {at}"));
                            this.mk(tir::ExprKind::Int { value: v }, s, span)
                        };
                        let step = if bounds.len() == 3 {
                            bounds.pop().expect("three bounds")
                        } else {
                            int(self, 1)
                        };
                        let stop = bounds.pop().expect("at least one bound");
                        let start = bounds.pop().unwrap_or_else(|| int(self, 0));
                        tir::ForIter::Range {
                            start: Box::new(start),
                            stop: Box::new(stop),
                            step: Box::new(step),
                        }
                    }
                    None => {
                        let seq = self.lower_expr(iter, ctx);
                        self.not_none(&seq, "the sequence of a `for` loop");
                        self.deferred.push(Deferred::Seq {
                            seq: seq.slot,
                            item: Some(slot),
                            role: SeqRole::Iter,
                            span: seq.span,
                            what: format!("the sequence of the `for` loop over `{}`", target.id),
                        });
                        tir::ForIter::Seq { seq: Box::new(seq) }
                    }
                };
                self.loop_depth += 1;
                self.note_assignment(ctx, &var);
                let body = self.lower_block(body, ctx);
                self.loop_depth -= 1;
                let orelse = orelse.as_ref().map(|b| self.lower_block(b, ctx));
                tir::StmtKind::For {
                    target: tir::Target::Var { var },
                    iter,
                    body,
                    orelse,
                }
            }
            ast::StmtKind::Exec {
                code,
                globals,
                locals,
            } => {
                if !self.dynamic {
                    self.needs_dynamic("the `exec` statement", span);
                }
                self.dir_scopes.insert(self.scope_name(ctx));
                self.exec_scopes.insert(self.scope_name(ctx));
                let mut args = vec![self.lower_expr(code, ctx)];
                for e in globals.iter().chain(locals.iter()) {
                    args.push(self.lower_expr(e, ctx));
                }
                let slot = self.new_slot();
                let value = self.mk(
                    tir::ExprKind::Exec {
                        mode: tir::ExecMode::Exec,
                        args,
                    },
                    slot,
                    span,
                );
                tir::StmtKind::Expr { value }
            }
            ast::StmtKind::Access { names, types } => {
                if !self.dynamic {
                    self.needs_dynamic("the `access` statement", span);
                }
                self.uses_access = true;
                let mode = self.access_mode(types);
                let defmode = match ctx {
                    _ if !self.class_frames.is_empty() => self
                        .class_frames
                        .last()
                        .and_then(|f| f.values().next())
                        .and_then(|h| h.split(':').next())
                        .map(|n| format!("pyx_dm_k{n}")),
                    Ctx::Module => Some("pyx_dm".to_string()),
                    Ctx::Function(i) if self.funcs[i].qual.ends_with(".__body__") => {
                        Some("pyx_dm".to_string())
                    }
                    Ctx::Function(_) => None,
                };
                let mut targets = Vec::new();
                for n in names.iter().flatten() {
                    let (var, _) = self.resolve_var(&n.id, ctx)?;
                    self.note_assignment(ctx, &var);
                    targets.push(var);
                }
                tir::StmtKind::Access {
                    star: names.is_none(),
                    vars: targets,
                    mode,
                    defmode,
                }
            }
            ast::StmtKind::Del { targets } => {
                if !self.dynamic {
                    self.needs_dynamic("`del` statements", span);
                }
                let mut lowered = Vec::new();
                for t in targets {
                    if let Some(t) = self.lower_del_target(t, ctx) {
                        lowered.push(t);
                    }
                }
                tir::StmtKind::Del { targets: lowered }
            }
            ast::StmtKind::FuncDef(def) => {
                let &index = self.lifted.get(&(def as *const ast::FuncDef))?;
                let slot = self.new_slot();
                let value = self.mk(
                    tir::ExprKind::FuncRef {
                        index,
                        name: def.name.id.clone(),
                    },
                    slot,
                    def.header,
                );
                let target = ast::Target::Name {
                    name: def.name.clone(),
                };
                let target = self.lower_target(&target, &value, ctx)?;
                tir::StmtKind::Assign {
                    targets: vec![target],
                    value,
                }
            }
            ast::StmtKind::Import { names } => {
                if !self.dynamic {
                    if let Some(n) = names.first() {
                        self.needs_dynamic("the built-in modules", n.span);
                    }
                }
                let missing = names.iter().position(|n| self.missing_modules.contains(&n.id));
                let bound: Vec<&ast::Name> = names
                    .iter()
                    .take(missing.unwrap_or(names.len()))
                    .filter(|n| self.rebound_imports.contains_key(&n.id))
                    .collect();
                let bind = self.bind_imports(bound, ctx, span);
                if let Some(i) = missing {
                    let raise = self.import_error(&names[i].id, span);
                    return Some(match bind {
                        Some(b) => self.block_stmt(vec![b, raise], span),
                        None => raise,
                    });
                }
                return bind;
            }
            ast::StmtKind::FromImport { module, .. } if self.missing_modules.contains(&module.id) => {
                return Some(self.import_error(&module.id, span));
            }
            ast::StmtKind::FromImport { module, names } => {
                if !self.dynamic {
                    self.needs_dynamic("the built-in modules", module.span);
                }
                let bound: Vec<&ast::Name> = names
                    .iter()
                    .flatten()
                    .filter(|n| self.rebound_imports.contains_key(&n.id))
                    .collect();
                return self.bind_imports(bound, ctx, span);
            }
            ast::StmtKind::ClassDef(class) => {
                if !self.dynamic {
                    self.needs_dynamic("classes", class.header);
                }
                let (var, slot) = self.resolve_var(&class.name.id, ctx)?;
                let value_slot = self.new_slot();
                self.unify(slot, value_slot, class.name.span, "a class");
                self.note_assignment(ctx, &var);
                let bases = class
                    .bases
                    .iter()
                    .map(|b| self.lower_expr(b, ctx))
                    .collect();
                // The body runs in the class's own namespace (its hidden
                // variables); `break` and `continue` do not reach out of it.
                let ns = self
                    .class_ns
                    .get(&(class as *const ast::ClassDef))
                    .cloned()
                    .unwrap_or_default();
                self.class_frames.push(ns.iter().cloned().collect());
                let depth = std::mem::replace(&mut self.loop_depth, 0);
                let body = self.lower_block(&class.body, ctx);
                self.loop_depth = depth;
                self.class_frames.pop();
                let namespace = ns
                    .iter()
                    .filter_map(|(n, h)| {
                        self.resolve_scope_var(h, ctx).map(|(v, _)| (n.clone(), v))
                    })
                    .collect();
                tir::StmtKind::ClassDef {
                    target: var,
                    name: class.name.id.clone(),
                    bases,
                    body,
                    namespace,
                }
            }
            ast::StmtKind::Raise { exc, value } => {
                if !self.dynamic {
                    self.needs_dynamic("`raise` statements", span);
                }
                let exc = self.lower_expr(exc, ctx);
                let value = value.as_ref().map(|v| self.lower_expr(v, ctx));
                tir::StmtKind::Raise { exc, value }
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                if !self.dynamic {
                    self.needs_dynamic("`try` statements", span);
                }
                let body = self.lower_block(body, ctx);
                let mut lowered = Vec::new();
                for h in handlers {
                    let spec = h.spec.as_ref().map(|e| self.lower_expr(e, ctx));
                    let target = h.target.as_ref().and_then(|t| {
                        let slot = self.new_slot();
                        let value = self.mk(tir::ExprKind::NoneValue, slot, h.span);
                        self.lower_target(t, &value, ctx)
                    });
                    let hbody = self.lower_block(&h.body, ctx);
                    lowered.push(tir::Handler {
                        spec,
                        target,
                        body: hbody,
                        span: h.span,
                    });
                }
                let finally = finally.as_ref().map(|b| self.lower_block(b, ctx));
                tir::StmtKind::Try {
                    body,
                    handlers: lowered,
                    finally,
                }
            }
        };
        Some(tir::Stmt { kind, span })
    }

    /// The arguments of `for x in range(...)`, when the loop is over a
    /// direct call of `range` with one to three arguments.
    fn range_args<'e>(&self, iter: &'e ast::Expr) -> Option<&'e [ast::Expr]> {
        match &iter.kind {
            ast::ExprKind::Call { func, args }
                if func.id == "range" && (1..=3).contains(&args.len()) =>
            {
                Some(args)
            }
            _ => None,
        }
    }

    fn lower_target(
        &mut self,
        t: &ast::Target,
        value: &tir::Expr,
        ctx: Ctx,
    ) -> Option<tir::Target> {
        match t {
            ast::Target::Attr { object, name, span } => {
                if !self.dynamic {
                    self.needs_dynamic("attribute assignment", *span);
                }
                if let Some(q) = self.module_member(object, &name.id, ctx) {
                    if modules::is_assignable(&q) {
                        return Some(tir::Target::ModuleAttr { name: q });
                    }
                    if q.starts_with("__main__.")
                        && let Some((var, slot)) = self.resolve_scope_var(&name.id, Ctx::Module)
                    {
                        self.unify(slot, value.slot, name.span, "a module variable");
                        return Some(tir::Target::Var { var });
                    }
                    // Any other attribute (0.12.0): the module keeps it,
                    // as 1.0.1's module dictionary does.
                }
                let object = self.lower_expr(object, ctx);
                Some(tir::Target::Attr {
                    object,
                    name: name.id.clone(),
                })
            }
            ast::Target::Name { name } => {
                // `None` means it was already reported while collecting.
                let (var, slot) = self.resolve_var(&name.id, ctx)?;
                let context = format!("assignment to `{}`", name.id);
                self.unify(slot, value.slot, name.span, &context);
                self.note_assignment(ctx, &var);
                Some(tir::Target::Var { var })
            }
            ast::Target::Item { seq, index, span } => {
                let at = format!("line {}, column {}", span.line, span.column);
                let seq = self.lower_expr(seq, ctx);
                let index = self.lower_expr(index, ctx);
                self.require_index(&index, &at);
                let item = self.new_slot();
                let list = self.list_of(
                    item,
                    format!("item assignment at {at} (only lists can be changed in place)"),
                );
                self.unify(
                    seq.slot,
                    list,
                    seq.span,
                    "item assignment (only lists can be changed in place; strings cannot)",
                );
                self.unify(
                    item,
                    value.slot,
                    value.span,
                    "the item assigned into a list",
                );
                Some(tir::Target::Item { seq, index })
            }
            ast::Target::Tuple { items, span } | ast::Target::List { items, span } => {
                if !self.dynamic {
                    self.needs_dynamic("tuple unpacking", *span);
                }
                let mut lowered = Vec::new();
                for t in items {
                    let slot = self.new_slot();
                    let item = self.mk(tir::ExprKind::NoneValue, slot, t.span());
                    lowered.push(self.lower_target(t, &item, ctx)?);
                }
                Some(if matches!(t, ast::Target::Tuple { .. }) {
                    tir::Target::Tuple { items: lowered }
                } else {
                    tir::Target::List { items: lowered }
                })
            }
            ast::Target::Slice {
                seq,
                lower,
                upper,
                span,
            } => {
                let at = format!("line {}, column {}", span.line, span.column);
                let seq = self.lower_expr(seq, ctx);
                let lower = lower.as_ref().map(|e| self.lower_expr(e, ctx));
                let upper = upper.as_ref().map(|e| self.lower_expr(e, ctx));
                for b in lower.iter().chain(upper.iter()) {
                    self.require_index(b, &at);
                }
                let item = self.new_slot();
                let list = self.list_of(
                    item,
                    format!("slice assignment at {at} (only lists can be changed in place)"),
                );
                self.unify(
                    seq.slot,
                    list,
                    seq.span,
                    "slice assignment (only lists can be changed in place; strings cannot)",
                );
                self.unify(
                    seq.slot,
                    value.slot,
                    value.span,
                    "slice assignment (the new items must be a list of the same type)",
                );
                Some(tir::Target::Slice { seq, lower, upper })
            }
        }
    }

    /// A target of `del` (dynamic mode): checked at run time, no types.
    fn lower_del_target(&mut self, t: &ast::Target, ctx: Ctx) -> Option<tir::Target> {
        Some(match t {
            ast::Target::Name { name } => {
                let (var, _) = self.resolve_var(&name.id, ctx)?;
                self.note_assignment(ctx, &var);
                tir::Target::Var { var }
            }
            ast::Target::Attr { object, name, span } => {
                // A module's attribute too (0.12.0): one the program set can
                // be deleted.
                let _ = span;
                tir::Target::Attr {
                    object: self.lower_expr(object, ctx),
                    name: name.id.clone(),
                }
            }
            ast::Target::Item { seq, index, .. } => tir::Target::Item {
                seq: self.lower_expr(seq, ctx),
                index: self.lower_expr(index, ctx),
            },
            ast::Target::Slice {
                seq, lower, upper, ..
            } => tir::Target::Slice {
                seq: self.lower_expr(seq, ctx),
                lower: lower.as_ref().map(|e| self.lower_expr(e, ctx)),
                upper: upper.as_ref().map(|e| self.lower_expr(e, ctx)),
            },
            ast::Target::Tuple { items, .. } | ast::Target::List { items, .. } => {
                let mut lowered = Vec::new();
                for t in items {
                    lowered.push(self.lower_del_target(t, ctx)?);
                }
                tir::Target::Tuple { items: lowered }
            }
        })
    }

    fn require_index(&mut self, index: &tir::Expr, at: &str) {
        self.require(
            index.slot,
            ValueType::Int,
            format!("an index or slice bound at {at} must be an int"),
            index.span,
            "an index",
        );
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
            ast::ExprKind::Attr { object, name } => {
                if let Some(q) = self.module_member(object, &name.id, ctx) {
                    // `__main__.x` is the program's variable `x`, and
                    // `__builtin__.len` the built-in (0.12.0).
                    if q.starts_with("__main__.")
                        && let Some((var, vslot)) = self.resolve_scope_var(&name.id, Ctx::Module)
                    {
                        return self.mk(tir::ExprKind::Var { var }, vslot, span);
                    }
                    if q.starts_with("__builtin__.") && Builtin::from_name(&name.id).is_some() {
                        let slot = self.new_slot();
                        return self.mk(
                            tir::ExprKind::BuiltinRef {
                                name: name.id.clone(),
                            },
                            slot,
                            span,
                        );
                    }
                    return match modules::member(&q) {
                        Some(modules::Member::Const) => {
                            let slot = self.new_slot();
                            self.mk(tir::ExprKind::ModuleAttr { name: q }, slot, span)
                        }
                        Some(modules::Member::Func(..)) => {
                            if !self.dynamic {
                                self.needs_dynamic("a module function used as a value", span);
                            }
                            let slot = self.new_slot();
                            self.mk(tir::ExprKind::BuiltinRef { name: q }, slot, span)
                        }
                        // One the module does not define: one the program set
                        // (0.12.0), else AttributeError when read.
                        None if self.dynamic => {
                            let object = self.lower_expr(object, ctx);
                            let slot = self.new_slot();
                            self.mk(
                                tir::ExprKind::Attr {
                                    object: Box::new(object),
                                    name: name.id.clone(),
                                },
                                slot,
                                span,
                            )
                        }
                        None => {
                            self.error("E529", format!("module has no `{q}`"), span);
                            let slot = self.new_slot();
                            self.mk(tir::ExprKind::NoneValue, slot, span)
                        }
                    };
                }
                if !self.dynamic {
                    self.needs_dynamic("attribute access", span);
                }
                let object = self.lower_expr(object, ctx);
                let slot = self.new_slot();
                self.mk(
                    tir::ExprKind::Attr {
                        object: Box::new(object),
                        name: name.id.clone(),
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::Float { text } | ast::ExprKind::Long { text } => {
                let float = matches!(e.kind, ast::ExprKind::Float { .. });
                if !self.dynamic {
                    self.needs_dynamic(
                        if float {
                            "floating-point numbers"
                        } else {
                            "long integers"
                        },
                        span,
                    );
                }
                let slot = self.new_slot();
                let text = text.clone();
                let kind = if float {
                    tir::ExprKind::Float { text }
                } else {
                    tir::ExprKind::Long { text }
                };
                self.mk(kind, slot, span)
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
                    ast::UnaryOp::Invert => "~",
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
                    ast::BinOp::Mod
                        if !self.dynamic && matches!(left.kind, tir::ExprKind::Str { .. }) =>
                    {
                        // `'...' % args`: string formatting.
                        self.needs_dynamic("`%` string formatting", span);
                        self.new_slot()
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
                let mut prev_span = first.span;
                let mut lowered = Vec::new();
                for (op, operand) in rest {
                    let operand = self.lower_expr(operand, ctx);
                    if matches!(op, ast::CmpOp::Is | ast::CmpOp::IsNot) {
                        if !self.dynamic {
                            self.needs_dynamic("the `is` operator", operand.span);
                        }
                    } else if op.is_membership() {
                        self.not_none(&operand, "the right side of `in`");
                        self.deferred.push(Deferred::Seq {
                            seq: operand.slot,
                            item: Some(prev),
                            role: SeqRole::Member,
                            span: prev_span.to(operand.span),
                            what: "the right side of `in`".into(),
                        });
                    } else {
                        let context = format!("a comparison at {at}");
                        self.unify(prev, operand.slot, operand.span, &context);
                    }
                    prev = operand.slot;
                    prev_span = operand.span;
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
            ast::ExprKind::List { items } => {
                let item = self.new_slot();
                let mut lowered = Vec::new();
                for (i, e) in items.iter().enumerate() {
                    let e = self.lower_expr(e, ctx);
                    self.not_none(&e, "a list item");
                    let context = format!(
                        "item {} of the list at {at} (a list holds one type in typed mode)",
                        i + 1
                    );
                    self.unify(item, e.slot, e.span, &context);
                    lowered.push(e);
                }
                let slot = self.list_of(item, format!("list display at {at}"));
                self.mk(tir::ExprKind::List { items: lowered }, slot, span)
            }
            ast::ExprKind::Index { seq, index } => {
                let seq = self.lower_expr(seq, ctx);
                let index = self.lower_expr(index, ctx);
                self.not_none(&seq, "an indexed value");
                self.require_index(&index, &at);
                let slot = self.new_slot();
                self.deferred.push(Deferred::Seq {
                    seq: seq.slot,
                    item: Some(slot),
                    role: SeqRole::Index,
                    span: seq.span,
                    what: "an indexed value".into(),
                });
                self.mk(
                    tir::ExprKind::Index {
                        seq: Box::new(seq),
                        index: Box::new(index),
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::Slice { seq, lower, upper } => {
                let seq = self.lower_expr(seq, ctx);
                self.not_none(&seq, "a sliced value");
                let lower = lower.as_ref().map(|e| Box::new(self.lower_expr(e, ctx)));
                let upper = upper.as_ref().map(|e| Box::new(self.lower_expr(e, ctx)));
                for b in lower.iter().chain(upper.iter()) {
                    self.require_index(b, &at);
                }
                self.deferred.push(Deferred::Seq {
                    seq: seq.slot,
                    item: None,
                    role: SeqRole::Any,
                    span: seq.span,
                    what: "a sliced value".into(),
                });
                let slot = seq.slot;
                self.mk(
                    tir::ExprKind::Slice {
                        seq: Box::new(seq),
                        lower,
                        upper,
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => self.lower_method_call(receiver, method, args, span, ctx),
            ast::ExprKind::Tuple { items } => {
                if !self.dynamic {
                    self.needs_dynamic("tuples", span);
                }
                let items: Vec<tir::Expr> = items.iter().map(|e| self.lower_expr(e, ctx)).collect();
                let slot = self.new_slot();
                self.mk(tir::ExprKind::Tuple { items }, slot, span)
            }
            ast::ExprKind::Dict { pairs } => {
                if !self.dynamic {
                    self.needs_dynamic("dictionaries", span);
                }
                let pairs: Vec<(tir::Expr, tir::Expr)> = pairs
                    .iter()
                    .map(|(k, v)| (self.lower_expr(k, ctx), self.lower_expr(v, ctx)))
                    .collect();
                let slot = self.new_slot();
                self.mk(tir::ExprKind::Dict { pairs }, slot, span)
            }
            ast::ExprKind::Lambda { def } => {
                if !self.dynamic {
                    self.needs_dynamic("`lambda` expressions", span);
                }
                let slot = self.new_slot();
                match self.lambda_index.get(&(&**def as *const ast::FuncDef)) {
                    Some(&index) => self.mk(
                        tir::ExprKind::FuncRef {
                            index,
                            name: String::new(),
                        },
                        slot,
                        span,
                    ),
                    // Not registered: an error was reported.
                    None => self.mk(tir::ExprKind::NoneValue, slot, span),
                }
            }
            ast::ExprKind::CallExpr { callee, args } => {
                if !self.dynamic {
                    self.needs_dynamic("calling the result of an expression", span);
                }
                let callee = self.lower_expr(callee, ctx);
                let args = args.iter().map(|a| self.lower_expr(a, ctx)).collect();
                let slot = self.new_slot();
                self.mk(
                    tir::ExprKind::CallValue {
                        callee: Box::new(callee),
                        args,
                    },
                    slot,
                    span,
                )
            }
            ast::ExprKind::Repr { value } => {
                let value = self.lower_expr(value, ctx);
                self.not_none(&value, "a backquoted value");
                let slot = self.concrete(ValueType::Str, format!("backquotes give a str at {at}"));
                self.mk(
                    tir::ExprKind::Repr {
                        value: Box::new(value),
                    },
                    slot,
                    span,
                )
            }
        }
    }

    /// `m.name` where `m` is an imported built-in module: the qualified
    /// name.
    fn module_member(&mut self, object: &ast::Expr, name: &str, ctx: Ctx) -> Option<String> {
        // `os.path.join`: the `path` of `os` is the module `posixpath`.
        if let ast::ExprKind::Attr {
            object: inner,
            name: sub,
        } = &object.kind
            && sub.id == "path"
            && let ast::ExprKind::Name { id } = &inner.kind
            && id == "os"
            && self.module_aliases.contains(id)
            && self.resolve_var(id, ctx).is_none()
        {
            return Some(format!("os.path.{name}"));
        }
        let ast::ExprKind::Name { id } = &object.kind else {
            return None;
        };
        if !self.module_aliases.contains(id) || self.resolve_var(id, ctx).is_some() {
            return None;
        }
        Some(format!("{id}.{name}"))
    }

    /// A call of a built-in module's function.
    fn module_call(&mut self, q: String, args: Vec<tir::Expr>, span: Span) -> tir::Expr {
        // `__builtin__.len(x)` and `__main__.f(x)` (0.12.0): called as
        // values, through the run-time call.
        if let Some(f) = q.strip_prefix("__builtin__.").or(q.strip_prefix("__main__."))
            && self.dynamic
        {
            let slot = self.new_slot();
            let callee = if q.starts_with("__main__.") {
                let index = self.func_index.get(f).copied();
                match (index, self.resolve_scope_var(f, Ctx::Module)) {
                    (_, Some((var, vslot))) => self.mk(tir::ExprKind::Var { var }, vslot, span),
                    (Some(index), None) => self.mk(
                        tir::ExprKind::FuncRef {
                            index,
                            name: f.to_string(),
                        },
                        slot,
                        span,
                    ),
                    (None, None) => self.mk(
                        tir::ExprKind::NameError {
                            name: f.to_string(),
                        },
                        slot,
                        span,
                    ),
                }
            } else {
                self.mk(
                    tir::ExprKind::BuiltinRef {
                        name: f.to_string(),
                    },
                    slot,
                    span,
                )
            };
            let slot = self.new_slot();
            return self.mk(
                tir::ExprKind::CallValue {
                    callee: Box::new(callee),
                    args,
                },
                slot,
                span,
            );
        }
        if !self.dynamic {
            self.needs_dynamic("the built-in modules", span);
        }
        let slot = self.new_slot();
        match modules::member(&q) {
            Some(modules::Member::Func(lo, hi)) => {
                if args.len() < lo || args.len() > hi {
                    self.error(
                        "E406",
                        if lo == hi {
                            format!(
                                "`{q}` takes {lo} argument{} but {} {} given",
                                if lo == 1 { "" } else { "s" },
                                args.len(),
                                if args.len() == 1 { "was" } else { "were" }
                            )
                        } else {
                            format!(
                                "`{q}` takes {lo} to {hi} arguments but {} {} given",
                                args.len(),
                                if args.len() == 1 { "was" } else { "were" }
                            )
                        },
                        span,
                    );
                }
                self.mk(tir::ExprKind::ModuleCall { name: q, args }, slot, span)
            }
            Some(modules::Member::Const) => {
                self.unsupported("calling a module constant", "E524", span, "");
                self.mk(tir::ExprKind::NoneValue, slot, span)
            }
            None => {
                self.error("E529", format!("module has no `{q}`"), span);
                self.mk(tir::ExprKind::NoneValue, slot, span)
            }
        }
    }

    fn lower_method_call(
        &mut self,
        receiver: &ast::Expr,
        method: &ast::Name,
        args: &[ast::Expr],
        span: Span,
        ctx: Ctx,
    ) -> tir::Expr {
        let at = format!("line {}, column {}", span.line, span.column);
        if let Some(q) = self.module_member(receiver, &method.id, ctx) {
            let lowered: Vec<tir::Expr> = args.iter().map(|a| self.lower_expr(a, ctx)).collect();
            return self.module_call(q, lowered, span);
        }
        let receiver = self.lower_expr(receiver, ctx);
        let lowered: Vec<tir::Expr> = args.iter().map(|a| self.lower_expr(a, ctx)).collect();
        for a in &lowered {
            self.not_none(a, "an argument");
        }
        if self.dynamic {
            // Checked at run time: list and dictionary methods, or a method
            // of an instance.
            let slot = self.new_slot();
            return self.mk(
                tir::ExprKind::CallMethod {
                    receiver: Box::new(receiver),
                    name: method.id.clone(),
                    args: lowered,
                },
                slot,
                span,
            );
        }
        if self.has_classes && ListMethod::from_name(&method.id).is_none() {
            self.needs_dynamic("method calls on instances", method.span);
            let slot = self.new_slot();
            return self.mk(tir::ExprKind::NoneValue, slot, span);
        }
        if ListMethod::from_name(&method.id).is_none() && FILE_METHODS.contains(&method.id.as_str())
        {
            self.needs_dynamic(
                "the methods of files, regex objects and arrays",
                method.span,
            );
            let slot = self.new_slot();
            return self.mk(tir::ExprKind::NoneValue, slot, span);
        }
        let Some(m) = ListMethod::from_name(&method.id) else {
            let names: Vec<&str> = ListMethod::ALL.iter().map(|m| m.name()).collect();
            self.diags.push(
                Diagnostic::error(
                    "E407",
                    format!("`{}` is not a list method in Python 1.0.1", method.id),
                    method.span,
                )
                .with_note(format!("lists have {}", names.join(", ")))
                .with_note("dictionaries have has_key, items, keys and values")
                .with_note("strings have no methods in Python 1.0.1; use the `string` module (import string)"),
            );
            let slot = self.new_slot();
            return self.mk(tir::ExprKind::NoneValue, slot, span);
        };
        let name = m.name();
        if m.is_dict_method() && !self.dynamic {
            self.needs_dynamic("dictionary methods", method.span);
        }
        let expected = match m {
            ListMethod::Sort if lowered.len() == 1 => {
                self.needs_dynamic("sorting with a comparison function", span);
                let slot = self.new_slot();
                return self.mk(tir::ExprKind::NoneValue, slot, span);
            }
            other => other.arity(),
        };
        let item = self.new_slot();
        let list = self.list_of(item, format!("`.{name}()` is a list method, at {at}"));
        let context =
            format!("the object of `.{name}()` (only lists have methods in Python 1.0.1)");
        self.unify(receiver.slot, list, receiver.span, &context);
        if lowered.len() != expected {
            self.error(
                "E406",
                format!(
                    "`.{name}()` takes {expected} argument{} but {} {} given",
                    if expected == 1 { "" } else { "s" },
                    lowered.len(),
                    if lowered.len() == 1 { "was" } else { "were" }
                ),
                span,
            );
        } else {
            let item_arg = match m {
                ListMethod::Insert => {
                    self.require(
                        lowered[0].slot,
                        ValueType::Int,
                        format!("the position given to `.insert()` at {at}"),
                        lowered[0].span,
                        "the position of `.insert()`",
                    );
                    Some(&lowered[1])
                }
                ListMethod::Reverse
                | ListMethod::Sort
                | ListMethod::Keys
                | ListMethod::Values
                | ListMethod::Items
                | ListMethod::HasKey => None,
                _ => Some(&lowered[0]),
            };
            if let Some(a) = item_arg {
                let context = format!("the argument of `.{name}()` and the list's items");
                self.unify(item, a.slot, a.span, &context);
            }
        }
        let ty = match m {
            ListMethod::Index | ListMethod::Count | ListMethod::HasKey => ValueType::Int,
            ListMethod::Keys | ListMethod::Values | ListMethod::Items => ValueType::Value,
            _ => ValueType::None,
        };
        let slot = self.concrete(ty.clone(), format!("`.{name}()` returns {ty}"));
        self.mk(
            tir::ExprKind::MethodCall {
                receiver: Box::new(receiver),
                method: m,
                args: lowered,
            },
            slot,
            span,
        )
    }

    fn lower_name(&mut self, id: &str, span: Span, ctx: Ctx) -> tir::Expr {
        if let Some((var, slot)) = self.resolve_var(id, ctx) {
            return self.mk(tir::ExprKind::Var { var }, slot, span);
        }
        if let Some(q) = self.from_names.get(id).cloned() {
            if !self.dynamic {
                self.needs_dynamic("the built-in modules", span);
            }
            let slot = self.new_slot();
            if modules::member(&q) == Some(modules::Member::Const) {
                return self.mk(tir::ExprKind::ModuleAttr { name: q }, slot, span);
            }
            return self.mk(tir::ExprKind::BuiltinRef { name: q }, slot, span);
        }
        if self.module_aliases.contains(id) || self.own_modules.contains(id) {
            // A built-in module used as a value (0.10.0): `if not sys:`,
            // and since 0.12.0 a module of the program's own (`m = helper`).
            // `type(sys)`, `getattr(string, name)`.
            if !self.dynamic {
                self.needs_dynamic("the built-in modules", span);
            }
            let slot = self.new_slot();
            return self.mk(
                tir::ExprKind::ModuleValue {
                    name: id.to_string(),
                },
                slot,
                span,
            );
        }
        if BUILTIN_EXCEPTIONS.contains(&id) {
            // 1.0.1's built-in exceptions are strings holding their names.
            let slot = self.concrete(ValueType::Str, format!("the built-in exception `{id}`"));
            return self.mk(
                tir::ExprKind::Str {
                    value: id.to_string(),
                },
                slot,
                span,
            );
        }
        let slot = self.new_slot();
        if id == "None" {
            let none = self.concrete(ValueType::None, "the built-in `None`".to_string());
            self.unify(slot, none, span, "`None`");
            return self.mk(tir::ExprKind::NoneValue, slot, span);
        }
        if let Some(&index) = self.func_index.get(id) {
            if !self.dynamic {
                self.needs_dynamic("functions used as values", span);
            }
            return self.mk(
                tir::ExprKind::FuncRef {
                    index,
                    name: id.to_string(),
                },
                slot,
                span,
            );
        }
        if let Some(b) = Builtin::from_name(id)
            && !matches!(b, Builtin::Eval | Builtin::Input)
        {
            // map, filter, reduce and apply too (0.11.0): the generated
            // call dispatcher lends them the program's function calls.
            if !self.dynamic {
                self.needs_dynamic("a built-in function used as a value", span);
            }
            return self.mk(
                tir::ExprKind::BuiltinRef {
                    name: id.to_string(),
                },
                slot,
                span,
            );
        }
        if id == "reload" && self.dynamic {
            // [1.0.1] bltinmodule.c reload (0.12.0): runs a module's code
            // again; the generated call dispatcher does it.
            return self.mk(
                tir::ExprKind::BuiltinRef {
                    name: id.to_string(),
                },
                slot,
                span,
            );
        }
        if Builtin::from_name(id).is_some() || self.bindings.get(id).is_some() {
            self.unsupported(
                "using this function as a value",
                "E524",
                span,
                "eval, input and Rust bindings can only be called",
            );
        } else if self.dynamic && id != "True" && id != "False" {
            // True and False stay errors: they mark a program written for
            // a later Python, which 1.0.1 would stop with a NameError.
            let mut d = Diagnostic::warning("W308", format!("name `{id}` is not defined"), span)
                .with_note("reading it raises NameError at run time, as in Python 1.0.1");
            if let Ctx::Function(i) = ctx
                && self.funcs[i].qual.starts_with("lambda.")
            {
                d = d.with_note(
                    "a `lambda` sees only its parameters, the module's names and the built-ins: Python 1.0.1 has no nested scopes, so pass the value in as an argument",
                );
            }
            // `exec` may bind it before the line runs (0.14.0).
            if !self.uses_exec {
                self.diags.push(d);
            }
            return self.mk(tir::ExprKind::NameError { name: id.to_string() }, slot, span);
        } else {
            let mut d = Diagnostic::error("E308", format!("name `{id}` is not defined"), span);
            if let Ctx::Function(i) = ctx
                && self.funcs[i].qual.starts_with("lambda.")
            {
                d = d.with_note(
                    "a `lambda` sees only its parameters, the module's names and the built-ins: Python 1.0.1 has no nested scopes, so pass the value in as an argument",
                );
            }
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
        if let Some(q) = self.from_names.get(name).cloned()
            && self.resolve_var(name, ctx).is_none()
        {
            return self.module_call(q, lowered, span);
        }
        if let Some((var, vslot)) = self.resolve_var(name, ctx) {
            // A class, or a function stored in a variable: called at run time.
            if !self.dynamic {
                self.needs_dynamic(
                    "calling a value (a class or a function in a variable)",
                    func.span,
                );
            }
            let callee = self.mk(tir::ExprKind::Var { var }, vslot, func.span);
            let slot = self.new_slot();
            return self.mk(
                tir::ExprKind::CallValue {
                    callee: Box::new(callee),
                    args: lowered,
                },
                slot,
                span,
            );
        }
        if let Some(&index) = self.func_index.get(name) {
            if ctx == Ctx::Module && !self.defined_functions.contains(name) && self.dynamic {
                self.diags.push(
                    Diagnostic::warning(
                        "W309",
                        format!("`{name}` is called before its `def` statement runs"),
                        func.span,
                    )
                    .with_note("the call raises NameError at run time, as in Python 1.0.1"),
                );
                let slot = self.new_slot();
                return self.mk(tir::ExprKind::NameError { name: name.to_string() }, slot, span);
            }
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
            if self.funcs[index].def.varargs {
                // `def f(a, *rest)`: checked here, packed by the generator.
                let fixed = params.len() - 1;
                if lowered.len() < fixed {
                    self.error(
                        "E406",
                        format!(
                            "`{name}` takes at least {fixed} argument{} but {} {} given",
                            if fixed == 1 { "" } else { "s" },
                            lowered.len(),
                            if lowered.len() == 1 { "was" } else { "were" }
                        ),
                        span,
                    );
                }
            } else if params.len() != lowered.len() {
                if self.dynamic {
                    // [1.0.1] `TypeError: arg count mismatch` at run time.
                    let callee_slot = self.new_slot();
                    let callee = self.mk(
                        tir::ExprKind::FuncRef {
                            index,
                            name: name.to_string(),
                        },
                        callee_slot,
                        func.span,
                    );
                    let slot = self.new_slot();
                    return self.mk(
                        tir::ExprKind::CallValue {
                            callee: Box::new(callee),
                            args: lowered,
                        },
                        slot,
                        span,
                    );
                }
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
                        ty.clone(),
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
                binding.returns.clone(),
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
            if builtin.is_dynamic_only() && !self.dynamic {
                self.needs_dynamic(&format!("the built-in `{name}()`"), span);
            }
            let arity = builtin.arity();
            let arity_ok = arity.contains(&lowered.len());
            if !arity_ok && self.dynamic && !builtin.calls_functions() {
                // [1.0.1] a built-in gets its arguments as one object: with
                // more than one they are a tuple, so `len(1, 2)` is 2 and
                // `abs(1, 2)` a TypeError at run time, never a compile error.
                let callee_slot = self.new_slot();
                let callee = self.mk(
                    tir::ExprKind::BuiltinRef {
                        name: name.to_string(),
                    },
                    callee_slot,
                    func.span,
                );
                let slot = self.new_slot();
                return self.mk(
                    tir::ExprKind::CallValue {
                        callee: Box::new(callee),
                        args: lowered,
                    },
                    slot,
                    span,
                );
            }
            if !arity_ok {
                if *arity.end() == usize::MAX {
                    self.error(
                        "E406",
                        format!(
                            "`{name}` takes at least {} arguments but {} {} given",
                            arity.start(),
                            lowered.len(),
                            if lowered.len() == 1 { "was" } else { "were" }
                        ),
                        span,
                    );
                } else if arity.start() != arity.end() {
                    self.error(
                        "E406",
                        format!(
                            "`{name}` takes {} to {} arguments but {} {} given",
                            arity.start(),
                            arity.end(),
                            lowered.len(),
                            if lowered.len() == 1 { "was" } else { "were" }
                        ),
                        span,
                    );
                } else {
                    arity_error(self, *arity.start());
                }
                if builtin == Builtin::Open
                    && let Some(d) = self.diags.last_mut()
                {
                    *d = d.clone().with_note(
                        "Python 1.0.1's open() needs the mode too: open(name, 'r'), 'w', 'a', 'r+', 'w+' or 'a+'",
                    );
                }
            } else if builtin.is_dynamic_only() {
                // Checked at run time.
            } else {
                let arg = &lowered[0];
                match builtin {
                    Builtin::Len => self.deferred.push(Deferred::Seq {
                        seq: arg.slot,
                        item: None,
                        role: SeqRole::Any,
                        span: arg.span,
                        what: "the argument of `len()`".into(),
                    }),
                    Builtin::Abs | Builtin::Chr => self.require(
                        arg.slot,
                        ValueType::Int,
                        format!("`{}()` takes an int", builtin.name()),
                        arg.span,
                        &format!("the argument of `{}()`", builtin.name()),
                    ),
                    Builtin::Ord => self.require(
                        arg.slot,
                        ValueType::Str,
                        "`ord()` takes a str of length 1".into(),
                        arg.span,
                        "the argument of `ord()`",
                    ),
                    Builtin::Str => self.deferred.push(Deferred::Known {
                        slot: arg.slot,
                        span: arg.span,
                        what: "the argument of `str()`".into(),
                    }),
                    Builtin::Range => {
                        for a in &lowered {
                            self.require(
                                a.slot,
                                ValueType::Int,
                                "`range()` takes ints".into(),
                                a.span,
                                "an argument of `range()`",
                            );
                        }
                    }
                    _ => unreachable!("dynamic-only built-ins are checked at run time"),
                }
            }
            let ty = match builtin {
                Builtin::Len | Builtin::Abs | Builtin::Ord => ValueType::Int,
                Builtin::Str | Builtin::Chr | Builtin::Hex | Builtin::Oct => ValueType::Str,
                Builtin::Range => ValueType::list(ValueType::Int),
                _ => ValueType::Value,
            };
            let slot = self.concrete(ty.clone(), format!("`{}()` returns {ty}", builtin.name()));
            if matches!(builtin, Builtin::Eval | Builtin::Input) && arity_ok && self.uses_exec {
                // With `exec` in the program, `eval` and `input` use the
                // interpreter too, so they see what `exec` defined.
                self.dir_scopes.insert(self.scope_name(ctx));
                let mode = if builtin == Builtin::Input {
                    tir::ExecMode::Input
                } else {
                    tir::ExecMode::Eval
                };
                return self.mk(tir::ExprKind::Exec { mode, args: lowered }, slot, span);
            }
            if matches!(builtin, Builtin::Eval | Builtin::Input) && arity_ok {
                let scope = self.scope_name(ctx);
                if scope != MODULE_SCOPE {
                    self.eval_in_function = true;
                }
                self.dir_scopes.insert(scope);
                let mut names = Vec::new();
                let fnames: Vec<String> = self
                    .funcs
                    .iter()
                    .map(|f| f.qual.clone())
                    .filter(|q| !q.contains('.'))
                    .collect();
                let mut from: Vec<String> = self.from_names.keys().cloned().collect();
                from.sort();
                for n in fnames.into_iter().chain(from) {
                    if self.resolve_var(&n, ctx).is_some() {
                        continue;
                    }
                    let e = ast::Expr {
                        kind: ast::ExprKind::Name { id: n.clone() },
                        span,
                    };
                    names.push((n, self.lower_expr(&e, ctx)));
                }
                let mut modules: Vec<String> = self.module_aliases.iter().cloned().collect();
                modules.sort();
                return self.mk(
                    tir::ExprKind::Eval {
                        input: builtin == Builtin::Input,
                        args: lowered,
                        names,
                        modules,
                    },
                    slot,
                    span,
                );
            }
            if builtin == Builtin::Repr && arity_ok {
                // `repr(x)` is `` `x` ``.
                let value = lowered.into_iter().next().expect("one argument");
                let slot = self.concrete(ValueType::Str, format!("`repr()` gives a str at {at}"));
                return self.mk(
                    tir::ExprKind::Repr {
                        value: Box::new(value),
                    },
                    slot,
                    span,
                );
            }
            if builtin == Builtin::Dir && lowered.is_empty() {
                let scope = self.scope_name(ctx);
                let fixed = if scope == MODULE_SCOPE {
                    // The `__main__` module's dictionary (`initmain`) holds
                    // `__name__`, then the functions and imported names.
                    let mut names = vec!["__name__".to_string()];
                    names.extend(
                        self.funcs
                            .iter()
                            .map(|f| f.qual.clone())
                            .filter(|q| !q.contains('.')),
                    );
                    names.extend(self.module_aliases.iter().cloned());
                    names.extend(self.from_names.keys().cloned());
                    names
                } else {
                    Vec::new()
                };
                self.dir_scopes.insert(scope);
                return self.mk(tir::ExprKind::DirScope { fixed }, slot, span);
            }
            return self.mk(
                tir::ExprKind::CallBuiltin {
                    builtin,
                    args: lowered,
                },
                slot,
                span,
            );
        }
        if name == "execfile" {
            // 0.14.0 (D55): the interpreter runs the file.
            if !self.dynamic {
                self.needs_dynamic("`execfile()`", span);
            }
            self.dir_scopes.insert(self.scope_name(ctx));
            self.exec_scopes.insert(self.scope_name(ctx));
            let slot = self.new_slot();
            return self.mk(
                tir::ExprKind::Exec {
                    mode: tir::ExecMode::File,
                    args: lowered,
                },
                slot,
                span,
            );
        }
        if name == "compile" {
            // 0.14.0: a code object, made by the runtime's parser.
            if !self.dynamic {
                self.needs_dynamic("`compile()`", span);
            }
            let slot = self.new_slot();
            let callee = self.mk(
                tir::ExprKind::BuiltinRef {
                    name: name.to_string(),
                },
                slot,
                func.span,
            );
            let slot = self.new_slot();
            return self.mk(
                tir::ExprKind::CallValue {
                    callee: Box::new(callee),
                    args: lowered,
                },
                slot,
                span,
            );
        }
        if name == "reload" && self.dynamic {
            let slot = self.new_slot();
            let callee = self.mk(
                tir::ExprKind::BuiltinRef {
                    name: name.to_string(),
                },
                slot,
                func.span,
            );
            let slot = self.new_slot();
            return self.mk(
                tir::ExprKind::CallValue {
                    callee: Box::new(callee),
                    args: lowered,
                },
                slot,
                span,
            );
        }
        if self.dynamic && self.bindings.get(name).is_none() {
            if !self.uses_exec {
                self.diags.push(
                    Diagnostic::warning("W308", format!("function `{name}` is not defined"), func.span)
                        .with_note("calling it raises NameError at run time, as in Python 1.0.1"),
                );
            }
            let slot = self.new_slot();
            if self.uses_exec {
                // `exec` may define it before the call runs (0.14.0).
                let callee = self.mk(tir::ExprKind::NameError { name: name.to_string() }, slot, func.span);
                let slot = self.new_slot();
                return self.mk(
                    tir::ExprKind::CallValue {
                        callee: Box::new(callee),
                        args: lowered,
                    },
                    slot,
                    span,
                );
            }
            return self.mk(tir::ExprKind::NameError { name: name.to_string() }, slot, span);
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
        if self.dynamic {
            // Every value is checked at run time.
            self.deferred.clear();
            return;
        }
        let mut done = vec![false; self.deferred.len()];
        loop {
            let mut progress = false;
            let deferred = self.deferred.clone();
            for (i, d) in deferred.iter().enumerate() {
                if done[i] {
                    continue;
                }
                match d {
                    Deferred::Mul {
                        left,
                        right,
                        result,
                        span,
                    } => {
                        if self.solve_mul(*left, *right, *result, *span) {
                            progress = true;
                        }
                    }
                    Deferred::Seq {
                        seq,
                        item,
                        role,
                        span,
                        what,
                    } => match self.shape(*seq) {
                        Some(Shape::Str) => {
                            done[i] = true;
                            progress = true;
                            if let Some(item) = item {
                                let context = match role {
                                    SeqRole::Member => {
                                        "the left side of `in` (a str only contains strs)"
                                            .to_string()
                                    }
                                    SeqRole::Iter => {
                                        "the loop variable (a `for` loop over a str gives strs)"
                                            .to_string()
                                    }
                                    _ => {
                                        "an item of a str (indexing a str gives a str)".to_string()
                                    }
                                };
                                self.require(
                                    *item,
                                    ValueType::Str,
                                    format!("{what} is a str"),
                                    *span,
                                    &context,
                                );
                            }
                        }
                        Some(Shape::List(list_item)) => {
                            done[i] = true;
                            progress = true;
                            if let Some(item) = item {
                                let context = match role {
                                    SeqRole::Member => "the left side of `in` and the list's items",
                                    SeqRole::Iter => "the loop variable and the list's items",
                                    _ => "an item of a list",
                                };
                                self.unify(*item, list_item, *span, context);
                            }
                        }
                        Some(other) => {
                            done[i] = true;
                            let ty = match other {
                                Shape::Int => "an int",
                                _ => "None",
                            };
                            self.error(
                                "E405",
                                format!("{what} must be a str or a list, but it is {ty}"),
                                *span,
                            );
                        }
                        None => {}
                    },
                    _ => {}
                }
            }
            if !progress {
                break;
            }
        }
        // Resolved sequence constraints have nothing left to report.
        let mut index = 0;
        self.deferred.retain(|_| {
            let keep = !done[index];
            index += 1;
            keep
        });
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
                Deferred::Seq { span, what, .. } => {
                    if reported_spans.insert(span) {
                        self.diags.push(
                            Diagnostic::error(
                                "E402",
                                format!("cannot infer whether {what} is a str or a list"),
                                span,
                            )
                            .with_note("Pyxidize does not guess; use the value somewhere that fixes its type"),
                        );
                    }
                }
            }
        }
    }

    /// Applies what is known about `left * right = result`. Returns true
    /// when a type was learned.
    fn solve_mul(&mut self, left: usize, right: usize, result: usize, span: Span) -> bool {
        #[derive(Clone, Copy, PartialEq)]
        enum K {
            Int,
            Str,
            List,
        }
        let kind = |sh: Option<Shape>| match sh {
            Some(Shape::Int) => Some(K::Int),
            Some(Shape::Str) => Some(K::Str),
            Some(Shape::List(_)) => Some(K::List),
            _ => None,
        };
        let (l, r, res) = (
            kind(self.shape(left)),
            kind(self.shape(right)),
            kind(self.shape(result)),
        );
        // Which operand is the sequence (if any) and of which kind.
        let plan: Option<(Option<usize>, K)> = match (l, r, res) {
            (Some(K::Str), _, _) => Some((Some(left), K::Str)),
            (_, Some(K::Str), _) => Some((Some(right), K::Str)),
            (Some(K::List), _, _) => Some((Some(left), K::List)),
            (_, Some(K::List), _) => Some((Some(right), K::List)),
            (Some(K::Int), Some(K::Int), _) | (_, _, Some(K::Int)) => Some((None, K::Int)),
            (Some(K::Int), _, Some(k)) => Some((Some(right), k)),
            (_, Some(K::Int), Some(k)) => Some((Some(left), k)),
            _ => None,
        };
        let Some((seq, k)) = plan else { return false };
        let before = (l, r, res);
        let at = format!("line {}, column {}", span.line, span.column);
        let context = format!("`*` at {at} (int * int, or a str or list times an int)");
        match seq {
            None => {
                for s in [left, right, result] {
                    self.require(s, ValueType::Int, format!("`*` at {at}"), span, &context);
                }
            }
            Some(seq) => {
                let count = if seq == left { right } else { left };
                self.require(
                    count,
                    ValueType::Int,
                    format!("the count of `*` at {at}"),
                    span,
                    &context,
                );
                match k {
                    K::Str => {
                        self.require(seq, ValueType::Str, format!("`*` at {at}"), span, &context);
                        self.require(
                            result,
                            ValueType::Str,
                            format!("`*` gives a str at {at}"),
                            span,
                            &context,
                        );
                    }
                    _ => {
                        if k == K::List && self.shape(seq).is_none() {
                            let item = self.new_slot();
                            let list = self.list_of(item, format!("`*` gives a list at {at}"));
                            self.unify(seq, list, span, &context);
                        }
                        self.unify(seq, result, span, &context);
                    }
                }
            }
        }
        let after = (
            kind(self.shape(left)),
            kind(self.shape(right)),
            kind(self.shape(result)),
        );
        before != after
    }

    fn check_unresolved(&mut self) {
        let mut any = false;
        for i in 0..self.module_vars.len() {
            let slot = self.module_vars[i].slot;
            if self.ty(slot).is_none() {
                any = true;
                let (name, span) = (self.module_vars[i].name.clone(), self.module_vars[i].span);
                let partial = self.partial_note(slot);
                self.diags.push(
                    Diagnostic::error(
                        "E402",
                        format!("cannot infer the type of module variable `{name}`"),
                        span,
                    )
                    .with_note(partial)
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
                    let partial = self.partial_note(slot);
                    self.diags.push(
                        Diagnostic::error(
                            "E402",
                            format!("cannot infer the type of local `{lname}` in `{fname}`"),
                            header,
                        )
                        .with_note(partial),
                    );
                }
            }
        }
        let _ = any;
    }

    /// A note saying how much of a type is known (`list of ?`).
    fn partial_note(&mut self, slot: usize) -> String {
        match self.shape(slot) {
            None => "nothing fixes its type".to_string(),
            Some(_) => format!(
                "it is a {}, but the `?` part is never fixed (for example, an empty list nothing is added to)",
                self.type_name(slot)
            ),
        }
    }

    // ----- phase 4: finalize -------------------------------------------------

    fn finalize_block(&mut self, stmts: &mut [tir::Stmt]) {
        for s in stmts {
            match &mut s.kind {
                tir::StmtKind::Expr { value } => self.finalize_expr(value),
                tir::StmtKind::Assign { value, targets } => {
                    self.finalize_expr(value);
                    for t in targets {
                        for e in t.exprs_mut() {
                            self.finalize_expr(e);
                        }
                    }
                }
                tir::StmtKind::Del { targets } => {
                    for t in targets {
                        for e in t.exprs_mut() {
                            self.finalize_expr(e);
                        }
                    }
                }
                tir::StmtKind::For {
                    iter,
                    body,
                    orelse,
                    target,
                } => {
                    for e in target.exprs_mut() {
                        self.finalize_expr(e);
                    }
                    match iter {
                        tir::ForIter::Range { start, stop, step } => {
                            self.finalize_expr(start);
                            self.finalize_expr(stop);
                            self.finalize_expr(step);
                        }
                        tir::ForIter::Seq { seq } => self.finalize_expr(seq),
                    }
                    self.finalize_block(body);
                    if let Some(b) = orelse {
                        self.finalize_block(b);
                    }
                }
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
                tir::StmtKind::Pass
                | tir::StmtKind::Break
                | tir::StmtKind::Continue
                | tir::StmtKind::Access { .. } => {}
                tir::StmtKind::ClassDef { bases, body, .. } => {
                    for b in bases {
                        self.finalize_expr(b);
                    }
                    self.finalize_block(body);
                }
                tir::StmtKind::Raise { exc, value } => {
                    self.finalize_expr(exc);
                    if let Some(v) = value {
                        self.finalize_expr(v);
                    }
                }
                tir::StmtKind::Try {
                    body,
                    handlers,
                    finally,
                } => {
                    self.finalize_block(body);
                    for h in handlers {
                        if let Some(spec) = &mut h.spec {
                            self.finalize_expr(spec);
                        }
                        if let Some(t) = &mut h.target {
                            for e in t.exprs_mut() {
                                self.finalize_expr(e);
                            }
                        }
                        self.finalize_block(&mut h.body);
                    }
                    if let Some(b) = finally {
                        self.finalize_block(b);
                    }
                }
            }
        }
    }

    fn finalize_expr(&mut self, e: &mut tir::Expr) {
        e.ty = match self.ty(e.slot) {
            Some(ty) => ty,
            None => {
                // Every named value was checked already; what is left is an
                // expression such as `[]` whose item type nothing fixes.
                if !matches!(e.kind, tir::ExprKind::NoneValue) {
                    let what = if matches!(e.kind, tir::ExprKind::List { .. }) {
                        "the items of this list".to_string()
                    } else {
                        format!("this expression (a {})", self.type_name(e.slot))
                    };
                    self.diags.push(
                        Diagnostic::error(
                            "E402",
                            format!("cannot infer the type of {what}"),
                            e.span,
                        )
                        .with_note(
                            "Pyxidize does not guess; use the value somewhere that fixes its type",
                        ),
                    );
                }
                ValueType::None
            }
        };
        for c in e.children_mut() {
            self.finalize_expr(c);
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
            let storage = if self.shared.contains(&name) || self.eval_in_function {
                GlobalStorage::Shared
            } else {
                GlobalStorage::ModuleLocal
            };
            let checked = self
                .maybe_unassigned
                .contains(&(MODULE_SCOPE.to_string(), name.clone()))
                || self.dir_scopes.contains(MODULE_SCOPE)
                || name.contains(':')
                // Any variable may hold an access object (0.13.0).
                || self.uses_access;
            globals.push(tir::GlobalVar {
                mutable: self.mutable(MODULE_SCOPE, &name) || checked,
                checked,
                name,
                ty,
                storage,
                span: self.module_vars[i].span,
            });
        }
        for (i, f) in functions.iter_mut().enumerate() {
            let fname = f.qual_name.clone();
            f.exec_locals = self.exec_scopes.contains(&fname);
            let params = self.funcs[i].params.clone();
            f.params = params
                .iter()
                .map(|(n, s)| {
                    // A parameter that `del` may unassign (dynamic mode).
                    // `exec` in the function may assign or delete it too.
                    let checked = self.maybe_unassigned.contains(&(fname.clone(), n.clone()))
                        || self.uses_access
                        || (self.uses_exec && self.dir_scopes.contains(&fname));
                    tir::LocalVar {
                        name: n.clone(),
                        ty: self.ty(*s).unwrap_or(ValueType::None),
                        mutable: self.assigned(&fname, n) || checked,
                        checked,
                    }
                })
                .collect();
            let locals = self.funcs[i].locals.clone();
            f.locals = locals
                .iter()
                .map(|(n, s)| {
                    let checked = self.maybe_unassigned.contains(&(fname.clone(), n.clone()))
                        || self.dir_scopes.contains(&fname)
                        || n.contains(':')
                        || self.uses_access;
                    tir::LocalVar {
                        name: n.clone(),
                        ty: self.ty(*s).unwrap_or(ValueType::None),
                        mutable: self.mutable(&fname, n) || checked,
                        checked,
                    }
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
            mode: if self.dynamic {
                tir::Mode::Dynamic
            } else {
                tir::Mode::Typed
            },
            globals,
            functions,
            body,
            bindings,
            crates,
            main_imported: self.main_imported,
            uses_access: self.uses_access,
            uses_exec: self.uses_exec,
            imported_modules: self.imported_modules.iter().cloned().collect(),
            warnings: self
                .diags
                .clone()
                .sorted()
                .iter()
                .filter(|d| d.severity == crate::diagnostics::Severity::Warning)
                .cloned()
                .collect(),
        }
    }

    // ----- definite assignment ----------------------------------------------

    fn check_definite_assignment(&mut self, body: &[tir::Stmt], functions: &[tir::Function]) {
        let mut reported = HashSet::new();
        let mut diags = Diagnostics::new();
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
            &mut diags,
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
                &mut diags,
            );
        }
        if self.dynamic {
            // Python 1.0.1 raises NameError at run time; these variables
            // become checked `Option`s.
            self.maybe_unassigned = reported;
        } else {
            self.diags.extend(diags);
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
                ty: g.ty.name(),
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
                    ty: p.ty.name(),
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
                    ty: l.ty.name(),
                    location: f.span.into(),
                    reason: format!("inferred from {}", self.origin(*slot)),
                });
            }
            let ret = self.funcs[i].ret;
            observer.on_event(CompilerEvent::TypeResolved {
                subject: "return".into(),
                scope: f.name.clone(),
                name: f.name.clone(),
                ty: f.returns.name(),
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
                returns: f.returns.name(),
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
            types.insert(g.ty.clone());
        }
        for f in &m.functions {
            types.insert(f.returns.clone());
            types.extend(f.params.iter().map(|p| p.ty.clone()));
            types.extend(f.locals.iter().map(|p| p.ty.clone()));
        }
        types.insert(ValueType::Int);
        for t in types {
            let (repr, reason) = match &t {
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
                ValueType::Value => (
                    "pyxidize_rt::value::Value, checked at run time",
                    "dynamic mode: values of any type, with 1.0.1's run-time type errors",
                ),
                ValueType::List(_) => (
                    "pyxidize_rt::List<T>, a shared growable vector (Rc<RefCell<Vec<T>>>), cloned as a handle when a variable is read",
                    "lists are mutable and shared in Python 1.0.1: assignment and argument passing share one list, so changes are seen through every name",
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
            // `access x: ...` binds `x` in the scope (0.13.0).
            ast::StmtKind::Access {
                names: Some(names), ..
            } => {
                for name in names {
                    if !out.iter().any(|n| n.id == name.id) {
                        out.push(name.clone());
                    }
                }
            }
            ast::StmtKind::Assign { targets, .. } | ast::StmtKind::Del { targets } => {
                for t in targets {
                    for name in t.names() {
                        if !out.iter().any(|n| n.id == name.id) {
                            out.push(name.clone());
                        }
                    }
                }
            }
            ast::StmtKind::For {
                target,
                body,
                orelse,
                ..
            } => {
                for name in target.names() {
                    if !out.iter().any(|n| n.id == name.id) {
                        out.push(name.clone());
                    }
                }
                collect_assigned(body, out);
                if let Some(b) = orelse {
                    collect_assigned(b, out);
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
            ast::StmtKind::ClassDef(class) => {
                if !out.iter().any(|n| n.id == class.name.id) {
                    out.push(class.name.clone());
                }
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                collect_assigned(body, out);
                for h in handlers {
                    for name in h.target.iter().flat_map(|t| t.names()) {
                        if !out.iter().any(|n| n.id == name.id) {
                            out.push(name.clone());
                        }
                    }
                    collect_assigned(&h.body, out);
                }
                if let Some(b) = finally {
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
            ast::StmtKind::For {
                iter,
                target,
                body,
                orelse,
            } => {
                expr_names(iter, &mut set);
                for e in target.exprs() {
                    expr_names(e, &mut set);
                }
                collect_reads(body, out);
                if let Some(b) = orelse {
                    collect_reads(b, out);
                }
            }
            ast::StmtKind::ClassDef(class) => {
                for b in &class.bases {
                    expr_names(b, &mut set);
                }
                for st in &class.body {
                    if let ast::StmtKind::Assign { value, .. } = &st.kind {
                        expr_names(value, &mut set);
                    }
                }
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                collect_reads(body, out);
                for h in handlers {
                    if let Some(spec) = &h.spec {
                        expr_names(spec, &mut set);
                    }
                    if let Some(t) = &h.target {
                        for e in t.exprs() {
                            expr_names(e, &mut set);
                        }
                    }
                    collect_reads(&h.body, out);
                }
                if let Some(b) = finally {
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
        ast::StmtKind::Assign { value, targets } => {
            expr_names(value, &mut set);
            for t in targets {
                for e in t.exprs() {
                    expr_names(e, &mut set);
                }
            }
        }
        ast::StmtKind::Print { items, .. } => {
            for e in items {
                expr_names(e, &mut set);
            }
        }
        ast::StmtKind::Return { value: Some(v) } => expr_names(v, &mut set),
        ast::StmtKind::Del { targets } => {
            for t in targets {
                for e in t.exprs() {
                    expr_names(e, &mut set);
                }
            }
        }
        ast::StmtKind::Raise { exc, value } => {
            expr_names(exc, &mut set);
            if let Some(v) = value {
                expr_names(v, &mut set);
            }
        }
        _ => {}
    }
    out.extend(set);
}

/// Names read or assigned by a simple statement.
fn stmt_shallow_names(kind: &ast::StmtKind, out: &mut Vec<String>) {
    stmt_shallow_reads(kind, out);
    if let ast::StmtKind::Assign { targets, .. } | ast::StmtKind::Del { targets } = kind {
        for t in targets {
            for name in t.names() {
                out.push(name.id.clone());
            }
        }
    }
    if let ast::StmtKind::Access {
        names: Some(names), ..
    } = kind
    {
        out.extend(names.iter().map(|n| n.id.clone()));
    }
}

/// Names read in an expression (call targets excluded).
fn expr_names(e: &ast::Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ast::ExprKind::Name { id } => {
            out.insert(id.clone());
        }
        // The called name: a module variable holding a function, or a
        // built-in such as `eval` that looks at the module's names.
        ast::ExprKind::Call { func, .. } => {
            out.insert(func.id.clone());
        }
        _ => {}
    }
    for c in e.children() {
        expr_names(c, out);
    }
}

fn first_call_span(module: &ast::Module, name: &str) -> Option<Span> {
    fn in_expr(e: &ast::Expr, name: &str) -> Option<Span> {
        if let ast::ExprKind::Call { func, .. } = &e.kind
            && func.id == name
        {
            return Some(func.span);
        }
        e.children().into_iter().find_map(|c| in_expr(c, name))
    }
    fn in_block(stmts: &[ast::Stmt], name: &str) -> Option<Span> {
        stmts.iter().find_map(|s| match &s.kind {
            ast::StmtKind::Expr { value } => in_expr(value, name),
            ast::StmtKind::Assign { value, targets } => in_expr(value, name).or_else(|| {
                targets
                    .iter()
                    .flat_map(|t| t.exprs())
                    .find_map(|e| in_expr(e, name))
            }),
            ast::StmtKind::Print { items, .. } => items.iter().find_map(|e| in_expr(e, name)),
            ast::StmtKind::Return { value: Some(v) } => in_expr(v, name),
            ast::StmtKind::If { branches, orelse } => branches
                .iter()
                .find_map(|(t, b)| in_expr(t, name).or_else(|| in_block(b, name)))
                .or_else(|| orelse.as_ref().and_then(|b| in_block(b, name))),
            ast::StmtKind::While { test, body, orelse } => in_expr(test, name)
                .or_else(|| in_block(body, name))
                .or_else(|| orelse.as_ref().and_then(|b| in_block(b, name))),
            ast::StmtKind::For {
                iter, body, orelse, ..
            } => in_expr(iter, name)
                .or_else(|| in_block(body, name))
                .or_else(|| orelse.as_ref().and_then(|b| in_block(b, name))),
            ast::StmtKind::FuncDef(def) => in_block(&def.body, name),
            ast::StmtKind::Raise { exc, value } => {
                in_expr(exc, name).or_else(|| value.as_ref().and_then(|v| in_expr(v, name)))
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => in_block(body, name)
                .or_else(|| {
                    handlers.iter().find_map(|h| {
                        h.spec
                            .as_ref()
                            .and_then(|e| in_expr(e, name))
                            .or_else(|| {
                                h.target
                                    .iter()
                                    .flat_map(|t| t.exprs())
                                    .find_map(|e| in_expr(e, name))
                            })
                            .or_else(|| in_block(&h.body, name))
                    })
                })
                .or_else(|| finally.as_ref().and_then(|b| in_block(b, name))),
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
        tir::StmtKind::For { body, orelse, .. } => {
            contains_break(body) || orelse.as_ref().map(|b| block_completes(b)).unwrap_or(true)
        }
        tir::StmtKind::Raise { .. } => false,
        tir::StmtKind::Try {
            body,
            handlers,
            finally,
        } => match finally {
            Some(f) => block_completes(body) && block_completes(f),
            None => block_completes(body) || handlers.iter().any(|h| block_completes(&h.body)),
        },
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
        tir::StmtKind::Try {
            body,
            handlers,
            finally,
        } => {
            contains_break(body)
                || handlers.iter().any(|h| contains_break(&h.body))
                || finally.as_ref().map(|b| contains_break(b)).unwrap_or(false)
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
    if let tir::ExprKind::Var { var } = &e.kind
        && tracked(var)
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
            .with_note("Python 1.0.1 would raise NameError here on some paths; the profile rejects it at compile time"),
        );
    }
    for c in e.children() {
        da_reads(c, state, tracked, report, diags);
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
            for t in targets {
                for e in t.exprs() {
                    da_reads(e, state, tracked, report, diags);
                }
                if let Some(set) = state.as_mut() {
                    for var in t.vars() {
                        if tracked(var) {
                            set.insert(var.name().to_string());
                        }
                    }
                }
            }
        }
        tir::StmtKind::Del { targets } => {
            for t in targets {
                for e in t.exprs() {
                    da_reads(e, state, tracked, report, diags);
                }
                for var in t.vars() {
                    if !tracked(var) {
                        continue;
                    }
                    // Deleting an unassigned name is a NameError: read it.
                    let read = tir::Expr {
                        kind: tir::ExprKind::Var { var: var.clone() },
                        ty: ValueType::None,
                        span: s.span,
                        slot: 0,
                    };
                    da_reads(&read, state, tracked, report, diags);
                    if let Some(set) = state.as_mut() {
                        set.remove(var.name());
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
        // An access object now holds the name (0.13.0).
        tir::StmtKind::Access { vars, .. } => {
            if let Some(set) = state.as_mut() {
                for var in vars {
                    if tracked(var) {
                        set.insert(var.name().to_string());
                    }
                }
            }
        }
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
            // A name deleted in the body is unassigned from the second
            // time round, and after the loop.
            forget_deleted(state, body);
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
        tir::StmtKind::For {
            target,
            iter,
            body,
            orelse,
        } => {
            match iter {
                tir::ForIter::Range { start, stop, step } => {
                    for e in [start.as_ref(), stop.as_ref(), step.as_ref()] {
                        da_reads(e, state, tracked, report, diags);
                    }
                }
                tir::ForIter::Seq { seq } => da_reads(seq, state, tracked, report, diags),
            }
            forget_deleted(state, body);
            let mut inner = state.clone();
            for e in target.exprs() {
                da_reads(e, &inner, tracked, report, diags);
            }
            if let Some(set) = inner.as_mut() {
                for var in target.vars() {
                    if tracked(var) {
                        set.insert(var.name().to_string());
                    }
                }
            }
            da_block(body, &mut inner, tracked, report, diags);
            if let Some(body) = orelse {
                let mut inner = state.clone();
                da_block(body, &mut inner, tracked, report, diags);
            }
            // The body may run zero times, so neither the loop variable nor
            // anything assigned inside counts afterwards (conservative).
        }
        tir::StmtKind::Raise { exc, value } => {
            da_reads(exc, state, tracked, report, diags);
            if let Some(v) = value {
                da_reads(v, state, tracked, report, diags);
            }
            *state = None;
        }
        tir::StmtKind::ClassDef {
            target,
            bases,
            body,
            ..
        } => {
            for b in bases {
                da_reads(b, state, tracked, report, diags);
            }
            da_block(body, state, tracked, report, diags);
            if let Some(set) = state.as_mut()
                && tracked(target)
            {
                set.insert(target.name().to_string());
            }
        }
        tir::StmtKind::Try {
            body,
            handlers,
            finally,
        } => {
            let mut before = state.clone();
            let mut after = before.clone();
            da_block(body, &mut after, tracked, report, diags);
            // A handler or `finally` can start after a `del` in the body.
            forget_deleted(&mut before, body);
            if let Some(fin) = finally {
                // The finally suite can run after any part of the body, so
                // only what was assigned before counts inside it.
                let mut f = before.clone();
                da_block(fin, &mut f, tracked, report, diags);
                *state = match (after, f) {
                    (Some(a), Some(f)) => Some(a.union(&f).cloned().collect()),
                    _ => None,
                };
            } else {
                // A handler can start after any part of the body.
                let mut result = after;
                for h in handlers {
                    let mut hs = before.clone();
                    if let Some(spec) = &h.spec {
                        da_reads(spec, &hs, tracked, report, diags);
                    }
                    if let Some(t) = &h.target {
                        for e in t.exprs() {
                            da_reads(e, &hs, tracked, report, diags);
                        }
                        if let Some(set) = hs.as_mut() {
                            for var in t.vars() {
                                if tracked(var) {
                                    set.insert(var.name().to_string());
                                }
                            }
                        }
                    }
                    da_block(&h.body, &mut hs, tracked, report, diags);
                    result = join(result, hs);
                }
                *state = result;
            }
        }
    }
}

/// Takes out of `state` every name a `del` in `stmts` may delete.
fn forget_deleted(state: &mut Option<BTreeSet<String>>, stmts: &[tir::Stmt]) {
    let Some(set) = state.as_mut() else { return };
    let mut deleted = Vec::new();
    deleted_in(stmts, &mut deleted);
    for name in deleted {
        set.remove(&name);
    }
}

fn deleted_in(stmts: &[tir::Stmt], out: &mut Vec<String>) {
    for s in stmts {
        match &s.kind {
            tir::StmtKind::Del { targets } => {
                for t in targets {
                    out.extend(t.vars().into_iter().map(|v| v.name().to_string()));
                }
            }
            tir::StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    deleted_in(b, out);
                }
                if let Some(b) = orelse {
                    deleted_in(b, out);
                }
            }
            tir::StmtKind::While { body, orelse, .. } | tir::StmtKind::For { body, orelse, .. } => {
                deleted_in(body, out);
                if let Some(b) = orelse {
                    deleted_in(b, out);
                }
            }
            tir::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                deleted_in(body, out);
                for h in handlers {
                    deleted_in(&h.body, out);
                }
                if let Some(b) = finally {
                    deleted_in(b, out);
                }
            }
            _ => {}
        }
    }
}

/// Every `lambda` in a block, outermost first, including those inside
/// function, class and lambda bodies.
fn lambdas_in_block<'m>(stmts: &'m [ast::Stmt], out: &mut Vec<&'m ast::FuncDef>) {
    for s in stmts {
        match &s.kind {
            ast::StmtKind::Expr { value } => lambdas_in_expr(value, out),
            ast::StmtKind::Assign { targets, value } => {
                for t in targets {
                    for e in t.exprs() {
                        lambdas_in_expr(e, out);
                    }
                }
                lambdas_in_expr(value, out);
            }
            ast::StmtKind::Del { targets } => {
                for e in targets.iter().flat_map(|t| t.exprs()) {
                    lambdas_in_expr(e, out);
                }
            }
            ast::StmtKind::Print { items, .. } => {
                for e in items {
                    lambdas_in_expr(e, out);
                }
            }
            ast::StmtKind::Return { value: Some(v) } => lambdas_in_expr(v, out),
            ast::StmtKind::If { branches, orelse } => {
                for (t, b) in branches {
                    lambdas_in_expr(t, out);
                    lambdas_in_block(b, out);
                }
                if let Some(b) = orelse {
                    lambdas_in_block(b, out);
                }
            }
            ast::StmtKind::While { test, body, orelse } => {
                lambdas_in_expr(test, out);
                lambdas_in_block(body, out);
                if let Some(b) = orelse {
                    lambdas_in_block(b, out);
                }
            }
            ast::StmtKind::For {
                target,
                iter,
                body,
                orelse,
            } => {
                for e in target.exprs() {
                    lambdas_in_expr(e, out);
                }
                lambdas_in_expr(iter, out);
                lambdas_in_block(body, out);
                if let Some(b) = orelse {
                    lambdas_in_block(b, out);
                }
            }
            ast::StmtKind::FuncDef(def) => lambdas_in_block(&def.body, out),
            ast::StmtKind::ClassDef(class) => {
                for b in &class.bases {
                    lambdas_in_expr(b, out);
                }
                lambdas_in_block(&class.body, out);
            }
            ast::StmtKind::Raise { exc, value } => {
                lambdas_in_expr(exc, out);
                if let Some(v) = value {
                    lambdas_in_expr(v, out);
                }
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                lambdas_in_block(body, out);
                for h in handlers {
                    if let Some(spec) = &h.spec {
                        lambdas_in_expr(spec, out);
                    }
                    for e in h.target.iter().flat_map(|t| t.exprs()) {
                        lambdas_in_expr(e, out);
                    }
                    lambdas_in_block(&h.body, out);
                }
                if let Some(b) = finally {
                    lambdas_in_block(b, out);
                }
            }
            _ => {}
        }
    }
}

fn lambdas_in_expr<'m>(e: &'m ast::Expr, out: &mut Vec<&'m ast::FuncDef>) {
    if let ast::ExprKind::Lambda { def } = &e.kind {
        out.push(def);
        lambdas_in_block(&def.body, out);
        return;
    }
    for c in e.children() {
        lambdas_in_expr(c, out);
    }
}

/// The `def` statements of a block, in blocks inside it too (`if`,
/// `while`, `for`, `try`), but not inside functions or classes.
fn defs_in_block<'a>(stmts: &'a [ast::Stmt], out: &mut Vec<&'a ast::FuncDef>) {
    for s in stmts {
        match &s.kind {
            ast::StmtKind::FuncDef(def) => out.push(def),
            ast::StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    defs_in_block(b, out);
                }
                if let Some(b) = orelse {
                    defs_in_block(b, out);
                }
            }
            ast::StmtKind::While { body, orelse, .. } | ast::StmtKind::For { body, orelse, .. } => {
                defs_in_block(body, out);
                if let Some(b) = orelse {
                    defs_in_block(b, out);
                }
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                defs_in_block(body, out);
                for h in handlers {
                    defs_in_block(&h.body, out);
                }
                if let Some(b) = finally {
                    defs_in_block(b, out);
                }
            }
            _ => {}
        }
    }
}

/// Names declared `global` anywhere inside the functions of a block.
fn globals_declared(stmts: &[ast::Stmt], out: &mut HashSet<String>) {
    for s in stmts {
        match &s.kind {
            ast::StmtKind::Global { names } => {
                out.extend(names.iter().map(|n| n.id.clone()));
            }
            ast::StmtKind::FuncDef(def) => globals_declared(&def.body, out),
            ast::StmtKind::ClassDef(class) => globals_declared(&class.body, out),
            ast::StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    globals_declared(b, out);
                }
                if let Some(b) = orelse {
                    globals_declared(b, out);
                }
            }
            ast::StmtKind::While { body, orelse, .. } | ast::StmtKind::For { body, orelse, .. } => {
                globals_declared(body, out);
                if let Some(b) = orelse {
                    globals_declared(b, out);
                }
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                globals_declared(body, out);
                for h in handlers {
                    globals_declared(&h.body, out);
                }
                if let Some(b) = finally {
                    globals_declared(b, out);
                }
            }
            _ => {}
        }
    }
}

/// The classes of a block, in blocks inside it and inside those classes'
/// bodies, but not inside functions.
fn classes_in_block<'a>(stmts: &'a [ast::Stmt], out: &mut Vec<&'a ast::ClassDef>) {
    for s in stmts {
        match &s.kind {
            ast::StmtKind::ClassDef(class) => {
                out.push(class);
                classes_in_block(&class.body, out);
            }
            ast::StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    classes_in_block(b, out);
                }
                if let Some(b) = orelse {
                    classes_in_block(b, out);
                }
            }
            ast::StmtKind::While { body, orelse, .. } | ast::StmtKind::For { body, orelse, .. } => {
                classes_in_block(body, out);
                if let Some(b) = orelse {
                    classes_in_block(b, out);
                }
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                classes_in_block(body, out);
                for h in handlers {
                    classes_in_block(&h.body, out);
                }
                if let Some(b) = finally {
                    classes_in_block(b, out);
                }
            }
            _ => {}
        }
    }
}

/// [1.0.1] compile.c: a `global` statement applies from where it appears,
/// so a name stored before it (in source order) is also a local of the
/// function. Collects those names.
fn stored_before_global(
    stmts: &[ast::Stmt],
    declared: &mut HashSet<String>,
    out: &mut HashSet<String>,
) {
    let store = |n: &str, declared: &HashSet<String>, out: &mut HashSet<String>| {
        if !declared.contains(n) {
            out.insert(n.to_string());
        }
    };
    for s in stmts {
        match &s.kind {
            ast::StmtKind::Global { names } => {
                declared.extend(names.iter().map(|n| n.id.clone()));
            }
            ast::StmtKind::Assign { targets, .. } | ast::StmtKind::Del { targets } => {
                for t in targets {
                    for n in t.names() {
                        store(&n.id, declared, out);
                    }
                }
            }
            ast::StmtKind::FuncDef(def) => store(&def.name.id, declared, out),
            ast::StmtKind::ClassDef(class) => store(&class.name.id, declared, out),
            ast::StmtKind::Access {
                names: Some(names), ..
            } => {
                for n in names {
                    store(&n.id, declared, out);
                }
            }
            ast::StmtKind::For {
                target,
                body,
                orelse,
                ..
            } => {
                for n in target.names() {
                    store(&n.id, declared, out);
                }
                stored_before_global(body, declared, out);
                if let Some(b) = orelse {
                    stored_before_global(b, declared, out);
                }
            }
            ast::StmtKind::If { branches, orelse } => {
                for (_, b) in branches {
                    stored_before_global(b, declared, out);
                }
                if let Some(b) = orelse {
                    stored_before_global(b, declared, out);
                }
            }
            ast::StmtKind::While { body, orelse, .. } => {
                stored_before_global(body, declared, out);
                if let Some(b) = orelse {
                    stored_before_global(b, declared, out);
                }
            }
            ast::StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                stored_before_global(body, declared, out);
                for h in handlers {
                    for n in h.target.iter().flat_map(|t| t.names()) {
                        store(&n.id, declared, out);
                    }
                    stored_before_global(&h.body, declared, out);
                }
                if let Some(b) = finally {
                    stored_before_global(b, declared, out);
                }
            }
            _ => {}
        }
    }
}
