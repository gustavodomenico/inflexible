//! `io`: standard output and input, through the [`Host`](crate::host::Host) (SPEC 13.2).

use super::{native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "io",
    functions: &[
        native("io", "print", 1, print),
        native("io", "readLine", 0, read_line),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// Writes `text` followed by a newline.
fn print(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [text] = take(args)?;
    ctx.host().print(text.as_str()?);
    Ok(Value::unit())
}

/// The next line of input without its line break, or `None` at end of input.
fn read_line(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [] = take(args)?;
    Ok(Value::option(ctx.host().read_line().map(Value::string)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{TestContext, call_in, int, string};

    #[test]
    fn print_writes_lines() {
        let mut ctx = TestContext::default();
        assert_eq!(
            call_in(&mut ctx, &MODULE, "print", vec![string("hi")]),
            Ok(Value::unit())
        );
        assert_eq!(
            call_in(&mut ctx, &MODULE, "print", vec![string("")]),
            Ok(Value::unit())
        );
        assert_eq!(ctx.host.output, "hi\n\n");
        assert!(call_in(&mut ctx, &MODULE, "print", vec![int(1)]).is_err());
    }

    #[test]
    fn read_line_returns_none_at_end() {
        let mut ctx = TestContext::default();
        ctx.host.input = vec!["first".to_string(), "second".to_string()];
        let mut read = || call_in(&mut ctx, &MODULE, "readLine", vec![]);
        assert_eq!(read(), Ok(Value::some(string("first"))));
        assert_eq!(read(), Ok(Value::some(string("second"))));
        assert_eq!(read(), Ok(Value::none()));
    }
}
