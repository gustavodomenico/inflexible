//! `env`: command line arguments and environment variables, through the
//! [`Host`](crate::host::Host) (SPEC 13.2).

use super::{native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "env",
    functions: &[
        native("env", "args", 0, args),
        native("env", "variable", 1, variable),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn args(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [] = take(args)?;
    let arguments = ctx.host().args();
    Ok(Value::List(
        arguments.into_iter().map(Value::string).collect(),
    ))
}

fn variable(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [name] = take(args)?;
    let value = ctx.host().variable(name.as_str()?);
    Ok(Value::option(value.map(Value::string)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{TestContext, call_in, string, strings};

    #[test]
    fn args_and_variables_come_from_the_host() {
        let mut ctx = TestContext::default();
        ctx.host.args = vec!["one".to_string(), "two".to_string()];
        ctx.host
            .variables
            .insert("HOME".to_string(), "/home/ana".to_string());
        assert_eq!(
            call_in(&mut ctx, &MODULE, "args", vec![]),
            Ok(strings(&["one", "two"]))
        );
        assert_eq!(
            call_in(&mut ctx, &MODULE, "variable", vec![string("HOME")]),
            Ok(Value::some(string("/home/ana")))
        );
        assert_eq!(
            call_in(&mut ctx, &MODULE, "variable", vec![string("NOPE")]),
            Ok(Value::none())
        );
    }
}
