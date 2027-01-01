//! `httpMethod`: the `HttpMethod` type of an `HttpRequest` (decision 0031, SPEC 13.2). Its
//! constructors are `pub` and it has no functions.

use crate::fatal::Fatal;
use crate::http::Method;
use crate::native::{NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "HttpMethod";

pub static MODULE: NativeModule = NativeModule {
    name: "httpMethod",
    functions: &[],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[
            ("Get", &[]),
            ("Post", &[]),
            ("Put", &[]),
            ("Patch", &[]),
            ("Delete", &[]),
            ("Head", &[]),
        ],
    }],
    tests_only: false,
};

/// The method that `value`, an `HttpMethod`, stands for.
pub(crate) fn read(value: &Value) -> Result<Method, Fatal> {
    let data = value.as_data()?;
    if &*data.type_name == TYPE
        && let Some(method) = Method::from_constructor(&data.constructor)
    {
        return Ok(method);
    }
    Err(Fatal::type_error(format!(
        "expected HttpMethod, found {}",
        value.type_name()
    )))
}

/// The `HttpMethod` value of `method`.
#[cfg(test)]
pub(crate) fn make(method: Method) -> Value {
    Value::data(TYPE, method.constructor(), &[], Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructors_match_the_methods_in_order() {
        let [method_type] = MODULE.types else {
            panic!("one type")
        };
        for (method, (constructor, fields)) in Method::ALL.into_iter().zip(method_type.constructors)
        {
            assert_eq!(method.constructor(), *constructor);
            assert!(fields.is_empty());
            assert_eq!(read(&make(method)), Ok(method));
        }
        assert_eq!(Method::ALL.len(), method_type.constructors.len());
    }

    #[test]
    fn other_values_are_refused() {
        assert!(read(&Value::unit()).is_err());
        assert!(read(&Value::int(1)).is_err());
    }
}
