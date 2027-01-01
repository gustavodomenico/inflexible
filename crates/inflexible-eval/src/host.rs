//! The outside world, as seen by a running program.
//!
//! The interpreter never touches stdout, stderr, files, environment variables, the clock, random
//! numbers, other programs, the exit code or the network directly: it asks the host. The CLI uses
//! [`SystemHost`]; [`BufferedHost`] collects the output in memory, has no file
//! system, a clock that never moves and a generator with a fixed seed, runs no programs and sends
//! no requests. A test never reaches any host: it builds fake capabilities (decision 0032), whose
//! state lives in the interpreter.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::http::{HttpRequest, HttpResponse, no_network_in_tests};
use crate::random::{FIXED_SEED, Generator, os_seed};

/// The instant that [`BufferedHost`] and `inflexible test` report: 2000-01-01T00:00:00Z, so no
/// test depends on when it runs (decision 0017).
pub const FIXED_NOW: Timestamp = Timestamp::constant(946_684_800, 0);

/// The time zone that [`BufferedHost`] and `inflexible test` report.
pub const FIXED_ZONE: &str = "UTC";

/// What `process.run` gives back when the command ran (decision 0030): its exit code and
/// everything it wrote, as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutput {
    /// The exit code. A program stopped by a signal has none; it gets 128 plus the signal's
    /// number, as shells report it.
    pub exit_code: i64,
    /// Standard output; bytes that are not UTF-8 become U+FFFD.
    pub standard_output: String,
    /// Standard error; bytes that are not UTF-8 become U+FFFD.
    pub standard_error: String,
}

pub trait Host {
    /// Writes a line of output (`console.print`); `text` has no trailing newline.
    fn print(&mut self, text: &str);
    /// Writes a line to standard error (`console.printError`); `text` has no trailing newline.
    fn print_error(&mut self, text: &str);
    /// Reads a line of input without its line break (`console.readLine`); `None` at end of input.
    fn read_line(&mut self) -> Option<String>;
    fn read_file(&mut self, path: &str) -> Result<String, String>;
    fn write_file(&mut self, path: &str, content: &str) -> Result<(), String>;
    /// Command line arguments given to the program (`env.args`).
    fn args(&self) -> Vec<String>;
    fn variable(&self, name: &str) -> Option<String>;
    /// The current instant (`clock.now`).
    fn now(&self) -> Timestamp;
    /// The IANA name of the current time zone (`clock.zone`), such as `America/Sao_Paulo`.
    /// `clock.zone` reads a name the time zone database does not know as UTC.
    fn zone(&self) -> String;
    /// The generator behind `random.int` and `random.float`.
    fn random(&mut self) -> &mut Generator;
    /// Records the code the process exits with when the program ends (`process.setExitCode`);
    /// the last one set wins. The interpreter has checked that it is between 0 and 255.
    fn set_exit_code(&mut self, code: u8);
    /// Runs `command` with `args`, without a shell, and waits for it (`process.run`). `Err` says
    /// why it could not run at all.
    fn run_process(&mut self, command: &str, args: &[String]) -> Result<ProcessOutput, String>;
    /// Sends an HTTP request and waits for the whole response (`net.send`). The request has
    /// passed [`HttpRequest::problem`]. `Err` is the message for the program, made with
    /// [`HttpRequest::failure`]: no response came (decision 0031).
    fn send_http(&mut self, request: &HttpRequest) -> Result<HttpResponse, String>;
}

/// The real terminal, file system, environment, clock, processes and network.
#[derive(Debug, Default)]
pub struct SystemHost {
    pub args: Vec<String>,
    /// The code the process exits with when the program ends (`process.setExitCode`), 0 unless
    /// the program set another one.
    pub exit_code: u8,
    /// Seeded from the operating system the first time the program asks for a number.
    random: Option<Generator>,
    /// Made the first time the program sends a request, and kept, so later requests to the same
    /// server reuse its connection.
    #[cfg(not(target_family = "wasm"))]
    http: Option<crate::http::client::Client>,
}

impl SystemHost {
    /// A host whose program gets `args` as its command line arguments.
    pub fn new(args: Vec<String>) -> Self {
        Self {
            args,
            ..Self::default()
        }
    }
}

impl Host for SystemHost {
    fn print(&mut self, text: &str) {
        let mut stdout = std::io::stdout().lock();
        // A closed stdout (such as `| head`) is not the program's fault: ignore it.
        let _ = writeln!(stdout, "{text}");
    }

    fn print_error(&mut self, text: &str) {
        // Whatever was printed to stdout goes out first, so the two streams keep their order
        // when both reach the same terminal.
        let _ = std::io::stdout().lock().flush();
        let _ = writeln!(std::io::stderr().lock(), "{text}");
    }

    fn read_line(&mut self) -> Option<String> {
        read_line_from(&mut std::io::stdin().lock())
    }

    fn read_file(&mut self, path: &str) -> Result<String, String> {
        std::fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))
    }

    fn write_file(&mut self, path: &str, content: &str) -> Result<(), String> {
        std::fs::write(path, content).map_err(|error| format!("cannot write {path}: {error}"))
    }

    fn args(&self) -> Vec<String> {
        self.args.clone()
    }

    fn variable(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    /// The zone of `TZ` or of the system settings. When it has no IANA name (a POSIX `TZ` rule,
    /// a copied `/etc/localtime`), there is no name to give the program, so it gets UTC.
    fn zone(&self) -> String {
        TimeZone::try_system()
            .ok()
            .and_then(|zone| zone.iana_name().map(str::to_string))
            .unwrap_or_else(|| FIXED_ZONE.to_string())
    }

    fn random(&mut self) -> &mut Generator {
        self.random
            .get_or_insert_with(|| Generator::from_seed(os_seed()))
    }

    fn set_exit_code(&mut self, code: u8) {
        self.exit_code = code;
    }

    fn run_process(&mut self, command: &str, args: &[String]) -> Result<ProcessOutput, String> {
        // What the program printed so far comes before what the command does.
        let _ = std::io::stdout().lock().flush();
        let output = std::process::Command::new(command)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|error| format!("cannot run {command}: {error}"))?;
        Ok(ProcessOutput {
            exit_code: exit_code(&output.status),
            standard_output: String::from_utf8_lossy(&output.stdout).into_owned(),
            standard_error: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    #[cfg(not(target_family = "wasm"))]
    fn send_http(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        // What the program printed so far shows before it waits for the server.
        let _ = std::io::stdout().lock().flush();
        self.http
            .get_or_insert_with(|| crate::http::client::Client::new(crate::http::TIMEOUT))
            .send(request)
    }

    /// WebAssembly builds carry no HTTP client (the playground has its own host).
    #[cfg(target_family = "wasm")]
    fn send_http(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        Err(request.failure("this build of inflexible cannot use the network"))
    }
}

/// The exit code of a finished process; one stopped by a signal gets 128 plus the signal's
/// number, as shells report it.
fn exit_code(status: &std::process::ExitStatus) -> i64 {
    if let Some(code) = status.code() {
        return i64::from(code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + i64::from(signal);
        }
    }
    -1
}

/// The next line of `input`, without its line break, or `None` at the end of the input (or when
/// it cannot be read). Bytes that are not UTF-8 become U+FFFD: `read_line` would refuse the
/// whole line, which the program would take for the end of the input although more lines
/// follow.
fn read_line_from(input: &mut impl BufRead) -> Option<String> {
    let mut bytes = Vec::new();
    match input.read_until(b'\n', &mut bytes) {
        Ok(0) | Err(_) => None,
        Ok(_) => {
            let line = String::from_utf8_lossy(&bytes);
            let trimmed = line.strip_suffix('\n').unwrap_or(&line);
            Some(trimmed.strip_suffix('\r').unwrap_or(trimmed).to_string())
        }
    }
}

/// An in-memory host: output is collected, input comes from a list of lines, files live in a
/// map, the clock always reads [`FIXED_NOW`] in [`FIXED_ZONE`], random numbers come from
/// [`FIXED_SEED`], no other program can be run and no request can be sent. Used to run the
/// examples' `main` in tests and, with the browser's clock and a seed from the browser, by the
/// playground; a test runner passes it too, but a test's fake capabilities never call it.
#[derive(Debug)]
pub struct BufferedHost {
    /// Every line printed with `console.print`, each followed by `\n`.
    pub output: String,
    /// Every line printed with `console.printError`, each followed by `\n`.
    pub errors: String,
    pub input: Vec<String>,
    pub files: BTreeMap<String, String>,
    pub args: Vec<String>,
    pub variables: BTreeMap<String, String>,
    /// The last code given to `process.setExitCode`, 0 if none.
    pub exit_code: u8,
    pub random: Generator,
}

impl Default for BufferedHost {
    fn default() -> Self {
        Self {
            output: String::new(),
            errors: String::new(),
            input: Vec::new(),
            files: BTreeMap::new(),
            args: Vec::new(),
            variables: BTreeMap::new(),
            exit_code: 0,
            random: Generator::from_seed(FIXED_SEED),
        }
    }
}

/// Why a test cannot run another program: its result would depend on the machine
/// (decision 0030).
pub fn no_processes_in_tests(command: &str) -> String {
    format!("cannot run {command}: tests cannot run other programs")
}

impl Host for BufferedHost {
    fn print(&mut self, text: &str) {
        self.output.push_str(text);
        self.output.push('\n');
    }

    fn print_error(&mut self, text: &str) {
        self.errors.push_str(text);
        self.errors.push('\n');
    }

    fn read_line(&mut self) -> Option<String> {
        if self.input.is_empty() {
            None
        } else {
            Some(self.input.remove(0))
        }
    }

    fn read_file(&mut self, path: &str) -> Result<String, String> {
        self.files
            .get(path)
            .cloned()
            .ok_or_else(|| format!("cannot read {path}: file not found"))
    }

    fn write_file(&mut self, path: &str, content: &str) -> Result<(), String> {
        self.files.insert(path.to_string(), content.to_string());
        Ok(())
    }

    fn args(&self) -> Vec<String> {
        self.args.clone()
    }

    fn variable(&self, name: &str) -> Option<String> {
        self.variables.get(name).cloned()
    }

    fn now(&self) -> Timestamp {
        FIXED_NOW
    }

    fn zone(&self) -> String {
        FIXED_ZONE.to_string()
    }

    fn random(&mut self) -> &mut Generator {
        &mut self.random
    }

    fn set_exit_code(&mut self, code: u8) {
        self.exit_code = code;
    }

    fn run_process(&mut self, command: &str, _args: &[String]) -> Result<ProcessOutput, String> {
        Err(no_processes_in_tests(command))
    }

    fn send_http(&mut self, request: &HttpRequest) -> Result<HttpResponse, String> {
        Err(no_network_in_tests(request))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn the_system_host_runs_programs_without_a_shell() {
        let mut host = SystemHost::default();
        let output = host
            .run_process("echo", &["a  b".to_string(), "$HOME".to_string()])
            .expect("echo runs");
        assert_eq!(output.exit_code, 0);
        // The arguments reach the program as they are: no shell splits or expands them.
        assert_eq!(output.standard_output, "a  b $HOME\n");
        assert_eq!(output.standard_error, "");
        let failed = host.run_process("false", &[]).expect("false runs");
        assert_eq!(failed.exit_code, 1);
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let mut host = SystemHost::default();
        let error = host
            .run_process("inflexible-no-such-program", &[])
            .expect_err("nothing to run");
        assert!(
            error.starts_with("cannot run inflexible-no-such-program: "),
            "{error}"
        );
    }

    #[test]
    fn the_buffered_host_captures_errors_and_runs_no_programs_or_requests() {
        let mut host = BufferedHost::default();
        host.print("out");
        host.print_error("err");
        host.set_exit_code(3);
        assert_eq!(host.output, "out\n");
        assert_eq!(host.errors, "err\n");
        assert_eq!(host.exit_code, 3);
        assert_eq!(
            host.run_process("git", &["status".to_string()]),
            Err("cannot run git: tests cannot run other programs".to_string())
        );
        let request = HttpRequest {
            method: crate::http::Method::Get,
            url: "https://example.com".to_string(),
            headers: Vec::new(),
            body: String::new(),
        };
        assert_eq!(
            host.send_http(&request),
            Err("cannot send GET https://example.com: tests cannot use the network".to_string())
        );
        let first = host.random().next_u64();
        assert_eq!(first, Generator::from_seed(FIXED_SEED).next_u64());
    }

    #[test]
    fn lines_that_are_not_utf8_are_read_not_taken_for_the_end() {
        let mut input: &[u8] = b"one\r\n\xff\xfe\nthree";
        assert_eq!(read_line_from(&mut input).as_deref(), Some("one"));
        assert_eq!(
            read_line_from(&mut input).as_deref(),
            Some("\u{fffd}\u{fffd}")
        );
        assert_eq!(read_line_from(&mut input).as_deref(), Some("three"));
        assert_eq!(read_line_from(&mut input), None);
    }
}
