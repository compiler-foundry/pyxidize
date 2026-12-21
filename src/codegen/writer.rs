//! A small indenting line writer for generated Rust.

pub(super) struct Writer {
    lines: Vec<String>,
    indent: usize,
}

impl Writer {
    pub(super) fn new() -> Self {
        Writer {
            lines: Vec::new(),
            indent: 0,
        }
    }

    /// The 1-based number of the next line to be written.
    pub(super) fn next_line(&self) -> usize {
        self.lines.len() + 1
    }

    pub(super) fn line(&mut self, text: &str) {
        self.lines
            .push(format!("{}{}", "    ".repeat(self.indent), text));
    }

    pub(super) fn blank(&mut self) {
        self.lines.push(String::new());
    }

    /// Writes a line ending a block opener and indents.
    pub(super) fn open(&mut self, text: &str) {
        self.line(text);
        self.indent += 1;
    }

    /// Dedents and writes a closing line.
    pub(super) fn close(&mut self, text: &str) {
        self.indent = self.indent.saturating_sub(1);
        self.line(text);
    }

    /// Dedents, writes a line such as `} else {`, and indents again.
    pub(super) fn reopen(&mut self, text: &str) {
        self.indent = self.indent.saturating_sub(1);
        self.line(text);
        self.indent += 1;
    }

    pub(super) fn finish(self) -> String {
        let mut s = self.lines.join("\n");
        s.push('\n');
        s
    }
}
