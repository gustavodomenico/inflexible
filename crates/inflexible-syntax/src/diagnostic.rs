//! Compile errors.
//!
//! Inflexible has no warnings (SPEC section 1), so every diagnostic is an error and there is no
//! severity field. Diagnostics are plain data: the CLI renders them with `codespan-reporting`
//! and the playground will turn them into editor markers.

use crate::span::Span;

/// A span with an optional message attached to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub span: Span,
    pub message: String,
}

/// A compile error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// One-line description of the problem.
    pub message: String,
    /// Where the problem is.
    pub primary: Label,
    /// Related places, such as where an unclosed delimiter was opened.
    pub secondary: Vec<Label>,
    /// How to fix it, when the fix is known.
    pub help: Option<String>,
}

impl Diagnostic {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            primary: Label {
                span,
                message: String::new(),
            },
            secondary: Vec::new(),
            help: None,
        }
    }

    /// Sets the message shown next to the primary span.
    pub fn with_label(mut self, message: impl Into<String>) -> Self {
        self.primary.message = message.into();
        self
    }

    pub fn with_secondary(mut self, span: Span, message: impl Into<String>) -> Self {
        self.secondary.push(Label {
            span,
            message: message.into(),
        });
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}
