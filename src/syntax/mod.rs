//! Tokenization and parsing: source text to an inspectable syntax tree.

// The lexer, parser and syntax tree live with the runtime, which parses
// code at run time for `exec` (0.14.0).
#[path = "../runtime/syntax/ast.rs"]
pub mod ast;
#[path = "../runtime/syntax/lexer.rs"]
pub mod lexer;
#[path = "../runtime/syntax/parser.rs"]
pub mod parser;
#[path = "../runtime/syntax/token.rs"]
pub mod token;

use crate::diagnostics::Diagnostics;
use crate::events::{CompilerEvent, Observer};
use crate::source::SourceFile;

pub use ast::Module;

/// Parses a source file into a syntax tree.
///
/// Reports `parsing_completed` and one `unsupported_construct` event per
/// construct outside the profile. Returns every lexical and syntax
/// diagnostic when any of them is an error.
pub fn parse<O: Observer>(source: &SourceFile, observer: &mut O) -> Result<Module, Diagnostics> {
    let (tokens, mut diagnostics) = lexer::tokenize(source);
    let output = parser::parse_tokens(source.name(), tokens);
    diagnostics.extend(output.diagnostics);
    for u in &output.unsupported {
        observer.on_event(CompilerEvent::UnsupportedConstruct {
            construct: u.construct.clone(),
            code: u.code.to_string(),
            location: u.span.into(),
            reason: u.reason.clone(),
        });
    }
    for d in diagnostics.iter().filter(|d| d.code.starts_with("E5")) {
        // Lexical profile rejections (floats, long literals, non-ASCII).
        if !output.unsupported.iter().any(|u| u.span == d.span) {
            let construct = match d.code {
                "E501" | "E503" => "floating-point numbers",
                "E502" => "long integers",
                "E504" => "non-ASCII strings",
                _ => "this construct",
            };
            observer.on_event(CompilerEvent::UnsupportedConstruct {
                construct: construct.to_string(),
                code: d.code.to_string(),
                location: d.span.into(),
                reason: d.message.clone(),
            });
        }
    }
    let diagnostics = diagnostics.sorted();
    if diagnostics.has_errors() {
        return Err(diagnostics);
    }
    observer.on_event(CompilerEvent::ParsingCompleted {
        file: source.name().to_string(),
        statements: output.module.body.len(),
        functions: output.module.functions().count(),
        lines: source.line_count(),
    });
    Ok(output.module)
}
