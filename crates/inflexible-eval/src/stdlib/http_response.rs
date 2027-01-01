//! `httpResponse`: the `HttpResponse` record that `net.send` returns when a server answered
//! (decision 0031, SPEC 13.2). Its constructor is `pub` and it has no functions.

use imbl::Vector;

use super::entry;
use crate::http::HttpResponse;
use crate::native::{NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "HttpResponse";
const CONSTRUCTOR: &str = "HttpResponse";
const FIELDS: &[&str] = &["status", "headers", "body"];

pub static MODULE: NativeModule = NativeModule {
    name: "httpResponse",
    functions: &[],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(CONSTRUCTOR, FIELDS)],
    }],
    tests_only: false,
};

/// `HttpResponse(status: ..., headers: ..., body: ...)`.
pub fn make(response: HttpResponse) -> Value {
    Value::data(
        TYPE,
        CONSTRUCTOR,
        FIELDS,
        vec![
            Value::int(response.status),
            header_list(&response.headers),
            Value::string(response.body),
        ],
    )
}

/// Headers as the program sees them: a `List(Entry(String, String))`, in order.
pub(crate) fn header_list(headers: &[(String, String)]) -> Value {
    Value::List(
        headers
            .iter()
            .map(|(name, value)| {
                entry::make(Value::string(name.as_str()), Value::string(value.as_str()))
            })
            .collect::<Vector<Value>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn make_builds_the_record() {
        let value = make(HttpResponse {
            status: 404,
            headers: vec![
                ("content-type".to_string(), "text/plain".to_string()),
                ("set-cookie".to_string(), "a=1".to_string()),
                ("set-cookie".to_string(), "b=2".to_string()),
            ],
            body: "not here".to_string(),
        });
        assert_eq!(
            value.show(),
            "HttpResponse(status: 404, headers: [Entry(key: \"content-type\", value: \"text/plain\"), Entry(key: \"set-cookie\", value: \"a=1\"), Entry(key: \"set-cookie\", value: \"b=2\")], body: \"not here\")"
        );
    }
}
