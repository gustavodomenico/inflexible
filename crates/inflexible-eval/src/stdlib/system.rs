//! `system`: the methods of `System`, the capability `main` receives (decision 0027, SPEC 13.2).
//!
//! A capability is a value of a type with no constructor in the language: the host makes it,
//! and having it is the permission to use it. Here the values carry no data (the
//! [`Host`](crate::host::Host) behind them belongs to the interpreter), so they are made once,
//! by [`capability`], when `main` is called or by `test::system()`.

use super::{method, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "system",
    functions: &[
        method("system", "console", 1, console),
        method("system", "files", 1, files),
        method("system", "env", 1, env),
        method("system", "clock", 1, clock),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// The capability of type `type_name` (`System`, `Console`, `Files`, `Env` or `Clock`).
pub(crate) fn capability(type_name: &str) -> Value {
    Value::data(type_name, type_name, &[], Vec::new())
}

/// Checks that `value` is the capability `type_name`: the checker guarantees it, so the error is
/// only a safety net.
pub(crate) fn expect(value: &Value, type_name: &str) -> Result<(), Fatal> {
    match value {
        Value::Data(data) if &*data.type_name == type_name => Ok(()),
        other => Err(Fatal::type_error(format!(
            "expected {type_name}, found {}",
            other.type_name()
        ))),
    }
}

fn narrow(args: Vec<Value>, wanted: &str) -> Result<Value, Fatal> {
    let [system] = take(args)?;
    expect(&system, "System")?;
    Ok(capability(wanted))
}

fn console(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    narrow(args, "Console")
}

fn files(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    narrow(args, "Files")
}

fn env(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    narrow(args, "Env")
}

fn clock(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    narrow(args, "Clock")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::call;

    #[test]
    fn a_system_hands_over_narrower_capabilities() {
        let system = capability("System");
        for (method, wanted) in [
            ("console", "Console"),
            ("files", "Files"),
            ("env", "Env"),
            ("clock", "Clock"),
        ] {
            assert_eq!(
                call(&MODULE, method, vec![system.clone()]),
                Ok(capability(wanted)),
                "{method}"
            );
        }
        assert!(call(&MODULE, "console", vec![capability("Console")]).is_err());
    }
}
