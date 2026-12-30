//! `inflexible` command line entry point.

mod exec;
mod report;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inflexible_syntax::{FILE_EXTENSION, SourceFile, ast, lex, parse_file};

use crate::report::Reporter;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn usage() -> String {
    format!(
        "inflexible {VERSION}\n\n\
         usage:\n  \
         inflexible --version\n  \
         inflexible run <file.ifx> [args...]  run `main`; the project root is the file's folder\n  \
         inflexible test [project]            run the tests in <project>/tests (default: .)\n  \
         inflexible check [paths...]          check the syntax of .ifx files (default: .)\n  \
         inflexible debug tokens <file>       print the tokens of a file\n  \
         inflexible debug ast <file>          print the syntax tree of a file\n  \
         inflexible fmt                       (not implemented yet)\n\n\
         exit codes: 0 success, 1 compile errors or failed tests, 2 fatal runtime error"
    )
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] | ["--version" | "-V"] => {
            println!("inflexible {VERSION}");
            ExitCode::SUCCESS
        }
        ["--help" | "-h"] => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        ["run", file, program_args @ ..] => exec::run(file, program_args),
        ["test"] => exec::test("."),
        ["test", project] => exec::test(project),
        ["check", paths @ ..] => check(paths),
        ["debug", "tokens", file] => debug_tokens(Path::new(file)),
        ["debug", "ast", file] => debug_ast(Path::new(file)),
        ["fmt", ..] => {
            eprintln!("inflexible: `fmt` is not implemented yet");
            ExitCode::FAILURE
        }
        _ => {
            eprintln!("inflexible: invalid arguments\n\n{}", usage());
            ExitCode::FAILURE
        }
    }
}

/// `inflexible check [paths...]`: reports every error in the given files and folders.
fn check(paths: &[&str]) -> ExitCode {
    let paths: Vec<&str> = if paths.is_empty() {
        vec!["."]
    } else {
        paths.to_vec()
    };
    let files = match collect_files(&paths) {
        Ok(files) => files,
        Err(message) => {
            eprintln!("inflexible: {message}");
            return ExitCode::FAILURE;
        }
    };

    let reporter = Reporter::stderr();
    let mut error_count = 0;
    let mut files_with_errors = 0;
    for file in &files {
        let source = match load(file) {
            Ok(source) => source,
            Err(message) => {
                eprintln!("inflexible: {message}");
                return ExitCode::FAILURE;
            }
        };
        let (_, diagnostics) = parse_file(&source);
        if diagnostics.is_empty() {
            continue;
        }
        error_count += diagnostics.len();
        files_with_errors += 1;
        if let Err(error) = reporter.emit(&source, &diagnostics) {
            eprintln!("inflexible: could not print diagnostics: {error}");
            return ExitCode::FAILURE;
        }
    }

    if error_count == 0 {
        println!("checked {}: no errors", plural(files.len(), "file"));
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "found {} in {}",
            plural(error_count, "error"),
            plural(files_with_errors, "file")
        );
        ExitCode::FAILURE
    }
}

/// `inflexible debug tokens <file>`: prints one token per line, then any errors.
fn debug_tokens(file: &Path) -> ExitCode {
    let source = match load(file) {
        Ok(source) => source,
        Err(message) => {
            eprintln!("inflexible: {message}");
            return ExitCode::FAILURE;
        }
    };
    let (tokens, diagnostics) = lex(&source);
    for token in &tokens {
        let at = source.location(token.span.start);
        println!("{:>4}:{:<4} {:?}", at.line, at.column, token.kind);
    }
    if diagnostics.is_empty() {
        return ExitCode::SUCCESS;
    }
    if let Err(error) = Reporter::stderr().emit(&source, &diagnostics) {
        eprintln!("inflexible: could not print diagnostics: {error}");
    }
    ExitCode::FAILURE
}

/// `inflexible debug ast <file>`: prints the syntax tree, then any errors.
fn debug_ast(file: &Path) -> ExitCode {
    let source = match load(file) {
        Ok(source) => source,
        Err(message) => {
            eprintln!("inflexible: {message}");
            return ExitCode::FAILURE;
        }
    };
    let (module, diagnostics) = parse_file(&source);
    print!("{}", ast::dump(&module, &source));
    if diagnostics.is_empty() {
        return ExitCode::SUCCESS;
    }
    if let Err(error) = Reporter::stderr().emit(&source, &diagnostics) {
        eprintln!("inflexible: could not print diagnostics: {error}");
    }
    ExitCode::FAILURE
}

fn load(file: &Path) -> Result<SourceFile, String> {
    let text = fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    Ok(SourceFile::new(file.display().to_string(), text))
}

/// Expands folders into their `.ifx` files (recursively, skipping hidden folders, `target`
/// and `node_modules`), in a stable order.
fn collect_files(paths: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for path in paths {
        let path = Path::new(path);
        if path.is_dir() {
            collect_from_folder(path, &mut files)?;
        } else if path.is_file() {
            if !is_source_file(path) {
                return Err(format!(
                    "{} is not a .{FILE_EXTENSION} file",
                    path.display()
                ));
            }
            files.push(path.to_path_buf());
        } else {
            return Err(format!("{} does not exist", path.display()));
        }
    }
    files.sort();
    files.dedup();
    Ok(files)
}

fn collect_from_folder(folder: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(folder)
        .map_err(|error| format!("cannot read {}: {error}", folder.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|error| format!("cannot read {}: {error}", folder.display()))?
            .path();
        if path.is_dir() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            if !(name.starts_with('.') || name == "target" || name == "node_modules") {
                collect_from_folder(&path, files)?;
            }
        } else if is_source_file(&path) {
            files.push(path);
        }
    }
    Ok(())
}

fn is_source_file(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == FILE_EXTENSION)
}

fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("1 {word}")
    } else {
        format!("{count} {word}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_mentions_version_and_commands() {
        let text = usage();
        assert!(text.contains(VERSION));
        assert!(text.contains("check [paths...]"));
        assert!(text.contains("run <file.ifx> [args...]"));
        assert!(text.contains("test [project]"));
        assert!(text.contains("debug tokens <file>"));
        assert!(text.contains("debug ast <file>"));
    }

    #[test]
    fn plural_forms() {
        assert_eq!(plural(1, "error"), "1 error");
        assert_eq!(plural(0, "file"), "0 files");
        assert_eq!(plural(3, "error"), "3 errors");
    }

    #[test]
    fn collects_ifx_files_recursively() {
        let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
        let files = collect_files(&[examples]).expect("examples folder");
        assert!(files.iter().any(|f| f.ends_with("fib.ifx")));
        assert!(files.iter().any(|f| f.ends_with("tests/userTest.ifx")));
        assert!(files.iter().all(|f| is_source_file(f)));
    }

    #[test]
    fn rejects_missing_paths_and_other_extensions() {
        assert!(collect_files(&["does/not/exist"]).is_err());
        let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        assert!(collect_files(&[manifest]).is_err());
    }
}
