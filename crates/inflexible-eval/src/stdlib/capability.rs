//! The values of the capabilities `Console`, `Files`, `Env`, `Clock`, `Random`, `Process` and
//! `Net` (decisions 0027, 0029, 0030 and 0031, SPEC 4.10).
//!
//! A capability is a value of a type with no constructor in the language: the host makes it,
//! and having it is the permission to use it. Here the values carry no data (the
//! [`Host`](crate::host::Host) behind them belongs to the interpreter), so they are made by
//! [`capability`] when `main` or a test is called with the capabilities it asks for.

use crate::fatal::Fatal;
use crate::value::Value;

/// The capability of type `type_name` (`Console`, `Files`, `Env`, `Clock`, `Random`, `Process`
/// or `Net`).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capability_is_checked_by_its_type() {
        assert_eq!(expect(&capability("Console"), "Console"), Ok(()));
        assert!(expect(&capability("Clock"), "Console").is_err());
        assert!(expect(&Value::unit(), "Console").is_err());
    }
}
