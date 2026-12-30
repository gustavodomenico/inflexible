//! The outside world, as seen by a running program.
//!
//! The interpreter never touches stdout, files or environment variables directly: it asks the
//! host. The CLI uses [`SystemHost`]; the playground uses [`BufferedHost`], which collects the
//! output in memory and has no file system.

use std::collections::BTreeMap;
use std::io::{BufRead, Write};

pub trait Host {
    /// Writes a line of output (`io::print`); `text` has no trailing newline.
    fn print(&mut self, text: &str);
    /// Reads a line of input without its line break (`io::readLine`); `None` at end of input.
    fn read_line(&mut self) -> Option<String>;
    fn read_file(&mut self, path: &str) -> Result<String, String>;
    fn write_file(&mut self, path: &str, content: &str) -> Result<(), String>;
    /// Command line arguments given to the program (`env::args`).
    fn args(&self) -> Vec<String>;
    fn variable(&self, name: &str) -> Option<String>;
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
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                let trimmed = line.strip_suffix('\n').unwrap_or(&line);
                Some(trimmed.strip_suffix('\r').unwrap_or(trimmed).to_string())
            }
        }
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
}

/// An in-memory host: output is collected, input comes from a list of lines, and files live in a
/// map. Used by the playground and by tests.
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
}
