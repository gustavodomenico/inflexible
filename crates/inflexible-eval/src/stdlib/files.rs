//! `files`: the methods of `Files`, reading and writing text files, through the
//! [`Host`](crate::host::Host) (decision 0027, SPEC 13.2).

use super::capability::expect;
use super::{method, take};
use crate::fake::fake_id;
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "files",
    functions: &[
        method("files", "read", 2, read),
        method("files", "write", 3, write),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// The content of the file, or `Err` with the host's message.
fn read(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [files, path] = take(args)?;
    expect(&files, "Files")?;
    let path = path.as_str()?;
    let content = match fake_id(&files) {
        Some(id) => ctx
            .fakes()
            .files_of(id)?
            .get(path)
            .cloned()
            .ok_or_else(|| format!("cannot read {path}: file not found")),
        None => ctx.host().read_file(path),
    };
    Ok(match content {
        Ok(content) => Value::ok(Value::string(content)),
        Err(message) => Value::err(Value::string(message)),
    })
}

/// Writes (replaces) the file; `Err` with the host's message on failure.
fn write(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [files, path, content] = take(args)?;
    expect(&files, "Files")?;
    let (path, content) = (path.as_str()?, content.as_str()?);
    let written = match fake_id(&files) {
        Some(id) => {
            ctx.fakes()
                .files_of(id)?
                .insert(path.to_string(), content.to_string());
            Ok(())
        }
        None => ctx.host().write_file(path, content),
    };
    Ok(match written {
        Ok(()) => Value::ok(Value::unit()),
        Err(message) => Value::err(Value::string(message)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::capability::capability;
    use crate::stdlib::testing::{TestContext, call_in, string};

    #[test]
    fn write_then_read() {
        let mut ctx = TestContext::default();
        let files = || capability("Files");
        let written = call_in(
            &mut ctx,
            &MODULE,
            "write",
            vec![files(), string("a.txt"), string("hi")],
        );
        assert_eq!(written, Ok(Value::ok(Value::unit())));
        let read = call_in(&mut ctx, &MODULE, "read", vec![files(), string("a.txt")]);
        assert_eq!(read, Ok(Value::ok(string("hi"))));
    }

    #[test]
    fn read_reports_the_host_error() {
        let mut ctx = TestContext::default();
        let read = call_in(
            &mut ctx,
            &MODULE,
            "read",
            vec![capability("Files"), string("missing.txt")],
        );
        assert_eq!(
            read,
            Ok(Value::err(string(
                "cannot read missing.txt: file not found"
            )))
        );
    }
}
