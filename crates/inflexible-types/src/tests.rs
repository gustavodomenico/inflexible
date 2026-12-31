//! Checks of whole projects. The wording of each resolution error is tested in
//! `inflexible-eval`, through `load`, which runs the same resolver.

use std::collections::BTreeMap;

use super::*;

fn project(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

/// Checks every file of the project, as `inflexible check <folder>` does.
fn check_all(files: &[(&str, &str)]) -> Vec<FileErrors> {
    let sources = project(files);
    let paths: Vec<&str> = sources.keys().map(String::as_str).collect();
    check(&paths, &sources)
}

/// `file: line:column: message` for every error.
fn render(errors: &[FileErrors]) -> Vec<String> {
    errors
        .iter()
        .flat_map(|file| {
            file.diagnostics.iter().map(move |d| {
                let at = file.source.location(d.primary.span.start);
                format!(
                    "{}:{}:{}: {}",
                    file.source.name(),
                    at.line,
                    at.column,
                    d.message
                )
            })
        })
        .collect()
}

const USER: &str = "\
pub type User {
  User(name: String, email: String)
}

pub fn new(name: String, email: String) -> User {
  User(name: name, email: email)
}

pub fn contact(u: User) -> String {
  \"{u.name} <{u.email}>\"
}
";

#[test]
fn a_clean_project_has_no_errors() {
    let errors = check_all(&[
        ("user.ifx", USER),
        (
            "main.ifx",
            "import user\n\npub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(user::new(\"Ana\", \"a@b.c\").contact())\n}\n",
        ),
        (
            "tests/userTest.ifx",
            "import test\nimport user\n\npub fn contact() -> Result(Unit, String) {\n  test::equal(user::new(\"Ana\", \"a@b.c\").contact(), \"Ana <a@b.c>\")\n}\n",
        ),
    ]);
    assert_eq!(render(&errors), Vec::<String>::new());
}

#[test]
fn reports_resolution_errors_across_modules() {
    let errors = check_all(&[
        ("user.ifx", USER),
        (
            "main.ifx",
            "import user\n\npub fn main(system: System) -> Unit {\n  let console = system.console()\n  let u = user::new(\"Ana\", \"a@b.c\")\n  console.print(user::contact(u))\n  console.print(greeting)\n}\n",
        ),
    ]);
    assert_eq!(
        render(&errors),
        [
            "main.ifx:6:17: `user::contact` is a method: call it on its first argument",
            "main.ifx:7:17: unknown name `greeting`",
        ]
    );
    assert_eq!(
        errors[0].diagnostics[0].help.as_deref(),
        Some("write `u.contact()`")
    );
}

#[test]
fn files_that_nothing_imports_are_checked_too() {
    let errors = check_all(&[
        (
            "main.ifx",
            "pub fn main(system: System) -> Unit {\n  system.console().print(\"\")\n}\n",
        ),
        (
            "report.ifx",
            "pub fn upTo(n: Int) -> List(Int) {\n  list::range(1, n)\n}\n",
        ),
        (
            "tests/mainTest.ifx",
            "import test\n\npub fn works() -> Result(Unit, String) {\n  test::equal(1, one)\n}\n",
        ),
    ]);
    assert_eq!(
        render(&errors),
        [
            "report.ifx:2:3: module `list` is not imported",
            "tests/mainTest.ifx:4:18: unknown name `one`",
        ]
    );
}

#[test]
fn a_module_imported_by_several_files_is_checked_once() {
    let errors = check_all(&[
        (
            "a.ifx",
            "import shared\n\npub fn a() -> Int {\n  shared::value\n}\n",
        ),
        (
            "b.ifx",
            "import shared\n\npub fn b() -> Int {\n  shared::value\n}\n",
        ),
        ("shared.ifx", "pub let value: Int = missing\n"),
    ]);
    assert_eq!(render(&errors), ["shared.ifx:1:22: unknown name `missing`"]);
}

#[test]
fn only_tests_import_the_test_module() {
    let errors = check_all(&[(
        "helper.ifx",
        "import test\n\npub fn check() -> Result(Unit, String) {\n  test::equal(1, 1)\n}\n",
    )]);
    assert_eq!(
        render(&errors),
        ["helper.ifx:1:1: the `test` module can only be imported by tests"]
    );
}

#[test]
fn syntax_errors_are_reported_and_hide_name_errors_in_that_file() {
    let errors = check_all(&[
        (
            "broken.ifx",
            "pub fn f() -> Int {\n  1 +\n}\n\npub fn g() -> Int {\n  unknown\n}\n",
        ),
        (
            "main.ifx",
            "pub fn main(system: System) -> Unit {\n  nothing\n}\n",
        ),
    ]);
    let rendered = render(&errors);
    assert_eq!(rendered.len(), 2, "{rendered:?}");
    assert!(rendered[0].starts_with("broken.ifx:"), "{rendered:?}");
    assert_eq!(rendered[1], "main.ifx:2:3: unknown name `nothing`");
}

#[test]
fn a_file_with_the_name_of_a_stdlib_module_is_reported() {
    let errors = check_all(&[("list.ifx", "pub fn f() -> Int {\n  1\n}\n")]);
    assert_eq!(
        render(&errors),
        ["list.ifx:1:1: a project module cannot have the name of the stdlib module `list`"]
    );
}

#[test]
fn type_names_are_unique_in_the_whole_project() {
    let errors = check_all(&[
        ("a/fixture.ifx", "pub type Fixture {\n  Fixture\n}\n"),
        ("b/fixture.ifx", "pub type Fixture {\n  Fixture\n}\n"),
    ]);
    assert_eq!(
        render(&errors),
        ["b/fixture.ifx:1:10: type `Fixture` is also declared in module `a::fixture`"]
    );
}

#[test]
fn check_and_load_report_the_same_errors() {
    let files = [
        ("user.ifx", USER),
        (
            "main.ifx",
            "import user\n\npub fn main(system: System) -> Unit {\n  let console = system.console()\n  console.print(user::contact(user::new(\"a\", \"b\")))\n  console.print(user::missing)\n}\n",
        ),
    ];
    let sources = project(&files);
    let loaded = match load("main.ifx", &sources) {
        Ok(_) => panic!("main.ifx has errors"),
        Err(errors) => render(&errors),
    };
    assert_eq!(loaded, render(&check(&["main.ifx"], &sources)));
    assert_eq!(loaded, render(&check_all(&files)));
}

#[test]
fn unreadable_files_are_reported() {
    let sources = project(&[]);
    assert_eq!(
        render(&check(&["main.ifx"], &sources)),
        ["main.ifx:1:1: cannot read `main.ifx`"]
    );
}

#[test]
fn a_file_that_is_not_canonical_does_not_compile() {
    let errors = check_all(&[(
        "main.ifx",
        "pub fn main(system: System) -> Unit {\n    system.console().print(\"hi\")\n}\n",
    )]);
    assert_eq!(
        render(&errors),
        vec!["main.ifx:2:1: expected 2 spaces of indentation"]
    );
}

#[test]
fn formatting_errors_come_after_the_other_errors_of_the_file() {
    let errors = check_all(&[(
        "main.ifx",
        "pub fn main(system: System) -> Unit {\n  system.console().print(missing)\n    system.console().print(\"hi\")\n}\n",
    )]);
    assert_eq!(
        render(&errors),
        vec![
            "main.ifx:2:26: unknown name `missing`",
            "main.ifx:3:1: expected 2 spaces of indentation",
        ]
    );
}

#[test]
fn files_with_syntax_errors_are_not_checked_for_format() {
    let errors = check_all(&[(
        "main.ifx",
        "pub fn main(system: System) -> Unit {\n      system.console().print(\"hi\"\n}\n",
    )]);
    let rendered = render(&errors);
    assert_eq!(rendered.len(), 1, "{rendered:?}");
    assert!(rendered[0].contains("unclosed `(`"), "{rendered:?}");
}
