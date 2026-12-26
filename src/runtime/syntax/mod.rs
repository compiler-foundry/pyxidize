//! The compiler's lexer and parser, shared with the runtime (0.14.0), which
//! reads the code that `exec`, `execfile` and `compile` run.

pub mod ast;
pub mod lexer;
pub mod parser;
pub mod token;

use crate::source::SourceFile;

/// Parses program text, or gives the first error's code and line.
pub fn parse_text(name: &str, text: &str) -> Result<ast::Module, (String, u32)> {
    let source = SourceFile::new(name, text);
    let (tokens, mut diagnostics) = lexer::tokenize(&source);
    let output = parser::parse_tokens(source.name(), tokens);
    diagnostics.extend(output.diagnostics);
    let diagnostics = diagnostics.sorted();
    if let Some(d) = diagnostics.iter().find(|d| d.severity == crate::diagnostics::Severity::Error) {
        return Err((d.code.to_string(), d.span.line));
    }
    Ok(output.module)
}
