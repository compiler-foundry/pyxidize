//! Recursive-descent parser for the supported subset of Python 1.0.1.
//!
//! The grammar follows 1.0.1's `Grammar/Grammar`. Valid 1.0.1 constructs
//! outside the Pyxidize profile are recognised and rejected with an `E5xx`
//! diagnostic that names the construct; syntax that 1.0.1 itself would
//! reject gets an `E2xx` diagnostic. After an error the parser skips to the
//! end of the logical line (and over a block that follows), so one run can
//! report several problems.

use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::source::Span;

use super::ast::*;
use super::token::{Token, TokenKind};

/// A construct the parser recognised but the profile does not support.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    pub construct: String,
    pub code: &'static str,
    pub span: Span,
    pub reason: String,
}

pub struct ParseOutput {
    pub module: Module,
    pub diagnostics: Diagnostics,
    pub unsupported: Vec<Unsupported>,
}

pub fn parse_tokens(file: &str, tokens: Vec<Token>) -> ParseOutput {
    let mut p = Parser {
        tokens,
        pos: 0,
        diagnostics: Diagnostics::new(),
        unsupported: Vec::new(),
    };
    let body = p.file_input();
    ParseOutput {
        module: Module {
            file: file.to_string(),
            body,
        },
        diagnostics: p.diagnostics,
        unsupported: p.unsupported,
    }
}

/// Marker for a reported error; the diagnostic is already recorded.
struct Reported;

type PResult<T> = Result<T, Reported>;

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    diagnostics: Diagnostics,
    unsupported: Vec<Unsupported>,
}

impl Parser {
    // ----- token helpers -------------------------------------------------

    fn tok(&self) -> &Token {
        let last = self.tokens.len() - 1;
        &self.tokens[self.pos.min(last)]
    }

    fn kind(&self) -> &TokenKind {
        &self.tok().kind
    }

    fn peek_kind(&self, offset: usize) -> &TokenKind {
        let last = self.tokens.len() - 1;
        &self.tokens[(self.pos + offset).min(last)].kind
    }

    fn span(&self) -> Span {
        self.tok().span
    }

    fn prev_span(&self) -> Span {
        if self.pos == 0 {
            self.span()
        } else {
            self.tokens[self.pos - 1].span
        }
    }

    fn advance(&mut self) -> Token {
        let t = self.tok().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(self.kind(), TokenKind::Op(o) if *o == op)
    }

    fn is_kw(&self, kw: &str) -> bool {
        matches!(self.kind(), TokenKind::Keyword(k) if *k == kw)
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if self.is_op(op) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect_op(&mut self, op: &str) -> PResult<Span> {
        if self.is_op(op) {
            Ok(self.advance().span)
        } else {
            Err(self.syntax_error(format!("expected `{op}`")))
        }
    }

    fn at_line_end(&self) -> bool {
        matches!(self.kind(), TokenKind::Newline | TokenKind::EndMarker) || self.is_op(";")
    }

    fn syntax_error(&mut self, expected: String) -> Reported {
        let found = self.kind().describe();
        let span = self.span();
        self.diagnostics.push(Diagnostic::error(
            "E205",
            format!("invalid syntax: {expected}, found {found}"),
            span,
        ));
        Reported
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) -> Reported {
        self.diagnostics
            .push(Diagnostic::error(code, message, span));
        Reported
    }

    /// Records a valid-1.0.1-but-unsupported construct.
    // No construct is outside the profile since 0.14.0; kept for the next.
    #[allow(dead_code)]
    fn unsupported(
        &mut self,
        construct: &str,
        code: &'static str,
        span: Span,
        hint: &str,
    ) -> Reported {
        let reason = format!("{construct}: valid Python 1.0.1, but outside the Pyxidize profile");
        let mut d = Diagnostic::error(code, reason.clone(), span);
        if !hint.is_empty() {
            d = d.with_note(hint);
        }
        self.diagnostics.push(d);
        self.unsupported.push(Unsupported {
            construct: construct.to_string(),
            code,
            span,
            reason,
        });
        Reported
    }

    /// Skips to just after the end of the current logical line, then over
    /// an indented block if one follows.
    fn recover(&mut self) {
        loop {
            match self.kind() {
                TokenKind::EndMarker => return,
                TokenKind::Newline => {
                    self.advance();
                    break;
                }
                _ => {
                    self.advance();
                }
            }
        }
        self.skip_block();
    }

    fn skip_block(&mut self) {
        if !matches!(self.kind(), TokenKind::Indent) {
            return;
        }
        let mut depth = 0usize;
        loop {
            match self.kind() {
                TokenKind::Indent => depth += 1,
                TokenKind::Dedent => {
                    depth -= 1;
                    if depth == 0 {
                        self.advance();
                        return;
                    }
                }
                TokenKind::EndMarker => return,
                _ => {}
            }
            self.advance();
        }
    }

    // ----- statements ----------------------------------------------------

    fn file_input(&mut self) -> Vec<Stmt> {
        let mut body = Vec::new();
        loop {
            match self.kind() {
                TokenKind::EndMarker => break,
                TokenKind::Newline => {
                    self.advance();
                }
                TokenKind::Indent => {
                    let span = self.span();
                    self.error("E206", "unexpected indentation", span);
                    self.skip_block();
                }
                TokenKind::Dedent => {
                    self.advance();
                }
                _ => self.stmt_into(&mut body),
            }
        }
        body
    }

    /// Parses one statement (a compound statement or a line of simple
    /// statements) and appends the result. Errors are recovered here.
    fn stmt_into(&mut self, out: &mut Vec<Stmt>) {
        let result = match self.kind() {
            TokenKind::Keyword("if") => self.if_stmt().map(|s| out.push(s)),
            TokenKind::Keyword("while") => self.while_stmt().map(|s| out.push(s)),
            TokenKind::Keyword("def") => self.funcdef().map(|s| out.push(s)),
            TokenKind::Keyword("for") => self.for_stmt().map(|s| out.push(s)),
            TokenKind::Keyword("try") => self.try_stmt().map(|s| out.push(s)),
            TokenKind::Keyword("class") => self.classdef().map(|s| out.push(s)),
            _ => self.simple_stmt(out),
        };
        if result.is_err() {
            self.recover();
        }
    }

    fn simple_stmt(&mut self, out: &mut Vec<Stmt>) -> PResult<()> {
        loop {
            let stmt = self.small_stmt()?;
            out.push(stmt);
            if self.eat_op(";") {
                if matches!(self.kind(), TokenKind::Newline | TokenKind::EndMarker) {
                    break;
                }
                continue;
            }
            break;
        }
        match self.kind() {
            TokenKind::Newline => {
                self.advance();
                Ok(())
            }
            TokenKind::EndMarker => Ok(()),
            _ => Err(self.syntax_error("expected end of line".into())),
        }
    }

    fn small_stmt(&mut self) -> PResult<Stmt> {
        let start = self.span();
        let kind = match self.kind().clone() {
            TokenKind::Keyword("print") => {
                self.advance();
                let mut items = Vec::new();
                let mut trailing_comma = false;
                while !self.at_line_end() {
                    items.push(self.test()?);
                    if self.eat_op(",") {
                        if self.at_line_end() {
                            trailing_comma = true;
                        }
                    } else {
                        break;
                    }
                }
                StmtKind::Print {
                    items,
                    trailing_comma,
                }
            }
            TokenKind::Keyword("pass") => {
                self.advance();
                StmtKind::Pass
            }
            TokenKind::Keyword("break") => {
                self.advance();
                StmtKind::Break
            }
            TokenKind::Keyword("continue") => {
                self.advance();
                StmtKind::Continue
            }
            TokenKind::Keyword("return") => {
                self.advance();
                let value = if self.at_line_end() {
                    None
                } else {
                    Some(self.testlist()?)
                };
                StmtKind::Return { value }
            }
            TokenKind::Keyword("global") => {
                self.advance();
                let mut names = vec![self.name()?];
                while self.eat_op(",") {
                    names.push(self.name()?);
                }
                StmtKind::Global { names }
            }
            TokenKind::Keyword("raise") => {
                self.advance();
                let exc = self.test()?;
                let value = if self.eat_op(",") {
                    Some(self.test()?)
                } else {
                    None
                };
                StmtKind::Raise { exc, value }
            }
            TokenKind::Keyword("import") => {
                self.advance();
                let mut names = vec![self.name()?];
                while self.eat_op(",") {
                    names.push(self.name()?);
                }
                StmtKind::Import { names }
            }
            TokenKind::Keyword("from") => {
                self.advance();
                let module = self.name()?;
                if !self.eat_kw("import") {
                    return Err(self.syntax_error("expected `import`".into()));
                }
                let names = if self.eat_op("*") {
                    None
                } else {
                    let mut names = vec![self.name()?];
                    while self.eat_op(",") {
                        names.push(self.name()?);
                    }
                    Some(names)
                };
                StmtKind::FromImport { module, names }
            }
            TokenKind::Keyword("del") => {
                self.advance();
                let list = self.exprlist()?;
                let items = match list.kind {
                    ExprKind::Tuple { items } if !items.is_empty() => items,
                    kind => vec![Expr {
                        kind,
                        span: list.span,
                    }],
                };
                let mut targets = Vec::new();
                for e in items {
                    targets.push(self.target_of(e)?);
                }
                StmtKind::Del { targets }
            }
            // access_stmt: 'access' ('*' | NAME (',' NAME)*) ':'
            //     accesstype (',' accesstype)*
            // accesstype: NAME+
            TokenKind::Keyword("access") => {
                self.advance();
                let names = if self.eat_op("*") {
                    None
                } else {
                    let mut names = vec![self.name()?];
                    while self.eat_op(",") {
                        names.push(self.name()?);
                    }
                    Some(names)
                };
                self.expect_op(":")?;
                let mut types = Vec::new();
                loop {
                    let mut words = vec![self.name()?];
                    while matches!(self.kind(), TokenKind::Name(_)) {
                        words.push(self.name()?);
                    }
                    types.push(words);
                    if !self.eat_op(",") {
                        break;
                    }
                }
                StmtKind::Access { names, types }
            }
            // exec_stmt: 'exec' expr ['in' expr [',' expr]] (0.14.0)
            TokenKind::Keyword("exec") => {
                self.advance();
                let code = self.expr()?;
                let (mut globals, mut locals) = (None, None);
                if self.eat_kw("in") {
                    globals = Some(self.expr()?);
                    if self.eat_op(",") {
                        locals = Some(self.expr()?);
                    }
                }
                StmtKind::Exec {
                    code,
                    globals,
                    locals,
                }
            }
            TokenKind::Keyword(kw @ ("else" | "elif" | "except" | "finally")) => {
                return Err(self.error(
                    "E207",
                    format!("`{kw}` without a matching statement"),
                    start,
                ));
            }
            _ => self.expr_stmt()?,
        };
        let span = start.to(self.prev_span());
        Ok(Stmt { kind, span })
    }

    /// `testlist`: one expression, or a tuple when commas follow. A
    /// trailing comma makes a one-item tuple, as in 1.0.1.
    fn testlist(&mut self) -> PResult<Expr> {
        let first = self.test()?;
        if !self.is_op(",") {
            return Ok(first);
        }
        let start = first.span;
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_line_end()
                // A backquote after a comma starts an item, as in 1.0.1's
                // LL(1) parser (so `` `a,` `` is a syntax error there too).
                || matches!(self.kind(), TokenKind::Op("=" | ")" | ":" | "]"))
            {
                break;
            }
            items.push(self.test()?);
        }
        let span = start.to(self.prev_span());
        Ok(Expr {
            kind: ExprKind::Tuple { items },
            span,
        })
    }

    /// `exprlist`: `expr (',' expr)* [',']`, as after `for` and `del`; a
    /// tuple when commas follow.
    fn exprlist(&mut self) -> PResult<Expr> {
        let first = self.expr()?;
        if !self.is_op(",") {
            return Ok(first);
        }
        let start = first.span;
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_line_end() || self.is_kw("in") {
                break;
            }
            items.push(self.expr()?);
        }
        let span = start.to(self.prev_span());
        Ok(Expr {
            kind: ExprKind::Tuple { items },
            span,
        })
    }

    fn expr_stmt(&mut self) -> PResult<StmtKind> {
        let first = self.testlist()?;
        if !self.is_op("=") {
            return Ok(StmtKind::Expr { value: first });
        }
        let mut exprs = vec![first];
        while self.eat_op("=") {
            exprs.push(self.testlist()?);
        }
        let value = exprs.pop().expect("at least two expressions");
        let mut targets = Vec::new();
        for target in exprs {
            targets.push(self.target_of(target)?);
        }
        Ok(StmtKind::Assign { targets, value })
    }

    /// An expression on the left of `=` (or after `except E,`) as a target.
    fn target_of(&mut self, target: Expr) -> PResult<Target> {
        let span = target.span;
        match target.kind {
            ExprKind::Name { id } => Ok(Target::Name {
                name: Name { id, span },
            }),
            ExprKind::Index { seq, index } => Ok(Target::Item {
                seq: *seq,
                index: *index,
                span,
            }),
            ExprKind::Slice { seq, lower, upper } => Ok(Target::Slice {
                seq: *seq,
                lower: lower.map(|e| *e),
                upper: upper.map(|e| *e),
                span,
            }),
            ExprKind::Attr { object, name } => Ok(Target::Attr {
                object: *object,
                name,
                span,
            }),
            ExprKind::Call { .. } | ExprKind::MethodCall { .. } | ExprKind::CallExpr { .. } => {
                Err(self.error("E208", "can't assign to a function call", span))
            }
            ExprKind::Tuple { items } => {
                if items.is_empty() {
                    return Err(self.error("E208", "can't assign to ()", span));
                }
                let mut targets = Vec::new();
                for e in items {
                    targets.push(self.target_of(e)?);
                }
                Ok(Target::Tuple {
                    items: targets,
                    span,
                })
            }
            ExprKind::List { items } => {
                if items.is_empty() {
                    return Err(self.error("E208", "can't assign to []", span));
                }
                let mut targets = Vec::new();
                for e in items {
                    targets.push(self.target_of(e)?);
                }
                Ok(Target::List {
                    items: targets,
                    span,
                })
            }
            _ => Err(self.error(
                "E208",
                "can't assign to an expression; only names, items and slices can be assigned",
                span,
            )),
        }
    }

    fn name(&mut self) -> PResult<Name> {
        match self.kind().clone() {
            TokenKind::Name(id) => {
                let span = self.advance().span;
                Ok(Name { id, span })
            }
            _ => Err(self.syntax_error("expected a name".into())),
        }
    }

    fn suite(&mut self) -> PResult<Vec<Stmt>> {
        let mut body = Vec::new();
        if matches!(self.kind(), TokenKind::Newline) {
            self.advance();
            if !matches!(self.kind(), TokenKind::Indent) {
                return Err(self.error("E209", "expected an indented block", self.span()));
            }
            self.advance();
            loop {
                match self.kind() {
                    TokenKind::Dedent => {
                        self.advance();
                        break;
                    }
                    TokenKind::EndMarker => break,
                    TokenKind::Newline => {
                        self.advance();
                    }
                    TokenKind::Indent => {
                        let span = self.span();
                        self.error("E206", "unexpected indentation", span);
                        self.skip_block();
                    }
                    _ => self.stmt_into(&mut body),
                }
            }
        } else {
            self.simple_stmt(&mut body)?;
        }
        Ok(body)
    }

    fn if_stmt(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let mut branches = Vec::new();
        let test = self.test()?;
        self.expect_op(":")?;
        let body = self.suite()?;
        branches.push((test, body));
        let mut orelse = None;
        loop {
            if self.eat_kw("elif") {
                let test = self.test()?;
                self.expect_op(":")?;
                let body = self.suite()?;
                branches.push((test, body));
            } else if self.eat_kw("else") {
                self.expect_op(":")?;
                orelse = Some(self.suite()?);
                break;
            } else {
                break;
            }
        }
        Ok(Stmt {
            kind: StmtKind::If { branches, orelse },
            span: start.to(self.prev_span()),
        })
    }

    /// `try: ... except E, v: ...` or `try: ... finally: ...`; 1.0.1's
    /// grammar does not allow both in one statement.
    fn try_stmt(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        self.expect_op(":")?;
        let body = self.suite()?;
        let mut handlers = Vec::new();
        let mut finally = None;
        if self.eat_kw("finally") {
            self.expect_op(":")?;
            finally = Some(self.suite()?);
        } else {
            while self.is_kw("except") {
                let hstart = self.advance().span;
                if let Some(prev) = handlers.last()
                    && matches!(prev, Handler { spec: None, .. })
                {
                    return Err(self.error("E213", "default 'except:' must be last", hstart));
                }
                let (spec, target) = if self.is_op(":") {
                    (None, None)
                } else {
                    let spec = self.test()?;
                    let target = if self.eat_op(",") {
                        let t = self.test()?;
                        Some(self.target_of(t)?)
                    } else {
                        None
                    };
                    (Some(spec), target)
                };
                self.expect_op(":")?;
                let hbody = self.suite()?;
                handlers.push(Handler {
                    spec,
                    target,
                    body: hbody,
                    span: hstart,
                });
            }
            if handlers.is_empty() {
                return Err(self.syntax_error("expected `except` or `finally`".into()));
            }
        }
        Ok(Stmt {
            kind: StmtKind::Try {
                body,
                handlers,
                finally,
            },
            span: start.to(self.prev_span()),
        })
    }

    fn while_stmt(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let test = self.test()?;
        self.expect_op(":")?;
        let body = self.suite()?;
        let orelse = if self.eat_kw("else") {
            self.expect_op(":")?;
            Some(self.suite()?)
        } else {
            None
        };
        Ok(Stmt {
            kind: StmtKind::While { test, body, orelse },
            span: start.to(self.prev_span()),
        })
    }

    fn for_stmt(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let target = self.exprlist()?;
        // Any target: a name, a tuple, an item, a slice or an attribute,
        // assigned each time round (0.11.0).
        let target = self.target_of(target)?;
        if !self.eat_kw("in") {
            return Err(self.syntax_error("expected `in`".into()));
        }
        let iter = self.testlist()?;
        self.expect_op(":")?;
        let body = self.suite()?;
        let orelse = if self.eat_kw("else") {
            self.expect_op(":")?;
            Some(self.suite()?)
        } else {
            None
        };
        Ok(Stmt {
            kind: StmtKind::For {
                target: Box::new(target),
                iter,
                body,
                orelse,
            },
            span: start.to(self.prev_span()),
        })
    }

    /// `class Name:` or `class Name(Base, ...):`.
    fn classdef(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let name = self.name()?;
        let mut bases = Vec::new();
        if self.eat_op("(") {
            while !self.is_op(")") {
                bases.push(self.test()?);
                if !self.eat_op(",") {
                    break;
                }
            }
            self.expect_op(")")?;
        }
        let colon = self.expect_op(":")?;
        let header = start.to(colon);
        let body = self.suite()?;
        Ok(Stmt {
            kind: StmtKind::ClassDef(ClassDef {
                name,
                bases,
                body,
                header,
            }),
            span: start.to(self.prev_span()),
        })
    }

    fn funcdef(&mut self) -> PResult<Stmt> {
        let start = self.advance().span;
        let name = self.name()?;
        self.expect_op("(")?;
        let (params, varargs, unpack) = self.varargslist(")")?;
        self.expect_op(")")?;
        let colon = self.expect_op(":")?;
        let header = start.to(colon);
        let mut body = self.suite()?;
        prepend_unpacking(&mut body, unpack, header);
        Ok(Stmt {
            kind: StmtKind::FuncDef(FuncDef {
                name,
                params,
                varargs,
                body,
                header,
            }),
            span: header,
        })
    }

    /// 1.0.1's `varargslist`, up to (not including) `end`: plain names,
    /// tuple parameters `(a, (b, c))`, and a last `*rest`. A tuple
    /// parameter becomes a hidden name and a target to unpack it into.
    #[allow(clippy::type_complexity)]
    fn varargslist(&mut self, end: &str) -> PResult<(Vec<Name>, bool, Vec<(Name, Target)>)> {
        let mut params = Vec::new();
        let mut unpack = Vec::new();
        let mut varargs = false;
        while !self.is_op(end) {
            if self.eat_op("*") {
                params.push(self.name()?);
                varargs = true;
                break;
            }
            if self.is_op("(") {
                let open = self.span();
                let target = self.fpdef()?;
                match target {
                    Target::Name { name } => params.push(name),
                    target => {
                        let hidden = Name {
                            id: format!(".{}", unpack.len()),
                            span: open.to(self.prev_span()),
                        };
                        params.push(hidden.clone());
                        unpack.push((hidden, target));
                    }
                }
            } else {
                params.push(self.name()?);
            }
            if self.is_op("=") {
                let span = self.span();
                return Err(self.error(
                    "E205",
                    "invalid syntax: Python 1.0.1 has no default argument values",
                    span,
                ));
            }
            if !self.eat_op(",") {
                break;
            }
        }
        Ok((params, varargs, unpack))
    }

    /// `fpdef: NAME | '(' fplist ')'`; `(a)` is just `a`, `(a,)` unpacks a
    /// one-item tuple.
    fn fpdef(&mut self) -> PResult<Target> {
        if !self.is_op("(") {
            let name = self.name()?;
            return Ok(Target::Name { name });
        }
        let open = self.advance().span;
        let mut items = Vec::new();
        let mut comma = false;
        while !self.is_op(")") {
            items.push(self.fpdef()?);
            if self.eat_op(",") {
                comma = true;
            } else {
                break;
            }
        }
        let close = self.expect_op(")")?;
        if items.is_empty() {
            return Err(self.syntax_error("expected a parameter name".into()));
        }
        if items.len() == 1 && !comma {
            return Ok(items.pop().expect("one item"));
        }
        Ok(Target::Tuple {
            items,
            span: open.to(close),
        })
    }

    /// `lambda params: expr`, held as a function that returns the
    /// expression.
    fn lambdef(&mut self) -> PResult<Expr> {
        let kw = self.advance().span;
        let (params, varargs, unpack) = self.varargslist(":")?;
        let colon = self.expect_op(":")?;
        let header = kw.to(colon);
        let value = self.test()?;
        let span = kw.to(value.span);
        let mut body = vec![Stmt {
            span: value.span,
            kind: StmtKind::Return { value: Some(value) },
        }];
        prepend_unpacking(&mut body, unpack, header);
        Ok(Expr {
            kind: ExprKind::Lambda {
                def: Box::new(FuncDef {
                    name: Name {
                        id: "lambda".to_string(),
                        span: kw,
                    },
                    params,
                    varargs,
                    body,
                    header,
                }),
            },
            span,
        })
    }

    // ----- expressions ---------------------------------------------------

    fn test(&mut self) -> PResult<Expr> {
        if self.is_kw("lambda") {
            return self.lambdef();
        }
        self.or_test()
    }

    fn or_test(&mut self) -> PResult<Expr> {
        let mut left = self.and_test()?;
        while self.eat_kw("or") {
            let right = self.and_test()?;
            let span = left.span.to(right.span);
            left = Expr {
                kind: ExprKind::BoolOp {
                    op: BoolOp::Or,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn and_test(&mut self) -> PResult<Expr> {
        let mut left = self.not_test()?;
        while self.eat_kw("and") {
            let right = self.not_test()?;
            let span = left.span.to(right.span);
            left = Expr {
                kind: ExprKind::BoolOp {
                    op: BoolOp::And,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn not_test(&mut self) -> PResult<Expr> {
        if self.is_kw("not") {
            let start = self.advance().span;
            let operand = self.not_test()?;
            let span = start.to(operand.span);
            return Ok(Expr {
                kind: ExprKind::Not {
                    operand: Box::new(operand),
                },
                span,
            });
        }
        self.comparison()
    }

    fn comp_op(&mut self) -> PResult<Option<CmpOp>> {
        let op = match self.kind() {
            TokenKind::Op("<") => CmpOp::Lt,
            TokenKind::Op(">") => CmpOp::Gt,
            TokenKind::Op("==") => CmpOp::Eq,
            TokenKind::Op("!=") | TokenKind::Op("<>") => CmpOp::Ne,
            TokenKind::Op("<=") => CmpOp::Le,
            TokenKind::Op(">=") => CmpOp::Ge,
            TokenKind::Keyword("in") => CmpOp::In,
            TokenKind::Keyword("not") if matches!(self.peek_kind(1), TokenKind::Keyword("in")) => {
                self.advance();
                CmpOp::NotIn
            }
            TokenKind::Keyword("is") => {
                if matches!(self.peek_kind(1), TokenKind::Keyword("not")) {
                    self.advance();
                    CmpOp::IsNot
                } else {
                    CmpOp::Is
                }
            }
            _ => return Ok(None),
        };
        self.advance();
        Ok(Some(op))
    }

    fn comparison(&mut self) -> PResult<Expr> {
        let first = self.expr()?;
        let mut rest = Vec::new();
        while let Some(op) = self.comp_op()? {
            rest.push((op, self.expr()?));
        }
        if rest.is_empty() {
            return Ok(first);
        }
        let span = first
            .span
            .to(rest.last().map(|r| r.1.span).unwrap_or(first.span));
        Ok(Expr {
            kind: ExprKind::Compare {
                first: Box::new(first),
                rest,
            },
            span,
        })
    }

    /// `expr: xor_expr ('|' xor_expr)*`, then `xor_expr`, `and_expr` and
    /// `shift_expr` down to `arith_expr`, as in 1.0.1's grammar.
    fn expr(&mut self) -> PResult<Expr> {
        self.binary_level(0)
    }

    fn binary_level(&mut self, level: usize) -> PResult<Expr> {
        const LEVELS: [&[(&str, BinOp)]; 4] = [
            &[("|", BinOp::BitOr)],
            &[("^", BinOp::BitXor)],
            &[("&", BinOp::BitAnd)],
            &[("<<", BinOp::Shl), (">>", BinOp::Shr)],
        ];
        if level == LEVELS.len() {
            return self.arith_expr();
        }
        let mut left = self.binary_level(level + 1)?;
        while let TokenKind::Op(sym) = self.kind() {
            let Some(&(_, op)) = LEVELS[level].iter().find(|(s, _)| *s == *sym) else {
                break;
            };
            self.advance();
            self.check_augmented(op.symbol())?;
            let right = self.binary_level(level + 1)?;
            let span = left.span.to(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    /// Reports `x += 1` style input, which 1.0.1 does not have.
    fn check_augmented(&mut self, op: &str) -> PResult<()> {
        if self.is_op("=") {
            let span = self.prev_span().to(self.span());
            return Err(self.error(
                "E203",
                format!(
                    "augmented assignment `{op}=` is not Python 1.0.1 syntax; write `x = x {op} y`"
                ),
                span,
            ));
        }
        Ok(())
    }

    fn arith_expr(&mut self) -> PResult<Expr> {
        let mut left = self.term()?;
        loop {
            let op = match self.kind() {
                TokenKind::Op("+") => BinOp::Add,
                TokenKind::Op("-") => BinOp::Sub,
                _ => break,
            };
            self.advance();
            self.check_augmented(op.symbol())?;
            let right = self.term()?;
            let span = left.span.to(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn term(&mut self) -> PResult<Expr> {
        let mut left = self.factor()?;
        loop {
            let op = match self.kind() {
                TokenKind::Op("*") => BinOp::Mul,
                TokenKind::Op("/") => BinOp::Div,
                TokenKind::Op("%") => BinOp::Mod,
                TokenKind::Op("**") => {
                    let span = self.span();
                    return Err(self.error(
                        "E204",
                        "`**` is not Python 1.0.1 syntax (it was added in a later release); 1.0.1 has no power operator",
                        span,
                    ));
                }
                _ => break,
            };
            self.advance();
            self.check_augmented(op.symbol())?;
            let right = self.factor()?;
            let span = left.span.to(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn factor(&mut self) -> PResult<Expr> {
        let op = match self.kind() {
            TokenKind::Op("-") => Some(UnaryOp::Neg),
            TokenKind::Op("+") => Some(UnaryOp::Pos),
            TokenKind::Op("~") => Some(UnaryOp::Invert),
            _ => None,
        };
        if let Some(op) = op {
            let start = self.advance().span;
            let operand = self.factor()?;
            let span = start.to(operand.span);
            return Ok(Expr {
                kind: ExprKind::Unary {
                    op,
                    operand: Box::new(operand),
                },
                span,
            });
        }
        let atom = self.atom()?;
        self.trailers(atom)
    }

    fn call_args(&mut self) -> PResult<(Vec<Expr>, Span)> {
        self.expect_op("(")?;
        let mut args = Vec::new();
        while !self.is_op(")") {
            args.push(self.test()?);
            if !self.eat_op(",") {
                break;
            }
        }
        let close = self.expect_op(")")?;
        Ok((args, close))
    }

    fn trailers(&mut self, atom: Expr) -> PResult<Expr> {
        let mut e = atom;
        loop {
            if self.is_op(".") {
                let dot = self.advance().span;
                let method = self.name()?;
                if !self.is_op("(") {
                    let span = e.span.to(method.span);
                    let _ = dot;
                    e = Expr {
                        kind: ExprKind::Attr {
                            object: Box::new(e),
                            name: method,
                        },
                        span,
                    };
                    continue;
                }
                let (args, close) = self.call_args()?;
                let span = e.span.to(close);
                e = Expr {
                    kind: ExprKind::MethodCall {
                        receiver: Box::new(e),
                        method,
                        args,
                    },
                    span,
                };
                continue;
            }
            if self.is_op("[") {
                self.advance();
                let lower = if self.is_op(":") {
                    None
                } else {
                    Some(Box::new(self.test()?))
                };
                if self.eat_op(":") {
                    let upper = if self.is_op("]") {
                        None
                    } else {
                        Some(Box::new(self.test()?))
                    };
                    let close = self.expect_op("]")?;
                    let span = e.span.to(close);
                    e = Expr {
                        kind: ExprKind::Slice {
                            seq: Box::new(e),
                            lower,
                            upper,
                        },
                        span,
                    };
                } else {
                    // 1.0.1's `subscript` is one expression: `d[1, 2]` is
                    // not 1.0.1 syntax (write `d[(1, 2)]`).
                    let close = self.expect_op("]")?;
                    let span = e.span.to(close);
                    e = Expr {
                        kind: ExprKind::Index {
                            seq: Box::new(e),
                            index: lower.expect("an index before `]`"),
                        },
                        span,
                    };
                }
                continue;
            }
            if self.is_op("(") {
                let ExprKind::Name { id } = &e.kind else {
                    let (args, close) = self.call_args()?;
                    let span = e.span.to(close);
                    e = Expr {
                        kind: ExprKind::CallExpr {
                            callee: Box::new(e),
                            args,
                        },
                        span,
                    };
                    continue;
                };
                let func = Name {
                    id: id.clone(),
                    span: e.span,
                };
                self.advance();
                let mut args = Vec::new();
                while !self.is_op(")") {
                    args.push(self.test()?);
                    if !self.eat_op(",") {
                        break;
                    }
                }
                let close = self.expect_op(")")?;
                let span = e.span.to(close);
                e = Expr {
                    kind: ExprKind::Call { func, args },
                    span,
                };
            } else {
                return Ok(e);
            }
        }
    }

    fn atom(&mut self) -> PResult<Expr> {
        let token = self.tok().clone();
        match token.kind {
            TokenKind::Int(value) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Int { value },
                    span: token.span,
                })
            }
            TokenKind::Float(text) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Float { text },
                    span: token.span,
                })
            }
            TokenKind::Long(text) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Long { text },
                    span: token.span,
                })
            }
            TokenKind::Str(value) => {
                self.advance();
                if matches!(self.kind(), TokenKind::Str(_)) {
                    let span = self.span();
                    return Err(self.error(
                        "E210",
                        "adjacent string literals are not joined in Python 1.0.1; use `+`",
                        span,
                    ));
                }
                Ok(Expr {
                    kind: ExprKind::Str { value },
                    span: token.span,
                })
            }
            TokenKind::Name(id) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Name { id },
                    span: token.span,
                })
            }
            TokenKind::Op("(") => {
                self.advance();
                if self.is_op(")") {
                    let close = self.advance().span;
                    return Ok(Expr {
                        kind: ExprKind::Tuple { items: Vec::new() },
                        span: token.span.to(close),
                    });
                }
                let inner = self.testlist()?;
                let close = self.expect_op(")")?;
                Ok(Expr {
                    kind: inner.kind,
                    span: token.span.to(close),
                })
            }
            TokenKind::Op("[") => {
                self.advance();
                let mut items = Vec::new();
                while !self.is_op("]") {
                    items.push(self.test()?);
                    if !self.eat_op(",") {
                        break;
                    }
                }
                let close = self.expect_op("]")?;
                Ok(Expr {
                    kind: ExprKind::List { items },
                    span: token.span.to(close),
                })
            }
            TokenKind::Op("{") => {
                self.advance();
                let mut pairs = Vec::new();
                while !self.is_op("}") {
                    let k = self.test()?;
                    self.expect_op(":")?;
                    let v = self.test()?;
                    pairs.push((k, v));
                    if !self.eat_op(",") {
                        break;
                    }
                }
                let close = self.expect_op("}")?;
                Ok(Expr {
                    kind: ExprKind::Dict { pairs },
                    span: token.span.to(close),
                })
            }
            TokenKind::Op("`") => {
                self.advance();
                let value = self.testlist()?;
                let close = self.expect_op("`")?;
                Ok(Expr {
                    kind: ExprKind::Repr {
                        value: Box::new(value),
                    },
                    span: token.span.to(close),
                })
            }
            TokenKind::Keyword("lambda") => Err(self.syntax_error(
                "expected an expression (a `lambda` here must be in parentheses)".into(),
            )),
            _ => Err(self.syntax_error("expected an expression".into())),
        }
    }
}

/// The first part of a `for` target that is not a name (1.0.1 allows
/// `for a[i] in ...`, the profile does not).
/// Puts the unpacking of tuple parameters at the top of a body.
fn prepend_unpacking(body: &mut Vec<Stmt>, unpack: Vec<(Name, Target)>, header: Span) {
    let stmts: Vec<Stmt> = unpack
        .into_iter()
        .map(|(hidden, target)| Stmt {
            span: header,
            kind: StmtKind::Assign {
                targets: vec![target],
                value: Expr {
                    span: hidden.span,
                    kind: ExprKind::Name { id: hidden.id },
                },
            },
        })
        .collect();
    body.splice(0..0, stmts);
}
