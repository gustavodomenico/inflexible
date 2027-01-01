use super::*;
use crate::ast::{TypeExprKind, dump};

fn parse_text(text: &str) -> (Module, Vec<Diagnostic>, SourceFile) {
    let source = SourceFile::new("test.ifx", text);
    let (module, diagnostics) = parse_file(&source);
    (module, diagnostics, source)
}

/// The dump of a module that must parse without errors.
fn tree(text: &str) -> String {
    let (module, diagnostics, source) = parse_text(text);
    assert!(
        diagnostics.is_empty(),
        "unexpected errors: {diagnostics:#?}"
    );
    dump(&module, &source)
}

/// The dump of the result expression of `fn f() -> Int { <expr> }`, without positions.
fn expr_tree(expr: &str) -> String {
    let text = tree(&format!("fn f() -> Int {{\n  {expr}\n}}\n"));
    text.lines()
        .skip(2)
        .map(|line| line.split(" @").next().unwrap_or_default()[4..].to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn messages(text: &str) -> Vec<String> {
    parse_text(text)
        .1
        .into_iter()
        .map(|diagnostic| diagnostic.message)
        .collect()
}

#[test]
fn multiplication_binds_tighter_than_addition() {
    assert_eq!(
        expr_tree("a + b * c"),
        "binary +\n  name a\n  binary *\n    name b\n    name c"
    );
}

#[test]
fn operators_of_the_same_level_associate_left() {
    assert_eq!(
        expr_tree("a - b - c"),
        "binary -\n  binary -\n    name a\n    name b\n  name c"
    );
}

#[test]
fn not_binds_tighter_than_comparison_so_it_needs_parentheses() {
    assert_eq!(
        expr_tree("(not x) == y"),
        "binary ==\n  group\n    not\n      name x\n  name y"
    );
    assert_eq!(
        expr_tree("not (x == y)"),
        "not\n  group\n    binary ==\n      name x\n      name y"
    );
    assert_eq!(
        expr_tree("x == not y"),
        "binary ==\n  name x\n  not\n    name y"
    );
}

#[test]
fn not_followed_by_a_comparison_is_an_error() {
    for op in ["==", "!=", "<", "<=", ">", ">="] {
        assert_eq!(
            messages(&format!("fn f() -> Bool {{\n  not a {op} b\n}}\n")),
            ["`not` cannot be followed by a comparison without parentheses"],
            "{op}"
        );
    }
    assert_eq!(messages("fn f() -> Bool {\n  not not a == b\n}\n").len(), 1);
    let (_, diagnostics, _) = parse_text("fn f() -> Bool {\n  not a < b\n}\n");
    let help = diagnostics[0].help.clone().unwrap_or_default();
    assert!(
        help.contains("`a >= b`") && help.contains("not (a < b)") && help.contains("(not a) < b")
    );
    assert!(messages("fn f() -> Bool {\n  (not a) == b\n}\n").is_empty());
    assert!(messages("fn f() -> Bool {\n  not (a == b)\n}\n").is_empty());
    assert!(messages("fn f() -> Bool {\n  not a and not b\n}\n").is_empty());
}

#[test]
fn postfix_binds_tighter_than_negation() {
    assert_eq!(expr_tree("-x?"), "negate -\n  try ?\n    name x");
}

#[test]
fn postfix_operators_chain() {
    assert_eq!(
        expr_tree("user::find(id)?.name"),
        "field .name\n  try ?\n    call\n      name user::find\n      name id"
    );
}

#[test]
fn and_binds_like_or_but_they_cannot_mix() {
    assert_eq!(
        expr_tree("a and b and c"),
        "binary and\n  binary and\n    name a\n    name b\n  name c"
    );
    assert_eq!(
        messages("fn f() -> Bool {\n  a and b or c\n}\n"),
        ["`and` and `or` cannot be mixed without parentheses"]
    );
    assert!(messages("fn f() -> Bool {\n  (a and b) or c\n}\n").is_empty());
}

#[test]
fn comparisons_do_not_chain() {
    assert_eq!(
        messages("fn f() -> Bool {\n  a < b < c\n}\n"),
        ["comparisons cannot be chained"]
    );
}

#[test]
fn match_with_several_subjects() {
    assert_eq!(
        expr_tree("match a, b {\n    0, _ -> x\n    _, _ -> y\n  }"),
        "match\n  name a\n  name b\n  arm 0, _ ->\n    name x\n  arm _, _ ->\n    name y"
    );
}

#[test]
fn lambdas_on_one_line_and_on_several() {
    assert_eq!(
        expr_tree("fn(acc, _) { acc + 1 }"),
        "lambda(acc, _)\n  block\n    binary +\n      name acc\n      int 1"
    );
    assert_eq!(
        expr_tree("fn(x) {\n    let y = x * 2\n    y\n  }"),
        "lambda(x)\n  block\n    let y\n      binary *\n        name x\n        int 2\n    name y"
    );
}

#[test]
fn interpolation_holds_expressions() {
    assert_eq!(
        expr_tree("\"total: {int::toString(n + 1)}!\""),
        "string\n  text \"total: \"\n  call\n    name int::toString\n    binary +\n      name n\n      int 1\n  text \"!\""
    );
}

#[test]
fn constructors_with_fields_copies_and_positional_values() {
    assert_eq!(
        expr_tree("User(..u, age: 31)"),
        "constructor User\n  copy of\n    name u\n  field age\n    int 31"
    );
    assert_eq!(expr_tree("Some(x)"), "constructor Some\n  name x");
    assert_eq!(
        expr_tree("shape::Circle(radius: 1.0)"),
        "constructor shape::Circle\n  field radius\n    float 1.0"
    );
}

#[test]
fn constructors_can_be_pub() {
    // `pub` before a constructor makes it usable outside the module (decision 0029); it does
    // not start a new declaration.
    let text = tree(
        "pub type Order {\n  pub Less\n  Equal\n  pub Greater(by: Int)\n}\n\npub fn f() -> Int {\n  1\n}\n",
    );
    let constructors: Vec<&str> = text
        .lines()
        .filter(|line| line.contains("constructor"))
        .map(|line| line.split(" @").next().unwrap_or_default().trim())
        .collect();
    assert_eq!(
        constructors,
        [
            "pub constructor Less",
            "constructor Equal",
            "pub constructor Greater(by: Int)"
        ]
    );
    assert!(text.contains("pub fn f() -> Int"), "{text}");
}

#[test]
fn list_rest_goes_last() {
    assert_eq!(
        expr_tree("[x, ..xs]"),
        "list\n  name x\n  rest\n    name xs"
    );
    assert_eq!(
        messages("fn f() -> Int {\n  [..xs]\n}\n"),
        ["`..` needs at least one element before it"]
    );
    assert_eq!(
        messages("fn f() -> Int {\n  [a, ..xs, b]\n}\n"),
        ["`..` must be the last item of a list"]
    );
}

#[test]
fn doc_comments_attach_to_the_next_declaration() {
    let (module, _, _) = parse_text(
        "// Not a doc: a blank line follows.\n\n// First line.\n// Second line.\npub fn f() -> Int {\n  // Not a doc either.\n  1\n}\n",
    );
    assert_eq!(
        module.functions[0].doc.as_deref(),
        Some("First line.\nSecond line.")
    );
}

#[test]
fn an_error_does_not_hide_the_next_declarations() {
    let errors = messages(
        "fn a() -> Int {\n  1 +\n}\n\nfn b() -> Int {\n  ]\n}\n\nfn c(x) -> Int {\n  x\n}\n",
    );
    assert_eq!(errors.len(), 3, "{errors:#?}");
}

#[test]
fn foreign_keywords_get_a_hint() {
    let (_, diagnostics, _) = parse_text("fn f() -> Int {\n  return 1\n}\n");
    assert_eq!(
        diagnostics[0].help.as_deref(),
        Some("there is no `return`: the last line of a block is its value")
    );
}

#[test]
fn a_type_parses_on_its_own() {
    let ty = parse_type("fn(List(T), fn(T) -> Bool) -> Option(T)").expect("a valid type");
    let TypeExprKind::Function { params, ret } = ty.kind else {
        panic!("expected a function type, got {ty:?}");
    };
    assert_eq!(params.len(), 2);
    assert!(
        matches!(ret.kind, TypeExprKind::Named { ref name, ref args } if name.name == "Option" && args.len() == 1)
    );
    assert!(parse_type("List(Int) extra").is_err());
    assert!(parse_type("fn(Int ->").is_err());
}
