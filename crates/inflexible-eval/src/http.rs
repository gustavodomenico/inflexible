//! HTTP requests (decision 0031): what `net.send` sends and gets back, the checks made before
//! a request leaves, whatever the host, and the text of its errors.
//!
//! The client that reaches the network is [`client`], compiled only in native builds: the
//! playground runs in WebAssembly, has no network, and does not carry an HTTP client.

use std::fmt::Display;
use std::time::Duration;

#[cfg(not(target_family = "wasm"))]
pub(crate) mod client;

/// How long a request may take, from the connection to the last byte of the response.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// The largest response body a request reads, in bytes (10 MB).
pub const MAX_RESPONSE_BYTES: u64 = 10_000_000;

/// The method of a request: the constructors of `HttpMethod`, in the order declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
}

impl Method {
    /// Every method, in the order `HttpMethod` declares its constructors.
    pub const ALL: [Method; 6] = [
        Method::Get,
        Method::Post,
        Method::Put,
        Method::Patch,
        Method::Delete,
        Method::Head,
    ];

    /// The name of its constructor in `HttpMethod`: `Get`.
    pub fn constructor(self) -> &'static str {
        match self {
            Method::Get => "Get",
            Method::Post => "Post",
            Method::Put => "Put",
            Method::Patch => "Patch",
            Method::Delete => "Delete",
            Method::Head => "Head",
        }
    }

    /// The method as HTTP writes it: `GET`.
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
            Method::Head => "HEAD",
        }
    }

    /// The method whose constructor is `name`.
    pub fn from_constructor(name: &str) -> Option<Method> {
        Method::ALL
            .into_iter()
            .find(|method| method.constructor() == name)
    }

    /// Whether a request with this method may carry a body. A `GET` or `HEAD` asks for
    /// something, and servers ignore or refuse a body there, so it is an error to send one, as
    /// in the browsers' `fetch`.
    pub fn takes_body(self) -> bool {
        !matches!(self, Method::Get | Method::Head)
    }
}

/// What `net.send` sends: an `HttpRequest` of the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    /// The headers, as written by the program: name and value, in order.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// What a server answered: an `HttpResponse` for the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    /// The headers, with lowercase names, sorted by name; a header received several times
    /// appears once per value, in the order received.
    pub headers: Vec<(String, String)>,
    /// The body as text; bytes that are not UTF-8 become U+FFFD.
    pub body: String,
}

/// Headers that depend on the URL, the body or the connection, which the client writes itself:
/// a program that wrote them could only contradict what is sent.
const MANAGED_HEADERS: [&str; 4] = ["Host", "Content-Length", "Transfer-Encoding", "Connection"];

impl HttpRequest {
    /// The text of an `Err` for this request: `cannot send GET https://example.com: {reason}`.
    pub fn failure(&self, reason: impl Display) -> String {
        format!(
            "cannot send {} {}: {reason}",
            self.method.as_str(),
            self.url
        )
    }

    /// Why this request cannot be sent, found without the network, so every host (the CLI,
    /// tests, the playground) reports the same mistakes the same way. The URL is only checked
    /// here for what is easy to get wrong by hand; the client parses the rest.
    pub fn problem(&self) -> Option<String> {
        url_problem(&self.url)
            .or_else(|| {
                (!self.method.takes_body() && !self.body.is_empty())
                    .then(|| format!("a {} request has no body", self.method.as_str()))
            })
            .or_else(|| {
                self.headers
                    .iter()
                    .find_map(|(name, value)| header_problem(name, value))
            })
    }
}

/// What is wrong with `url` that is easy to check without parsing it.
fn url_problem(url: &str) -> Option<String> {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return Some("the URL must start with http:// or https://".to_string());
    };
    if rest.is_empty() || rest.starts_with(['/', '?', '#']) {
        return Some("the URL has no host".to_string());
    }
    let shown = url.chars().find(|c| !c.is_ascii_graphic())?;
    Some(match shown {
        ' ' => "the URL contains a space, which must be written %20".to_string(),
        c if c.is_control() => "the URL contains a control character".to_string(),
        c => format!("the URL contains `{c}`, which must be percent-encoded"),
    })
}

/// What is wrong with a header the program wrote.
fn header_problem(name: &str, value: &str) -> Option<String> {
    if name.is_empty() || !name.bytes().all(is_token_byte) {
        return Some(format!("invalid header name `{name}`"));
    }
    if let Some(managed) = MANAGED_HEADERS
        .iter()
        .find(|managed| managed.eq_ignore_ascii_case(name))
    {
        return Some(format!(
            "`{managed}` is a header that inflexible writes itself"
        ));
    }
    if value.chars().any(|c| c.is_control() && c != '\t') {
        return Some(format!(
            "the value of the header `{name}` contains a line break or a control character"
        ));
    }
    None
}

/// A byte that may appear in a header name (a `tchar` of RFC 9110).
fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

/// Why the in-memory host of the examples cannot send a request: its result would depend on the
/// network (decision 0031). A test builds a fake `Net` instead (decision 0032).
pub fn no_network_in_tests(request: &HttpRequest) -> String {
    request.failure("tests cannot use the network")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(method: Method, url: &str, headers: &[(&str, &str)], body: &str) -> HttpRequest {
        HttpRequest {
            method,
            url: url.to_string(),
            headers: headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            body: body.to_string(),
        }
    }

    fn problem(method: Method, url: &str, headers: &[(&str, &str)], body: &str) -> Option<String> {
        request(method, url, headers, body).problem()
    }

    #[test]
    fn methods_match_the_constructors_in_order() {
        let names: Vec<&str> = Method::ALL.iter().map(|m| m.constructor()).collect();
        assert_eq!(names, ["Get", "Post", "Put", "Patch", "Delete", "Head"]);
        for method in Method::ALL {
            assert_eq!(Method::from_constructor(method.constructor()), Some(method));
            assert_eq!(method.as_str(), method.constructor().to_uppercase());
        }
        assert_eq!(Method::from_constructor("GET"), None);
    }

    #[test]
    fn a_good_request_has_no_problem() {
        assert_eq!(
            problem(
                Method::Post,
                "https://example.com/items?page=2#top",
                &[("Content-Type", "application/json"), ("X-Tag", "a\tb é")],
                "{}",
            ),
            None
        );
        assert_eq!(problem(Method::Get, "http://127.0.0.1:8080", &[], ""), None);
        assert_eq!(
            problem(Method::Delete, "http://localhost/x", &[], "why"),
            None
        );
    }

    #[test]
    fn urls_need_a_scheme_a_host_and_encoding() {
        let url = |url: &str| problem(Method::Get, url, &[], "");
        let scheme = Some("the URL must start with http:// or https://".to_string());
        assert_eq!(url("example.com"), scheme);
        assert_eq!(url("ftp://example.com"), scheme);
        assert_eq!(url("HTTPS://example.com"), scheme);
        assert_eq!(url(""), scheme);
        let host = Some("the URL has no host".to_string());
        assert_eq!(url("https://"), host);
        assert_eq!(url("http:///path"), host);
        assert_eq!(
            url("https://example.com/a b"),
            Some("the URL contains a space, which must be written %20".to_string())
        );
        assert_eq!(
            url("https://example.com/caf\u{e9}"),
            Some("the URL contains `\u{e9}`, which must be percent-encoded".to_string())
        );
        assert_eq!(
            url("https://example.com/\n"),
            Some("the URL contains a control character".to_string())
        );
    }

    #[test]
    fn get_and_head_have_no_body() {
        assert_eq!(
            problem(Method::Get, "https://example.com", &[], "x"),
            Some("a GET request has no body".to_string())
        );
        assert_eq!(
            problem(Method::Head, "https://example.com", &[], "x"),
            Some("a HEAD request has no body".to_string())
        );
        for method in [Method::Post, Method::Put, Method::Patch, Method::Delete] {
            assert_eq!(problem(method, "https://example.com", &[], "x"), None);
        }
    }

    #[test]
    fn header_names_and_values_are_checked() {
        let header = |name: &str, value: &str| {
            problem(Method::Get, "https://example.com", &[(name, value)], "")
        };
        assert_eq!(
            header("Bad Name", "x"),
            Some("invalid header name `Bad Name`".to_string())
        );
        assert_eq!(header("", "x"), Some("invalid header name ``".to_string()));
        assert_eq!(
            header("X-Évite", "x"),
            Some("invalid header name `X-Évite`".to_string())
        );
        assert_eq!(
            header("X-Injected", "a\r\nSet-Cookie: b"),
            Some(
                "the value of the header `X-Injected` contains a line break or a control character"
                    .to_string()
            )
        );
        assert_eq!(header("X-Empty", ""), None);
    }

    #[test]
    fn headers_the_client_writes_are_refused_in_any_case() {
        for (name, shown) in [
            ("host", "Host"),
            ("Content-Length", "Content-Length"),
            ("TRANSFER-ENCODING", "Transfer-Encoding"),
            ("connection", "Connection"),
        ] {
            assert_eq!(
                problem(Method::Post, "https://example.com", &[(name, "1")], ""),
                Some(format!(
                    "`{shown}` is a header that inflexible writes itself"
                ))
            );
        }
    }

    #[test]
    fn failures_name_the_method_and_the_url() {
        let request = request(Method::Patch, "https://example.com/a", &[], "");
        assert_eq!(
            request.failure("connection refused"),
            "cannot send PATCH https://example.com/a: connection refused"
        );
        assert_eq!(
            no_network_in_tests(&request),
            "cannot send PATCH https://example.com/a: tests cannot use the network"
        );
    }
}
