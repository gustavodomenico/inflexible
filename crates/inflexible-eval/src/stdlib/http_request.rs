//! `httpRequest`: the `HttpRequest` record that `net.send` sends (decision 0031, SPEC 13.2).
//! Its constructor is `pub` and it has no functions.

use super::{entry, fields, http_method};
use crate::fatal::Fatal;
use crate::http::HttpRequest;
use crate::native::{NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "HttpRequest";
const CONSTRUCTOR: &str = "HttpRequest";
const FIELDS: &[&str] = &["method", "url", "headers", "body"];

pub static MODULE: NativeModule = NativeModule {
    name: "httpRequest",
    functions: &[],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(CONSTRUCTOR, FIELDS)],
    }],
    tests_only: false,
};

/// The request that `value`, an `HttpRequest` of the program, describes.
pub(crate) fn read(value: &Value) -> Result<HttpRequest, Fatal> {
    let [method, url, headers, body] = fields(value, TYPE)? else {
        return Err(Fatal::type_error("an HttpRequest has four fields"));
    };
    let headers = headers
        .as_list()?
        .iter()
        .map(|header| {
            let (name, value) = entry::parts(header)?;
            Ok((name.as_str()?.to_string(), value.as_str()?.to_string()))
        })
        .collect::<Result<Vec<_>, Fatal>>()?;
    Ok(HttpRequest {
        method: http_method::read(method)?,
        url: url.as_str()?.to_string(),
        headers,
        body: body.as_str()?.to_string(),
    })
}

/// `HttpRequest(method: ..., url: ..., headers: ..., body: ...)`, as a program builds it.
#[cfg(test)]
pub(crate) fn make(request: &HttpRequest) -> Value {
    Value::data(
        TYPE,
        CONSTRUCTOR,
        FIELDS,
        vec![
            http_method::make(request.method),
            Value::string(request.url.as_str()),
            super::http_response::header_list(&request.headers),
            Value::string(request.body.as_str()),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Method;

    #[test]
    fn a_request_is_read_with_its_headers_in_order() {
        let request = HttpRequest {
            method: Method::Put,
            url: "https://example.com/a".to_string(),
            headers: vec![
                ("Accept".to_string(), "text/plain".to_string()),
                ("X-A".to_string(), "1".to_string()),
                ("accept".to_string(), "text/html".to_string()),
            ],
            body: "hello".to_string(),
        };
        let value = make(&request);
        assert_eq!(
            value.show(),
            "HttpRequest(method: Put, url: \"https://example.com/a\", headers: [Entry(key: \"Accept\", value: \"text/plain\"), Entry(key: \"X-A\", value: \"1\"), Entry(key: \"accept\", value: \"text/html\")], body: \"hello\")"
        );
        assert_eq!(read(&value), Ok(request));
    }

    #[test]
    fn other_values_are_refused() {
        assert!(read(&Value::unit()).is_err());
        let wrong_header = Value::data(
            TYPE,
            CONSTRUCTOR,
            FIELDS,
            vec![
                http_method::make(Method::Get),
                Value::string("https://example.com"),
                Value::List(vec![Value::int(1)].into()),
                Value::string(""),
            ],
        );
        assert!(read(&wrong_header).is_err());
    }
}
