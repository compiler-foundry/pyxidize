//! Diagnostics: errors and warnings with stable codes and source spans.
//!
//! Codes are grouped by stage:
//! - `E1xx` lexical errors,
//! - `E2xx` syntax that is not Python 1.0.1,
//! - `E3xx` names and scopes,
//! - `E4xx` types,
//! - `E5xx` valid Python 1.0.1 outside the Pyxidize profile,
//! - `E6xx` external bindings.
//!
//! The full catalogue is in `docs/src/language/diagnostics.md`.

use std::fmt::Write as _;


use crate::source::{SourceFile, Span};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
#[cfg_attr(feature = "tree-serde", serde(rename_all = "snake_case"))]
pub enum Severity {
    Error,
    Warning,
}

/// One message about the program.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub span: Span,
    pub notes: Vec<String>,
}

impl Diagnostic {
    pub fn error(code: &'static str, message: impl Into<String>, span: Span) -> Self {
        Diagnostic {
            severity: Severity::Error,
            code,
            message: message.into(),
            span,
            notes: Vec::new(),
        }
    }

    pub fn warning(code: &'static str, message: impl Into<String>, span: Span) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            code,
            message: message.into(),
            span,
            notes: Vec::new(),
        }
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Renders the diagnostic with the offending source line.
    pub fn render(&self, source: &SourceFile) -> String {
        let mut out = String::new();
        let kind = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let _ = writeln!(out, "{kind}[{}]: {}", self.code, self.message);
        let line = self.span.line.max(1);
        let _ = writeln!(
            out,
            "  --> {}:{}:{}",
            source.name(),
            line,
            self.span.column.max(1)
        );
        let text = source.line_text(line);
        let gutter = line.to_string();
        let pad = " ".repeat(gutter.len());
        let _ = writeln!(out, "{pad} |");
        let _ = writeln!(out, "{gutter} | {text}");
        let col = self.span.column.max(1) as usize - 1;
        let width = if self.span.end > self.span.start {
            let len = self.span.end - self.span.start;
            let rest = text.chars().count().saturating_sub(col);
            len.min(rest).max(1)
        } else {
            1
        };
        let underline: String = text
            .chars()
            .take(col)
            .map(|c| if c == '\t' { '\t' } else { ' ' })
            .collect();
        let _ = writeln!(out, "{pad} | {underline}{}", "^".repeat(width));
        for note in &self.notes {
            let _ = writeln!(out, "{pad} = note: {note}");
        }
        out
    }
}

/// An ordered collection of diagnostics.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "tree-serde", derive(serde::Serialize))]
pub struct Diagnostics {
    items: Vec<Diagnostic>,
}

impl Diagnostics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, diagnostic: Diagnostic) {
        self.items.push(diagnostic);
    }

    pub fn extend(&mut self, other: Diagnostics) {
        self.items.extend(other.items);
    }

    /// The diagnostic pushed last, to add a note to it.
    pub fn last_mut(&mut self) -> Option<&mut Diagnostic> {
        self.items.last_mut()
    }

    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Error)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Diagnostic> {
        self.items.iter()
    }

    /// Diagnostics sorted by position, then code (stable for equal keys).
    /// Sorts by position and drops exact repeats (the same code, message
    /// and span reported twice by different checks).
    pub fn sorted(mut self) -> Self {
        self.items
            .sort_by(|a, b| (a.span.start, a.code).cmp(&(b.span.start, b.code)));
        let mut seen: Vec<(Span, &'static str, String)> = Vec::new();
        self.items.retain(|d| {
            let key = (d.span, d.code, d.message.clone());
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
        self
    }

    /// Whether any diagnostic has the given code.
    pub fn contains_code(&self, code: &str) -> bool {
        self.items.iter().any(|d| d.code == code)
    }

    pub fn render(&self, source: &SourceFile) -> String {
        let mut out = String::new();
        for d in &self.items {
            out.push_str(&d.render(source));
            out.push('\n');
        }
        let errors = self
            .items
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count();
        if errors > 0 {
            let _ = writeln!(
                out,
                "{errors} error{} in {}",
                if errors == 1 { "" } else { "s" },
                source.name()
            );
        }
        out
    }
}

impl IntoIterator for Diagnostics {
    type Item = Diagnostic;
    type IntoIter = std::vec::IntoIter<Diagnostic>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.into_iter()
    }
}

impl std::fmt::Display for Diagnostics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for d in &self.items {
            writeln!(
                f,
                "{}:{}: {}[{}]: {}",
                d.span.line,
                d.span.column,
                match d.severity {
                    Severity::Error => "error",
                    Severity::Warning => "warning",
                },
                d.code,
                d.message
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for Diagnostics {}
