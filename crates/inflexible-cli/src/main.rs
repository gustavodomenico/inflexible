//! `inflexible` command line entry point.

mod exec;
mod fmt;
mod report;

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use inflexible_syntax::{FILE_EXTENSION, SourceFile, ast, lex, parse_file};

use crate::exec::Project;
use crate::report::Reporter;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn usage() -> String {
    format!(
        "inflexible {VERSION}\n\n\
         usage:\n  \
         inflexible --version (or -V)         print the version\n  \
         inflexible --help (or -h)            print this usage\n  \
         inflexible run <file.ifx> [args...]  run `main`; the project root is the file's folder\n  \
         inflexible test [project]            run the tests in <project>/tests (default: .)\n  \
         inflexible check [path]              report compile errors without running anything:\n                                       \
         a folder (default: .) is a whole project, a file is\n                                       \
         checked with its imports\n  \
         inflexible fmt [--check] [path]      rewrite files in canonical form (a folder, default\n                                       \
         ., means every .ifx under it); with --check, only\n                                       \
         list the files that are not canonical\n  \
         inflexible debug tokens <file>       print the tokens of a file\n  \
         inflexible debug ast <file>          print the syntax tree of a file\n\n\
         exit codes: 0 success, 1 compile errors, failed tests, files that cannot be\n\
         formatted or (with --check) files that are not canonical, 2 fatal runtime error,\n\
         101 a bug of inflexible;\n\
         a program that runs to its end exits with the code it set with\n\
         process.setExitCode (0 by default)"
    )
}

fn main() -> ExitCode {
    let args = match utf8_args(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("inflexible: {message}");
            return ExitCode::FAILURE;
        }
    };
    exec::on_big_stack(move || dispatch(&args))
}

/// The command line arguments as text. `std::env::args` panics on an argument that is not valid
/// UTF-8 (a file name in another encoding, say); this reports it instead.
fn utf8_args(args: impl Iterator<Item = OsString>) -> Result<Vec<String>, String> {
    args.map(|arg| {
        arg.into_string()
            .map_err(|arg| format!("the argument {} is not valid UTF-8", arg.to_string_lossy()))
    })
    .collect()
}

fn dispatch(args: &[String]) -> ExitCode {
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
        ["check"] => check("."),
        ["check", path] => check(path),
        ["debug", "tokens", file] => debug_tokens(Path::new(file)),
        ["debug", "ast", file] => debug_ast(Path::new(file)),
        ["fmt"] => fmt::run(".", false),
        ["fmt", "--check"] => fmt::run(".", true),
        ["fmt", "--check", path] | ["fmt", path, "--check"] => fmt::run(path, true),
        ["fmt", path] if !path.starts_with('-') => fmt::run(path, false),
        _ => {
            eprintln!("inflexible: invalid arguments\n\n{}", usage());
            ExitCode::FAILURE
        }
    }
}

/// `inflexible check [path]`: reports the syntax, import, name resolution and type errors of
/// a project without running it. A folder is a project root and every `.ifx` file under it is
/// checked, `tests/` included, whether or not a `main` imports it. A file is checked with the
/// modules it imports, taking its folder as the project root (as `run` does), or the folder
/// that contains `tests/` for a test file.
fn check(path: &str) -> ExitCode {
    let path = Path::new(path);
    let (root, files) = if path.is_dir() {
        let mut found = Vec::new();
        if let Err(message) = collect_from_folder(path, &mut found) {
            eprintln!("inflexible: {message}");
            return ExitCode::FAILURE;
        }
        let mut files: Vec<String> = found
            .iter()
            .filter_map(|file| relative_path(path, file))
            .collect();
        files.sort();
        (path, files)
    } else if path.is_file() {
        if !is_source_file(path) {
            eprintln!(
                "inflexible: {} is not a .{FILE_EXTENSION} file",
                path.display()
            );
            return ExitCode::FAILURE;
        }
        let folder = path.parent().unwrap_or(Path::new(""));
        // `tests/` sits at the project root (SPEC 12.2), possibly with subfolders, and its
        // files import the project's modules from there. A `tests` folder whose parent has no
        // `.ifx` file is not a project's: the file is not a test.
        let tests = folder
            .ancestors()
            .find(|ancestor| ancestor.file_name().is_some_and(|name| name == "tests"))
            .filter(|tests| tests.parent().is_some_and(has_source_files));
        let root = tests.and_then(Path::parent).unwrap_or(folder);
        let Some(name) = relative_path(root, path) else {
            eprintln!("inflexible: cannot check {}", path.display());
            return ExitCode::FAILURE;
        };
        (root, vec![name])
    } else {
        eprintln!("inflexible: {} does not exist", path.display());
        return ExitCode::FAILURE;
    };

    let project = Project::new(root);
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let errors = inflexible_types::check(&files, &project);
    if errors.is_empty() {
        println!("checked {}: no errors", plural(files.len(), "file"));
        ExitCode::SUCCESS
    } else {
        let shown = path.display().to_string();
        exec::report_compile_errors(&Reporter::stderr(), &project, &shown, &errors);
        ExitCode::FAILURE
    }
}

/// `file` relative to `root`, with `/` separators: the form module paths are derived from.
fn relative_path(root: &Path, file: &Path) -> Option<String> {
    let relative = file.strip_prefix(root).ok()?;
    let parts: Vec<_> = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    Some(parts.join("/"))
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

/// Adds the `.ifx` files of `folder` to `files`, recursively, skipping hidden folders,
/// `target` and `node_modules`. A folder reached twice (through a symbolic link that points back
/// up the tree, say) is read only once, so a link loop cannot make the walk endless.
pub(crate) fn collect_from_folder(folder: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    collect_unvisited(folder, files, &mut HashSet::new())
}

fn collect_unvisited(
    folder: &Path,
    files: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), String> {
    let canonical = fs::canonicalize(folder)
        .map_err(|error| format!("cannot read {}: {error}", folder.display()))?;
    if !visited.insert(canonical) {
        return Ok(());
    }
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
                collect_unvisited(&path, files, visited)?;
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

/// Whether `folder` directly holds a `.ifx` file.
fn has_source_files(folder: &Path) -> bool {
    let folder = if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    };
    std::fs::read_dir(folder).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| is_source_file(&entry.path()) && entry.path().is_file())
    })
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
        assert!(text.contains("--version (or -V)"));
        assert!(text.contains("check [path]"));
        assert!(text.contains("run <file.ifx> [args...]"));
        assert!(text.contains("test [project]"));
        assert!(text.contains("debug tokens <file>"));
        assert!(text.contains("debug ast <file>"));
        assert!(text.contains("fmt [--check] [path]"));
    }

    #[test]
    fn arguments_that_are_not_utf8_are_an_error_not_a_panic() {
        let text = |s: &str| OsString::from(s);
        assert_eq!(
            utf8_args([text("run"), text("main.ifx")].into_iter()),
            Ok(vec!["run".to_string(), "main.ifx".to_string()])
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let invalid = OsString::from_vec(vec![b'a', 0xff, b'.', b'i', b'f', b'x']);
            let error = utf8_args([text("run"), invalid].into_iter()).unwrap_err();
            assert!(error.contains("is not valid UTF-8"), "{error}");
        }
    }

    #[test]
    fn plural_forms() {
        assert_eq!(plural(1, "error"), "1 error");
        assert_eq!(plural(0, "file"), "0 files");
        assert_eq!(plural(3, "error"), "3 errors");
    }

    #[test]
    fn collects_ifx_files_recursively() {
        let examples = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples"));
        let mut files = Vec::new();
        collect_from_folder(examples, &mut files).expect("examples folder");
        assert!(
            files
                .iter()
                .any(|f| f.ends_with("repetition/fibonacci/main.ifx"))
        );
        assert!(files.iter().any(|f| f.ends_with("tests/userTest.ifx")));
        assert!(files.iter().all(|f| is_source_file(f)));
        assert!(collect_from_folder(Path::new("does/not/exist"), &mut files).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_loop_is_walked_once() {
        let root =
            std::env::temp_dir().join(format!("inflexible-link-loop-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub")).expect("folders");
        fs::write(root.join("main.ifx"), "").expect("main.ifx");
        std::os::unix::fs::symlink("..", root.join("sub").join("loop")).expect("link");
        let mut files = Vec::new();
        collect_from_folder(&root, &mut files).expect("walks");
        assert_eq!(files, [root.join("main.ifx")]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn relative_paths_use_slashes() {
        let root = Path::new("examples");
        assert_eq!(
            relative_path(root, &root.join("tests").join("userTest.ifx")).as_deref(),
            Some("tests/userTest.ifx")
        );
        assert_eq!(relative_path(root, Path::new("other/x.ifx")), None);
    }
}
