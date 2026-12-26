//! Tokens produced by the lexer.

use crate::source::Span;

/// Python 1.0.1 reserved words (Grammar/Grammar). `None` is a built-in
/// name, not a keyword, in this release.
pub const KEYWORDS: &[&str] = &[
    "access", "and", "break", "class", "continue", "def", "del", "elif", "else", "except", "exec",
    "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "not", "or", "pass",
    "print", "raise", "return", "try", "while",
];

pub fn is_keyword(word: &str) -> bool {
    KEYWORDS.contains(&word)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Name(String),
    Keyword(&'static str),
    Int(i64),
    /// A float literal, as written (`1.5`, `1e10`, `2.`).
    Float(String),
    /// A long integer literal, as written (`10L`, `0x1fL`).
    Long(String),
    Str(String),
    /// An operator or delimiter, such as `+`, `<>` or `(`.
    Op(&'static str),
    Newline,
    Indent,
    Dedent,
    EndMarker,
}

impl TokenKind {
    /// How the token reads in a diagnostic.
    pub fn describe(&self) -> String {
        match self {
            TokenKind::Name(n) => format!("name `{n}`"),
            TokenKind::Keyword(k) => format!("keyword `{k}`"),
            TokenKind::Int(i) => format!("integer `{i}`"),
            TokenKind::Float(f) => format!("float `{f}`"),
            TokenKind::Long(l) => format!("long integer `{l}`"),
            TokenKind::Str(_) => "string literal".to_string(),
            TokenKind::Op(o) => format!("`{o}`"),
            TokenKind::Newline => "end of line".to_string(),
            TokenKind::Indent => "indentation".to_string(),
            TokenKind::Dedent => "dedent".to_string(),
            TokenKind::EndMarker => "end of file".to_string(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}
