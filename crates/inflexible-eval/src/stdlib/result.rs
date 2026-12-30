//! `result`: functions over `Result(T, E)` (SPEC 13.2).

use super::{method, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "result",
    functions: &[
        method("result", "isOk", 1, is_ok),
        method("result", "map", 2, map),
        method("result", "mapError", 2, map_error),
        method("result", "withDefault", 2, with_default),
        method("result", "toOption", 1, to_option),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn is_ok(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [r] = take(args)?;
    Ok(Value::bool(r.as_result()?.is_ok()))
}

fn map(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [r, f] = take(args)?;
    match r.as_result()? {
        Ok(value) => Ok(Value::ok(ctx.call(&f, vec![value.clone()])?)),
        Err(_) => Ok(r),
    }
}

fn map_error(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [r, f] = take(args)?;
    match r.as_result()? {
        Ok(_) => Ok(r),
        Err(error) => Ok(Value::err(ctx.call(&f, vec![error.clone()])?)),
    }
}

fn with_default(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [r, default] = take(args)?;
    Ok(r.as_result()?.ok().cloned().unwrap_or(default))
}

fn to_option(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [r] = take(args)?;
    Ok(Value::option(r.as_result()?.ok().cloned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::string;
    use crate::stdlib::testing::{DOUBLE, call, int, native, string};

    fn err(text: &str) -> Value {
        Value::err(string(text))
    }

    #[test]
    fn is_ok() {
        assert_eq!(
            call(&MODULE, "isOk", vec![Value::ok(int(1))]),
            Ok(Value::bool(true))
        );
        assert_eq!(
            call(&MODULE, "isOk", vec![err("no")]),
            Ok(Value::bool(false))
        );
        assert!(call(&MODULE, "isOk", vec![Value::none()]).is_err());
    }

    #[test]
    fn map_and_map_error() {
        assert_eq!(
            call(&MODULE, "map", vec![Value::ok(int(2)), native(&DOUBLE)]),
            Ok(Value::ok(int(4)))
        );
        assert_eq!(
            call(&MODULE, "map", vec![err("no"), native(&DOUBLE)]),
            Ok(err("no"))
        );
        let uppercase = native(string::MODULE.function("uppercase").expect("uppercase"));
        assert_eq!(
            call(&MODULE, "mapError", vec![err("no"), uppercase.clone()]),
            Ok(err("NO"))
        );
        assert_eq!(
            call(&MODULE, "mapError", vec![Value::ok(int(1)), uppercase]),
            Ok(Value::ok(int(1)))
        );
    }

    #[test]
    fn with_default_and_to_option() {
        assert_eq!(
            call(&MODULE, "withDefault", vec![Value::ok(int(2)), int(0)]),
            Ok(int(2))
        );
        assert_eq!(
            call(&MODULE, "withDefault", vec![err("no"), int(0)]),
            Ok(int(0))
        );
        assert_eq!(
            call(&MODULE, "toOption", vec![Value::ok(int(2))]),
            Ok(Value::some(int(2)))
        );
        assert_eq!(
            call(&MODULE, "toOption", vec![err("no")]),
            Ok(Value::none())
        );
    }
}
