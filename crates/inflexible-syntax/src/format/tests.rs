use super::*;

fn fmt(text: &str) -> String {
    match format(&SourceFile::new("test.ifx", text)) {
        Ok(formatted) => formatted,
        Err(errors) => panic!("cannot format {text:?}: {errors:#?}"),
    }
}

/// The formatting errors of `text`, as `(line, column, message)`.
fn errors(text: &str) -> Vec<(usize, usize, String)> {
    let source = SourceFile::new("test.ifx", text);
    let (module, diagnostics) = parse_file(&source);
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    format_errors(&source, &module)
        .into_iter()
        .map(|d| {
            let at = source.location(d.primary.span.start);
            (at.line, at.column, d.message)
        })
        .collect()
}

#[test]
fn spaces_indentation_and_function_bodies() {
    assert_eq!(
        fmt("import io\nfn main()->Unit{io::print(\"hi\")}\n"),
        "import io\n\nfn main() -> Unit {\n  io::print(\"hi\")\n}\n"
    );
}

#[test]
fn empty_and_comment_only_files() {
    assert_eq!(fmt(""), "");
    assert_eq!(fmt("\n\n"), "");
    assert_eq!(fmt("//only\n\n\n//   two\n"), "// only\n\n//   two\n");
    assert_eq!(fmt("//\n"), "//\n");
}

#[test]
fn imports_are_packed_and_declarations_separated() {
    assert_eq!(
        fmt("import io\n\nimport list\nfn a() -> Int {\n  1\n}\n\n\n\nfn b() -> Int {\n  2\n}"),
        "import io\nimport list\n\nfn a() -> Int {\n  1\n}\n\nfn b() -> Int {\n  2\n}\n"
    );
}

#[test]
fn documentation_stays_attached_and_notes_stay_detached() {
    let text = "// note\n\n// doc\nfn a() -> Int {\n  1\n}\n";
    assert_eq!(fmt(text), text);
    // An indented comment line still documents the declaration below it.
    assert_eq!(
        fmt("  // doc\nfn a() -> Int {\n  1\n}\n"),
        "// doc\nfn a() -> Int {\n  1\n}\n"
    );
}

#[test]
fn a_trailing_lambda_stays_on_the_line_of_the_call() {
    let text =
        "fn f(xs: List(Int)) -> Unit {\n  xs.each(fn(x) {\n    let y = x\n    g(y)\n  })\n}\n";
    assert_eq!(fmt(text), text);
    let long = format!(
        "fn f(xs: List(Int)) -> List(String) {{\n  xs.map(fn(x) {{ \"{}{{x.toString()}}\" }})\n}}\n",
        "a".repeat(80)
    );
    assert_eq!(
        fmt(&long),
        format!(
            "fn f(xs: List(Int)) -> List(String) {{\n  xs.map(fn(x) {{\n    \"{}{{x.toString()}}\"\n  }})\n}}\n",
            "a".repeat(80)
        )
    );
}

#[test]
fn a_trailing_list_stays_on_the_line_of_the_call() {
    let item = format!("\"{}\"", "x".repeat(46));
    let text = format!("fn f() -> Int {{\n  g([{item}, {item}])\n}}\n");
    assert_eq!(
        fmt(&text),
        format!("fn f() -> Int {{\n  g([\n    {item},\n    {item},\n  ])\n}}\n")
    );
}

#[test]
fn arguments_go_one_per_line_when_they_do_not_fit() {
    let arg = format!("\"{}\"", "x".repeat(46));
    let text = format!("fn f() -> Int {{\n  g({arg}, {arg})\n}}\n");
    assert_eq!(
        fmt(&text),
        format!("fn f() -> Int {{\n  g(\n    {arg},\n    {arg},\n  )\n}}\n")
    );
}

#[test]
fn numbers_and_strings_are_written_canonically() {
    assert_eq!(
        fmt("fn f() -> String {\n  \"a\\tb{ 1_000_000 + 2 }\"\n}\n"),
        "fn f() -> String {\n  \"a\\tb{1_000_000 + 2}\"\n}\n"
    );
}

#[test]
fn files_with_syntax_errors_are_refused() {
    let source = SourceFile::new("test.ifx", "fn f( -> Int {\n  1\n}\n");
    assert!(format(&source).is_err());
}

#[test]
fn comments_without_a_place_are_refused() {
    let source = SourceFile::new(
        "test.ifx",
        "fn f() -> Int {\n  g(1\n    // here\n    + 2)\n}\n",
    );
    let errors = format(&source).expect_err("refused");
    assert_eq!(errors[0].message, "a comment cannot go here");
}

#[test]
fn canonical_files_have_no_errors() {
    assert!(errors("fn f() -> Int {\n  1\n}\n").is_empty());
}

#[test]
fn line_endings_and_the_final_line_break() {
    assert_eq!(
        errors("fn f() -> Int {\r\n  1\r\n}\r\n"),
        vec![(1, 16, "lines end with `\\r\\n`".to_string())]
    );
    assert_eq!(
        errors("fn f() -> Int {\n  1\n}"),
        vec![(3, 1, "the file must end with a line break".to_string())]
    );
}

#[test]
fn a_missing_trailing_comma_is_explained() {
    let arg = format!("\"{}\"", "x".repeat(46));
    let text = format!("fn f() -> Int {{\n  g(\n    {arg},\n    {arg}\n  )\n}}\n");
    assert_eq!(
        errors(&text),
        vec![(
            4,
            5,
            "a list that spans several lines ends with a comma".to_string()
        )]
    );
}

#[test]
fn too_long_lines_that_cannot_be_split_are_errors() {
    let text = format!("fn f() -> String {{\n  \"{}\"\n}}\n", "x".repeat(120));
    assert_eq!(
        errors(&text),
        vec![(
            2,
            101,
            "this line is 124 columns long; the limit is 100".to_string()
        )]
    );
}
