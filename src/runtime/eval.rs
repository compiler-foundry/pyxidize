//! `eval()` and `input()` (0.9.0, decision D39): a small expression
//! evaluator carried by the binaries that use them.
//!
//! 1.0.1 compiles the string with its own parser (`eval_input:
//! testlist NEWLINE* ENDMARKER`) and runs it in the caller's globals and
//! locals. Here the string is read by a tokenizer and parser for the same
//! expression grammar, limited to what the compiler itself accepts, and
//! evaluated over a snapshot of the caller's names that the generated code
//! hands in. Calls of program functions, methods of instances and
//! `__repr__` go back to the generated code through a [`Host`] callback.

use std::rc::Rc;

use crate::value::{self as pv, Value};
use crate::{ErrorKind, PyErr, PyResult};

/// What the evaluator asks of the generated code.
pub enum HostCall<'a> {
    /// Call a function value, a bound method, a class or a built-in.
    Call(&'a Value, Vec<Value>),
    /// `receiver.name(args)`.
    Method(&'a Value, &'a str, Vec<Value>),
    /// The representation of a value, `__repr__` included.
    Repr(&'a Value),
}

pub type Host<'a> = dyn FnMut(HostCall<'_>) -> PyResult<Value> + 'a;

/// The names an `eval` string can see, in lookup order: the current scope's
/// variables (`None` while unbound), then module variables, functions and
/// names brought in by `from ... import`. `modules` lists the imported
/// built-in modules.
pub struct Scope<'a> {
    pub vars: &'a [(&'a str, Option<Value>)],
    pub modules: &'a [&'a str],
    /// The script's name, for `sys.argv`.
    pub script: &'a str,
}

/// The built-ins an `eval` string can name: the ones the compiler accepts.
const BUILTINS: &[&str] = &[
    "len",
    "abs",
    "str",
    "ord",
    "chr",
    "range",
    "float",
    "int",
    "long",
    "divmod",
    "pow",
    "round",
    "hex",
    "oct",
    "map",
    "filter",
    "reduce",
    "apply",
    "open",
    "raw_input",
    "getattr",
    "setattr",
    "hasattr",
    "dir",
    "eval",
    "input",
    "type",
    "cmp",
    "min",
    "max",
    "repr",
    "xrange",
    "hash",
    "id",
    "coerce",
];

/// The standard exceptions, which are strings in 1.0.1.
const EXCEPTIONS: &[&str] = &[
    "AttributeError",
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

/// The words 1.0.1's grammar reserves.
const KEYWORDS: &[&str] = &[
    "access", "and", "break", "class", "continue", "def", "del", "elif", "else", "except", "exec",
    "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "not", "or", "pass",
    "print", "raise", "return", "try", "while",
];

fn syntax(msg: &str, line: u32) -> PyErr {
    PyErr::new(ErrorKind::SyntaxError, msg, line)
}

/// A construct that 1.0.1 accepts in an expression but that the profile
/// leaves out, as it does in compiled code.
fn outside(what: &str, line: u32) -> PyErr {
    syntax(&format!("{what} is outside the Pyxidize profile"), line)
}

// ---------------------------------------------------------------------------
// Tokens

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Name(String),
    Int(i64),
    Long(String),
    Float(f64),
    Str(String),
    Op(&'static str),
    Newline,
    End,
}

const OPS2: &[&str] = &["==", "!=", "<>", "<=", ">=", "<<", ">>", "**"];
const OPS1: &[&str] = &[
    "(", ")", "[", "]", "{", "}", ",", ":", ";", ".", "+", "-", "*", "/", "%", "<", ">", "=", "|",
    "&", "^", "~", "`",
];

fn tokenize(src: &str, line: u32) -> PyResult<Vec<Tok>> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    let mut depth = 0usize;
    // A tab or space after a line break starts an indented line, which
    // `eval_input` does not allow.
    let mut line_start = false;
    while i < b.len() {
        let c = b[i];
        if c == b' ' || c == b'\t' || c == b'\x0c' {
            if line_start && depth == 0 {
                // Indentation on a later line: only blank lines may follow.
                let rest = &src[i..];
                if rest
                    .trim_start_matches([' ', '\t', '\x0c'])
                    .starts_with(['\n', '#'])
                    || rest.trim().is_empty()
                {
                    i += 1;
                    continue;
                }
                return Err(syntax("invalid syntax", line));
            }
            i += 1;
            continue;
        }
        line_start = false;
        if c == b'#' {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'\\' && b.get(i + 1) == Some(&b'\n') {
            i += 2;
            continue;
        }
        if c == b'\n' || c == b'\r' {
            i += 1;
            if depth == 0 && !matches!(out.last(), None | Some(Tok::Newline)) {
                out.push(Tok::Newline);
            }
            line_start = true;
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Name(src[s..i].to_string()));
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let (tok, n) = number(&src[i..], line)?;
            out.push(tok);
            i += n;
            continue;
        }
        if c == b'\'' || c == b'"' {
            let (s, n) = string(&b[i..], line)?;
            out.push(Tok::Str(s));
            i += n;
            continue;
        }
        if let Some(op) = OPS2.iter().find(|op| src[i..].starts_with(**op)) {
            out.push(Tok::Op(op));
            i += 2;
            continue;
        }
        if let Some(op) = OPS1.iter().find(|op| op.as_bytes()[0] == c) {
            match *op {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
            out.push(Tok::Op(op));
            i += 1;
            continue;
        }
        return Err(syntax("invalid token", line));
    }
    if depth > 0 {
        return Err(syntax("unexpected EOF while parsing", line));
    }
    out.push(Tok::End);
    Ok(out)
}

/// A number, as the compiler's lexer reads it (1.0.1's tokenizer and
/// `parsenumber`).
fn number(s: &str, line: u32) -> PyResult<(Tok, usize)> {
    let b = s.as_bytes();
    let hex = b[0] == b'0' && matches!(b.get(1), Some(b'x' | b'X'));
    let mut i = if hex { 2 } else { 0 };
    while i < b.len() && (b[i].is_ascii_digit() || hex && b[i].is_ascii_hexdigit()) {
        i += 1;
    }
    let digits = &s[..i];
    let may_float = !hex && (digits == "0" || digits.is_empty() || !digits.starts_with('0'));
    let mut float = false;
    if may_float && b.get(i) == Some(&b'.') {
        float = true;
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    if (may_float && digits != "0" || float) && matches!(b.get(i), Some(b'e' | b'E')) {
        float = true;
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    let text = &s[..i];
    if float {
        return match text.parse::<f64>() {
            Ok(x) => Ok((Tok::Float(x), i)),
            Err(_) => Err(syntax("invalid token", line)),
        };
    }
    if matches!(b.get(i), Some(b'l' | b'L')) {
        return Ok((Tok::Long(s[..=i].to_string()), i + 1));
    }
    if matches!(b.get(i), Some(c) if c.is_ascii_alphabetic() || *c == b'_') {
        return Err(syntax("invalid syntax", line));
    }
    let parsed = if hex {
        u64::from_str_radix(&text[2..], 16).ok()
    } else if text.len() > 1 && text.starts_with('0') {
        u64::from_str_radix(&text[1..], 8).ok()
    } else {
        text.parse::<u64>().ok()
    };
    // [1.0.1] parsenumber: strtoul for a literal starting with 0, cast to
    // long, so 64-bit octal and hex literals wrap (0.14.0).
    let wraps = text.len() > 1 && text.starts_with('0');
    match parsed.and_then(|v| if wraps { Some(v as i64) } else { i64::try_from(v).ok() }) {
        Some(v) => Ok((Tok::Int(v), i)),
        None => Err(PyErr::new(
            ErrorKind::OverflowError,
            "integer literal too large",
            line,
        )),
    }
}

/// A string literal with 1.0.1's escapes (`parsestr`); byte strings as in
/// compiled code (D22).
fn string(b: &[u8], line: u32) -> PyResult<(String, usize)> {
    let quote = b[0];
    let mut i = 1;
    let mut v: Vec<u8> = Vec::new();
    loop {
        let Some(&c) = b.get(i) else {
            return Err(syntax("invalid token", line));
        };
        i += 1;
        match c {
            _ if c == quote => break,
            b'\n' => return Err(syntax("invalid token", line)),
            b'\\' => {
                let Some(&e) = b.get(i) else {
                    return Err(syntax("invalid token", line));
                };
                i += 1;
                match e {
                    b'\n' => return Err(syntax("invalid token", line)),
                    b'\\' => v.push(b'\\'),
                    b'\'' => v.push(b'\''),
                    b'"' => v.push(b'"'),
                    b'b' => v.push(0x08),
                    b'f' => v.push(0x0c),
                    b't' => v.push(b'\t'),
                    b'n' => v.push(b'\n'),
                    b'r' => v.push(b'\r'),
                    b'v' => v.push(0x0b),
                    b'a' => v.push(0x07),
                    b'0'..=b'7' => {
                        let mut x = u32::from(e - b'0');
                        for _ in 0..2 {
                            match b.get(i) {
                                Some(d @ b'0'..=b'7') => {
                                    x = (x << 3) + u32::from(d - b'0');
                                    i += 1;
                                }
                                _ => break,
                            }
                        }
                        v.push((x & 0xff) as u8);
                    }
                    b'x' if b.get(i).is_some_and(u8::is_ascii_hexdigit) => {
                        let mut x: u32 = 0;
                        while let Some(d) = b.get(i).filter(|d| d.is_ascii_hexdigit()) {
                            x = x
                                .wrapping_mul(16)
                                .wrapping_add((*d as char).to_digit(16).unwrap_or(0));
                            i += 1;
                        }
                        v.push((x & 0xff) as u8);
                    }
                    other => {
                        v.push(b'\\');
                        v.push(other);
                    }
                }
            }
            _ => v.push(c),
        }
    }
    Ok((v.iter().map(|&c| char::from(c)).collect(), i))
}

// ---------------------------------------------------------------------------
// Expressions

#[derive(Debug)]
enum Cmp {
    Lt,
    Le,
    Eq,
    Ne,
    Gt,
    Ge,
    In,
    NotIn,
    Is,
    IsNot,
}

#[derive(Debug)]
enum E {
    Lit(Value),
    Name(String),
    Tuple(Vec<E>),
    List(Vec<E>),
    Dict(Vec<(E, E)>),
    Repr(Box<E>),
    Neg(Box<E>),
    Pos(Box<E>),
    Invert(Box<E>),
    Bin(&'static str, Box<E>, Box<E>),
    Compare(Box<E>, Vec<(Cmp, E)>),
    Not(Box<E>),
    And(Box<E>, Box<E>),
    Or(Box<E>, Box<E>),
    Attr(Box<E>, String),
    Call(Box<E>, Vec<E>),
    Index(Box<E>, Box<E>),
    Slice(Box<E>, Option<Box<E>>, Option<Box<E>>),
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    line: u32,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos]
    }

    fn next(&mut self) -> Tok {
        let t = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Tok::Op(o) if *o == op)
    }

    fn is_word(&self, w: &str) -> bool {
        matches!(self.peek(), Tok::Name(n) if n == w)
    }

    fn error(&self) -> PyErr {
        if matches!(self.peek(), Tok::End | Tok::Newline) {
            syntax("unexpected EOF while parsing", self.line)
        } else {
            syntax("invalid syntax", self.line)
        }
    }

    fn expect(&mut self, op: &str) -> PyResult<()> {
        if self.is_op(op) {
            self.next();
            Ok(())
        } else {
            Err(self.error())
        }
    }

    /// Tokens that may start a `test`.
    fn starts_test(&self) -> bool {
        match self.peek() {
            Tok::Name(n) => !KEYWORDS.contains(&n.as_str()) || n == "not" || n == "lambda",
            Tok::Int(_) | Tok::Long(_) | Tok::Float(_) | Tok::Str(_) => true,
            Tok::Op(o) => matches!(*o, "(" | "[" | "{" | "`" | "-" | "+" | "~"),
            _ => false,
        }
    }

    /// `testlist`: one test, or a tuple when a comma follows.
    fn testlist(&mut self) -> PyResult<E> {
        let first = self.test()?;
        if !self.is_op(",") {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.is_op(",") {
            self.next();
            if !self.starts_test() {
                break;
            }
            items.push(self.test()?);
        }
        Ok(E::Tuple(items))
    }

    /// Items between brackets, as a list of tests.
    fn items(&mut self, close: &str) -> PyResult<(Vec<E>, bool)> {
        let mut items = Vec::new();
        let mut comma = false;
        while !self.is_op(close) {
            items.push(self.test()?);
            if self.is_op(",") {
                self.next();
                comma = true;
            } else {
                break;
            }
        }
        self.expect(close)?;
        Ok((items, comma))
    }

    fn test(&mut self) -> PyResult<E> {
        if self.is_word("lambda") {
            return Err(outside("lambda in eval()", self.line));
        }
        let mut left = self.and_test()?;
        while self.is_word("or") {
            self.next();
            let right = self.and_test()?;
            left = E::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn and_test(&mut self) -> PyResult<E> {
        let mut left = self.not_test()?;
        while self.is_word("and") {
            self.next();
            let right = self.not_test()?;
            left = E::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn not_test(&mut self) -> PyResult<E> {
        if self.is_word("not") {
            self.next();
            return Ok(E::Not(Box::new(self.not_test()?)));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> PyResult<E> {
        let first = self.expr()?;
        let mut rest = Vec::new();
        loop {
            let op = match self.peek() {
                Tok::Op("<") => Cmp::Lt,
                Tok::Op("<=") => Cmp::Le,
                Tok::Op("==") => Cmp::Eq,
                Tok::Op("!=") | Tok::Op("<>") => Cmp::Ne,
                Tok::Op(">") => Cmp::Gt,
                Tok::Op(">=") => Cmp::Ge,
                Tok::Name(n) if n == "in" => Cmp::In,
                Tok::Name(n) if n == "is" => {
                    self.next();
                    if self.is_word("not") {
                        Cmp::IsNot
                    } else {
                        rest.push((Cmp::Is, self.expr()?));
                        continue;
                    }
                }
                Tok::Name(n) if n == "not" => {
                    self.next();
                    if !self.is_word("in") {
                        return Err(self.error());
                    }
                    Cmp::NotIn
                }
                _ => break,
            };
            self.next();
            rest.push((op, self.expr()?));
        }
        Ok(if rest.is_empty() {
            first
        } else {
            E::Compare(Box::new(first), rest)
        })
    }

    /// `expr: xor_expr ('|' xor_expr)*` down to `shift_expr`.
    fn expr(&mut self) -> PyResult<E> {
        self.bits(0)
    }

    fn bits(&mut self, level: usize) -> PyResult<E> {
        const LEVELS: [&[&str]; 4] = [&["|"], &["^"], &["&"], &["<<", ">>"]];
        if level == LEVELS.len() {
            return self.arith();
        }
        let mut left = self.bits(level + 1)?;
        while let Tok::Op(o) = self.peek() {
            let Some(op) = LEVELS[level].iter().find(|s| **s == *o).copied() else {
                break;
            };
            self.next();
            let right = self.bits(level + 1)?;
            left = E::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn arith(&mut self) -> PyResult<E> {
        let mut left = self.term()?;
        loop {
            let op = match self.peek() {
                Tok::Op("+") => "add",
                Tok::Op("-") => "sub",
                _ => break,
            };
            self.next();
            let right = self.term()?;
            left = E::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn term(&mut self) -> PyResult<E> {
        let mut left = self.factor()?;
        loop {
            let op = match self.peek() {
                Tok::Op("*") => "mul",
                Tok::Op("/") => "div",
                Tok::Op("%") => "rem",
                Tok::Op("**") => return Err(syntax("invalid syntax", self.line)),
                _ => break,
            };
            self.next();
            let right = self.factor()?;
            left = E::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn factor(&mut self) -> PyResult<E> {
        match self.peek() {
            Tok::Op("-") => {
                self.next();
                Ok(E::Neg(Box::new(self.factor()?)))
            }
            Tok::Op("+") => {
                self.next();
                Ok(E::Pos(Box::new(self.factor()?)))
            }
            Tok::Op("~") => {
                self.next();
                Ok(E::Invert(Box::new(self.factor()?)))
            }
            _ => {
                let mut e = self.atom()?;
                loop {
                    if self.is_op("(") {
                        self.next();
                        let (args, _) = self.items(")")?;
                        e = E::Call(Box::new(e), args);
                    } else if self.is_op("[") {
                        self.next();
                        e = self.subscript(e)?;
                    } else if self.is_op(".") {
                        self.next();
                        match self.next() {
                            Tok::Name(n) if !KEYWORDS.contains(&n.as_str()) => {
                                e = E::Attr(Box::new(e), n)
                            }
                            _ => return Err(syntax("invalid syntax", self.line)),
                        }
                    } else {
                        return Ok(e);
                    }
                }
            }
        }
    }

    fn subscript(&mut self, seq: E) -> PyResult<E> {
        let lower = if self.is_op(":") {
            None
        } else {
            Some(Box::new(self.test()?))
        };
        if self.is_op(":") {
            self.next();
            let upper = if self.is_op("]") {
                None
            } else {
                Some(Box::new(self.test()?))
            };
            self.expect("]")?;
            return Ok(E::Slice(Box::new(seq), lower, upper));
        }
        self.expect("]")?;
        let index = lower.ok_or_else(|| self.error())?;
        Ok(E::Index(Box::new(seq), index))
    }

    fn atom(&mut self) -> PyResult<E> {
        match self.next() {
            Tok::Int(i) => Ok(E::Lit(Value::Int(i))),
            Tok::Long(t) => Ok(E::Lit(pv::long_lit(&t))),
            Tok::Float(f) => Ok(E::Lit(Value::Float(f))),
            Tok::Str(s) => {
                // Adjacent literals join, as in compiled code.
                let mut s = s;
                while let Tok::Str(more) = self.peek().clone() {
                    self.next();
                    s.push_str(&more);
                }
                Ok(E::Lit(Value::from(s)))
            }
            Tok::Name(n) if !KEYWORDS.contains(&n.as_str()) => Ok(E::Name(n)),
            Tok::Op("(") => {
                if self.is_op(")") {
                    self.next();
                    return Ok(E::Tuple(Vec::new()));
                }
                let e = self.testlist()?;
                self.expect(")")?;
                Ok(e)
            }
            Tok::Op("[") => Ok(E::List(self.items("]")?.0)),
            Tok::Op("{") => {
                let mut pairs = Vec::new();
                while !self.is_op("}") {
                    let k = self.test()?;
                    self.expect(":")?;
                    let v = self.test()?;
                    pairs.push((k, v));
                    if self.is_op(",") {
                        self.next();
                    } else {
                        break;
                    }
                }
                self.expect("}")?;
                Ok(E::Dict(pairs))
            }
            Tok::Op("`") => {
                let e = self.testlist()?;
                self.expect("`")?;
                Ok(E::Repr(Box::new(e)))
            }
            Tok::End | Tok::Newline => Err(syntax("unexpected EOF while parsing", self.line)),
            _ => Err(syntax("invalid syntax", self.line)),
        }
    }
}

fn parse(src: &str, line: u32) -> PyResult<E> {
    // `exec_eval` skips leading blanks of an eval string.
    let src = src.trim_start_matches([' ', '\t']);
    let toks = tokenize(src, line)?;
    let mut p = Parser { toks, pos: 0, line };
    while matches!(p.peek(), Tok::Newline) {
        p.next();
    }
    let e = p.testlist()?;
    while matches!(p.peek(), Tok::Newline) {
        p.next();
    }
    if !matches!(p.peek(), Tok::End) {
        return Err(syntax("invalid syntax", line));
    }
    Ok(e)
}

// ---------------------------------------------------------------------------
// Evaluation

/// A value, or a built-in module named in the string (`string`, `os.path`),
/// which is not a value in compiled code either.
enum Val {
    V(Value),
    Module(String),
}

struct Eval<'s, 'h> {
    scope: &'s Scope<'s>,
    /// Explicit dictionaries: `eval(s, globals)` or `eval(s, globals, locals)`.
    dicts: Vec<pv::Dict>,
    host: &'s mut Host<'h>,
    line: u32,
}

impl Eval<'_, '_> {
    fn value(&mut self, e: &E) -> PyResult<Value> {
        match self.val(e)? {
            Val::V(v) => Ok(v),
            Val::Module(m) => Ok(Value::Module(Rc::from(m))),
        }
    }

    fn lookup(&self, name: &str) -> PyResult<Val> {
        let line = self.line;
        if !self.dicts.is_empty() {
            // 1.0.1 looks in the given dictionaries, then the built-ins.
            for d in self.dicts.iter().rev() {
                if let Some(v) = d.get_str(name) {
                    return Ok(Val::V(v));
                }
            }
        } else {
            for (n, v) in self.scope.vars {
                if *n == name
                    && let Some(v) = v
                {
                    return Ok(Val::V(v.clone()));
                }
            }
            if self.scope.modules.contains(&name) {
                return Ok(Val::Module(name.to_string()));
            }
        }
        if name == "None" {
            return Ok(Val::V(Value::None));
        }
        if BUILTINS.contains(&name) {
            return Ok(Val::V(Value::builtin(name)));
        }
        if EXCEPTIONS.contains(&name) {
            return Ok(Val::V(Value::str(name)));
        }
        Err(PyErr::new(ErrorKind::NameError, name, line))
    }

    fn val(&mut self, e: &E) -> PyResult<Val> {
        let line = self.line;
        Ok(Val::V(match e {
            E::Lit(v) => v.clone(),
            E::Name(n) => return self.lookup(n),
            E::Tuple(items) => Value::tuple(self.values(items)?),
            E::List(items) => Value::list(self.values(items)?),
            E::Dict(pairs) => {
                let d = pv::Dict::new();
                for (k, v) in pairs {
                    let k = self.value(k)?;
                    let v = self.value(v)?;
                    d.set(k, v, line)?;
                }
                Value::Dict(d)
            }
            E::Repr(x) => {
                let v = self.value(x)?;
                (self.host)(HostCall::Repr(&v))?
            }
            E::Neg(x) => pv::neg(&self.value(x)?, line)?,
            E::Pos(x) => pv::pos(&self.value(x)?, line)?,
            E::Invert(x) => pv::invert(&self.value(x)?, line)?,
            E::Bin(op, a, b) => {
                let a = self.value(a)?;
                let b = self.value(b)?;
                match *op {
                    "add" => pv::add(&a, &b, line)?,
                    "sub" => pv::sub(&a, &b, line)?,
                    "mul" => pv::mul(&a, &b, line)?,
                    "div" => pv::div(&a, &b, line)?,
                    "rem" => pv::rem(&a, &b, line)?,
                    bit => pv::bitop(bit, &a, &b, line)?,
                }
            }
            E::Compare(first, rest) => {
                let mut left = self.value(first)?;
                for (op, e) in rest {
                    let right = self.value(e)?;
                    let ok = match op {
                        Cmp::Lt => pv::lt(&left, &right),
                        Cmp::Le => pv::le(&left, &right),
                        Cmp::Eq => pv::eq(&left, &right),
                        Cmp::Ne => pv::ne(&left, &right),
                        Cmp::Gt => pv::gt(&left, &right),
                        Cmp::Ge => pv::ge(&left, &right),
                        Cmp::In => pv::contains(&left, &right, line)?,
                        Cmp::NotIn => !pv::contains(&left, &right, line)?,
                        Cmp::Is => pv::is(&left, &right),
                        Cmp::IsNot => !pv::is(&left, &right),
                    };
                    if !ok {
                        return Ok(Val::V(Value::Int(0)));
                    }
                    left = right;
                }
                Value::Int(1)
            }
            E::Not(x) => Value::Int(i64::from(!self.value(x)?.truth())),
            E::And(a, b) => {
                let a = self.value(a)?;
                if a.truth() { self.value(b)? } else { a }
            }
            E::Or(a, b) => {
                let a = self.value(a)?;
                if a.truth() { a } else { self.value(b)? }
            }
            E::Attr(o, name) => match self.val(o)? {
                Val::Module(m) if m == "os" && name == "path" => {
                    return Ok(Val::Module("os.path".to_string()));
                }
                Val::Module(m) => {
                    let q = format!("{m}.{name}");
                    match crate::modules::attr(&q, self.scope.script) {
                        Value::None => Value::builtin(&q),
                        v => v,
                    }
                }
                Val::V(v) => pv::getattr(&v, name, line)?,
            },
            E::Call(f, args) => return self.call(f, args).map(Val::V),
            E::Index(s, i) => {
                let s = self.value(s)?;
                let i = self.value(i)?;
                pv::getitem(&s, &i, line)?
            }
            E::Slice(s, lo, hi) => {
                let s = self.value(s)?;
                let lo = lo.as_ref().map(|e| self.value(e)).transpose()?;
                let hi = hi.as_ref().map(|e| self.value(e)).transpose()?;
                pv::getslice(&s, lo.as_ref(), hi.as_ref(), line)?
            }
        }))
    }

    fn values(&mut self, items: &[E]) -> PyResult<Vec<Value>> {
        items.iter().map(|e| self.value(e)).collect()
    }

    fn call(&mut self, f: &E, args: &[E]) -> PyResult<Value> {
        let line = self.line;
        // `receiver.name(args)`: a method of an instance or a built-in type,
        // or a function of a built-in module.
        if let E::Attr(o, name) = f {
            match self.val(o)? {
                Val::Module(m) => {
                    let q = format!("{m}.{name}");
                    let args = self.values(args)?;
                    if matches!(q.as_str(), "os.path.walk" | "posixpath.walk") && args.len() == 3 {
                        let host = &mut *self.host;
                        return crate::os::walk(
                            &args[0],
                            &args[1],
                            &args[2],
                            &mut |f: &Value, a: Vec<Value>| host(HostCall::Call(f, a)),
                            line,
                        );
                    }
                    return crate::modules::call(&q, &args, line);
                }
                Val::V(recv) => {
                    let args = self.values(args)?;
                    return (self.host)(HostCall::Method(&recv, name, args));
                }
            }
        }
        let callee = self.value(f)?;
        let args = self.values(args)?;
        if let Value::Builtin(b) = &callee {
            match &**b {
                "eval" => return self.nested(&args, false),
                "input" => return self.nested(&args, true),
                "dir" if args.is_empty() => return Ok(self.dir()),
                "repr" if args.len() == 1 => return (self.host)(HostCall::Repr(&args[0])),
                _ => {}
            }
            let host = &mut *self.host;
            let mut call = |f: &Value, a: Vec<Value>| host(HostCall::Call(f, a));
            match &**b {
                "map" => return crate::func::map(&args, &mut call, line),
                "filter" if args.len() == 2 => {
                    return crate::func::filter(&args[0], &args[1], &mut call, line);
                }
                "reduce" => return crate::func::reduce(&args, &mut call, line),
                "apply" if args.len() == 2 => {
                    return crate::func::apply(&args[0], &args[1], &mut call, line);
                }
                _ => {}
            }
        }
        (self.host)(HostCall::Call(&callee, args))
    }

    /// `eval` or `input` inside an eval string: the same names.
    fn nested(&mut self, args: &[Value], input: bool) -> PyResult<Value> {
        let arg = match args {
            [] if input => crate::os::raw_input(None, self.line)?,
            [] => return Err(pv::bad_argument_list(self.line)),
            [a] if input => crate::os::raw_input(Some(a), self.line)?,
            [a] => a.clone(),
            _ => Value::tuple(args.to_vec()),
        };
        eval_in(&arg, self.scope, self.host, self.line)
    }

    fn dir(&self) -> Value {
        if let Some(d) = self.dicts.last() {
            if let Value::List(l) = d.keys() {
                let mut keys = l.to_vec();
                keys.sort_by(pv::compare);
                return Value::list(keys);
            }
        }
        let names: Vec<(&str, bool)> = self
            .scope
            .vars
            .iter()
            .map(|(n, v)| (*n, v.is_some()))
            .chain(self.scope.modules.iter().map(|m| (*m, true)))
            .collect();
        let mut seen = std::collections::HashSet::new();
        let unique: Vec<(&str, bool)> = names
            .into_iter()
            .filter(|(n, b)| *b && seen.insert(*n))
            .collect();
        pv::dir_scope(&unique)
    }
}

/// `eval(arg)`, where `arg` is a string or a tuple `(string, globals)` or
/// `(string, globals, locals)` of dictionaries (`exec_eval`).
pub fn eval_in(arg: &Value, scope: &Scope<'_>, host: &mut Host<'_>, line: u32) -> PyResult<Value> {
    let bad = || {
        PyErr::new(
            ErrorKind::TypeError,
            "eval arguments must be (string|code)[,dict[,dict]]",
            line,
        )
    };
    let (src, dicts): (Rc<str>, Vec<pv::Dict>) = match arg {
        Value::Str(s) => (s.clone(), Vec::new()),
        Value::Tuple(t) if t.len() == 2 || t.len() == 3 => {
            let Value::Str(s) = &t[0] else {
                return Err(bad());
            };
            let mut dicts = Vec::new();
            for d in &t[1..] {
                match d {
                    Value::Dict(d) => dicts.push(d.clone()),
                    _ => return Err(bad()),
                }
            }
            (s.clone(), dicts)
        }
        _ => return Err(bad()),
    };
    if src.contains('\0') {
        return Err(PyErr::new(
            ErrorKind::ValueError,
            "embedded '\\0' in string arg",
            line,
        ));
    }
    let e = parse(&src, line)?;
    let mut ev = Eval {
        scope,
        dicts,
        host,
        line,
    };
    ev.value(&e)
}

/// `input()` or `input(prompt)`: `raw_input`, then `eval` of the line.
pub fn input(
    prompt: Option<&Value>,
    scope: &Scope<'_>,
    host: &mut Host<'_>,
    line: u32,
) -> PyResult<Value> {
    let text = crate::os::raw_input(prompt, line)?;
    eval_in(&text, scope, host, line)
}
