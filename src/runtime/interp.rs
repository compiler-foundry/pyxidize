//! The interpreter for code that the program builds while it runs (0.14.0,
//! decision D55): `exec`, `execfile`, `compile`, and `eval` in programs
//! that use them.
//!
//! The code is parsed with the compiler's own parser (`crate::syntax`) and
//! walked as a tree. Its names live in namespaces: a dictionary
//! (`exec ... in d`, a function's locals), or a module of the program,
//! whose variables the generated code reads and writes through the
//! [`Host`] callback, so `exec` sees and changes the program's own
//! variables. Everything else the interpreter cannot do by itself (calls of
//! compiled functions, classes and built-ins, printing, own modules) also
//! goes through the host. Functions and classes defined by the code are
//! ordinary values: an interpreted function is `Value::IFunc`, which the
//! generated code calls back into [`call`].

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::syntax::ast::{BinOp, BoolOp, CmpOp, Expr, ExprKind, FuncDef, Stmt, StmtKind, Target, UnaryOp};
use crate::value::{self as pv, Dict, Value};
use crate::{ErrorKind, PyErr, PyResult};

/// What the interpreter asks of the generated code.
pub enum HostCall<'a> {
    /// Call a value the program compiled: a function, a method, a class or
    /// a built-in.
    Call(&'a Value, Vec<Value>),
    /// `receiver.name(args)` on anything but an instance or a class.
    Method(&'a Value, &'a str, Vec<Value>),
    /// `o.name`, `o.name = v` and `del o.name` on a module of the program
    /// or a built-in module.
    GetAttr(&'a Value, &'a str),
    SetAttr(&'a Value, &'a str, Value),
    DelAttr(&'a Value, &'a str),
    /// `dir(o)`.
    Dir(&'a Value),
    /// The representation of a value, `__repr__` included.
    Repr(&'a Value),
    /// `print` of one item, the end of a `print` line, and an expression
    /// statement's value.
    PrintItem(&'a Value),
    PrintNewline,
    PrintExpr(&'a Value),
    /// A variable of a module of the program (`__main__` included): its
    /// value, `None` if unbound.
    ModGet(&'a str, &'a str),
    ModSet(&'a str, &'a str, Value),
    /// Gives `Some` if the variable was bound.
    ModDel(&'a str, &'a str),
    /// `import name`: the program's own module (its code runs on first
    /// import) or a built-in one; `None` for any other name.
    Import(&'a str),
}

/// The generated code's answer: `None` where the call has no value.
pub type Host<'a> = dyn FnMut(HostCall<'_>) -> PyResult<Option<Value>> + 'a;

/// Where names live.
#[derive(Clone)]
pub enum Ns {
    /// A dictionary (`exec ... in d`, a function's locals, a class body).
    Dict(Dict),
    /// A module's variables: one of the program's (through the host), or
    /// one this interpreter loaded from a `.py` file.
    Module(Rc<str>),
}

/// A function defined by interpreted code.
pub struct IFunc {
    pub name: Rc<str>,
    params: Vec<String>,
    varargs: bool,
    body: Rc<Vec<Stmt>>,
    globals: Ns,
    /// [1.0.1] compile.c: the names the body assigns (unless declared
    /// `global`) and the parameters are the function's locals.
    locals: Rc<HashSet<String>>,
}

/// What `compile()` was asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CodeKind {
    Exec,
    Eval,
}

/// A code object (`compile()`).
pub struct CodeObj {
    pub body: Rc<Vec<Stmt>>,
    pub kind: CodeKind,
    pub file: Rc<str>,
}

thread_local! {
    /// Modules this interpreter loaded from `.py` files; their variables
    /// are kept in `modules::EXTRAS`.
    static LOADED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

fn loaded(m: &str) -> bool {
    LOADED.with(|l| l.borrow().contains(m))
}

/// [1.0.1] bltinmodule.c: the built-in functions.
const BUILTINS: &[&str] = &[
    "abs", "apply", "chr", "cmp", "coerce", "compile", "dir", "divmod", "eval", "execfile",
    "filter", "float", "getattr", "hasattr", "hash", "hex", "id", "input", "int", "len", "long",
    "map", "max", "min", "oct", "open", "ord", "pow", "range", "raw_input", "reduce", "reload",
    "repr", "round", "setattr", "str", "type", "xrange",
];

/// The standard exceptions, strings in 1.0.1.
const EXCEPTIONS: &[&str] = &[
    "AccessError", "AttributeError", "ConflictError", "EOFError", "IOError", "ImportError",
    "IndexError", "KeyError", "KeyboardInterrupt", "MemoryError", "NameError", "OverflowError",
    "RuntimeError", "SyntaxError", "SystemError", "SystemExit", "TypeError", "ValueError",
    "ZeroDivisionError",
];

fn builtin(name: &str) -> Option<Value> {
    if name == "None" {
        return Some(Value::None);
    }
    if EXCEPTIONS.contains(&name) {
        return Some(Value::str(name));
    }
    if BUILTINS.contains(&name) {
        return Some(Value::builtin(name));
    }
    None
}

fn err(kind: ErrorKind, message: &str, line: u32) -> PyErr {
    PyErr::new(kind, message, line)
}

/// A standard exception that `ErrorKind` does not list.
fn named(name: &str, message: &str, line: u32) -> PyErr {
    PyErr {
        name: Rc::from(name),
        value: crate::ErrValue::Message(message.to_string()),
        line,
        trace: Vec::new(),
    }
}

/// An error leaving interpreted code takes the line of the statement in
/// the program that ran it (the interpreted code's own lines belong to
/// another text).
fn at(mut e: PyErr, line: u32) -> PyErr {
    e.line = line;
    e.trace.clear();
    e
}

/// Parses code text; a syntax error is 1.0.1's `SyntaxError`.
fn parse(text: &str, file: &str) -> PyResult<Rc<Vec<Stmt>>> {
    // 1.0.1 accepts code without a final newline.
    let mut src = text.replace("\r\n", "\n");
    if !src.ends_with('\n') {
        src.push('\n');
    }
    crate::syntax::parse_text(file, &src)
        .map(|m| Rc::new(m.body))
        .map_err(|(code, line)| match code.as_str() {
            // [1.0.1] parsenumber: a decimal literal too large for an int.
            "E106" => err(ErrorKind::OverflowError, "integer literal too large", line),
            _ => err(ErrorKind::SyntaxError, "invalid syntax", line),
        })
}

/// An expression to evaluate: `eval_input`, one expression statement.
fn parse_expr(text: &str) -> PyResult<Expr> {
    let body = parse(text.trim_start_matches([' ', '\t']), "<string>")?;
    match body.as_slice() {
        [Stmt {
            kind: StmtKind::Expr { value },
            ..
        }] => Ok(value.clone()),
        [] => Err(err(ErrorKind::SyntaxError, "unexpected EOF while parsing", 1)),
        _ => Err(err(ErrorKind::SyntaxError, "invalid syntax", 1)),
    }
}

/// `compile(string, filename, kind)`.
pub fn compile(args: &[Value], line: u32) -> PyResult<Value> {
    let (Some(Value::Str(text)), Some(Value::Str(file)), Some(Value::Str(kind))) =
        (args.first(), args.get(1), args.get(2))
    else {
        return Err(pv::bad_format("sss", line));
    };
    if args.len() != 3 {
        return Err(pv::bad_format("sss", line));
    }
    let kind = match &**kind {
        "exec" => CodeKind::Exec,
        "eval" => CodeKind::Eval,
        // [1.0.1] bltinmodule.c builtin_compile: no 'single' mode yet.
        _ => {
            return Err(err(
                ErrorKind::ValueError,
                "compile() mode must be 'exec' or 'eval'",
                line,
            ));
        }
    };
    let body = if kind == CodeKind::Eval {
        let e = parse_expr(text).map_err(|e| at(e, line))?;
        let span = e.span;
        Rc::new(vec![Stmt {
            kind: StmtKind::Expr { value: e },
            span,
        }])
    } else {
        parse(text, file).map_err(|e| at(e, line))?
    };
    Ok(Value::Code(Rc::new(CodeObj {
        body,
        kind,
        file: Rc::from(&**file),
    })))
}

enum Flow {
    Next,
    Break,
    Continue,
    Return(Value),
}

struct Frame {
    globals: Ns,
    locals: Ns,
    /// In a function: its local names.
    fast: Option<Rc<HashSet<String>>>,
    /// Names declared `global` outside functions.
    declared: HashSet<String>,
}

struct Interp<'h, 'a> {
    host: &'h mut Host<'a>,
}

/// Calls an interpreted function from the generated code.
pub fn call(f: &Rc<IFunc>, args: Vec<Value>, host: &mut Host<'_>, line: u32) -> PyResult<Value> {
    let mut i = Interp { host };
    i.call_ifunc(f, args, line).map_err(|e| at(e, line))
}

/// `exec code in globals, locals` (and `execfile`, with `code` the file's
/// text): runs it with those namespaces.
pub fn exec(code: &Value, globals: Ns, locals: Ns, host: &mut Host<'_>, line: u32) -> PyResult<()> {
    let mut i = Interp { host };
    i.exec_value(code, globals, locals, line)
}

/// `execfile(name, globals, locals)`.
pub fn execfile(name: &Value, globals: Ns, locals: Ns, host: &mut Host<'_>, line: u32) -> PyResult<()> {
    let mut i = Interp { host };
    i.execfile(name, globals, locals, line)
}

/// `eval(code, globals, locals)`: a string holds an expression; a code
/// object from `compile()` runs.
pub fn eval(code: &Value, globals: Ns, locals: Ns, host: &mut Host<'_>, line: u32) -> PyResult<Value> {
    let mut i = Interp { host };
    i.eval_value(code, globals, locals, line)
}

impl Ns {
    /// A module of the program, by name.
    pub fn module(name: &str) -> Ns {
        Ns::Module(Rc::from(name))
    }
}

/// The generated code's `exec code in g, l` (`mode` "exec"),
/// `execfile(...)` ("file"), `eval(...)` ("eval") and `input(...)`
/// ("input"), with the current scope's namespaces for those not given.
pub fn run(
    mode: &str,
    args: Vec<Value>,
    globals: Ns,
    locals: Ns,
    host: &mut Host<'_>,
    line: u32,
) -> PyResult<Value> {
    let mut i = Interp { host };
    let mut fr = Frame {
        globals,
        locals,
        fast: None,
        declared: HashSet::new(),
    };
    let f = match mode {
        "file" => "execfile",
        "eval" => "eval",
        "input" => "input",
        _ => {
            if args.is_empty() || args.len() > 3 {
                return Err(pv::bad_argument_list(line));
            }
            let (g, l) = i.namespaces(&fr, args.get(1), args.get(2), line)?;
            i.exec_value(&args[0], g, l, line)?;
            return Ok(Value::None);
        }
    };
    if !(f == "input" || (1..=3).contains(&args.len())) {
        return Err(pv::bad_argument_list(line));
    }
    i.call_in(&mut fr, &Value::builtin(f), args, line)
}

/// A namespace from the dictionary `exec ... in d` gives.
pub fn dict_ns(v: &Value, line: u32) -> PyResult<Ns> {
    match v {
        Value::Dict(d) => Ok(Ns::Dict(d.clone())),
        _ => Err(err(ErrorKind::TypeError, "exec 2nd/3rd args must be dict or None", line)),
    }
}

/// [1.0.1] compile.c: a function's locals are the names its body binds,
/// unless declared `global`.
fn function_locals(def: &FuncDef) -> HashSet<String> {
    fn walk(stmts: &[Stmt], out: &mut HashSet<String>, globals: &mut HashSet<String>) {
        for s in stmts {
            match &s.kind {
                StmtKind::Assign { targets, .. } | StmtKind::Del { targets } => {
                    for t in targets {
                        out.extend(t.names().into_iter().map(|n| n.id.clone()));
                    }
                }
                StmtKind::FuncDef(d) => {
                    out.insert(d.name.id.clone());
                }
                StmtKind::ClassDef(c) => {
                    out.insert(c.name.id.clone());
                }
                StmtKind::Import { names } => out.extend(names.iter().map(|n| n.id.clone())),
                StmtKind::FromImport {
                    names: Some(names), ..
                } => out.extend(names.iter().map(|n| n.id.clone())),
                StmtKind::Global { names } => globals.extend(names.iter().map(|n| n.id.clone())),
                StmtKind::Access {
                    names: Some(names), ..
                } => out.extend(names.iter().map(|n| n.id.clone())),
                StmtKind::For {
                    target,
                    body,
                    orelse,
                    ..
                } => {
                    out.extend(target.names().into_iter().map(|n| n.id.clone()));
                    walk(body, out, globals);
                    if let Some(b) = orelse {
                        walk(b, out, globals);
                    }
                }
                StmtKind::If { branches, orelse } => {
                    for (_, b) in branches {
                        walk(b, out, globals);
                    }
                    if let Some(b) = orelse {
                        walk(b, out, globals);
                    }
                }
                StmtKind::While { body, orelse, .. } => {
                    walk(body, out, globals);
                    if let Some(b) = orelse {
                        walk(b, out, globals);
                    }
                }
                StmtKind::Try {
                    body,
                    handlers,
                    finally,
                } => {
                    walk(body, out, globals);
                    for h in handlers {
                        if let Some(t) = &h.target {
                            out.extend(t.names().into_iter().map(|n| n.id.clone()));
                        }
                        walk(&h.body, out, globals);
                    }
                    if let Some(b) = finally {
                        walk(b, out, globals);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = HashSet::new();
    let mut globals = HashSet::new();
    walk(&def.body, &mut out, &mut globals);
    out.extend(def.params.iter().map(|p| p.id.clone()));
    out.retain(|n| !globals.contains(n));
    out
}

impl Interp<'_, '_> {
    fn host(&mut self, h: HostCall<'_>) -> PyResult<Option<Value>> {
        (self.host)(h)
    }

    // ----- namespaces -----------------------------------------------------

    fn ns_get(&mut self, ns: &Ns, name: &str) -> PyResult<Option<Value>> {
        match ns {
            Ns::Dict(d) => Ok(d.get_str(name)),
            Ns::Module(m) if loaded(m) => Ok(crate::modules::extra_get(m, name)),
            Ns::Module(m) => self.host(HostCall::ModGet(m, name)),
        }
    }

    fn ns_set(&mut self, ns: &Ns, name: &str, v: Value) -> PyResult<()> {
        match ns {
            Ns::Dict(d) => {
                d.set_str(name, v);
                Ok(())
            }
            Ns::Module(m) if loaded(m) => {
                crate::modules::extra_set(m, name, v);
                Ok(())
            }
            Ns::Module(m) => self.host(HostCall::ModSet(m, name, v)).map(|_| ()),
        }
    }

    fn ns_del(&mut self, ns: &Ns, name: &str) -> PyResult<bool> {
        match ns {
            Ns::Dict(d) => Ok(d.remove_str(name)),
            Ns::Module(m) if loaded(m) => Ok(crate::modules::extra_del(m, name)),
            Ns::Module(m) => Ok(self.host(HostCall::ModDel(m, name))?.is_some()),
        }
    }

    fn load(&mut self, fr: &Frame, name: &str, line: u32) -> PyResult<Value> {
        let found = match &fr.fast {
            Some(fast) if fast.contains(name) => match self.ns_get(&fr.locals, name)? {
                Some(v) => Some(v),
                None => return Err(err(ErrorKind::NameError, "undefined local variable", line)),
            },
            Some(_) => None,
            None => self.ns_get(&fr.locals, name)?,
        };
        let found = match found {
            Some(v) => Some(v),
            None => self.ns_get(&fr.globals, name)?,
        };
        match found.or_else(|| builtin(name)) {
            Some(v) => crate::access::unwrap(v, crate::access::Caller::Module, line),
            None => Err(err(ErrorKind::NameError, name, line)),
        }
    }

    fn is_global(fr: &Frame, name: &str) -> bool {
        match &fr.fast {
            Some(fast) => !fast.contains(name),
            None => fr.declared.contains(name),
        }
    }

    fn store(&mut self, fr: &Frame, name: &str, v: Value) -> PyResult<()> {
        if Self::is_global(fr, name) {
            self.ns_set(&fr.globals, name, v)
        } else {
            self.ns_set(&fr.locals, name, v)
        }
    }

    fn delete(&mut self, fr: &Frame, name: &str, line: u32) -> PyResult<()> {
        let removed = if Self::is_global(fr, name) {
            self.ns_del(&fr.globals, name)?
        } else {
            self.ns_del(&fr.locals, name)?
        };
        if removed {
            Ok(())
        } else if fr.fast.is_some() && !Self::is_global(fr, name) {
            Err(err(ErrorKind::NameError, "undefined local variable", line))
        } else {
            Err(err(ErrorKind::NameError, name, line))
        }
    }

    // ----- calls ----------------------------------------------------------

    fn call_ifunc(&mut self, f: &Rc<IFunc>, args: Vec<Value>, line: u32) -> PyResult<Value> {
        let n = f.params.len();
        let locals = Dict::new();
        if f.varargs {
            let fixed = n - 1;
            if args.len() < fixed {
                return Err(pv::not_enough_arguments(line));
            }
            let mut it = args.into_iter();
            for p in &f.params[..fixed] {
                locals.set_str(p, it.next().expect("counted"));
            }
            locals.set_str(&f.params[fixed], Value::tuple(it.collect()));
        } else {
            // [1.0.1] One argument for several parameters is unpacked.
            let args = match (n, args.len()) {
                (n, 1) if n > 1 => match &args[0] {
                    Value::Tuple(t) if t.len() == n => t.to_vec(),
                    _ => return Err(pv::arg_count_mismatch(line)),
                },
                _ => args,
            };
            if args.len() != n {
                return Err(pv::arg_count_mismatch(line));
            }
            for (p, a) in f.params.iter().zip(args) {
                locals.set_str(p, a);
            }
        }
        let mut fr = Frame {
            globals: f.globals.clone(),
            locals: Ns::Dict(locals),
            fast: Some(f.locals.clone()),
            declared: HashSet::new(),
        };
        match self.exec_block(&mut fr, &f.body)? {
            Flow::Return(v) => Ok(v),
            _ => Ok(Value::None),
        }
    }

    fn call_value(&mut self, f: &Value, args: Vec<Value>, line: u32) -> PyResult<Value> {
        match f {
            Value::IFunc(func) => self.call_ifunc(func, args, line),
            Value::IMethod(m) => {
                let mut all = Vec::with_capacity(args.len() + 1);
                all.push(m.0.clone());
                all.extend(args);
                let func = m.1.clone();
                self.call_ifunc(&func, all, line)
            }
            Value::Builtin(name) if &**name == "compile" => compile(&args, line),
            _ => Ok(self.host(HostCall::Call(f, args))?.unwrap_or(Value::None)),
        }
    }

    /// `name(args)`: the built-ins that need the caller's namespaces.
    fn call_in(&mut self, fr: &mut Frame, f: &Value, args: Vec<Value>, line: u32) -> PyResult<Value> {
        if let Value::Builtin(name) = f {
            match (&**name, args.len()) {
                ("eval", 1..=3) => {
                    let (g, l) = self.namespaces(fr, args.get(1), args.get(2), line)?;
                    return self.eval_value(&args[0], g, l, line);
                }
                ("execfile", 1..=3) => {
                    let (g, l) = self.namespaces(fr, args.get(1), args.get(2), line)?;
                    return self.execfile(&args[0], g, l, line).map(|_| Value::None);
                }
                ("input", _) => {
                    let text = self.host(HostCall::Call(&Value::builtin("raw_input"), args))?
                        .unwrap_or(Value::None);
                    let (g, l) = (fr.globals.clone(), fr.locals.clone());
                    return self.eval_value(&text, g, l, line);
                }
                ("dir", 0) => {
                    let mut names: Vec<String> = match &fr.locals {
                        Ns::Dict(d) => d
                            .items_vec()
                            .into_iter()
                            .filter_map(|(k, _)| match k {
                                Value::Str(s) => Some(s.to_string()),
                                _ => None,
                            })
                            .collect(),
                        Ns::Module(m) => {
                            let v = self.host(HostCall::Dir(&Value::Module(m.clone())))?;
                            return Ok(v.unwrap_or(Value::None));
                        }
                    };
                    names.sort();
                    return Ok(Value::list(names.into_iter().map(Value::from).collect()));
                }
                _ => {}
            }
        }
        self.call_value(f, args, line)
    }

    /// The namespaces `eval`, `exec` and `execfile` use: the dictionaries
    /// given, or the caller's.
    fn namespaces(
        &mut self,
        fr: &Frame,
        g: Option<&Value>,
        l: Option<&Value>,
        line: u32,
    ) -> PyResult<(Ns, Ns)> {
        match g {
            None | Some(Value::None) => Ok((fr.globals.clone(), fr.locals.clone())),
            Some(g) => {
                let g = dict_ns(g, line)?;
                let l = match l {
                    None | Some(Value::None) => g.clone(),
                    Some(l) => dict_ns(l, line)?,
                };
                Ok((g, l))
            }
        }
    }

    fn execfile(&mut self, name: &Value, globals: Ns, locals: Ns, line: u32) -> PyResult<()> {
        let Value::Str(path) = name else {
            return Err(pv::bad_format("s|O!O!", line));
        };
        let bytes = std::fs::read(&**path)
            .map_err(|_| named("IOError", "execfile cannot open file", line))?;
        let text: String = bytes.iter().map(|&b| b as char).collect();
        let body = parse(&text, path).map_err(|e| at(e, line))?;
        let mut fr = Frame {
            globals,
            locals,
            fast: None,
            declared: HashSet::new(),
        };
        self.exec_block(&mut fr, &body).map(|_| ()).map_err(|e| at(e, line))
    }

    fn exec_value(&mut self, code: &Value, globals: Ns, locals: Ns, line: u32) -> PyResult<()> {
        let body = match code {
            Value::Str(s) => parse(s, "<string>").map_err(|e| at(e, line))?,
            Value::Code(c) => c.body.clone(),
            Value::File(f) => {
                let text = crate::files::call_method(f, "read", &[], line)?;
                parse(&pv::to_str(&text), "<file>").map_err(|e| at(e, line))?
            }
            _ => {
                return Err(err(
                    ErrorKind::TypeError,
                    "exec 1st arg must be string, code or file object",
                    line,
                ));
            }
        };
        let mut fr = Frame {
            globals,
            locals,
            fast: None,
            declared: HashSet::new(),
        };
        self.exec_block(&mut fr, &body).map(|_| ()).map_err(|e| at(e, line))
    }

    fn eval_value(&mut self, code: &Value, globals: Ns, locals: Ns, line: u32) -> PyResult<Value> {
        let mut fr = Frame {
            globals,
            locals,
            fast: None,
            declared: HashSet::new(),
        };
        match code {
            Value::Str(s) => {
                let e = parse_expr(s).map_err(|e| at(e, line))?;
                self.eval(&mut fr, &e).map_err(|e| at(e, line))
            }
            Value::Code(c) => match (c.kind, c.body.as_slice()) {
                (
                    CodeKind::Eval,
                    [Stmt {
                        kind: StmtKind::Expr { value },
                        ..
                    }],
                ) => self.eval(&mut fr, value).map_err(|e| at(e, line)),
                _ => {
                    let body = c.body.clone();
                    self.exec_block(&mut fr, &body).map_err(|e| at(e, line))?;
                    Ok(Value::None)
                }
            },
            _ => Err(err(
                ErrorKind::TypeError,
                "eval() argument 1 must be string or code object",
                line,
            )),
        }
    }

    // ----- imports --------------------------------------------------------

    fn import(&mut self, name: &str, line: u32) -> PyResult<Value> {
        if loaded(name) {
            return Ok(Value::Module(Rc::from(name)));
        }
        if let Some(v) = self.host(HostCall::Import(name))? {
            crate::modules::note_imported(&[name]);
            return Ok(v);
        }
        // [1.0.1] import.c: a `.py` file on `sys.path`, run as a module.
        let path = crate::modules::attr("sys.path", "");
        let dirs: Vec<String> = match &path {
            Value::List(l) => l.to_vec().iter().map(pv::to_str).collect(),
            _ => vec![String::new()],
        };
        for dir in dirs {
            let file = if dir.is_empty() {
                format!("{name}.py")
            } else {
                format!("{dir}/{name}.py")
            };
            let Ok(bytes) = std::fs::read(&file) else {
                continue;
            };
            let text: String = bytes.iter().map(|&b| b as char).collect();
            let body = parse(&text, &file).map_err(|e| at(e, line))?;
            LOADED.with(|l| l.borrow_mut().insert(name.to_string()));
            crate::modules::note_imported(&[name]);
            crate::modules::extra_set(name, "__name__", Value::str(name));
            let m: Rc<str> = Rc::from(name);
            let mut fr = Frame {
                globals: Ns::Module(m.clone()),
                locals: Ns::Module(m.clone()),
                fast: None,
                declared: HashSet::new(),
            };
            self.exec_block(&mut fr, &body).map_err(|e| at(e, line))?;
            return Ok(Value::Module(m));
        }
        Err(named("ImportError", &format!("No module named {name}"), line))
    }

    fn module_names(&mut self, m: &Value) -> PyResult<Vec<String>> {
        if let Value::Module(name) = m
            && loaded(name)
        {
            return Ok(crate::modules::extra_names(name));
        }
        let list = self.host(HostCall::Dir(m))?.unwrap_or(Value::None);
        Ok(match list {
            Value::List(l) => l.to_vec().iter().map(pv::to_str).collect(),
            _ => Vec::new(),
        })
    }

    // ----- attributes -----------------------------------------------------

    fn getattr(&mut self, v: &Value, name: &str, line: u32) -> PyResult<Value> {
        match v {
            Value::Module(m) if loaded(m) => crate::modules::extra_get(m, name)
                .ok_or_else(|| err(ErrorKind::AttributeError, name, line)),
            Value::Module(_) => Ok(self.host(HostCall::GetAttr(v, name))?.unwrap_or(Value::None)),
            _ => pv::getattr(v, name, line),
        }
    }

    fn setattr(&mut self, v: &Value, name: &str, x: Value, line: u32) -> PyResult<()> {
        match v {
            Value::Module(m) if loaded(m) => {
                crate::modules::extra_set(m, name, x);
                Ok(())
            }
            Value::Module(_) => self.host(HostCall::SetAttr(v, name, x)).map(|_| ()),
            _ => pv::setattr(v, name, x, line),
        }
    }

    fn delattr(&mut self, v: &Value, name: &str, line: u32) -> PyResult<()> {
        match v {
            Value::Module(m) if loaded(m) => {
                if crate::modules::extra_del(m, name) {
                    Ok(())
                } else {
                    Err(err(ErrorKind::AttributeError, "delete non-existing module attribute", line))
                }
            }
            Value::Module(_) => self.host(HostCall::DelAttr(v, name)).map(|_| ()),
            _ => pv::delattr(v, name, line),
        }
    }

    // ----- statements -----------------------------------------------------

    fn exec_block(&mut self, fr: &mut Frame, stmts: &[Stmt]) -> PyResult<Flow> {
        for s in stmts {
            match self.exec_stmt(fr, s)? {
                Flow::Next => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::Next)
    }

    fn assign(&mut self, fr: &mut Frame, t: &Target, v: Value, line: u32) -> PyResult<()> {
        match t {
            Target::Name { name } => self.store(fr, &name.id, v),
            Target::Attr { object, name, .. } => {
                let o = self.eval(fr, object)?;
                self.setattr(&o, &name.id, v, line)
            }
            Target::Item { seq, index, .. } => {
                let s = self.eval(fr, seq)?;
                let i = self.eval(fr, index)?;
                crate::instances::setitem(&s, &i, v, &mut |f: &Value, a| self.call_value(f, a, line), line)
            }
            Target::Slice {
                seq, lower, upper, ..
            } => {
                let s = self.eval(fr, seq)?;
                let lo = lower.as_ref().map(|e| self.eval(fr, e)).transpose()?;
                let hi = upper.as_ref().map(|e| self.eval(fr, e)).transpose()?;
                crate::instances::setslice(
                    &s,
                    lo.as_ref(),
                    hi.as_ref(),
                    &v,
                    &mut |f: &Value, a| self.call_value(f, a, line),
                    line,
                )
            }
            Target::Tuple { items, .. } => {
                let vals = pv::unpack_tuple(v, items.len(), line)?;
                for (t, x) in items.iter().zip(vals) {
                    self.assign(fr, t, x, line)?;
                }
                Ok(())
            }
            Target::List { items, .. } => {
                let vals = pv::unpack_list(v, items.len(), line)?;
                for (t, x) in items.iter().zip(vals) {
                    self.assign(fr, t, x, line)?;
                }
                Ok(())
            }
        }
    }

    fn del(&mut self, fr: &mut Frame, t: &Target, line: u32) -> PyResult<()> {
        match t {
            Target::Name { name } => self.delete(fr, &name.id, line),
            Target::Attr { object, name, .. } => {
                let o = self.eval(fr, object)?;
                self.delattr(&o, &name.id, line)
            }
            Target::Item { seq, index, .. } => {
                let s = self.eval(fr, seq)?;
                let i = self.eval(fr, index)?;
                crate::instances::delitem(&s, &i, &mut |f: &Value, a| self.call_value(f, a, line), line)
            }
            Target::Slice {
                seq, lower, upper, ..
            } => {
                let s = self.eval(fr, seq)?;
                let lo = lower.as_ref().map(|e| self.eval(fr, e)).transpose()?;
                let hi = upper.as_ref().map(|e| self.eval(fr, e)).transpose()?;
                crate::instances::delslice(
                    &s,
                    lo.as_ref(),
                    hi.as_ref(),
                    &mut |f: &Value, a| self.call_value(f, a, line),
                    line,
                )
            }
            Target::Tuple { items, .. } | Target::List { items, .. } => {
                for t in items {
                    self.del(fr, t, line)?;
                }
                Ok(())
            }
        }
    }

    fn truth(&mut self, v: &Value, line: u32) -> PyResult<bool> {
        crate::instances::truth(v, &mut |f: &Value, a| self.call_value(f, a, line), line)
    }

    fn make_function(&mut self, fr: &Frame, def: &FuncDef, name: &str) -> Value {
        Value::IFunc(Rc::new(IFunc {
            name: Rc::from(name),
            params: def.params.iter().map(|p| p.id.clone()).collect(),
            varargs: def.varargs,
            body: Rc::new(def.body.clone()),
            globals: fr.globals.clone(),
            locals: Rc::new(function_locals(def)),
        }))
    }

    fn exec_stmt(&mut self, fr: &mut Frame, s: &Stmt) -> PyResult<Flow> {
        let line = s.span.line;
        match &s.kind {
            StmtKind::Expr { value } => {
                let v = self.eval(fr, value)?;
                if !matches!(v, Value::None) {
                    self.host(HostCall::PrintExpr(&v))?;
                }
            }
            StmtKind::Assign { targets, value } => {
                let v = self.eval(fr, value)?;
                for t in targets {
                    self.assign(fr, t, v.clone(), line)?;
                }
            }
            StmtKind::Print {
                items,
                trailing_comma,
            } => {
                for e in items {
                    let v = self.eval(fr, e)?;
                    self.host(HostCall::PrintItem(&v))?;
                }
                if !trailing_comma {
                    self.host(HostCall::PrintNewline)?;
                }
            }
            StmtKind::Pass => {}
            StmtKind::Break => return Ok(Flow::Break),
            StmtKind::Continue => return Ok(Flow::Continue),
            StmtKind::Return { value } => {
                let v = match value {
                    Some(e) => self.eval(fr, e)?,
                    None => Value::None,
                };
                return Ok(Flow::Return(v));
            }
            StmtKind::Global { names } => {
                if fr.fast.is_none() {
                    fr.declared.extend(names.iter().map(|n| n.id.clone()));
                }
            }
            StmtKind::Exec {
                code,
                globals,
                locals,
            } => {
                let c = self.eval(fr, code)?;
                let g = globals.as_ref().map(|e| self.eval(fr, e)).transpose()?;
                let l = locals.as_ref().map(|e| self.eval(fr, e)).transpose()?;
                let (g, l) = self.namespaces(fr, g.as_ref(), l.as_ref(), line)?;
                self.exec_value(&c, g, l, line)?;
            }
            StmtKind::Access { .. } => {
                return Err(named(
                    "SystemError",
                    "the access statement is not supported in exec'd code",
                    line,
                ));
            }
            StmtKind::Del { targets } => {
                for t in targets {
                    self.del(fr, t, line)?;
                }
            }
            StmtKind::If { branches, orelse } => {
                for (test, body) in branches {
                    let t = self.eval(fr, test)?;
                    if self.truth(&t, line)? {
                        return self.exec_block(fr, body);
                    }
                }
                if let Some(b) = orelse {
                    return self.exec_block(fr, b);
                }
            }
            StmtKind::While { test, body, orelse } => {
                loop {
                    let t = self.eval(fr, test)?;
                    if !self.truth(&t, line)? {
                        if let Some(b) = orelse {
                            return self.exec_block(fr, b);
                        }
                        break;
                    }
                    match self.exec_block(fr, body)? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        _ => {}
                    }
                }
            }
            StmtKind::For {
                target,
                iter,
                body,
                orelse,
            } => {
                let seq = self.eval(fr, iter)?;
                let mut i = 0;
                loop {
                    let item = crate::instances::loop_item(
                        &seq,
                        i,
                        &mut |f: &Value, a| self.call_value(f, a, line),
                        line,
                    )?;
                    let Some(item) = item else {
                        if let Some(b) = orelse {
                            return self.exec_block(fr, b);
                        }
                        break;
                    };
                    i += 1;
                    self.assign(fr, target, item, line)?;
                    match self.exec_block(fr, body)? {
                        Flow::Break => break,
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        _ => {}
                    }
                }
            }
            StmtKind::FuncDef(def) => {
                let f = self.make_function(fr, def, &def.name.id);
                self.store(fr, &def.name.id, f)?;
            }
            StmtKind::ClassDef(class) => {
                let mut bases = Vec::new();
                for b in &class.bases {
                    bases.push(self.eval(fr, b)?);
                }
                let ns = Dict::new();
                let mut body = Frame {
                    globals: fr.globals.clone(),
                    locals: Ns::Dict(ns.clone()),
                    fast: None,
                    declared: HashSet::new(),
                };
                self.exec_block(&mut body, &class.body)
                    .map_err(|e| e.called_from(line))?;
                let attrs: Vec<(String, Value)> = ns
                    .items_vec()
                    .into_iter()
                    .filter_map(|(k, v)| match k {
                        Value::Str(s) => Some((s.to_string(), v)),
                        _ => None,
                    })
                    .collect();
                let attrs: Vec<(&str, Value)> = attrs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
                let c = pv::new_class(&class.name.id, bases, attrs, line)?;
                self.store(fr, &class.name.id, c)?;
            }
            StmtKind::Import { names } => {
                for n in names {
                    let m = self.import(&n.id, line)?;
                    self.store(fr, &n.id, m)?;
                }
            }
            StmtKind::FromImport { module, names } => {
                let m = self.import(&module.id, line)?;
                match names {
                    Some(names) => {
                        for n in names {
                            let v = self.getattr(&m, &n.id, line).map_err(|_| {
                                named("ImportError", &format!("cannot import name {}", n.id), line)
                            })?;
                            self.store(fr, &n.id, v)?;
                        }
                    }
                    None => {
                        for n in self.module_names(&m)? {
                            if n.starts_with('_') {
                                continue;
                            }
                            if let Ok(v) = self.getattr(&m, &n, line) {
                                self.store(fr, &n, v)?;
                            }
                        }
                    }
                }
            }
            StmtKind::Raise { exc, value } => {
                let e = self.eval(fr, exc)?;
                let v = value.as_ref().map(|v| self.eval(fr, v)).transpose()?;
                return Err(pv::raise(&e, v, line));
            }
            StmtKind::Try {
                body,
                handlers,
                finally,
            } => {
                let r = self.exec_block(fr, body);
                if let Some(fin) = finally {
                    match self.exec_block(fr, fin)? {
                        Flow::Next => return r,
                        other => return Ok(other),
                    }
                }
                let e = match r {
                    Ok(flow) => return Ok(flow),
                    Err(e) => e,
                };
                for h in handlers {
                    let matched = match &h.spec {
                        Some(spec) => {
                            let s = self.eval(fr, spec)?;
                            pv::exc_matches(&e, &s)
                        }
                        None => true,
                    };
                    if matched {
                        crate::set_exc_info(&e);
                        if let Some(t) = &h.target {
                            self.assign(fr, t, pv::exc_value(&e), h.span.line)?;
                        }
                        return self.exec_block(fr, &h.body);
                    }
                }
                return Err(e);
            }
        }
        Ok(Flow::Next)
    }

    // ----- expressions ----------------------------------------------------

    fn args(&mut self, fr: &mut Frame, args: &[Expr]) -> PyResult<Vec<Value>> {
        let mut out = Vec::with_capacity(args.len());
        for a in args {
            out.push(self.eval(fr, a)?);
        }
        Ok(out)
    }

    fn eval(&mut self, fr: &mut Frame, e: &Expr) -> PyResult<Value> {
        let line = e.span.line;
        Ok(match &e.kind {
            ExprKind::Int { value } => Value::Int(*value),
            ExprKind::Float { text } => Value::Float(
                text.parse::<f64>()
                    .map_err(|_| err(ErrorKind::SyntaxError, "invalid syntax", line))?,
            ),
            ExprKind::Long { text } => pv::long_lit(text),
            ExprKind::Str { value } => Value::str(value),
            ExprKind::Name { id } => self.load(fr, id, line)?,
            ExprKind::Unary { op, operand } => {
                let v = self.eval(fr, operand)?;
                let f = match op {
                    UnaryOp::Neg => "neg",
                    UnaryOp::Pos => "pos",
                    UnaryOp::Invert => "invert",
                };
                crate::instances::unop(f, &v, &mut |f: &Value, a| self.call_value(f, a, line), line)?
            }
            ExprKind::Binary { op, left, right } => {
                let a = self.eval(fr, left)?;
                let b = self.eval(fr, right)?;
                let f = match op {
                    BinOp::Add => "add",
                    BinOp::Sub => "sub",
                    BinOp::Mul => "mul",
                    BinOp::Div => "div",
                    BinOp::Mod => "rem",
                    other => other.symbol(),
                };
                crate::instances::binop(f, &a, &b, &mut |f: &Value, a| self.call_value(f, a, line), line)?
            }
            ExprKind::Compare { first, rest } => {
                let mut left = self.eval(fr, first)?;
                for (op, e) in rest {
                    let right = self.eval(fr, e)?;
                    let ok = match op {
                        CmpOp::In | CmpOp::NotIn => {
                            let c = crate::instances::contains(
                                &left,
                                &right,
                                &mut |f: &Value, a| self.call_value(f, a, line),
                                line,
                            )?;
                            c == (*op == CmpOp::In)
                        }
                        CmpOp::Is => pv::is(&left, &right),
                        CmpOp::IsNot => !pv::is(&left, &right),
                        _ => crate::instances::cmp_op(
                            op.rust_symbol(),
                            &left,
                            &right,
                            &mut |f: &Value, a| self.call_value(f, a, line),
                            line,
                        )?,
                    };
                    if !ok {
                        return Ok(Value::Int(0));
                    }
                    left = right;
                }
                Value::Int(1)
            }
            ExprKind::BoolOp { op, left, right } => {
                let a = self.eval(fr, left)?;
                let t = self.truth(&a, line)?;
                match (op, t) {
                    (BoolOp::And, false) | (BoolOp::Or, true) => a,
                    _ => self.eval(fr, right)?,
                }
            }
            ExprKind::Not { operand } => {
                let v = self.eval(fr, operand)?;
                Value::from(!self.truth(&v, line)?)
            }
            ExprKind::Call { func, args } => {
                let f = self.load(fr, &func.id, line)?;
                let a = self.args(fr, args)?;
                self.call_in(fr, &f, a, line)?
            }
            ExprKind::CallExpr { callee, args } => {
                let f = self.eval(fr, callee)?;
                let a = self.args(fr, args)?;
                self.call_in(fr, &f, a, line)?
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                let r = self.eval(fr, receiver)?;
                let a = self.args(fr, args)?;
                match &r {
                    Value::Instance(_) | Value::Class(_) => {
                        let m = pv::getattr(&r, &method.id, line)?;
                        self.call_value(&m, a, line)?
                    }
                    Value::Module(m) if loaded(m) => {
                        let f = self.getattr(&r, &method.id, line)?;
                        self.call_in(fr, &f, a, line)?
                    }
                    _ => self
                        .host(HostCall::Method(&r, &method.id, a))?
                        .unwrap_or(Value::None),
                }
            }
            ExprKind::List { items } => Value::list(self.args(fr, items)?),
            ExprKind::Tuple { items } => Value::tuple(self.args(fr, items)?),
            ExprKind::Dict { pairs } => {
                let d = Dict::new();
                for (k, v) in pairs {
                    let k = self.eval(fr, k)?;
                    let v = self.eval(fr, v)?;
                    d.set(k, v, line)?;
                }
                Value::Dict(d)
            }
            ExprKind::Index { seq, index } => {
                let s = self.eval(fr, seq)?;
                let i = self.eval(fr, index)?;
                crate::instances::getitem(&s, &i, &mut |f: &Value, a| self.call_value(f, a, line), line)?
            }
            ExprKind::Slice { seq, lower, upper } => {
                let s = self.eval(fr, seq)?;
                let lo = lower.as_ref().map(|e| self.eval(fr, e)).transpose()?;
                let hi = upper.as_ref().map(|e| self.eval(fr, e)).transpose()?;
                crate::instances::getslice(
                    &s,
                    lo.as_ref(),
                    hi.as_ref(),
                    &mut |f: &Value, a| self.call_value(f, a, line),
                    line,
                )?
            }
            ExprKind::Attr { object, name } => {
                let o = self.eval(fr, object)?;
                self.getattr(&o, &name.id, line)?
            }
            ExprKind::Repr { value } => {
                let v = self.eval(fr, value)?;
                self.host(HostCall::Repr(&v))?.unwrap_or(Value::None)
            }
            ExprKind::Lambda { def } => self.make_function(fr, def, "lambda"),
        })
    }
}

/// Whether the interpreter loaded module `m` from a `.py` file.
pub fn is_loaded(m: &str) -> bool {
    loaded(m)
}
