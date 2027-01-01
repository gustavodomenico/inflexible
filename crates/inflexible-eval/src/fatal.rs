//! Fatal runtime errors (SPEC 7.3) and their stack traces (decision 0030).

use std::collections::VecDeque;

use inflexible_syntax::Span;

use crate::ir::{ConstId, FunctionId, ModuleId, Program};

/// An error that aborts the program.
///
/// The language only has the ones SPEC 7.3 lists: division or remainder by zero, a float result
/// that is too large or undefined, an exponent too large to compute, date and time arithmetic
/// that leaves years 1 to 9999, a zone the database no longer has, an empty range for
/// `random.int`, an exit code outside 0 to 255, stack overflow, running out of memory and, when
/// the host sets one, the step limit. The interpreter keeps checking what the compiler already
/// rules out (a value of the wrong type, a `match` that misses a case) as a safety net; those
/// errors are marked `internal`, and a program that compiles cannot reach them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fatal {
    pub message: String,
    /// Whether the error is one the compiler is meant to prevent.
    pub internal: bool,
    /// Where it happened: module path (such as `user` or `geometry::shape`) and span. Native
    /// functions leave it empty; the interpreter fills it with the call site.
    pub location: Option<(String, Span)>,
    /// The calls that led to it, collected by the interpreter while it unwinds (empty for an
    /// error that did not come from running a program). [`Fatal::trace_lines`] shows it.
    pub trace: Trace,
}

impl Fatal {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            internal: false,
            location: None,
            trace: Trace::default(),
        }
    }

    /// An error the compiler is meant to prevent (a safety net of the interpreter).
    pub fn type_error(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            internal: true,
            location: None,
            trace: Trace::default(),
        }
    }

    /// Sets the location if it is not set yet.
    pub fn at(mut self, module: &str, span: Span) -> Self {
        if self.location.is_none() {
            self.location = Some((module.to_string(), span));
        }
        self
    }

    /// The stack trace, innermost first: where the error happened ("in `average`") and then
    /// each pending call ("called from `report`"), with direct recursion collapsed into one line
    /// and the middle of a very long trace left out. Empty when the error happened in the first
    /// function of the run (`main`, or a test), where the location says it all, or when the
    /// error did not come from running a program.
    ///
    /// Calls in tail position reused their caller's frame (SPEC 6), so they are not in the
    /// trace: a function reached through tail calls is reported as called from where the first
    /// of them was made.
    pub fn trace_lines(&self, program: &Program) -> Vec<TraceLine> {
        let Some(trace) = self.trace.0.as_deref() else {
            return Vec::new();
        };
        if trace.head.is_empty() {
            return Vec::new();
        }
        let mut lines = Vec::new();
        if let Some(code) = trace.innermost {
            lines.push(TraceLine {
                text: format!("in {}", code.describe(program)),
                location: self.location.clone(),
                repeated: 1,
            });
        }
        let caller = |frame: &Frame| TraceLine {
            text: format!("called from {}", frame.code.describe(program)),
            location: Some((program.module_path(frame.module).to_string(), frame.span)),
            repeated: frame.repeated,
        };
        lines.extend(trace.head.iter().map(caller));
        if trace.omitted > 0 {
            lines.push(TraceLine {
                text: format!(
                    "... {} more {} ...",
                    thousands(trace.omitted),
                    if trace.omitted == 1 { "call" } else { "calls" }
                ),
                location: None,
                repeated: 1,
            });
        }
        lines.extend(trace.tail.iter().map(caller));
        lines
    }
}

/// One line of a stack trace, ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceLine {
    /// What the line says before its location: "in `average`", "called from `report`",
    /// "called from a lambda in `main`", or "... 1,234 more calls ..." for the calls left out.
    pub text: String,
    /// Where: the module path and span of the error (for the first line) or of the call.
    pub location: Option<(String, Span)>,
    /// How many times the line repeats in a row (direct recursion); 1 when it does not.
    pub repeated: u64,
}

impl TraceLine {
    /// The line as text, with `at` its location as the host writes it (`main.ifx:7:10`):
    /// "called from `sum` at main.ifx:12:14, repeated 1,999,990 times".
    pub fn describe(&self, at: Option<&str>) -> String {
        let mut text = self.text.clone();
        if let Some(at) = at {
            text.push_str(" at ");
            text.push_str(at);
        }
        if self.repeated > 1 {
            text.push_str(&format!(", repeated {} times", thousands(self.repeated)));
        }
        text
    }
}

/// `n` with a comma between groups of three digits: `1,999,990`.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// How many distinct lines of callers a trace keeps from the innermost end...
const HEAD: usize = 20;
/// ...and from the outermost end (`main`); the calls in between are only counted.
const TAIL: usize = 10;

/// The calls pending when a fatal error happened, collected as the interpreter unwinds its
/// stack (decision 0030): nothing is recorded while the program runs normally. Boxed, so a
/// [`Fatal`] stays small.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trace(Option<Box<TraceData>>);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct TraceData {
    /// The function or constant running where the error happened.
    innermost: Option<Code>,
    /// The callers nearest to the error, innermost first, with repeats collapsed.
    head: Vec<Frame>,
    /// The callers nearest to the start of the run, once `head` is full.
    tail: VecDeque<Frame>,
    /// Calls dropped from the middle, between `head` and `tail`.
    omitted: u64,
}

/// A pending call: the function that made it, and where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frame {
    code: Code,
    module: ModuleId,
    span: Span,
    repeated: u64,
}

impl Trace {
    fn data(&mut self) -> &mut TraceData {
        self.0.get_or_insert_with(Box::default)
    }

    /// Whether the interpreter has started unwinding for this error: it knows where it
    /// happened.
    pub(crate) fn started(&self) -> bool {
        self.0.as_ref().is_some_and(|data| data.innermost.is_some())
    }

    /// Records the function or constant where the error happened, unless it is known already.
    pub(crate) fn start(&mut self, code: Code) {
        let data = self.data();
        if data.innermost.is_none() {
            data.innermost = Some(code);
        }
    }

    /// Adds the next caller outwards: `code`, running in `module`, made the call at `span`. The
    /// same call as the previous one (direct recursion) only counts a repeat, and once the
    /// trace is long only its two ends are kept, so a trace has a bounded size whatever the
    /// depth.
    pub(crate) fn push(&mut self, code: Code, module: ModuleId, span: Span) {
        if code == Code::HOST {
            return;
        }
        let data = self.data();
        let last = match data.tail.back_mut() {
            Some(frame) => Some(frame),
            None => data.head.last_mut(),
        };
        if let Some(last) = last
            && last.code == code
            && last.module == module
            && last.span == span
        {
            last.repeated += 1;
            return;
        }
        let frame = Frame {
            code,
            module,
            span,
            repeated: 1,
        };
        if data.head.len() < HEAD {
            data.head.push(frame);
            return;
        }
        data.tail.push_back(frame);
        if data.tail.len() > TAIL
            && let Some(dropped) = data.tail.pop_front()
        {
            data.omitted += dropped.repeated;
        }
    }
}

/// What a frame of the interpreter runs, packed in a `u32`: a function, a constant (being
/// evaluated the first time it is used) or, for the frame that started a run, the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Code(u32);

impl Code {
    /// The host, which calls `main` or a test: it is never shown in a trace.
    pub(crate) const HOST: Code = Code(u32::MAX);
    const CONSTANT: u32 = 1 << 31;

    pub(crate) fn function(id: FunctionId) -> Code {
        Code(id)
    }

    pub(crate) fn constant(id: ConstId) -> Code {
        Code(id | Self::CONSTANT)
    }

    /// How a trace names it: "`report`", "a lambda in `main`", "the constant `limit`".
    fn describe(self, program: &Program) -> String {
        if self == Code::HOST {
            return "the host".to_string();
        }
        if self.0 & Self::CONSTANT != 0 {
            let id = self.0 & !Self::CONSTANT;
            return match program.constants.get(id as usize) {
                Some(constant) => format!("the constant `{}`", constant.name),
                None => "a constant".to_string(),
            };
        }
        match program.functions.get(self.0 as usize) {
            Some(function) => match function.name.split_once("::<lambda>") {
                Some((enclosing, _)) => format!("a lambda in `{enclosing}`"),
                None => format!("`{}`", function.name),
            },
            None => "a function".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(start: u32) -> Span {
        Span {
            start,
            end: start + 1,
        }
    }

    #[test]
    fn thousands_are_separated_by_commas() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(thousands(1_999_990), "1,999,990");
    }

    #[test]
    fn repeats_of_the_same_call_collapse() {
        let mut trace = Trace::default();
        trace.start(Code::function(1));
        for _ in 0..1_000 {
            trace.push(Code::function(1), 0, span(10));
        }
        trace.push(Code::function(0), 0, span(3));
        let data = trace.0.as_deref().expect("started");
        assert_eq!(data.head.len(), 2);
        assert_eq!(data.head[0].repeated, 1_000);
        assert_eq!(data.head[1].repeated, 1);
        assert_eq!(data.omitted, 0);
    }

    #[test]
    fn a_long_trace_keeps_its_two_ends() {
        let mut trace = Trace::default();
        trace.start(Code::function(0));
        // Two functions calling each other never repeat the previous line.
        for index in 0..10_000u32 {
            trace.push(Code::function(index % 2), 0, span(index % 2));
        }
        let data = trace.0.as_deref().expect("started");
        assert_eq!(data.head.len(), HEAD);
        assert_eq!(data.tail.len(), TAIL);
        assert_eq!(data.omitted, 10_000 - (HEAD + TAIL) as u64);
    }

    #[test]
    fn the_host_is_never_a_caller() {
        let mut trace = Trace::default();
        trace.push(Code::HOST, 0, span(0));
        assert!(!trace.started());
        assert!(trace.0.as_deref().is_none_or(|data| data.head.is_empty()));
    }

    #[test]
    fn lines_say_how_often_they_repeat() {
        let line = TraceLine {
            text: "called from `sum`".to_string(),
            location: None,
            repeated: 1_999_990,
        };
        assert_eq!(
            line.describe(Some("main.ifx:12:14")),
            "called from `sum` at main.ifx:12:14, repeated 1,999,990 times"
        );
        let once = TraceLine {
            repeated: 1,
            ..line
        };
        assert_eq!(once.describe(None), "called from `sum`");
    }
}
