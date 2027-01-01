//! `env`: the methods of `Env`, command line arguments and environment variables, through the
//! [`Host`](crate::host::Host) (decision 0027, SPEC 13.2).

use super::capability::expect;
use super::{method, take};
use crate::fake::fake_id;
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "env",
    functions: &[
        method("env", "args", 1, args),
        method("env", "variable", 2, variable),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn args(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [env] = take(args)?;
    expect(&env, "Env")?;
    let arguments = match fake_id(&env) {
        Some(id) => ctx.fakes().env_of(id)?.args().to_vec(),
        None => ctx.host().args(),
    };
    Ok(Value::List(
        arguments.into_iter().map(Value::string).collect(),
    ))
}

fn variable(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [env, name] = take(args)?;
    expect(&env, "Env")?;
    let name = name.as_str()?;
    let value = match fake_id(&env) {
        Some(id) => ctx.fakes().env_of(id)?.variable(name).cloned(),
        None => ctx.host().variable(name),
    };
    Ok(Value::option(value.map(Value::string)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::capability::capability;
    use crate::stdlib::testing::{TestContext, call_in, string, strings};

    #[test]
    fn args_and_variables_come_from_the_host() {
        let mut ctx = TestContext::default();
        ctx.host.args = vec!["one".to_string(), "two".to_string()];
        ctx.host
            .variables
            .insert("HOME".to_string(), "/home/ana".to_string());
        assert_eq!(
            call_in(&mut ctx, &MODULE, "args", vec![capability("Env")]),
            Ok(strings(&["one", "two"]))
        );
        assert_eq!(
            call_in(
                &mut ctx,
                &MODULE,
                "variable",
                vec![capability("Env"), string("HOME")]
            ),
            Ok(Value::some(string("/home/ana")))
        );
        assert_eq!(
            call_in(
                &mut ctx,
                &MODULE,
                "variable",
                vec![capability("Env"), string("NOPE")]
            ),
            Ok(Value::none())
        );
    }
}
