//! Compiler events: structured records of the decisions each stage makes.
//!
//! Stages report to an [`Observer`]. Observers are passed by generic
//! parameter (static dispatch); [`NoopObserver`] costs nothing,
//! [`CollectingObserver`] keeps events in memory and [`JsonLinesObserver`]
//! writes one JSON object per line (the machine-readable format, described
//! by `schemas/event.jtd.json`).
//!
//! Events are not stored persistently and there is no runtime tracing in
//! 0.1.0.

use std::io::Write;

use serde::Serialize;

use crate::source::Span;

/// A source location as it appears in events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Location {
    pub line: u32,
    pub column: u32,
}

impl From<Span> for Location {
    fn from(span: Span) -> Self {
        Location {
            line: span.line,
            column: span.column,
        }
    }
}

/// One compiler decision or milestone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum CompilerEvent {
    ParsingCompleted {
        file: String,
        statements: usize,
        functions: usize,
        lines: u32,
    },
    UnsupportedConstruct {
        construct: String,
        code: String,
        location: Location,
        reason: String,
    },
    TypeResolved {
        /// `variable`, `global`, `parameter` or `return`.
        subject: String,
        /// Function name, or `<module>`.
        scope: String,
        name: String,
        ty: String,
        location: Location,
        reason: String,
    },
    FunctionAnalysisCompleted {
        name: String,
        params: Vec<String>,
        returns: String,
        locals: usize,
        location: Location,
    },
    BindingResolved {
        name: String,
        rust_path: String,
        signature: String,
        location: Location,
    },
    RepresentationSelected {
        /// What the decision is about, such as `int`, `str` or `global counter`.
        subject: String,
        representation: String,
        reason: String,
        location: Option<Location>,
    },
    GenerationCompleted {
        package: String,
        files: Vec<String>,
        rust_lines: usize,
        mapped_statements: usize,
    },
}

impl CompilerEvent {
    /// The event's tag, as written in JSON.
    pub fn kind(&self) -> &'static str {
        match self {
            CompilerEvent::ParsingCompleted { .. } => "parsing_completed",
            CompilerEvent::UnsupportedConstruct { .. } => "unsupported_construct",
            CompilerEvent::TypeResolved { .. } => "type_resolved",
            CompilerEvent::FunctionAnalysisCompleted { .. } => "function_analysis_completed",
            CompilerEvent::BindingResolved { .. } => "binding_resolved",
            CompilerEvent::RepresentationSelected { .. } => "representation_selected",
            CompilerEvent::GenerationCompleted { .. } => "generation_completed",
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("events always serialize")
    }
}

/// Receives compiler events.
pub trait Observer {
    fn on_event(&mut self, event: CompilerEvent);
}

impl<O: Observer + ?Sized> Observer for &mut O {
    fn on_event(&mut self, event: CompilerEvent) {
        (**self).on_event(event);
    }
}

/// Ignores every event.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopObserver;

impl Observer for NoopObserver {
    fn on_event(&mut self, _event: CompilerEvent) {}
}

/// Keeps events in memory, in order.
#[derive(Clone, Debug, Default)]
pub struct CollectingObserver {
    pub events: Vec<CompilerEvent>,
}

impl CollectingObserver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn of_kind<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a CompilerEvent> {
        self.events.iter().filter(move |e| e.kind() == kind)
    }
}

impl Observer for CollectingObserver {
    fn on_event(&mut self, event: CompilerEvent) {
        self.events.push(event);
    }
}

/// Writes each event as one line of JSON. Write errors are remembered and
/// reported by [`JsonLinesObserver::finish`].
pub struct JsonLinesObserver<W: Write> {
    writer: W,
    error: Option<std::io::Error>,
}

impl<W: Write> JsonLinesObserver<W> {
    pub fn new(writer: W) -> Self {
        JsonLinesObserver {
            writer,
            error: None,
        }
    }

    /// Flushes and returns the first write error, if any.
    pub fn finish(mut self) -> std::io::Result<W> {
        if let Some(e) = self.error.take() {
            return Err(e);
        }
        self.writer.flush()?;
        Ok(self.writer)
    }
}

impl<W: Write> Observer for JsonLinesObserver<W> {
    fn on_event(&mut self, event: CompilerEvent) {
        if self.error.is_some() {
            return;
        }
        if let Err(e) = writeln!(self.writer, "{}", event.to_json()) {
            self.error = Some(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_lines_are_tagged() {
        let mut obs = JsonLinesObserver::new(Vec::new());
        obs.on_event(CompilerEvent::ParsingCompleted {
            file: "a.py".into(),
            statements: 2,
            functions: 0,
            lines: 2,
        });
        let bytes = obs.finish().unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(
            text,
            "{\"event\":\"parsing_completed\",\"file\":\"a.py\",\"statements\":2,\"functions\":0,\"lines\":2}\n"
        );
    }
}
