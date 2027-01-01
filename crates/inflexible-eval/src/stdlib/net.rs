//! `net`: the methods of `Net`, HTTP requests through the [`Host`](crate::host::Host)
//! (decision 0031, SPEC 13.2).

use super::capability::expect;
use super::{http_request, http_response, method, take};
use crate::fake::fake_id;
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "net",
    functions: &[method("net", "send", 2, send)],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// Sends a request and waits for the response. `Ok` with the response whatever its status
/// (a 404 or a 500 is an answer); `Err` when no response came: a request that cannot be sent,
/// a host that cannot be found or reached, a TLS problem, the timeout.
fn send(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [net, request] = take(args)?;
    expect(&net, "Net")?;
    let request = http_request::read(&request)?;
    // The same mistakes give the same `Err` on every host, tests and the playground included.
    if let Some(problem) = request.problem() {
        return Ok(Value::err(Value::string(request.failure(problem))));
    }
    if let Some(id) = fake_id(&net) {
        return ctx.fakes().net_of(id)?.send(&request);
    }
    Ok(match ctx.host().send_http(&request) {
        Ok(response) => Value::ok(http_response::make(response)),
        Err(message) => Value::err(Value::string(message)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{HttpRequest, Method};
    use crate::stdlib::capability::capability;
    use crate::stdlib::testing::{call, string};

    fn send_in_a_test(request: HttpRequest) -> Result<Value, Fatal> {
        call(
            &MODULE,
            "send",
            vec![capability("Net"), http_request::make(&request)],
        )
    }

    fn get(url: &str) -> HttpRequest {
        HttpRequest {
            method: Method::Get,
            url: url.to_string(),
            headers: Vec::new(),
            body: String::new(),
        }
    }

    #[test]
    fn tests_cannot_use_the_network() {
        assert_eq!(
            send_in_a_test(get("https://example.com/a")),
            Ok(Value::err(string(
                "cannot send GET https://example.com/a: tests cannot use the network"
            )))
        );
    }

    #[test]
    fn a_request_that_cannot_be_sent_is_refused_before_the_host() {
        assert_eq!(
            send_in_a_test(get("example.com")),
            Ok(Value::err(string(
                "cannot send GET example.com: the URL must start with http:// or https://"
            )))
        );
        let with_body = HttpRequest {
            body: "x".to_string(),
            ..get("https://example.com")
        };
        assert_eq!(
            send_in_a_test(with_body),
            Ok(Value::err(string(
                "cannot send GET https://example.com: a GET request has no body"
            )))
        );
    }

    #[test]
    fn only_a_net_sends() {
        let result = call(
            &MODULE,
            "send",
            vec![
                capability("Clock"),
                http_request::make(&get("https://example.com")),
            ],
        );
        assert!(result.is_err());
    }
}
