//! The outside world, as seen by a running program.
//!
//! The interpreter never touches stdout, files, environment variables or the clock directly: it
//! asks the host. The CLI uses [`SystemHost`]; tests use [`BufferedHost`], which collects the
//! output in memory, has no file system and a clock that never moves.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// The instant that [`BufferedHost`] and `inflexible test` report: 2000-01-01T00:00:00Z, so no
/// test depends on when it runs (decision 0017).
pub const FIXED_NOW: Timestamp = Timestamp::constant(946_684_800, 0);

/// The time zone that [`BufferedHost`] and `inflexible test` report.
pub const FIXED_ZONE: &str = "UTC";

pub trait Host {
    /// Writes a line of output (`console.print`); `text` has no trailing newline.
    fn print(&mut self, text: &str);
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
}

/// The real terminal, file system and environment.
#[derive(Debug, Default)]
pub struct SystemHost {
    pub args: Vec<String>,
}

impl Host for SystemHost {
    fn print(&mut self, text: &str) {
        let mut stdout = std::io::stdout().lock();
        // A closed stdout (such as `| head`) is not the program's fault: ignore it.
        let _ = writeln!(stdout, "{text}");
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
/// map, and the clock always reads [`FIXED_NOW`] in [`FIXED_ZONE`]. Used by tests and, with the
/// browser's clock, by the playground.
#[derive(Debug, Default)]
pub struct BufferedHost {
    /// Every printed line, each followed by `\n`.
    pub output: String,
    pub input: Vec<String>,
    pub files: BTreeMap<String, String>,
    pub args: Vec<String>,
    pub variables: BTreeMap<String, String>,
}

impl Host for BufferedHost {
    fn print(&mut self, text: &str) {
        self.output.push_str(text);
        self.output.push('\n');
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
