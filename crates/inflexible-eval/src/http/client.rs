//! The HTTP client of the CLI (decision 0031): `ureq`, blocking like the interpreter, with TLS
//! from rustls (ring for the cryptography) and the certificates the operating system trusts
//! (`rustls-platform-verifier`).
//!
//! The settings are the decision's: redirects are not followed (a 3xx is a response like any
//! other), every status is a response (only a request that got no answer is an error), the whole
//! exchange has [`TIMEOUT`](super::TIMEOUT), the body is read up to
//! [`MAX_RESPONSE_BYTES`](super::MAX_RESPONSE_BYTES), certificates are always verified, and the
//! only headers added to the program's are `Host`, `Content-Length` and a `User-Agent` the
//! program can replace. Proxies come from the environment (`HTTPS_PROXY`, `HTTP_PROXY`,
//! `ALL_PROXY`, `NO_PROXY`), as for other command line tools.

use std::io::{self, ErrorKind};
use std::sync::Arc;
use std::time::Duration;

use ureq::http::{self, HeaderValue};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Error, Proxy};

use super::{HttpRequest, HttpResponse, MAX_RESPONSE_BYTES, Method};

/// An HTTP client, which keeps connections open between requests to the same server.
pub(crate) struct Client {
    agent: Agent,
    timeout: Duration,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// A client whose requests take at most `timeout`, from the connection to the last byte,
    /// through the proxy set in the environment, if any.
    pub(crate) fn new(timeout: Duration) -> Client {
        Client::configured(timeout, Proxy::try_from_env())
    }

    /// A client whose requests take at most `timeout` and go through `proxy`.
    fn configured(timeout: Duration, proxy: Option<Proxy>) -> Client {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(ring_provider()))
            .build();
        let agent = Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(timeout))
            .proxy(proxy)
            .user_agent(format!("inflexible/{}", env!("CARGO_PKG_VERSION")))
            // No header the program did not ask for, except the ones HTTP needs.
            .accept("")
            .accept_encoding("")
            .tls_config(tls)
            .build()
            .new_agent();
        Client { agent, timeout }
    }

    /// Sends `request`, which has passed [`HttpRequest::problem`], and waits for the whole
    /// response. `Err` is the message the program gets.
    pub(crate) fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
        let uri: http::Uri = request
            .url
            .parse()
            .map_err(|error| request.failure(format!("invalid URL: {error}")))?;
        let mut builder = http::Request::builder()
            .method(request.method.as_str())
            .uri(uri);
        for (name, value) in &request.headers {
            let value = HeaderValue::from_bytes(value.as_bytes())
                .map_err(|_| request.failure(format!("invalid value for the header `{name}`")))?;
            builder = builder.header(name.as_str(), value);
        }
        let sent = if request.method.takes_body() {
            // An empty body is sent too, as `Content-Length: 0`, which servers expect of a
            // `POST` or a `PUT`.
            builder
                .body(request.body.as_bytes())
                .map(|built| self.agent.run(built))
        } else {
            builder.body(()).map(|built| self.agent.run(built))
        };
        let response = sent
            .map_err(|error| request.failure(format!("invalid request: {error}")))?
            .map_err(|error| request.failure(describe(&error, self.timeout)))?;
        let (parts, mut body) = response.into_parts();
        let text = if request.method == Method::Head {
            String::new()
        } else {
            let bytes = body
                .with_config()
                .limit(MAX_RESPONSE_BYTES)
                .read_to_vec()
                .map_err(|error| request.failure(describe(&error, self.timeout)))?;
            String::from_utf8_lossy(&bytes).into_owned()
        };
        Ok(HttpResponse {
            status: parts.status.as_u16(),
            headers: headers(&parts.headers),
            body: text,
        })
    }
}

/// The cryptography of TLS: ring, which builds with a C compiler alone on every release target
/// (decision 0031). rustls marks its ring provider deprecated because it has no post-quantum key
/// exchange; the classical one it uses (X25519, P-256) is what most servers offer today. Moving
/// to another provider is this one function.
#[allow(deprecated)]
fn ring_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// The headers of a response, with lowercase names, sorted by name; a header received several
/// times gives one entry per value, in the order received. Values that are not UTF-8 are read
/// with U+FFFD for their bad bytes.
fn headers(map: &http::HeaderMap) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = map
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    // Stable, so the values of one name keep their order.
    headers.sort_by(|a, b| a.0.cmp(&b.0));
    headers
}

/// Why a request got no response, in a few words for the program's `Err`.
pub(crate) fn describe(error: &Error, timeout: Duration) -> String {
    match error {
        Error::Timeout(_) => timed_out(timeout),
        Error::HostNotFound => "host not found".to_string(),
        Error::Io(io) => describe_io(io, timeout),
        Error::ConnectionFailed => "connection failed".to_string(),
        Error::BodyExceedsLimit(_) => format!(
            "the response is larger than {} MB",
            MAX_RESPONSE_BYTES / 1_000_000
        ),
        Error::Tls(reason) => format!("TLS error: {reason}"),
        Error::Rustls(reason) => describe_tls(reason),
        Error::BadUri(reason) => format!("invalid URL: {reason}"),
        Error::Http(reason) => format!("invalid request: {reason}"),
        Error::Protocol(reason) => format!("the answer is not valid HTTP: {reason}"),
        Error::InvalidProxyUrl => {
            "the proxy set in the environment (HTTPS_PROXY, HTTP_PROXY or ALL_PROXY) is not a valid URL"
                .to_string()
        }
        other => other.to_string(),
    }
}

/// Why a connection failed or broke. TLS problems come this way too, inside the error.
fn describe_io(error: &io::Error, timeout: Duration) -> String {
    if let Some(tls) = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<rustls::Error>())
    {
        return describe_tls(tls);
    }
    if is_lookup_failure(error) {
        return "host not found".to_string();
    }
    match error.kind() {
        ErrorKind::ConnectionRefused => "connection refused".to_string(),
        ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::UnexpectedEof => {
            "the server closed the connection".to_string()
        }
        ErrorKind::TimedOut | ErrorKind::WouldBlock => timed_out(timeout),
        _ => error.to_string(),
    }
}

/// Whether the name of the host could not be resolved. The standard library reports it as an
/// uncategorized error: on Unix with the text of `getaddrinfo`, on Windows with the codes of
/// Winsock for "no such host" and "no data".
fn is_lookup_failure(error: &io::Error) -> bool {
    error
        .to_string()
        .starts_with("failed to lookup address information")
        || (cfg!(windows) && matches!(error.raw_os_error(), Some(11001 | 11004)))
}

/// A TLS problem, with the reason a certificate was refused in words.
fn describe_tls(error: &rustls::Error) -> String {
    use rustls::CertificateError as Certificate;
    let rustls::Error::InvalidCertificate(problem) = error else {
        return format!("TLS error: {error}");
    };
    let reason = match problem {
        Certificate::UnknownIssuer => {
            "it is not signed by an authority this machine trusts".to_string()
        }
        Certificate::Expired | Certificate::ExpiredContext { .. } => "it has expired".to_string(),
        Certificate::NotValidYet | Certificate::NotValidYetContext { .. } => {
            "it is not valid yet".to_string()
        }
        Certificate::NotValidForName | Certificate::NotValidForNameContext { .. } => {
            "it is for another host name".to_string()
        }
        Certificate::Revoked => "it was revoked".to_string(),
        Certificate::Other(other) => other.to_string(),
        other => format!("{other:?}"),
    };
    format!("the server's certificate is not valid: {reason}")
}

/// "no response within 30 seconds".
fn timed_out(timeout: Duration) -> String {
    match timeout.as_secs() {
        0 => format!("no response within {} milliseconds", timeout.as_millis()),
        1 => "no response within 1 second".to_string(),
        seconds => format!("no response within {seconds} seconds"),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    use super::*;

    /// Serves one connection on an ephemeral port of 127.0.0.1 with `answer`, which gets the
    /// request as text (head and body) and returns the raw response. Returns the base URL.
    fn serve_once(answer: impl FnOnce(String) -> Vec<u8> + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("an address").port();
        thread::spawn(move || {
            let (stream, _) = listener.accept().expect("a connection");
            let request = read_request(&stream);
            let mut stream = stream;
            let _ = stream.write_all(&answer(request));
        });
        format!("http://127.0.0.1:{port}")
    }

    /// Reads a request's head and, if it has a `Content-Length`, its body.
    fn read_request(stream: &TcpStream) -> String {
        let mut reader = BufReader::new(stream);
        let mut text = String::new();
        let mut length = 0;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap_or(0);
            }
            text.push_str(&line);
            if line == "\r\n" {
                break;
            }
        }
        let mut body = vec![0; length];
        let _ = reader.read_exact(&mut body);
        text.push_str(&String::from_utf8_lossy(&body));
        text
    }

    fn request(method: Method, url: String, headers: &[(&str, &str)], body: &str) -> HttpRequest {
        HttpRequest {
            method,
            url,
            headers: headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            body: body.to_string(),
        }
    }

    /// A client that ignores the proxy of the environment: the servers are on 127.0.0.1.
    fn client() -> Client {
        Client::configured(Duration::from_secs(10), None)
    }

    #[test]
    fn a_request_is_sent_as_written_and_the_response_read_back() {
        let (seen, received) = std::sync::mpsc::channel();
        let base = serve_once(move |request| {
            let _ = seen.send(request);
            b"HTTP/1.1 201 Created\r\nX-B: 2\r\nContent-Type: application/json\r\nX-A: 1\r\nx-a: 0\r\nContent-Length: 11\r\n\r\n{\"id\": 7}\r\n"
                .to_vec()
        });
        let response = client()
            .send(&request(
                Method::Post,
                format!("{base}/items?x=1"),
                &[("Content-Type", "application/json"), ("X-Tag", "café")],
                "{\"name\": \"a\"}",
            ))
            .expect("a response");
        assert_eq!(response.status, 201);
        assert_eq!(response.body, "{\"id\": 7}\r\n");
        assert_eq!(
            response.headers,
            [
                ("content-length", "11"),
                ("content-type", "application/json"),
                ("x-a", "1"),
                ("x-a", "0"),
                ("x-b", "2"),
            ]
            .map(|(name, value)| (name.to_string(), value.to_string()))
        );
        let sent = received.recv().expect("the request");
        let lower = sent.to_ascii_lowercase();
        assert!(sent.starts_with("POST /items?x=1 HTTP/1.1\r\n"), "{sent}");
        assert!(
            lower.contains("\r\ncontent-type: application/json\r\n"),
            "{sent}"
        );
        assert!(sent.contains("café"), "{sent}");
        assert!(lower.contains("\r\ncontent-length: 13\r\n"), "{sent}");
        assert!(
            lower.contains(&format!(
                "\r\nuser-agent: inflexible/{}\r\n",
                env!("CARGO_PKG_VERSION")
            )),
            "{sent}"
        );
        assert!(!lower.contains("accept"), "{sent}");
        assert!(sent.ends_with("\r\n\r\n{\"name\": \"a\"}"), "{sent}");
    }

    #[test]
    fn a_program_can_replace_the_user_agent() {
        let (seen, received) = std::sync::mpsc::channel();
        let base = serve_once(move |request| {
            let _ = seen.send(request);
            b"HTTP/1.1 204 No Content\r\n\r\n".to_vec()
        });
        let response = client()
            .send(&request(Method::Get, base, &[("User-Agent", "mine/1")], ""))
            .expect("a response");
        assert_eq!(response.status, 204);
        let sent = received.recv().expect("the request").to_ascii_lowercase();
        assert!(sent.contains("\r\nuser-agent: mine/1\r\n"), "{sent}");
        assert!(!sent.contains("inflexible/"), "{sent}");
        assert!(!sent.contains("content-length"), "{sent}");
    }

    #[test]
    fn every_status_is_a_response_and_redirects_are_not_followed() {
        for (status, line) in [
            (404, "404 Not Found"),
            (500, "500 Internal Server Error"),
            (301, "301 Moved Permanently"),
        ] {
            let base = serve_once(move |_| {
                format!("HTTP/1.1 {line}\r\nLocation: /elsewhere\r\nContent-Length: 4\r\n\r\ngone")
                    .into_bytes()
            });
            let response = client()
                .send(&request(Method::Get, base, &[], ""))
                .expect("a response");
            assert_eq!(response.status, status);
            assert_eq!(response.body, "gone");
            assert!(
                response
                    .headers
                    .contains(&("location".to_string(), "/elsewhere".to_string()))
            );
        }
    }

    #[test]
    fn a_head_request_has_an_empty_body() {
        let base = serve_once(|_| b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n".to_vec());
        let response = client()
            .send(&request(Method::Head, base, &[], ""))
            .expect("a response");
        assert_eq!(response.status, 200);
        assert_eq!(response.body, "");
    }

    #[test]
    fn bodies_that_are_not_utf8_are_read_with_replacement_characters() {
        let base =
            serve_once(|_| b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nok\xff\xfe".to_vec());
        let response = client()
            .send(&request(Method::Get, base, &[], ""))
            .expect("a response");
        assert_eq!(response.body, "ok\u{fffd}\u{fffd}");
    }

    #[test]
    fn a_body_larger_than_the_limit_is_an_error() {
        let base = serve_once(|_| {
            let mut answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                MAX_RESPONSE_BYTES + 1
            )
            .into_bytes();
            answer.resize(answer.len() + MAX_RESPONSE_BYTES as usize + 1, b'a');
            answer
        });
        let url = format!("{base}/big");
        let error = client()
            .send(&request(Method::Get, url.clone(), &[], ""))
            .expect_err("too large");
        assert_eq!(
            error,
            format!("cannot send GET {url}: the response is larger than 10 MB")
        );
    }

    #[test]
    fn a_refused_connection_is_an_error() {
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
            listener.local_addr().expect("an address").port()
        };
        let url = format!("http://127.0.0.1:{port}/");
        let error = client()
            .send(&request(Method::Get, url.clone(), &[], ""))
            .expect_err("nothing listens");
        assert_eq!(error, format!("cannot send GET {url}: connection refused"));
    }

    #[test]
    fn a_server_that_does_not_answer_times_out() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let port = listener.local_addr().expect("an address").port();
        // Accepts and keeps the connection open without answering, until the test ends.
        thread::spawn(move || {
            let kept: Vec<TcpStream> = listener.incoming().filter_map(Result::ok).collect();
            drop(kept);
        });
        let url = format!("http://127.0.0.1:{port}/slow");
        let error = Client::configured(Duration::from_millis(300), None)
            .send(&request(Method::Get, url.clone(), &[], ""))
            .expect_err("no answer");
        assert_eq!(
            error,
            format!("cannot send GET {url}: no response within 300 milliseconds")
        );
    }

    #[test]
    fn errors_are_described_in_a_few_words() {
        let timeout = Duration::from_secs(30);
        assert_eq!(
            describe(&Error::Timeout(ureq::Timeout::Global), timeout),
            "no response within 30 seconds"
        );
        assert_eq!(describe(&Error::HostNotFound, timeout), "host not found");
        assert_eq!(
            describe(&Error::Io(ErrorKind::ConnectionRefused.into()), timeout),
            "connection refused"
        );
        assert_eq!(
            describe(&Error::Io(ErrorKind::ConnectionReset.into()), timeout),
            "the server closed the connection"
        );
        assert_eq!(
            describe(&Error::BodyExceedsLimit(MAX_RESPONSE_BYTES), timeout),
            "the response is larger than 10 MB"
        );
        assert_eq!(
            describe(&Error::Tls("no certificate"), timeout),
            "TLS error: no certificate"
        );
        assert_eq!(
            describe(&Error::InvalidProxyUrl, timeout),
            "the proxy set in the environment (HTTPS_PROXY, HTTP_PROXY or ALL_PROXY) is not a valid URL"
        );
        assert_eq!(
            timed_out(Duration::from_secs(1)),
            "no response within 1 second"
        );
        let certificate = |problem| {
            describe(
                &Error::Rustls(rustls::Error::InvalidCertificate(problem)),
                timeout,
            )
        };
        assert_eq!(
            certificate(rustls::CertificateError::UnknownIssuer),
            "the server's certificate is not valid: it is not signed by an authority this machine trusts"
        );
        assert_eq!(
            certificate(rustls::CertificateError::Expired),
            "the server's certificate is not valid: it has expired"
        );
        assert_eq!(
            certificate(rustls::CertificateError::NotValidForName),
            "the server's certificate is not valid: it is for another host name"
        );
        // TLS errors usually arrive inside an I/O error.
        let inside = io::Error::new(
            ErrorKind::InvalidData,
            rustls::Error::InvalidCertificate(rustls::CertificateError::Revoked),
        );
        assert_eq!(
            describe(&Error::Io(inside), timeout),
            "the server's certificate is not valid: it was revoked"
        );
        assert_eq!(
            describe(&Error::Rustls(rustls::Error::HandshakeNotComplete), timeout),
            format!("TLS error: {}", rustls::Error::HandshakeNotComplete)
        );
        let lookup = io::Error::other(
            "failed to lookup address information: nodename nor servname provided, or not known",
        );
        assert_eq!(describe(&Error::Io(lookup), timeout), "host not found");
    }

    #[test]
    fn an_unparsable_url_is_an_error() {
        let error = client()
            .send(&request(
                Method::Get,
                "http://exa mple".to_string(),
                &[],
                "",
            ))
            .expect_err("not a URL");
        assert!(
            error.starts_with("cannot send GET http://exa mple: invalid URL: "),
            "{error}"
        );
    }
}
