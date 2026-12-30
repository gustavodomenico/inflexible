//! Fatal runtime errors (SPEC 7.3).

use inflexible_syntax::Span;

/// An error that aborts the program.
///
/// The language only has four: division or remainder by zero, date and time arithmetic that
/// leaves years 1 to 9999, stack overflow and running out of memory. Until the type checker exists (M5), mistakes that it will catch at compile time (a
/// value of the wrong type, a non-exhaustive `match`...) also surface here, marked as
/// `internal`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fatal {
    pub message: String,
    /// Whether the error is one the type checker will report at compile time.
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

    /// An error the type checker will prevent once it exists.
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
