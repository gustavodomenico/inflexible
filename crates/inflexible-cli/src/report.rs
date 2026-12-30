//! Terminal rendering of diagnostics with `codespan-reporting`.

use std::io::IsTerminal;

use codespan_reporting::diagnostic::{Diagnostic as Report, Label};
use codespan_reporting::files::{self, SimpleFile};
use codespan_reporting::term::termcolor::{ColorChoice, StandardStream};
use codespan_reporting::term::{self, Config};
use inflexible_syntax::{Diagnostic, SourceFile, Span};

/// Writes diagnostics to stderr, with colors when stderr is a terminal.
pub struct Reporter {
    stream: StandardStream,
    config: Config,
}

impl Reporter {
    pub fn stderr() -> Self {
        let color = if std::io::stderr().is_terminal() {
            ColorChoice::Auto
        } else {
            ColorChoice::Never
        };
        Self {
            stream: StandardStream::stderr(color),
            config: Config::default(),
        }
    }

    pub fn emit(
        &self,
        source: &SourceFile,
        diagnostics: &[Diagnostic],
    ) -> Result<(), files::Error> {
        let file = SimpleFile::new(source.name(), source.text());
        let mut writer = self.stream.lock();
        for diagnostic in diagnostics {
            term::emit_to_write_style(&mut writer, &self.config, &file, &to_report(diagnostic))?;
        }
        Ok(())
    }

    /// Writes an error that is not a compile error (such as a fatal runtime error): a title,
    /// optionally pointing at a span of a file, followed by notes.
    pub fn emit_error(
        &self,
        title: &str,
        location: Option<(&SourceFile, Span)>,
        notes: Vec<String>,
    ) -> Result<(), files::Error> {
        let (name, text) = location.map_or(("", ""), |(source, _)| (source.name(), source.text()));
        let file = SimpleFile::new(name, text);
        let labels = location
            .map(|(_, span)| vec![Label::primary((), span.range())])
            .unwrap_or_default();
        let report = Report::error()
            .with_message(title)
            .with_labels(labels)
            .with_notes(notes);
        let mut writer = self.stream.lock();
        term::emit_to_write_style(&mut writer, &self.config, &file, &report)
    }
}

fn to_report(diagnostic: &Diagnostic) -> Report<()> {
    let primary = Label::primary((), diagnostic.primary.span.range())
        .with_message(&diagnostic.primary.message);
    let secondary = diagnostic
        .secondary
        .iter()
        .map(|label| Label::secondary((), label.span.range()).with_message(&label.message));
    Report::error()
        .with_message(&diagnostic.message)
        .with_labels(std::iter::once(primary).chain(secondary).collect())
        .with_notes(
            diagnostic
                .help
                .iter()
                .map(|help| format!("help: {help}"))
                .collect(),
        )
}
