//! Loading: reads the root files (the entry file of a run, or every file of a project for a
//! check) and, recursively, every module they import, parses them and checks the import graph
//! (SPEC 4.2).

use std::collections::BTreeMap;

use inflexible_syntax::{Diagnostic, SourceFile, Span, ast, format_errors, parse_file};

use crate::stdlib::Module as NativeModule;
use crate::{SourceProvider, stdlib};

/// What an `import` refers to.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ImportTarget {
    Native(&'static NativeModule),
    /// Index into [`Loaded::modules`].
    Project(usize),
    /// The import has an error (already reported); uses of the module are not checked.
    Invalid,
}

/// One import of a module, resolved.
#[derive(Debug)]
pub(crate) struct ResolvedImport {
    /// The last segment of the path: how the module is written at use sites.
    pub name: String,
    pub target: ImportTarget,
}

/// A parsed project module.
#[derive(Debug)]
pub(crate) struct ParsedModule {
    /// Module path, such as `geometry::shape`.
    pub path: String,
    pub source: SourceFile,
    pub ast: ast::Module,
    pub diagnostics: Vec<Diagnostic>,
    /// Whether the parser reported errors (the AST may be missing declarations).
    pub has_syntax_errors: bool,
    /// Where the text differs from its canonical form (SPEC 8). Only checked in files without
    /// syntax errors, and reported after the file's other errors.
    pub format_diagnostics: Vec<Diagnostic>,
    pub imports: Vec<ResolvedImport>,
}

impl ParsedModule {
    /// The last segment of the module path: how other modules write it.
    pub fn name(&self) -> &str {
        self.path.rsplit("::").next().unwrap_or(&self.path)
    }

    pub fn is_test(&self) -> bool {
        self.path.starts_with("tests::")
    }
}

/// Every module reachable from the root files. The first root is `modules[0]`.
#[derive(Debug)]
pub(crate) struct Loaded {
    pub modules: Vec<ParsedModule>,
}

/// The module path of a file: `geometry/shape.ifx` is `geometry::shape`.
pub(crate) fn module_path(file: &str) -> String {
    file.strip_suffix(".ifx").unwrap_or(file).replace('/', "::")
}

/// The file of a module path: `geometry::shape` is `geometry/shape.ifx`.
fn file_path(module: &str) -> String {
    format!("{}.ifx", module.replace("::", "/"))
}

/// Loads every root file (paths relative to the project root, such as `main.ifx`) and the
/// modules they import. A root already loaded as the import of an earlier one is not loaded
/// twice. Each file without syntax errors is also compared with its canonical text (SPEC 8).
pub(crate) fn load(roots: &[&str], sources: &dyn SourceProvider) -> Loaded {
    let mut loader = Loader {
        sources,
        modules: Vec::new(),
        index: BTreeMap::new(),
        in_progress: Vec::new(),
    };
    for &root in roots {
        let path = module_path(root);
        if loader.index.contains_key(&path) {
            continue;
        }
        match sources.read(root) {
            Some(text) => {
                let index = loader.visit(&path, root, text);
                let module = &mut loader.modules[index];
                let name = module.name().to_string();
                // An import of this name would reach the stdlib module, so the file could
                // never be used.
                if stdlib::module(&name).is_some() {
                    module.diagnostics.push(
                        Diagnostic::new(
                            format!(
                                "a project module cannot have the name of the stdlib module `{name}`"
                            ),
                            Span::empty(0),
                        )
                        .with_help(reserved_help(&name, root)),
                    );
                }
            }
            None => {
                loader.index.insert(path.clone(), loader.modules.len());
                loader.modules.push(ParsedModule {
                    path,
                    source: SourceFile::new(root, ""),
                    ast: ast::Module::default(),
                    diagnostics: vec![Diagnostic::new(
                        format!("cannot read `{root}`"),
                        Span::empty(0),
                    )],
                    has_syntax_errors: true,
                    format_diagnostics: Vec::new(),
                    imports: Vec::new(),
                });
            }
        }
    }
    Loaded {
        modules: loader.modules,
    }
}

struct Loader<'a> {
    sources: &'a dyn SourceProvider,
    modules: Vec<ParsedModule>,
    /// Module path to index in `modules`.
    index: BTreeMap<String, usize>,
    /// Modules whose imports are being loaded, to detect cycles.
    in_progress: Vec<String>,
}

impl Loader<'_> {
    /// Parses a module and loads its imports. Returns its index.
    fn visit(&mut self, path: &str, file: &str, text: String) -> usize {
        let source = SourceFile::new(file, text);
        let (ast, diagnostics) = parse_file(&source);
        let format_diagnostics = if diagnostics.is_empty() {
            format_errors(&source, &ast)
        } else {
            Vec::new()
        };
        let index = self.modules.len();
        self.modules.push(ParsedModule {
            path: path.to_string(),
            source,
            has_syntax_errors: !diagnostics.is_empty(),
            format_diagnostics,
            ast,
            diagnostics,
            imports: Vec::new(),
        });
        self.index.insert(path.to_string(), index);
        self.in_progress.push(path.to_string());

        let imports = std::mem::take(&mut self.modules[index].ast.imports);
        let mut resolved = Vec::new();
        let mut errors = Vec::new();
        for import in &imports {
            let (target, error) = self.resolve(index, import);
            if let Some(error) = error {
                errors.push(error);
            }
            let name = import
                .path
                .last()
                .map(|i| i.name.clone())
                .unwrap_or_default();
            // Two imports with the same last segment (SPEC 4.2). Repeating the same import is
            // already reported by the parser.
            if let Some(previous) = imports
                .iter()
                .take_while(|i| !std::ptr::eq(*i, import))
                .find(|i| {
                    i.path.last().map(|i| &i.name) == Some(&name)
                        && i.path_text() != import.path_text()
                })
            {
                errors.push(
                    Diagnostic::new(
                        format!("two imports are written as `{name}`"),
                        import.span,
                    )
                    .with_label(format!("`{}` is also used as `{name}`", import.path_text()))
                    .with_secondary(previous.span, format!("`{}` imported here", previous.path_text()))
                    .with_help("a module is written by the last segment of its path, so two imports cannot end in the same name"),
                );
            }
            resolved.push(ResolvedImport { name, target });
        }

        self.in_progress.pop();
        let module = &mut self.modules[index];
        module.ast.imports = imports;
        module.imports = resolved;
        module.diagnostics.extend(errors);
        index
    }

    fn resolve(
        &mut self,
        importer: usize,
        import: &ast::Import,
    ) -> (ImportTarget, Option<Diagnostic>) {
        let text = import.path_text();
        if import.path.len() == 1
            && let Some((_, native)) = stdlib::module(&text)
        {
            if native.tests_only && !self.modules[importer].is_test() {
                return (
                    ImportTarget::Invalid,
                    Some(
                        Diagnostic::new(
                            format!("the `{text}` module can only be imported by tests"),
                            import.span,
                        )
                        .with_label("not inside `tests/`")
                        .with_help("move the tests to a file inside the `tests/` folder"),
                    ),
                );
            }
            let file = file_path(&text);
            if self.sources.read(&file).is_some() {
                return (
                    ImportTarget::Native(native),
                    Some(
                        Diagnostic::new(
                            format!("`{file}` has the name of the stdlib module `{text}`"),
                            import.span,
                        )
                        .with_label("this imports the stdlib module")
                        .with_help(reserved_help(&text, &file)),
                    ),
                );
            }
            return (ImportTarget::Native(native), None);
        }

        let last = import
            .path
            .last()
            .map(|i| i.name.as_str())
            .unwrap_or_default();
        if stdlib::module(last).is_some() {
            return (
                ImportTarget::Invalid,
                Some(
                    Diagnostic::new(
                        format!(
                            "a project module cannot have the name of the stdlib module `{last}`"
                        ),
                        import.span,
                    )
                    .with_help(reserved_help(last, &file_path(&text))),
                ),
            );
        }

        if let Some(&index) = self.index.get(&text) {
            if let Some(start) = self.in_progress.iter().position(|path| *path == text) {
                let mut cycle: Vec<&str> = self.in_progress[start..]
                    .iter()
                    .map(String::as_str)
                    .collect();
                cycle.push(&text);
                return (
                    ImportTarget::Invalid,
                    Some(
                        Diagnostic::new("circular import", import.span)
                            .with_label(format!("`{}` imports `{text}`", self.modules[importer].path))
                            .with_help(format!(
                                "imports cannot form a cycle ({}); move the shared code to another module",
                                cycle.join(" -> ")
                            )),
                    ),
                );
            }
            return (ImportTarget::Project(index), None);
        }

        let file = file_path(&text);
        match self.sources.read(&file) {
            Some(source) => {
                let index = self.visit(&text, &file, source);
                (ImportTarget::Project(index), None)
            }
            None => (
                ImportTarget::Invalid,
                Some(
                    Diagnostic::new(format!("unknown module `{text}`"), import.span)
                        .with_label("not found")
                        .with_help(match text.as_str() {
                            "io" | "file" => format!(
                                "there is no module `{text}` any more: the world is reached through the `System` that `main` receives (decision 0027): `system.console()` prints and reads lines, `system.files()` reads and writes files"
                            ),
                            _ => format!(
                                "there is no stdlib module `{text}` and no file `{file}` in the project"
                            ),
                        }),
                ),
            ),
        }
    }
}

/// Why a project file cannot be called `name`, and what to do about it.
fn reserved_help(name: &str, file: &str) -> String {
    format!(
        "`{name}` is the name of a module of the standard library (`system`, `console`, `files`, `env`, `clock`, `list`, ...): choose another name for `{file}`"
    )
}
