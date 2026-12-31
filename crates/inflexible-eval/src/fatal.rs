//! Fatal runtime errors (SPEC 7.3).

use inflexible_syntax::Span;

/// An error that aborts the program.
///
/// The language only has four: division or remainder by zero, date and time arithmetic that
/// leaves years 1 to 9999, stack overflow and running out of memory. The interpreter keeps
/// checking what the compiler already rules out (a value of the wrong type...) as a safety net;
/// those errors are marked `internal`. Until exhaustiveness is checked (M5c), a `match` that
/// misses a case is the one such error a program can reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fatal {
    pub message: String,
    /// Whether the error is one the compiler is meant to prevent.
    pub internal: bool,
    /// Where it happened: module path (such as `user` or `geometry::shape`) and span. Native
    /// functions leave it empty; the interpreter fills it with the call site.
    pub location: Option<(String, Span)>,
}

impl Fatal {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            internal: false,
            location: None,
        }
    }

    /// An error the compiler is meant to prevent (a safety net of the interpreter).
    pub fn type_error(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            internal: true,
            location: None,
        }
    }

    /// Sets the location if it is not set yet.
    pub fn at(mut self, module: &str, span: Span) -> Self {
        if self.location.is_none() {
            self.location = Some((module.to_string(), span));
        }
        self
    }
}
