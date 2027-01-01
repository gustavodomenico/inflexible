//! Semantic analysis of the inflexible language.
//!
//! - [`check`] loads every file of a project and reports its compile errors: syntax, imports,
//!   name resolution, types, the semantic "one way" rules (decision 0021) and the canonical
//!   format (SPEC 8, decision 0022). It needs no
//!   interpreter, so `inflexible check` and the playground's live errors report the same errors
//!   as a run, without running anything.
//! - [`load`] loads the program whose entry file is given and resolves it into the [`ir`],
//!   which backends run (the tree-walking interpreter in `inflexible-eval`).
//!
//! Both go through the same loader, resolver and type checker (decisions 0016 and 0018), so a
//! rule is written once, and `load` refuses a program with type errors. The type checker works
//! on the syntax tree, with mandatory top-level annotations and local inference, and resolves
//! method calls from the receiver's type. [`stdlib`] declares what the standard library
//! contains, with the signature of each function; the interpreter implements it.

pub mod ir;
mod loader;
mod oneway;
pub mod pattern;
mod resolve;
pub mod stdlib;
mod typeck;
pub mod yaml;

use inflexible_syntax::{Diagnostic, SourceFile};

pub use ir::Program;

/// Where module sources come from. Paths are relative to the project root and use `/`:
/// `main.ifx`, `geometry/shape.ifx`, `tests/userTest.ifx`.
pub trait SourceProvider {
    fn read(&self, path: &str) -> Option<String>;
}

/// An in-memory project: file path to source text.
impl SourceProvider for std::collections::BTreeMap<String, String> {
    fn read(&self, path: &str) -> Option<String> {
        self.get(path).cloned()
    }
}

/// The compile errors of one file.
#[derive(Debug)]
pub struct FileErrors {
    pub source: SourceFile,
    pub diagnostics: Vec<Diagnostic>,
}

/// Loads the program whose entry file is `entry` (a path relative to the project root), with
/// every module it imports, and resolves it.
pub fn load(entry: &str, sources: &dyn SourceProvider) -> Result<Program, Vec<FileErrors>> {
    resolve::resolve(loader::load(&[entry], sources), sources)
}

/// Checks a whole project: every file in `files` (paths relative to the project root) and every
/// module they import, whether or not a `main` reaches them. Returns the errors of each file
/// that has any, sorted by file name; an empty list means the project compiles.
pub fn check(files: &[&str], sources: &dyn SourceProvider) -> Vec<FileErrors> {
    match resolve::resolve(loader::load(files, sources), sources) {
        Ok(_) => Vec::new(),
        Err(errors) => errors,
    }
}

#[cfg(test)]
mod tests;
