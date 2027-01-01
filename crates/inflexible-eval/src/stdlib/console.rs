//! `console`: the methods of `Console`, standard output, standard error and input, through the
//! [`Host`](crate::host::Host) (decisions 0027 and 0030, SPEC 13.2).

use super::capability::expect;
use super::{method, take};
use crate::fake::fake_id;
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "console",
    functions: &[
        method("console", "print", 2, print),
        method("console", "printError", 2, print_error),
        method("console", "readLine", 1, read_line),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// Writes `text` followed by a newline.
fn print(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [console, text] = take(args)?;
    expect(&console, "Console")?;
    match fake_id(&console) {
        Some(id) => ctx.fakes().console_of(id)?.print(text.as_str()?),
        None => ctx.host().print(text.as_str()?),
    }
    Ok(Value::unit())
}

/// Writes `text` followed by a newline to standard error.
fn print_error(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [console, text] = take(args)?;
    expect(&console, "Console")?;
    match fake_id(&console) {
        Some(id) => ctx.fakes().console_of(id)?.print_error(text.as_str()?),
        None => ctx.host().print_error(text.as_str()?),
    }
    Ok(Value::unit())
}

/// The next line of input without its line break, or `None` at end of input.
fn read_line(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [console] = take(args)?;
    expect(&console, "Console")?;
    let line = match fake_id(&console) {
        Some(id) => ctx.fakes().console_of(id)?.read_line(),
        None => ctx.host().read_line(),
    };
    Ok(Value::option(line.map(Value::string)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::capability::capability;
    use crate::stdlib::testing::{TestContext, call_in, int, string};

    #[test]
    fn print_writes_lines() {
        let mut ctx = TestContext::default();
        let console = || capability("Console");
        assert_eq!(
            call_in(&mut ctx, &MODULE, "print", vec![console(), string("hi")]),
            Ok(Value::unit())
        );
        assert_eq!(
            call_in(&mut ctx, &MODULE, "print", vec![console(), string("")]),
            Ok(Value::unit())
        );
        assert_eq!(ctx.host.output, "hi\n\n");
        assert!(call_in(&mut ctx, &MODULE, "print", vec![console(), int(1)]).is_err());
    }

    #[test]
    fn print_error_writes_to_standard_error_only() {
        let mut ctx = TestContext::default();
        let console = || capability("Console");
        assert_eq!(
            call_in(
                &mut ctx,
                &MODULE,
                "printError",
                vec![console(), string("oops")]
            ),
            Ok(Value::unit())
        );
        call_in(&mut ctx, &MODULE, "print", vec![console(), string("fine")]).expect("prints");
        assert_eq!(ctx.host.errors, "oops\n");
        assert_eq!(ctx.host.output, "fine\n");
        assert!(call_in(&mut ctx, &MODULE, "printError", vec![console(), int(1)]).is_err());
    }

    #[test]
    fn read_line_returns_none_at_end() {
        let mut ctx = TestContext::default();
        ctx.host.input = vec!["first".to_string(), "second".to_string()];
        let mut read = || call_in(&mut ctx, &MODULE, "readLine", vec![capability("Console")]);
        assert_eq!(read(), Ok(Value::some(string("first"))));
        assert_eq!(read(), Ok(Value::some(string("second"))));
        assert_eq!(read(), Ok(Value::none()));
    }
}
