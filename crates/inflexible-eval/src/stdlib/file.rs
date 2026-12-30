//! `file`: reading and writing text files, through the [`Host`](crate::host::Host)
//! (SPEC 13.2).

use super::{native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "file",
    functions: &[
        native("file", "read", 1, read),
        native("file", "write", 2, write),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// The content of the file, or `Err` with the host's message.
fn read(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [path] = take(args)?;
    Ok(match ctx.host().read_file(path.as_str()?) {
        Ok(content) => Value::ok(Value::string(content)),
        Err(message) => Value::err(Value::string(message)),
    })
}

/// Writes (replaces) the file; `Err` with the host's message on failure.
fn write(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [path, content] = take(args)?;
    Ok(
        match ctx.host().write_file(path.as_str()?, content.as_str()?) {
            Ok(()) => Value::ok(Value::unit()),
            Err(message) => Value::err(Value::string(message)),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{TestContext, call_in, string};

    #[test]
    fn write_then_read() {
        let mut ctx = TestContext::default();
        let written = call_in(
            &mut ctx,
            &MODULE,
            "write",
            vec![string("a.txt"), string("hi")],
        );
        assert_eq!(written, Ok(Value::ok(Value::unit())));
        let read = call_in(&mut ctx, &MODULE, "read", vec![string("a.txt")]);
        assert_eq!(read, Ok(Value::ok(string("hi"))));
    }

    #[test]
    fn read_reports_the_host_error() {
        let mut ctx = TestContext::default();
        let read = call_in(&mut ctx, &MODULE, "read", vec![string("missing.txt")]);
        assert_eq!(
            read,
            Ok(Value::err(string(
                "cannot read missing.txt: file not found"
            )))
        );
    }
}
