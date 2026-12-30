//! `option`: functions over `Option(T)` (SPEC 13.2).

use super::{method, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "option",
    functions: &[
        method("option", "isSome", 1, is_some),
        method("option", "map", 2, map),
        method("option", "withDefault", 2, with_default),
        method("option", "toResult", 2, to_result),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn is_some(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [o] = take(args)?;
    Ok(Value::bool(o.as_option()?.is_some()))
}

fn map(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [o, f] = take(args)?;
    match o.as_option()? {
        Some(value) => Ok(Value::some(ctx.call(&f, vec![value.clone()])?)),
        None => Ok(o),
    }
}

fn with_default(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [o, default] = take(args)?;
    Ok(o.as_option()?.cloned().unwrap_or(default))
}

fn to_result(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [o, error] = take(args)?;
    Ok(match o.as_option()? {
        Some(value) => Value::ok(value.clone()),
        None => Value::err(error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{DOUBLE, call, int, native, string};

    #[test]
    fn is_some() {
        assert_eq!(
            call(&MODULE, "isSome", vec![Value::some(int(1))]),
            Ok(Value::bool(true))
        );
        assert_eq!(
            call(&MODULE, "isSome", vec![Value::none()]),
            Ok(Value::bool(false))
        );
        assert!(call(&MODULE, "isSome", vec![int(1)]).is_err());
    }

    #[test]
    fn map_applies_to_some_only() {
        assert_eq!(
            call(&MODULE, "map", vec![Value::some(int(2)), native(&DOUBLE)]),
            Ok(Value::some(int(4)))
        );
        assert_eq!(
            call(&MODULE, "map", vec![Value::none(), native(&DOUBLE)]),
            Ok(Value::none())
        );
    }

    #[test]
    fn with_default_and_to_result() {
        assert_eq!(
            call(&MODULE, "withDefault", vec![Value::some(int(2)), int(0)]),
            Ok(int(2))
        );
        assert_eq!(
            call(&MODULE, "withDefault", vec![Value::none(), int(0)]),
            Ok(int(0))
        );
        assert_eq!(
            call(
                &MODULE,
                "toResult",
                vec![Value::some(int(2)), string("missing")]
            ),
            Ok(Value::ok(int(2)))
        );
        assert_eq!(
            call(&MODULE, "toResult", vec![Value::none(), string("missing")]),
            Ok(Value::err(string("missing")))
        );
    }
}
