//! `inflexible fmt [--check] [path]`: rewrites files in canonical form (SPEC 8).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inflexible_syntax::{FILE_EXTENSION, SourceFile, format};

use crate::report::Reporter;
use crate::{collect_from_folder, is_source_file, plural};

/// Formats `path`: a file, or every `.ifx` file under a folder. With `check`, nothing is
/// written: the files that are not canonical are listed and the exit code is 1.
///
/// A file with lexical or syntax errors is never rewritten: its errors are reported and the exit
/// code is 1.
pub fn run(path: &str, check: bool) -> ExitCode {
    let path = Path::new(path);
    let mut files: Vec<PathBuf> = Vec::new();
    if path.is_dir() {
        if let Err(message) = collect_from_folder(path, &mut files) {
            eprintln!("inflexible: {message}");
            return ExitCode::FAILURE;
        }
        files.sort();
    } else if path.is_file() {
        if !is_source_file(path) {
            eprintln!(
                "inflexible: {} is not a .{FILE_EXTENSION} file",
                path.display()
            );
            return ExitCode::FAILURE;
        }
        files.push(path.to_path_buf());
    } else {
        eprintln!("inflexible: {} does not exist", path.display());
        return ExitCode::FAILURE;
    }

    let reporter = Reporter::stderr();
    let mut changed = Vec::new();
    let mut broken = 0;
    for file in &files {
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("inflexible: cannot read {}: {error}", file.display());
                broken += 1;
                continue;
            }
        };
        let source = SourceFile::new(file.display().to_string(), text);
        match format(&source) {
            Ok(formatted) => {
                if formatted == source.text() {
                    continue;
                }
                if !check && let Err(error) = fs::write(file, &formatted) {
                    eprintln!("inflexible: cannot write {}: {error}", file.display());
                    broken += 1;
                    continue;
                }
                changed.push(file);
            }
            Err(diagnostics) => {
                if let Err(error) = reporter.emit(&source, &diagnostics) {
                    eprintln!("inflexible: could not print diagnostics: {error}");
                }
                eprintln!(
                    "inflexible: {} was not formatted: fix its errors first",
                    file.display()
                );
                broken += 1;
            }
        }
    }

    if check {
        for file in &changed {
            println!("not formatted: {}", file.display());
        }
        if changed.is_empty() && broken == 0 {
            println!("checked {}: all formatted", plural(files.len(), "file"));
            return ExitCode::SUCCESS;
        }
        if !changed.is_empty() {
            println!(
                "{} not formatted; run `inflexible fmt` to format",
                plural_be(changed.len())
            );
        }
        return ExitCode::FAILURE;
    }

    for file in &changed {
        println!("formatted {}", file.display());
    }
    println!(
        "{} checked, {} rewritten",
        plural(files.len(), "file"),
        changed.len()
    );
    if broken == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `1 file is` / `3 files are`.
fn plural_be(count: usize) -> String {
    if count == 1 {
        "1 file is".to_string()
    } else {
        format!("{count} files are")
    }
}
