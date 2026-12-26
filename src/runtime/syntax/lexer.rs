//! Tokenizer following Python 1.0.1's `Parser/tokenizer.c`.
//!
//! Historical rules kept here:
//! - a tab advances the column to the next multiple of 8 (`TABSIZE 8`);
//! - at most 100 indentation levels (`MAXINDENT`);
//! - a dedent must return to an earlier level ("inconsistent dedent");
//! - blank and comment-only lines produce no tokens;
//! - inside `()`, `[]` and `{}` line breaks and indentation are ignored;
//! - a backslash at the end of a line joins it with the next;
//! - string literals use single or double quotes, with the same escapes.
//!
//! The vi `tabsize` comment override of the original is not supported.

use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::source::{SourceFile, Span};

use super::token::{Token, TokenKind, is_keyword};

const TABSIZE: usize = 8;
const MAXINDENT: usize = 100;

const TWO_CHAR_OPS: &[&str] = &["==", "!=", "<>", "<=", ">=", "<<", ">>", "**"];
const ONE_CHAR_OPS: &[&str] = &[
    "(", ")", "[", "]", "{", "}", ",", ":", ";", ".", "+", "-", "*", "/", "%", "<", ">", "=", "|",
    "&", "^", "~", "`",
];

/// Splits source text into tokens. Lexical errors are collected; the token
/// stream is still complete enough for the parser to report more problems.
pub fn tokenize(source: &SourceFile) -> (Vec<Token>, Diagnostics) {
    let mut lexer = Lexer {
        src: source,
        bytes: source.text().as_bytes(),
        pos: 0,
        tokens: Vec::new(),
        diagnostics: Diagnostics::new(),
        indents: vec![0],
        paren_level: 0,
        at_line_start: true,
    };
    lexer.run();
    (lexer.tokens, lexer.diagnostics)
}

struct Lexer<'a> {
    src: &'a SourceFile,
    bytes: &'a [u8],
    pos: usize,
    tokens: Vec<Token>,
    diagnostics: Diagnostics,
    indents: Vec<usize>,
    paren_level: usize,
    at_line_start: bool,
}

impl Lexer<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.pos + offset).copied()
    }

    fn span(&self, start: usize, end: usize) -> Span {
        self.src.span(start, end)
    }

    fn push(&mut self, kind: TokenKind, start: usize, end: usize) {
        let span = self.span(start, end);
        self.tokens.push(Token { kind, span });
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, start: usize, end: usize) {
        let span = self.span(start, end);
        self.diagnostics
            .push(Diagnostic::error(code, message, span));
    }

    fn is_newline_at(&self, pos: usize) -> bool {
        matches!(self.bytes.get(pos), Some(b'\n'))
            || (self.bytes.get(pos) == Some(&b'\r') && self.bytes.get(pos + 1) == Some(&b'\n'))
    }

    fn newline_len(&self) -> usize {
        if self.peek() == Some(b'\r') { 2 } else { 1 }
    }

    fn run(&mut self) {
        loop {
            if self.at_line_start && self.paren_level == 0 {
                if self.handle_line_start() {
                    continue;
                }
                if self.pos >= self.bytes.len() {
                    break;
                }
            }
            // Skip horizontal whitespace.
            while matches!(self.peek(), Some(b' ' | b'\t' | b'\x0c')) {
                self.pos += 1;
            }
            let Some(c) = self.peek() else { break };
            let start = self.pos;
            match c {
                b'#' => {
                    while self.pos < self.bytes.len() && !self.is_newline_at(self.pos) {
                        self.pos += 1;
                    }
                }
                b'\\' => {
                    if self.is_newline_at(self.pos + 1) {
                        self.pos += 1;
                        self.pos += self.newline_len();
                    } else {
                        self.pos += 1;
                        self.error(
                            "E101",
                            "a backslash is only allowed at the end of a line, to join it with the next",
                            start,
                            self.pos,
                        );
                    }
                }
                b'\n' | b'\r' if self.is_newline_at(self.pos) => {
                    let len = self.newline_len();
                    self.pos += len;
                    if self.paren_level == 0 {
                        self.push(TokenKind::Newline, start, start + len);
                        self.at_line_start = true;
                    }
                }
                c if c.is_ascii_alphabetic() || c == b'_' => self.name(),
                c if c.is_ascii_digit() => self.number(),
                // `.5`: tokenizer.c reads a fraction after a lone dot.
                b'.' if self.peek_at(1).is_some_and(|d| d.is_ascii_digit()) => self.number(),
                b'\'' => self.string(b'\''),
                // `Parser/tokenizer.c` reads "..." exactly like '...' (D41).
                b'"' => self.string(b'"'),
                _ => self.operator(),
            }
        }
        // End of input: close the last logical line and all open blocks.
        let end = self.bytes.len();
        if let Some(last) = self.tokens.last()
            && last.kind != TokenKind::Newline
            && last.kind != TokenKind::Dedent
        {
            self.push(TokenKind::Newline, end, end);
        }
        if self.paren_level > 0 {
            self.error("E102", "unclosed bracket at end of file", end, end);
        }
        while self.indents.len() > 1 {
            self.indents.pop();
            self.push(TokenKind::Dedent, end, end);
        }
        self.push(TokenKind::EndMarker, end, end);
    }

    /// Measures indentation at the start of a logical line and emits
    /// INDENT/DEDENT tokens. Returns true when the line was blank (and has
    /// been consumed).
    fn handle_line_start(&mut self) -> bool {
        let line_start = self.pos;
        let mut col = 0usize;
        loop {
            match self.peek() {
                Some(b' ') => col += 1,
                Some(b'\t') => col = (col / TABSIZE + 1) * TABSIZE,
                Some(b'\x0c') => col = 0,
                _ => break,
            }
            self.pos += 1;
        }
        // Blank line, comment-only line or end of input: no tokens.
        match self.peek() {
            None => return false,
            Some(b'#') => {
                while self.pos < self.bytes.len() && !self.is_newline_at(self.pos) {
                    self.pos += 1;
                }
                if self.pos < self.bytes.len() {
                    self.pos += self.newline_len();
                }
                return true;
            }
            Some(b'\n') => {
                self.pos += 1;
                return true;
            }
            Some(b'\r') if self.is_newline_at(self.pos) => {
                self.pos += 2;
                return true;
            }
            Some(b'\\') if self.is_newline_at(self.pos + 1) => {
                // A line holding only a backslash continuation.
                self.pos += 1;
                self.pos += self.newline_len();
                return true;
            }
            _ => {}
        }
        self.at_line_start = false;
        let top = *self.indents.last().unwrap_or(&0);
        if col > top {
            if self.indents.len() >= MAXINDENT {
                self.error(
                    "E103",
                    "too many levels of indentation (Python 1.0.1 allows 100)",
                    line_start,
                    self.pos,
                );
            }
            self.indents.push(col);
            self.push(TokenKind::Indent, line_start, self.pos);
        } else if col < top {
            while col < *self.indents.last().unwrap_or(&0) {
                self.indents.pop();
                self.push(TokenKind::Dedent, self.pos, self.pos);
            }
            if col != *self.indents.last().unwrap_or(&0) {
                self.error(
                    "E104",
                    "inconsistent dedent: this line does not line up with any enclosing block",
                    line_start,
                    self.pos,
                );
                self.indents.push(col);
            }
        }
        false
    }

    fn name(&mut self) {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
            self.pos += 1;
        }
        let word = &self.src.text()[start..self.pos];
        let kind = if is_keyword(word) {
            let kw = super::token::KEYWORDS
                .iter()
                .find(|k| **k == word)
                .copied()
                .unwrap_or("");
            TokenKind::Keyword(kw)
        } else {
            TokenKind::Name(word.to_string())
        };
        self.push(kind, start, self.pos);
    }

    fn number(&mut self) {
        let start = self.pos;
        let is_hex = self.peek() == Some(b'0') && matches!(self.peek_at(1), Some(b'x' | b'X'));
        if is_hex {
            self.pos += 2;
            while matches!(self.peek(), Some(c) if c.is_ascii_hexdigit()) {
                self.pos += 1;
            }
        } else {
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        // Floats, as 1.0.1's tokenizer reads them: digits, then a fraction
        // (`2.` counts) and/or an exponent. A number starting with `0`
        // other than `0` itself is octal and takes neither.
        let digits = &self.src.text()[start..self.pos];
        let may_float = !is_hex && (digits == "0" || !digits.starts_with('0'));
        let mut float = false;
        if may_float && self.peek() == Some(b'.') {
            float = true;
            self.pos += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if (may_float && digits != "0" || float) && matches!(self.peek(), Some(b'e' | b'E')) {
            float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        let text = &self.src.text()[start..self.pos];
        if float {
            match text.parse::<f64>() {
                Ok(x) if x.is_finite() => {
                    self.push(TokenKind::Float(text.to_string()), start, self.pos)
                }
                Ok(_) => {
                    self.error(
                        "E107",
                        format!("float literal `{text}` is too large"),
                        start,
                        self.pos,
                    );
                    self.push(TokenKind::Int(0), start, self.pos);
                }
                Err(_) => {
                    self.error("E105", format!("invalid number `{text}`"), start, self.pos);
                    self.push(TokenKind::Int(0), start, self.pos);
                }
            }
            return;
        }
        if matches!(self.peek(), Some(b'l' | b'L')) {
            self.pos += 1;
            let text = &self.src.text()[start..self.pos];
            if text.len() <= 3 && is_hex {
                self.error("E105", format!("invalid number `{text}`"), start, self.pos);
                self.push(TokenKind::Int(0), start, self.pos);
            } else {
                self.push(TokenKind::Long(text.to_string()), start, self.pos);
            }
            return;
        }
        if matches!(self.peek(), Some(c) if c.is_ascii_alphabetic() || c == b'_') {
            while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == b'_') {
                self.pos += 1;
            }
            self.error(
                "E105",
                format!("invalid number `{}`", &self.src.text()[start..self.pos]),
                start,
                self.pos,
            );
            self.push(TokenKind::Int(0), start, self.pos);
            return;
        }
        let parsed = if is_hex {
            if text.len() == 2 {
                None
            } else {
                u64::from_str_radix(&text[2..], 16).ok()
            }
        } else if text.len() > 1 && text.starts_with('0') {
            if text.bytes().any(|b| b == b'8' || b == b'9') {
                self.error(
                    "E503",
                    format!(
                        "`{text}` starts with 0 but is not octal; Python 1.0.1 reads it as `0` followed by another number"
                    ),
                    start,
                    self.pos,
                );
                self.push(TokenKind::Int(0), start, self.pos);
                return;
            }
            u64::from_str_radix(&text[1..], 8).ok()
        } else {
            text.parse::<u64>().ok()
        };
        // [1.0.1] compile.c parsenumber: a literal starting with 0 is read
        // with strtoul and cast to long, so 64-bit octal and hex literals
        // wrap (0xffffffffffffffff is -1); decimal ones must fit (0.14.0).
        let wraps = text.len() > 1 && text.starts_with('0');
        match parsed.and_then(|v| if wraps { Some(v as i64) } else { i64::try_from(v).ok() }) {
            Some(v) => self.push(TokenKind::Int(v), start, self.pos),
            None => {
                self.error(
                    "E106",
                    format!("integer literal `{text}` does not fit in a signed 64-bit integer"),
                    start,
                    self.pos,
                );
                self.push(TokenKind::Int(0), start, self.pos);
            }
        }
    }

    /// Reads a string literal with the escapes of 1.0.1's `parsestr`.
    fn string(&mut self, quote: u8) {
        let start = self.pos;
        self.pos += 1;
        let mut value: Vec<u8> = Vec::new();
        let mut terminated = false;
        while let Some(c) = self.peek() {
            if c == quote {
                self.pos += 1;
                terminated = true;
                break;
            }
            if self.is_newline_at(self.pos) {
                break;
            }
            if c != b'\\' {
                value.push(c);
                self.pos += 1;
                continue;
            }
            // Escape sequence.
            self.pos += 1;
            let Some(e) = self.peek() else { break };
            if self.is_newline_at(self.pos) {
                // A backslash-newline inside a string is not allowed in 1.0.1.
                break;
            }
            self.pos += 1;
            match e {
                b'\\' => value.push(b'\\'),
                b'\'' => value.push(b'\''),
                b'"' => value.push(b'"'),
                b'b' => value.push(0x08),
                b'f' => value.push(0x0c),
                b't' => value.push(b'\t'),
                b'n' => value.push(b'\n'),
                b'r' => value.push(b'\r'),
                b'v' => value.push(0x0b),
                b'a' => value.push(0x07),
                b'0'..=b'7' => {
                    let mut v = (e - b'0') as u32;
                    for _ in 0..2 {
                        match self.peek() {
                            Some(d @ b'0'..=b'7') => {
                                v = (v << 3) + (d - b'0') as u32;
                                self.pos += 1;
                            }
                            _ => break,
                        }
                    }
                    value.push((v & 0xff) as u8);
                }
                b'x' if matches!(self.peek(), Some(d) if d.is_ascii_hexdigit()) => {
                    // 1.0.1 reads every following hex digit; the value is
                    // truncated to a byte.
                    let mut v: u32 = 0;
                    while let Some(d) = self.peek().filter(|d| d.is_ascii_hexdigit()) {
                        v = v.wrapping_mul(16) + (d as char).to_digit(16).unwrap_or(0);
                        self.pos += 1;
                    }
                    value.push((v & 0xff) as u8);
                }
                other => {
                    value.push(b'\\');
                    value.push(other);
                }
            }
        }
        if !terminated {
            self.error("E107", "unterminated string literal", start, self.pos);
        }
        // Strings are byte strings (decision D22): each byte becomes the
        // character with that code point, so bytes 128-255 survive intact.
        let text: String = value.iter().map(|&b| char::from(b)).collect();
        self.push(TokenKind::Str(text), start, self.pos);
    }

    fn operator(&mut self) {
        let start = self.pos;
        let rest = &self.bytes[self.pos..];
        for op in TWO_CHAR_OPS {
            if rest.starts_with(op.as_bytes()) {
                self.pos += 2;
                self.push(TokenKind::Op(op), start, self.pos);
                return;
            }
        }
        for op in ONE_CHAR_OPS {
            if rest.starts_with(op.as_bytes()) {
                self.pos += 1;
                match *op {
                    "(" | "[" | "{" => self.paren_level += 1,
                    ")" | "]" | "}" => self.paren_level = self.paren_level.saturating_sub(1),
                    _ => {}
                }
                self.push(TokenKind::Op(op), start, self.pos);
                return;
            }
        }
        // Unknown character: report it and skip the whole UTF-8 sequence.
        let ch = self.src.text()[self.pos..].chars().next().unwrap_or('?');
        self.pos += ch.len_utf8();
        self.error(
            "E108",
            format!("unexpected character `{ch}`"),
            start,
            self.pos,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<TokenKind> {
        let src = SourceFile::new("t.py", text);
        let (tokens, diags) = tokenize(&src);
        assert!(diags.is_empty(), "{diags}");
        tokens.into_iter().map(|t| t.kind).collect()
    }

    #[test]
    fn indentation_and_blank_lines() {
        let k = kinds("if 1:\n    x = 1\n\n    # c\n    y = 2\nz = 3\n");
        let indents = k.iter().filter(|t| **t == TokenKind::Indent).count();
        let dedents = k.iter().filter(|t| **t == TokenKind::Dedent).count();
        assert_eq!((indents, dedents), (1, 1));
    }

    #[test]
    fn tabs_advance_to_multiples_of_eight() {
        // A tab (column 8) and eight spaces are the same level.
        let k = kinds("if 1:\n\tx = 1\n        y = 2\n");
        assert_eq!(k.iter().filter(|t| **t == TokenKind::Indent).count(), 1);
    }

    #[test]
    fn parens_join_lines() {
        let k = kinds("x = (1 +\n     2)\n");
        assert_eq!(k.iter().filter(|t| **t == TokenKind::Newline).count(), 1);
    }

    #[test]
    fn numbers() {
        assert_eq!(kinds("0x1F")[0], TokenKind::Int(31));
        assert_eq!(kinds("017")[0], TokenKind::Int(15));
        assert_eq!(kinds("0")[0], TokenKind::Int(0));
        assert_eq!(kinds("2.")[0], TokenKind::Float("2.".into()));
        assert_eq!(kinds("0.5e-3")[0], TokenKind::Float("0.5e-3".into()));
        assert_eq!(kinds("1E10")[0], TokenKind::Float("1E10".into()));
        assert_eq!(kinds("10L")[0], TokenKind::Long("10L".into()));
        assert_eq!(kinds("0x1fl")[0], TokenKind::Long("0x1fl".into()));
    }

    #[test]
    fn string_escapes() {
        assert_eq!(
            kinds(r"'a\tb\n\101\x41\q'")[0],
            TokenKind::Str("a\tb\nAA\\q".into())
        );
    }

    #[test]
    fn inconsistent_dedent() {
        let src = SourceFile::new("t.py", "if 1:\n    x = 1\n  y = 2\n");
        let (_, diags) = tokenize(&src);
        assert!(diags.contains_code("E104"));
    }

    #[test]
    fn double_quotes_like_single_quotes() {
        assert_eq!(kinds("\"it's\"")[0], TokenKind::Str("it's".into()));
        assert_eq!(kinds(r#""a\"b\n""#)[0], TokenKind::Str("a\"b\n".into()));
    }
}
