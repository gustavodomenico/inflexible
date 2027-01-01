//! From the syntax tree to a [`Doc`](super::doc::Doc): where each construct may break, and how.
//!
//! Comments are not part of the tree. They are placed by position: the comments between two
//! items of a sequence (declarations, lines of a block, `match` arms, constructors, items of a
//! list, a call, a parameter list or a constructor's fields) go on their own lines before the
//! second item, and those after the last item go before the closing delimiter. Every comment the
//! layout places is marked; one that no sequence claims is an error (SPEC 8).

use super::Comment;
use super::doc::{
    D, broken_group, choice, concat, group, hardline, if_broken, indent, is_hard, line, print_flat,
    softline, text,
};
use crate::ast::{
    Arm, ArmBody, Block, ConstDecl, Constructor, ConstructorArgs, Expr, ExprKind, FnDecl, Import,
    LambdaParam, Line, Module, Pattern, PatternArgs, PatternKind, StringPart, TypeDecl, TypeExpr,
    TypeExprKind, UnaryOp,
};
use crate::lexer::canonical_integer;
use crate::span::Span;

pub(super) struct Layout<'a> {
    comments: &'a [Comment],
    used: Vec<bool>,
}

/// An item of a delimited list, with the comments written before it.
struct Item {
    comments: Vec<D>,
    doc: D,
}

/// A top-level declaration, in source order.
enum Decl<'m> {
    Import(&'m Import),
    Type(&'m TypeDecl),
    Const(&'m ConstDecl),
    Fn(&'m FnDecl),
}

impl Decl<'_> {
    fn span(&self) -> Span {
        match self {
            Decl::Import(import) => import.span,
            Decl::Type(decl) => decl.span,
            Decl::Const(decl) => decl.span,
            Decl::Fn(decl) => decl.span,
        }
    }
}

impl<'a> Layout<'a> {
    pub(super) fn new(comments: &'a [Comment]) -> Self {
        Self {
            comments,
            used: vec![false; comments.len()],
        }
    }

    /// The first comment no construct placed.
    pub(super) fn first_unplaced(&self) -> Option<&'a Comment> {
        self.used
            .iter()
            .position(|used| !used)
            .map(|index| &self.comments[index])
    }

    /// Indices of the comments not placed yet that start in `start..end`, now marked as placed.
    fn take(&mut self, start: u32, end: u32) -> Vec<usize> {
        let first = self.comments.partition_point(|c| c.span.start < start);
        let mut taken = Vec::new();
        for index in first..self.comments.len() {
            if self.comments[index].span.start >= end {
                break;
            }
            if !self.used[index] {
                self.used[index] = true;
                taken.push(index);
            }
        }
        taken
    }

    fn comment_doc(&self, index: usize) -> D {
        text(self.comments[index].canonical())
    }

    /// The comments in `start..end`, as documents.
    fn comments_in(&mut self, start: u32, end: u32) -> Vec<D> {
        self.take(start, end)
            .into_iter()
            .map(|index| self.comment_doc(index))
            .collect()
    }

    // ----- module ----------------------------------------------------------------------------

    pub(super) fn module(&mut self, module: &Module) -> D {
        let mut decls: Vec<Decl<'_>> = Vec::new();
        decls.extend(module.imports.iter().map(Decl::Import));
        decls.extend(module.type_decl.iter().map(Decl::Type));
        decls.extend(module.consts.iter().map(Decl::Const));
        decls.extend(module.functions.iter().map(Decl::Fn));
        decls.sort_by_key(|decl| decl.span().start);

        let mut parts: Vec<D> = Vec::new();
        let mut previous_import = false;
        let mut previous_end = 0;
        for decl in &decls {
            let span = decl.span();
            let blocks = self.comment_blocks(previous_end, span.start);
            let is_import = matches!(decl, Decl::Import(_));
            let attached = blocks
                .last()
                .filter(|block| {
                    block
                        .last()
                        .is_some_and(|&index| !self.comments[index].blank_line_after)
                })
                .cloned();
            let detached = blocks.len() - usize::from(attached.is_some());
            for block in &blocks[..detached] {
                if !parts.is_empty() {
                    parts.push(hardline());
                    parts.push(hardline());
                }
                self.push_comment_lines(&mut parts, block);
                previous_import = false;
            }
            if !parts.is_empty() {
                parts.push(hardline());
                if !(previous_import && is_import && detached == 0) {
                    parts.push(hardline());
                }
            }
            if let Some(block) = &attached {
                for &index in block {
                    parts.push(self.comment_doc(index));
                    parts.push(hardline());
                }
            }
            parts.push(match decl {
                Decl::Import(import) => text(format!("import {}", import.path_text())),
                Decl::Type(decl) => self.type_decl(decl),
                Decl::Const(decl) => self.const_decl(decl),
                Decl::Fn(decl) => self.fn_decl(decl),
            });
            previous_import = is_import;
            previous_end = span.end;
        }
        for block in self.comment_blocks(previous_end, u32::MAX) {
            if !parts.is_empty() {
                parts.push(hardline());
                parts.push(hardline());
            }
            self.push_comment_lines(&mut parts, &block);
        }
        if !parts.is_empty() {
            parts.push(hardline());
        }
        concat(parts)
    }

    /// The comments in `start..end`, grouped into blocks separated by blank lines.
    fn comment_blocks(&mut self, start: u32, end: u32) -> Vec<Vec<usize>> {
        let mut blocks: Vec<Vec<usize>> = Vec::new();
        let mut open = false;
        for index in self.take(start, end) {
            if !open {
                blocks.push(Vec::new());
            }
            blocks.last_mut().expect("a block was pushed").push(index);
            open = !self.comments[index].blank_line_after;
        }
        blocks
    }

    fn push_comment_lines(&self, parts: &mut Vec<D>, block: &[usize]) {
        for (position, &index) in block.iter().enumerate() {
            if position > 0 {
                parts.push(hardline());
            }
            parts.push(self.comment_doc(index));
        }
    }

    fn type_decl(&mut self, decl: &TypeDecl) -> D {
        let mut head = String::new();
        if decl.public {
            head.push_str("pub ");
        }
        head.push_str("type ");
        head.push_str(&decl.name.name);
        if !decl.params.is_empty() {
            let params: Vec<&str> = decl.params.iter().map(|p| p.name.as_str()).collect();
            head.push('(');
            head.push_str(&params.join(", "));
            head.push(')');
        }
        head.push_str(" {");
        let mut entries = Vec::new();
        let mut previous_end = decl.name.span.end;
        for constructor in &decl.constructors {
            let comments = self.comments_in(previous_end, constructor.span.start);
            entries.push(Item {
                comments,
                doc: self.constructor(constructor),
            });
            previous_end = constructor.span.end;
        }
        let dangling = self.comments_in(previous_end, decl.span.end);
        concat(vec![text(head), lines_body(entries, dangling), text("}")])
    }

    fn constructor(&mut self, constructor: &Constructor) -> D {
        let visibility = if constructor.public { "pub " } else { "" };
        let name = text(format!("{visibility}{}", constructor.name.name));
        if constructor.fields.is_empty() {
            return name;
        }
        let mut items = Vec::new();
        let mut previous_end = constructor.name.span.end;
        for field in &constructor.fields {
            let comments = self.comments_in(previous_end, field.span.start);
            items.push(Item {
                comments,
                doc: text(format!("{}: {}", field.name.name, type_text(&field.ty))),
            });
            previous_end = field.span.end;
        }
        let dangling = self.comments_in(previous_end, constructor.span.end);
        concat(vec![name, delimited("(", items, dangling, ")")])
    }

    fn const_decl(&mut self, decl: &ConstDecl) -> D {
        let visibility = if decl.public { "pub " } else { "" };
        concat(vec![
            text(format!(
                "{visibility}let {}: {} = ",
                decl.name.name,
                type_text(&decl.ty)
            )),
            self.expr(&decl.value),
        ])
    }

    fn fn_decl(&mut self, decl: &FnDecl) -> D {
        let visibility = if decl.public { "pub " } else { "" };
        let mut items = Vec::new();
        let mut previous_end = decl.name.span.end;
        for param in &decl.params {
            let comments = self.comments_in(previous_end, param.span.start);
            items.push(Item {
                comments,
                doc: text(format!("{}: {}", param.name.name, type_text(&param.ty))),
            });
            previous_end = param.span.end;
        }
        let dangling = self.comments_in(previous_end, decl.return_type.span.start);
        concat(vec![
            text(format!("{visibility}fn {}", decl.name.name)),
            delimited("(", items, dangling, ")"),
            text(format!(" -> {} ", type_text(&decl.return_type))),
            self.block(&decl.body, true),
        ])
    }

    // ----- blocks ----------------------------------------------------------------------------

    /// A block. Function bodies are always on their own lines (`multi_line`); other blocks stay
    /// on one line when they are a single expression that fits.
    fn block(&mut self, block: &Block, multi_line: bool) -> D {
        self.block_parts(block, multi_line).doc(false)
    }

    fn block_parts(&mut self, block: &Block, multi_line: bool) -> BlockDoc {
        let mut entries = Vec::new();
        let mut previous_end = block.span.start;
        let mut has_comments = false;
        for line in &block.lines {
            let span = match line {
                Line::Let { span, .. } => *span,
                Line::Expr(expr) => expr.span,
            };
            let comments = self.comments_in(previous_end, span.start);
            has_comments |= !comments.is_empty();
            let doc = match line {
                Line::Let { name, value, .. } => concat(vec![
                    text(format!("let {} = ", name.name)),
                    self.expr(value),
                ]),
                Line::Expr(expr) => self.expr(expr),
            };
            entries.push(Item { comments, doc });
            previous_end = span.end;
        }
        let comments = self.comments_in(previous_end, block.result.span.start);
        has_comments |= !comments.is_empty();
        let result = self.expr(&block.result);
        let dangling = self.comments_in(block.result.span.end, block.span.end);
        has_comments |= !dangling.is_empty();

        if !multi_line && block.lines.is_empty() && !has_comments {
            return BlockDoc::OneLine(concat(vec![
                text("{"),
                indent(concat(vec![line(), result])),
                line(),
                text("}"),
            ]));
        }
        entries.push(Item {
            comments,
            doc: result,
        });
        BlockDoc::Lines(concat(vec![
            text("{"),
            lines_body(entries, dangling),
            text("}"),
        ]))
    }

    // ----- expressions -----------------------------------------------------------------------

    fn expr(&mut self, expr: &Expr) -> D {
        match &expr.kind {
            ExprKind::Int(digits) => text(canonical_integer(digits)),
            ExprKind::Float(digits) => text(canonical_float(digits)),
            ExprKind::String(parts) => text(self.string(parts)),
            ExprKind::Name(name) => text(name.name.clone()),
            ExprKind::Qualified { module, name } => text(format!("{}::{}", module.name, name.name)),
            ExprKind::Constructor { module, name, args } => {
                let head = match module {
                    Some(module) => format!("{}::{}", module.name, name.name),
                    None => name.name.clone(),
                };
                match args {
                    ConstructorArgs::None => text(head),
                    // `Some(`, the value and `)` stay together: the grammar has no trailing
                    // comma here, so the value breaks inside instead.
                    ConstructorArgs::Positional(value) => {
                        concat(vec![text(format!("{head}(")), self.expr(value), text(")")])
                    }
                    ConstructorArgs::Fields { base, fields } => {
                        let mut items = Vec::new();
                        let mut previous_end = name.span.end;
                        if let Some(base) = base {
                            let comments = self.comments_in(previous_end, base.span.start);
                            let doc = concat(vec![text(".."), self.expr(base)]);
                            items.push(Item { comments, doc });
                            previous_end = base.span.end;
                        }
                        for field in fields {
                            let comments = self.comments_in(previous_end, field.span.start);
                            let doc = concat(vec![
                                text(format!("{}: ", field.name.name)),
                                self.expr(&field.value),
                            ]);
                            items.push(Item { comments, doc });
                            previous_end = field.span.end;
                        }
                        let dangling = self.comments_in(previous_end, expr.span.end);
                        concat(vec![text(head), delimited("(", items, dangling, ")")])
                    }
                }
            }
            ExprKind::List { .. } => group(self.list_inner(expr)),
            ExprKind::Lambda { params, body } => {
                let head = lambda_head(params);
                concat(vec![head, self.block(body, false)])
            }
            ExprKind::Match { subjects, arms } => self.match_expr(expr, subjects, arms),
            ExprKind::Call { callee, args } => self.call(expr, callee, args),
            ExprKind::Field { target, field } => {
                concat(vec![self.expr(target), text(format!(".{}", field.name))])
            }
            ExprKind::Try(inner) => concat(vec![self.expr(inner), text("?")]),
            ExprKind::Unary { op, operand } => {
                let symbol = match op {
                    UnaryOp::Not => "not ",
                    UnaryOp::Negate => "-",
                };
                concat(vec![text(symbol), self.expr(operand)])
            }
            // Operators never start or end a line: a line break there would end the line of a
            // block. A long expression is split with `let`s.
            ExprKind::Binary { op, left, right } => concat(vec![
                self.expr(left),
                text(format!(" {} ", op.symbol())),
                self.expr(right),
            ]),
            ExprKind::Group(inner) => concat(vec![text("("), self.expr(inner), text(")")]),
            ExprKind::Error => text(""),
        }
    }

    /// `[a, b, ..rest]`, without its group.
    fn list_inner(&mut self, expr: &Expr) -> D {
        let ExprKind::List { items, rest } = &expr.kind else {
            unreachable!("list_inner() is only called on lists");
        };
        let mut entries = Vec::new();
        let mut previous_end = expr.span.start;
        for item in items {
            let comments = self.comments_in(previous_end, item.span.start);
            entries.push(Item {
                comments,
                doc: self.expr(item),
            });
            previous_end = item.span.end;
        }
        if let Some(rest) = rest {
            let comments = self.comments_in(previous_end, rest.span.start);
            entries.push(Item {
                comments,
                doc: concat(vec![text(".."), self.expr(rest)]),
            });
            previous_end = rest.span.end;
        }
        let dangling = self.comments_in(previous_end, expr.span.end);
        delimited_inner("[", entries, dangling, "]")
    }

    fn match_expr(&mut self, expr: &Expr, subjects: &[Expr], arms: &[Arm]) -> D {
        let mut head = vec![text("match ")];
        for (index, subject) in subjects.iter().enumerate() {
            if index > 0 {
                head.push(text(", "));
            }
            head.push(self.expr(subject));
        }
        head.push(text(" {"));
        let mut entries = Vec::new();
        let mut previous_end = subjects.last().map_or(expr.span.start, |s| s.span.end);
        for arm in arms {
            let comments = self.comments_in(previous_end, arm.span.start);
            let doc = self.arm(arm);
            entries.push(Item { comments, doc });
            previous_end = arm.span.end;
        }
        let dangling = self.comments_in(previous_end, expr.span.end);
        head.push(lines_body(entries, dangling));
        head.push(text("}"));
        concat(head)
    }

    fn arm(&mut self, arm: &Arm) -> D {
        let mut parts = Vec::new();
        for (index, pattern) in arm.patterns.iter().enumerate() {
            if index > 0 {
                parts.push(text(", "));
            }
            parts.push(self.pattern(pattern));
        }
        parts.push(text(" -> "));
        parts.push(match &arm.body {
            ArmBody::Expr(body) => self.expr(body),
            ArmBody::Block(block) => self.block(block, true),
        });
        concat(parts)
    }

    /// A call. When the last argument is a lambda or a list, the call keeps it on the line of
    /// its `(` if the other arguments fit there, and breaks the lambda's body or the list
    /// instead of the arguments.
    fn call(&mut self, expr: &Expr, callee: &Expr, args: &[Expr]) -> D {
        let callee_doc = self.expr(callee);
        let mut items = Vec::new();
        let mut previous_end = callee.span.end;
        let mut has_comments = false;
        // The last argument broken on its own lines, when it can be kept after the `(`.
        let mut hugged = None;
        for (index, arg) in args.iter().enumerate() {
            let comments = self.comments_in(previous_end, arg.span.start);
            has_comments |= !comments.is_empty();
            let doc = match &arg.kind {
                ExprKind::Lambda { params, body } if index + 1 == args.len() => {
                    let head = lambda_head(params);
                    let body = self.block_parts(body, false);
                    hugged = Some(concat(vec![head.clone(), body.doc(true)]));
                    concat(vec![head, body.doc(false)])
                }
                ExprKind::List { .. } if index + 1 == args.len() => {
                    let inner = self.list_inner(arg);
                    hugged = Some(broken_group(inner.clone()));
                    group(inner)
                }
                _ => self.expr(arg),
            };
            items.push(Item { comments, doc });
            previous_end = arg.span.end;
        }
        let dangling = self.comments_in(previous_end, expr.span.end);
        has_comments |= !dangling.is_empty();

        let others_flat = items
            .iter()
            .take(items.len().saturating_sub(1))
            .all(|item| !is_hard(&item.doc));
        if let (Some(hugged), false, true) = (hugged, has_comments, others_flat) {
            let mut prefix = vec![text("(")];
            for item in &items[..items.len() - 1] {
                prefix.push(item.doc.clone());
                prefix.push(text(", "));
            }
            let prefix = concat(prefix);
            let last = items[items.len() - 1].doc.clone();
            let expanded = delimited_inner("(", items, Vec::new(), ")");
            return concat(vec![
                callee_doc,
                choice(vec![
                    concat(vec![prefix.clone(), last, text(")")]),
                    concat(vec![prefix, hugged, text(")")]),
                    broken_group(expanded),
                ]),
            ]);
        }
        concat(vec![callee_doc, delimited("(", items, dangling, ")")])
    }

    fn string(&mut self, parts: &[StringPart]) -> String {
        let mut out = String::from("\"");
        for part in parts {
            match part {
                StringPart::Text(value) => escape_into(&mut out, value),
                StringPart::Interpolation(expr) => {
                    out.push('{');
                    out.push_str(&print_flat(&self.expr(expr)));
                    out.push('}');
                }
            }
        }
        out.push('"');
        out
    }

    // ----- patterns --------------------------------------------------------------------------

    fn pattern(&mut self, pattern: &Pattern) -> D {
        match &pattern.kind {
            PatternKind::Wildcard => text("_"),
            PatternKind::Bind(name) => text(name.name.clone()),
            PatternKind::Int(digits) => match digits.strip_prefix('-') {
                Some(positive) => text(format!("-{}", canonical_integer(positive))),
                None => text(canonical_integer(digits)),
            },
            PatternKind::String(value) => {
                let mut out = String::from("\"");
                escape_into(&mut out, value);
                out.push('"');
                text(out)
            }
            PatternKind::Constructor { module, name, args } => {
                let head = match module {
                    Some(module) => format!("{}::{}", module.name, name.name),
                    None => name.name.clone(),
                };
                match args {
                    PatternArgs::None => text(head),
                    PatternArgs::Positional(inner) => concat(vec![
                        text(format!("{head}(")),
                        self.pattern(inner),
                        text(")"),
                    ]),
                    PatternArgs::Fields(fields) => {
                        let mut items = Vec::new();
                        let mut previous_end = name.span.end;
                        for field in fields {
                            let comments = self.comments_in(previous_end, field.span.start);
                            let doc = concat(vec![
                                text(format!("{}: ", field.name.name)),
                                self.pattern(&field.pattern),
                            ]);
                            items.push(Item { comments, doc });
                            previous_end = field.span.end;
                        }
                        let dangling = self.comments_in(previous_end, pattern.span.end);
                        concat(vec![text(head), delimited("(", items, dangling, ")")])
                    }
                }
            }
            PatternKind::List { items, rest } => {
                let mut entries = Vec::new();
                let mut previous_end = pattern.span.start;
                for item in items {
                    let comments = self.comments_in(previous_end, item.span.start);
                    entries.push(Item {
                        comments,
                        doc: self.pattern(item),
                    });
                    previous_end = item.span.end;
                }
                if let Some(rest) = rest {
                    let comments = self.comments_in(previous_end, rest.span.start);
                    entries.push(Item {
                        comments,
                        doc: concat(vec![text(".."), self.pattern(rest)]),
                    });
                    previous_end = rest.span.end;
                }
                let dangling = self.comments_in(previous_end, pattern.span.end);
                delimited("[", entries, dangling, "]")
            }
            PatternKind::Error => text(""),
        }
    }
}

/// How a block is laid out: on one line when it fits, or always on its own lines.
enum BlockDoc {
    OneLine(D),
    Lines(D),
}

impl BlockDoc {
    /// The block; `forced` puts a block that could be on one line on its own lines.
    fn doc(&self, forced: bool) -> D {
        match self {
            BlockDoc::OneLine(inner) if forced => broken_group(inner.clone()),
            BlockDoc::OneLine(inner) => group(inner.clone()),
            BlockDoc::Lines(doc) => doc.clone(),
        }
    }
}

/// `fn(a, _) `, the start of a lambda. Lambda parameters stay on one line: the grammar has no
/// trailing comma there.
fn lambda_head(params: &[LambdaParam]) -> D {
    let names: Vec<&str> = params
        .iter()
        .map(|param| match param {
            LambdaParam::Name(name) => name.name.as_str(),
            LambdaParam::Ignored(_) => "_",
        })
        .collect();
    text(format!("fn({}) ", names.join(", ")))
}

/// The lines of a block, a `match` or a type, each on its own line one level deeper, followed
/// by the line break before the closing `}`.
fn lines_body(entries: Vec<Item>, dangling: Vec<D>) -> D {
    let mut inner = Vec::new();
    for entry in entries {
        for comment in entry.comments {
            inner.push(hardline());
            inner.push(comment);
        }
        inner.push(hardline());
        inner.push(entry.doc);
    }
    for comment in dangling {
        inner.push(hardline());
        inner.push(comment);
    }
    concat(vec![indent(concat(inner)), hardline()])
}

/// A list between `open` and `close`: on one line when it fits, otherwise one item per line
/// with a trailing comma.
fn delimited(open: &str, items: Vec<Item>, dangling: Vec<D>, close: &str) -> D {
    group(delimited_inner(open, items, dangling, close))
}

fn delimited_inner(open: &str, items: Vec<Item>, dangling: Vec<D>, close: &str) -> D {
    if items.is_empty() && dangling.is_empty() {
        return text(format!("{open}{close}"));
    }
    let has_items = !items.is_empty();
    let mut inner = vec![softline()];
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            inner.push(text(","));
            inner.push(line());
        }
        for comment in item.comments {
            inner.push(comment);
            inner.push(hardline());
        }
        inner.push(item.doc);
    }
    if has_items {
        inner.push(if_broken(","));
    }
    for (index, comment) in dangling.into_iter().enumerate() {
        if has_items || index > 0 {
            inner.push(hardline());
        }
        inner.push(comment);
    }
    concat(vec![
        text(open),
        indent(concat(inner)),
        softline(),
        text(close),
    ])
}

/// A type, always on one line: the grammar has no trailing comma in type arguments.
fn type_text(ty: &TypeExpr) -> String {
    match &ty.kind {
        TypeExprKind::Named { name, args } => {
            if args.is_empty() {
                name.name.clone()
            } else {
                let args: Vec<String> = args.iter().map(type_text).collect();
                format!("{}({})", name.name, args.join(", "))
            }
        }
        TypeExprKind::Function { params, ret } => {
            let params: Vec<String> = params.iter().map(type_text).collect();
            format!("fn({}) -> {}", params.join(", "), type_text(ret))
        }
        TypeExprKind::Error => String::new(),
    }
}

/// `1000000.5` as `1_000_000.5`.
fn canonical_float(digits: &str) -> String {
    match digits.split_once('.') {
        Some((integer, fraction)) => format!("{}.{fraction}", canonical_integer(integer)),
        None => canonical_integer(digits),
    }
}

/// Writes string text with the escapes it needs (SPEC 2.6). A tab is written `\t`, since files
/// have no tabs.
fn escape_into(out: &mut String, value: &str) {
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
}
