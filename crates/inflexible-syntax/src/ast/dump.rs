//! A readable, indented rendering of the AST, used by `inflexible debug ast` and by snapshot
//! tests. Every node shows its source range as `line:column-line:column`.

use std::fmt::Write;

use super::*;
use crate::source::SourceFile;

/// Renders `module` as an indented tree.
pub fn dump(module: &Module, source: &SourceFile) -> String {
    let mut printer = Printer {
        source,
        out: String::new(),
        depth: 0,
    };
    printer.module(module);
    printer.out
}

struct Printer<'a> {
    source: &'a SourceFile,
    out: String,
    depth: usize,
}

impl Printer<'_> {
    fn line(&mut self, text: impl AsRef<str>, span: Span) {
        let start = self.source.location(span.start);
        let end = self.source.location(span.end);
        let indent = "  ".repeat(self.depth);
        // Writing to a `String` cannot fail.
        let _ = writeln!(
            self.out,
            "{indent}{} @{}:{}-{}:{}",
            text.as_ref(),
            start.line,
            start.column,
            end.line,
            end.column
        );
    }

    fn text(&mut self, text: impl AsRef<str>) {
        let indent = "  ".repeat(self.depth);
        let _ = writeln!(self.out, "{indent}{}", text.as_ref());
    }

    fn nested(&mut self, body: impl FnOnce(&mut Self)) {
        self.depth += 1;
        body(self);
        self.depth -= 1;
    }

    fn doc(&mut self, doc: &Option<String>) {
        if let Some(doc) = doc {
            self.text(format!("doc {doc:?}"));
        }
    }

    fn module(&mut self, module: &Module) {
        for import in &module.imports {
            self.line(format!("import {}", import.path_text()), import.span);
        }
        if let Some(decl) = &module.type_decl {
            self.type_decl(decl);
        }
        for decl in &module.consts {
            self.line(
                format!(
                    "{}let {}: {}",
                    visibility(decl.public),
                    decl.name.name,
                    type_text(&decl.ty)
                ),
                decl.span,
            );
            self.nested(|p| {
                p.doc(&decl.doc);
                p.expr(&decl.value);
            });
        }
        for decl in &module.functions {
            let params: Vec<String> = decl
                .params
                .iter()
                .map(|param| format!("{}: {}", param.name.name, type_text(&param.ty)))
                .collect();
            self.line(
                format!(
                    "{}fn {}({}) -> {}",
                    visibility(decl.public),
                    decl.name.name,
                    params.join(", "),
                    type_text(&decl.return_type)
                ),
                decl.span,
            );
            self.nested(|p| {
                p.doc(&decl.doc);
                p.block(&decl.body);
            });
        }
    }

    fn type_decl(&mut self, decl: &TypeDecl) {
        let params = if decl.params.is_empty() {
            String::new()
        } else {
            let names: Vec<&str> = decl.params.iter().map(|p| p.name.as_str()).collect();
            format!("({})", names.join(", "))
        };
        self.line(
            format!("{}type {}{params}", visibility(decl.public), decl.name.name),
            decl.span,
        );
        self.nested(|p| {
            p.doc(&decl.doc);
            for constructor in &decl.constructors {
                let fields: Vec<String> = constructor
                    .fields
                    .iter()
                    .map(|field| format!("{}: {}", field.name.name, type_text(&field.ty)))
                    .collect();
                let fields = if fields.is_empty() {
                    String::new()
                } else {
                    format!("({})", fields.join(", "))
                };
                p.line(
                    format!(
                        "{}constructor {}{fields}",
                        visibility(constructor.public),
                        constructor.name.name
                    ),
                    constructor.span,
                );
            }
        });
    }

    fn block(&mut self, block: &Block) {
        self.line("block", block.span);
        self.nested(|p| {
            for line in &block.lines {
                match line {
                    Line::Let { name, value, span } => {
                        p.line(format!("let {}", name.name), *span);
                        p.nested(|p| p.expr(value));
                    }
                    Line::Expr(expr) => p.expr(expr),
                }
            }
            p.expr(&block.result);
        });
    }

    fn expr(&mut self, expr: &Expr) {
        let span = expr.span;
        match &expr.kind {
            ExprKind::Int(digits) => self.line(format!("int {digits}"), span),
            ExprKind::Float(digits) => self.line(format!("float {digits}"), span),
            ExprKind::String(parts) => {
                self.line("string", span);
                self.nested(|p| {
                    for part in parts {
                        match part {
                            StringPart::Text(text) => p.text(format!("text {text:?}")),
                            StringPart::Interpolation(expr) => p.expr(expr),
                        }
                    }
                });
            }
            ExprKind::Name(ident) => self.line(format!("name {}", ident.name), span),
            ExprKind::Qualified { module, name } => {
                self.line(format!("name {}::{}", module.name, name.name), span);
            }
            ExprKind::Constructor { module, name, args } => {
                self.line(format!("constructor {}", qualified(module, name)), span);
                self.nested(|p| match args {
                    ConstructorArgs::None => {}
                    ConstructorArgs::Positional(value) => p.expr(value),
                    ConstructorArgs::Fields { base, fields } => {
                        if let Some(base) = base {
                            p.text("copy of");
                            p.nested(|p| p.expr(base));
                        }
                        for field in fields {
                            p.line(format!("field {}", field.name.name), field.span);
                            p.nested(|p| p.expr(&field.value));
                        }
                    }
                });
            }
            ExprKind::List { items, rest } => {
                self.line("list", span);
                self.nested(|p| {
                    for item in items {
                        p.expr(item);
                    }
                    if let Some(rest) = rest {
                        p.text("rest");
                        p.nested(|p| p.expr(rest));
                    }
                });
            }
            ExprKind::Lambda { params, body } => {
                let names: Vec<&str> = params
                    .iter()
                    .map(|param| match param {
                        LambdaParam::Name(ident) => ident.name.as_str(),
                        LambdaParam::Ignored(_) => "_",
                    })
                    .collect();
                self.line(format!("lambda({})", names.join(", ")), span);
                self.nested(|p| p.block(body));
            }
            ExprKind::Match { subjects, arms } => {
                self.line("match", span);
                self.nested(|p| {
                    for subject in subjects {
                        p.expr(subject);
                    }
                    for arm in arms {
                        let patterns: Vec<String> = arm.patterns.iter().map(pattern_text).collect();
                        p.line(format!("arm {} ->", patterns.join(", ")), arm.span);
                        p.nested(|p| match &arm.body {
                            ArmBody::Expr(expr) => p.expr(expr),
                            ArmBody::Block(block) => p.block(block),
                        });
                    }
                });
            }
            ExprKind::Call { callee, args } => {
                self.line("call", span);
                self.nested(|p| {
                    p.expr(callee);
                    for arg in args {
                        p.expr(arg);
                    }
                });
            }
            ExprKind::Field { target, field } => {
                self.line(format!("field .{}", field.name), span);
                self.nested(|p| p.expr(target));
            }
            ExprKind::Try(inner) => {
                self.line("try ?", span);
                self.nested(|p| p.expr(inner));
            }
            ExprKind::Unary { op, operand } => {
                let name = match op {
                    UnaryOp::Not => "not",
                    UnaryOp::Negate => "negate -",
                };
                self.line(name, span);
                self.nested(|p| p.expr(operand));
            }
            ExprKind::Binary { op, left, right } => {
                self.line(format!("binary {}", op.symbol()), span);
                self.nested(|p| {
                    p.expr(left);
                    p.expr(right);
                });
            }
            ExprKind::Group(inner) => {
                self.line("group", span);
                self.nested(|p| p.expr(inner));
            }
            ExprKind::Error => self.line("error", span),
        }
    }
}

fn visibility(public: bool) -> &'static str {
    if public { "pub " } else { "" }
}

fn qualified(module: &Option<Ident>, name: &Ident) -> String {
    match module {
        Some(module) => format!("{}::{}", module.name, name.name),
        None => name.name.clone(),
    }
}

/// A type as it would be written in source code.
pub(crate) fn type_text(ty: &TypeExpr) -> String {
    match &ty.kind {
        TypeExprKind::Named { name, args } if args.is_empty() => name.name.clone(),
        TypeExprKind::Named { name, args } => {
            let args: Vec<String> = args.iter().map(type_text).collect();
            format!("{}({})", name.name, args.join(", "))
        }
        TypeExprKind::Function { params, ret } => {
            let params: Vec<String> = params.iter().map(type_text).collect();
            format!("fn({}) -> {}", params.join(", "), type_text(ret))
        }
        TypeExprKind::Error => "<error>".to_string(),
    }
}

/// A pattern as it would be written in source code.
fn pattern_text(pattern: &Pattern) -> String {
    match &pattern.kind {
        PatternKind::Wildcard => "_".to_string(),
        PatternKind::Bind(ident) => ident.name.clone(),
        PatternKind::Int(digits) => digits.clone(),
        PatternKind::String(text) => format!("{text:?}"),
        PatternKind::Constructor { module, name, args } => {
            let name = qualified(module, name);
            match args {
                PatternArgs::None => name,
                PatternArgs::Positional(inner) => format!("{name}({})", pattern_text(inner)),
                PatternArgs::Fields(fields) => {
                    let fields: Vec<String> = fields
                        .iter()
                        .map(|field| {
                            format!("{}: {}", field.name.name, pattern_text(&field.pattern))
                        })
                        .collect();
                    format!("{name}({})", fields.join(", "))
                }
            }
        }
        PatternKind::List { items, rest } => {
            let mut parts: Vec<String> = items.iter().map(pattern_text).collect();
            if let Some(rest) = rest {
                parts.push(format!("..{}", pattern_text(rest)));
            }
            format!("[{}]", parts.join(", "))
        }
        PatternKind::Error => "<error>".to_string(),
    }
}
