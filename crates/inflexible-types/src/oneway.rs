//! The "one way" rules that need the resolved names and the method each call resolves to
//! (decision 0021). They run after the type checker, on the syntax tree of one module:
//!
//! - nothing may be left over (SPEC 1): a private function or constant that no public
//!   declaration of its module reaches, and an import that nothing uses, are errors;
//! - a lambda whose body only passes its parameters on, in order, is the function it calls
//!   (SPEC 4.8): `fn(n) { n.toString() }` is `int::toString`;
//! - a `match` arm that only rebuilds the failure it matched (`Err(e) -> Err(e)`, `None -> None`)
//!   is `?` (SPEC 5.6);
//! - a `match` whose every arm matches the same expression again is one `match` with several
//!   subjects (SPEC 5.3);
//! - `{n.toString()}` is `{n}`: interpolation already calls `toString` (SPEC 2.6);
//! - a function whose body only passes its parameters, in order, to a constructor of its
//!   module's type is that constructor (SPEC 4.6): `point::new(x, y)` is `point::Point(x: x,
//!   y: y)` with a `pub` constructor.
//!
//! Unused parameters, `let`s and pattern bindings, and shadowing, are reported by the resolver,
//! which has the scopes.

use std::collections::{HashMap, HashSet, VecDeque};

use inflexible_syntax::ast::{
    self, ArmBody, ConstructorArgs, Expr, ExprKind, Ident, LambdaParam, PatternArgs, PatternKind,
    StringPart, TypeExpr, TypeExprKind,
};
use inflexible_syntax::{Diagnostic, Span};

use crate::ir::{ConstId, ConstantDef, CtorId, FunctionDef, FunctionId};
use crate::loader::{ImportTarget, ParsedModule};
use crate::resolve::{ModuleSymbols, NameRef, Names};
use crate::stdlib;
use crate::typeck::{MethodTarget, MethodTargets};

/// What the rules need to know about the program.
pub(crate) struct Input<'a> {
    pub modules: &'a [ParsedModule],
    pub symbols: &'a [ModuleSymbols],
    pub names: &'a [Names],
    pub method_targets: &'a [MethodTargets],
    /// The `toString` each interpolation of a value that is not a `String` calls.
    pub interpolations: &'a [MethodTargets],
    pub functions: &'a [FunctionDef],
    pub constants: &'a [ConstantDef],
    /// Prelude constructor ids, by name.
    pub prelude: &'a HashMap<String, CtorId>,
}

/// A top-level declaration of a project module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Decl {
    Function(FunctionId),
    Constant(ConstId),
}

/// The declarations of one module, in source order, with the declarations of the same module
/// each one uses.
struct Usage<'a> {
    decls: Vec<(Decl, &'a Ident, bool)>,
    graph: HashMap<Decl, HashSet<Decl>>,
    /// Something did not resolve: nothing is reported as unused.
    unresolved: bool,
}

/// Checks the rules on every module without syntax errors. Returns the errors of each module,
/// by module index.
pub(crate) fn check(input: &Input) -> Vec<Vec<Diagnostic>> {
    let mut errors = vec![Vec::new(); input.modules.len()];
    let mut usages = Vec::new();
    // Private declarations named from another module: that is an error of its own (already
    // reported), so they are not reported as unused too.
    let mut external: HashSet<Decl> = HashSet::new();
    for (m, module) in input.modules.iter().enumerate() {
        if module.has_syntax_errors {
            continue;
        }
        let mut walker = Walker {
            input,
            m,
            module,
            names: &input.names[m],
            method_targets: &input.method_targets[m],
            interpolations: &input.interpolations[m],
            diagnostics: Vec::new(),
            uses: HashSet::new(),
            external: &mut external,
            prefixes: HashSet::new(),
            unresolved: false,
        };
        let usage = walker.walk_module();
        if !usage.unresolved {
            walker.unused_imports();
        }
        errors[m] = walker.diagnostics;
        usages.push((m, usage));
    }
    for (m, usage) in usages {
        if !usage.unresolved {
            unused_declarations(&usage, &external, &mut errors[m]);
        }
    }
    errors
}

/// A private declaration that no public declaration of its module reaches, directly or through
/// other declarations.
fn unused_declarations(usage: &Usage, external: &HashSet<Decl>, errors: &mut Vec<Diagnostic>) {
    let Usage { decls, graph, .. } = usage;
    let mut reached: HashSet<Decl> = HashSet::new();
    let mut queue: VecDeque<Decl> = VecDeque::new();
    for &(decl, _, public) in decls {
        if (public || external.contains(&decl)) && reached.insert(decl) {
            queue.push_back(decl);
        }
    }
    while let Some(decl) = queue.pop_front() {
        for &next in graph.get(&decl).into_iter().flatten() {
            if reached.insert(next) {
                queue.push_back(next);
            }
        }
    }
    for &(decl, ident, _) in decls {
        if reached.contains(&decl) {
            continue;
        }
        let kind = match decl {
            Decl::Function(_) => "function",
            Decl::Constant(_) => "constant",
        };
        let user = decls.iter().find(|(other, _, _)| {
            *other != decl && graph.get(other).is_some_and(|uses| uses.contains(&decl))
        });
        let name = &ident.name;
        let diagnostic = match user {
            None => Diagnostic::new(format!("{kind} `{name}` is never used"), ident.span)
                .with_label("never used")
                .with_help("remove it, or use it"),
            Some((_, user, _)) => Diagnostic::new(
                format!(
                    "{kind} `{name}` is only used by `{}`, which is never used",
                    user.name
                ),
                ident.span,
            )
            .with_label("only used by unused code")
            .with_secondary(user.span, "never used")
            .with_help(format!(
                "remove both, or use `{}` from a `pub` declaration",
                user.name
            )),
        };
        errors.push(diagnostic);
    }
}

struct Walker<'a, 'x> {
    input: &'a Input<'a>,
    /// The index of the module walked.
    m: usize,
    module: &'a ParsedModule,
    names: &'a Names,
    method_targets: &'a MethodTargets,
    interpolations: &'a MethodTargets,
    diagnostics: Vec<Diagnostic>,
    /// Declarations of this module used by the declaration being walked.
    uses: HashSet<Decl>,
    /// Private declarations of other modules named here.
    external: &'x mut HashSet<Decl>,
    /// Module names written as a prefix (`list::range`, `shape::Circle(...)`).
    prefixes: HashSet<&'a str>,
    /// A name, prefix or method call did not resolve (its error is already reported).
    unresolved: bool,
}

impl<'a> Walker<'a, '_> {
    /// Walks every declaration, applying the rules on expressions, and returns what each uses.
    fn walk_module(&mut self) -> Usage<'a> {
        let input = self.input;
        let module = self.module;
        let symbols = &input.symbols[self.m];
        let mut decls = Vec::new();
        let mut graph = HashMap::new();
        for decl in &module.ast.consts {
            let Some(&(id, public)) = symbols.constants.get(&decl.name.name) else {
                continue;
            };
            if input.constants[id as usize].span != decl.span {
                // A second declaration with the same name (already reported).
                continue;
            }
            self.expr(&decl.value);
            let key = Decl::Constant(id);
            decls.push((key, &decl.name, public));
            graph.insert(key, std::mem::take(&mut self.uses));
        }
        for decl in &module.ast.functions {
            let Some(&(id, public)) = symbols.functions.get(&decl.name.name) else {
                continue;
            };
            if input.functions[id as usize].span != decl.span {
                continue;
            }
            self.forwarding_constructor(decl);
            self.block(&decl.body);
            let key = Decl::Function(id);
            decls.push((key, &decl.name, public));
            graph.insert(key, std::mem::take(&mut self.uses));
        }
        Usage {
            decls,
            graph,
            unresolved: self.unresolved,
        }
    }

    fn text(&self, span: Span) -> &'a str {
        self.module
            .source
            .text()
            .get(span.start as usize..span.end as usize)
            .unwrap_or("")
    }

    /// Source text to quote in a message, or `None` when it is too long.
    fn quote(&self, span: Span) -> Option<&'a str> {
        let text = self.text(span);
        (text.len() <= 40 && !text.contains('\n')).then_some(text)
    }

    fn is_own(&self, module: crate::ir::ModuleId) -> bool {
        module as usize == self.m
    }

    // ----- Walking ----------------------------------------------------------------------------

    fn block(&mut self, block: &'a ast::Block) {
        for line in &block.lines {
            match line {
                ast::Line::Let { value, .. } => self.expr(value),
                ast::Line::Expr(expr) => self.expr(expr),
            }
        }
        self.expr(&block.result);
    }

    fn expr(&mut self, expr: &'a Expr) {
        match &expr.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Error => {}
            ExprKind::String(parts) => {
                for part in parts {
                    if let StringPart::Interpolation(inner) = part {
                        self.interpolated(inner, parts.len() == 1);
                        self.expr(inner);
                    }
                }
            }
            ExprKind::Name(ident) => self.name(ident),
            ExprKind::Qualified { module, name } => self.qualified(module, name),
            ExprKind::Constructor { module, args, .. } => {
                if let Some(module) = module {
                    self.prefix(module);
                }
                match args {
                    ConstructorArgs::None => {}
                    ConstructorArgs::Positional(value) => self.expr(value),
                    ConstructorArgs::Fields { base, fields } => {
                        if let Some(base) = base {
                            self.expr(base);
                        }
                        for field in fields {
                            self.expr(&field.value);
                        }
                    }
                }
            }
            ExprKind::List { items, rest } => {
                for item in items {
                    self.expr(item);
                }
                if let Some(rest) = rest {
                    self.expr(rest);
                }
            }
            ExprKind::Lambda { params, body } => {
                self.forwarding(params, body, expr.span);
                self.block(body);
            }
            ExprKind::Match { subjects, arms } => {
                self.propagation(arms);
                self.nesting(subjects, arms);
                for subject in subjects {
                    self.expr(subject);
                }
                for arm in arms {
                    for pattern in &arm.patterns {
                        self.pattern(pattern);
                    }
                    match &arm.body {
                        ArmBody::Expr(body) => self.expr(body),
                        ArmBody::Block(body) => self.block(body),
                    }
                }
            }
            ExprKind::Call { callee, args } => {
                if let ExprKind::Field { target, field } = &callee.kind {
                    self.method(field);
                    self.expr(target);
                } else {
                    self.expr(callee);
                }
                for arg in args {
                    self.expr(arg);
                }
            }
            ExprKind::Field { target, .. } => self.expr(target),
            ExprKind::Try(inner) | ExprKind::Group(inner) => self.expr(inner),
            ExprKind::Unary { operand, .. } => self.expr(operand),
            ExprKind::Binary { left, right, .. } => {
                self.expr(left);
                self.expr(right);
            }
        }
    }

    fn pattern(&mut self, pattern: &'a ast::Pattern) {
        match &pattern.kind {
            // A prefix on a constructor in a pattern is an error (decision 0028): it uses no
            // import.
            PatternKind::Constructor { args, .. } => match args {
                PatternArgs::None => {}
                PatternArgs::Positional(inner) => self.pattern(inner),
                PatternArgs::Fields(fields) => {
                    for field in fields {
                        self.pattern(&field.pattern);
                    }
                }
            },
            PatternKind::List { items, .. } => {
                for item in items {
                    self.pattern(item);
                }
            }
            _ => {}
        }
    }

    /// A name without prefix: a local, or a function or constant of this module.
    fn name(&mut self, ident: &Ident) {
        let input = self.input;
        match self.names.get(&ident.span) {
            Some(&NameRef::Function(id)) if self.is_own(input.functions[id as usize].module) => {
                self.uses.insert(Decl::Function(id));
            }
            Some(&NameRef::Constant(id)) if self.is_own(input.constants[id as usize].module) => {
                self.uses.insert(Decl::Constant(id));
            }
            Some(_) => {}
            None => self.unresolved = true,
        }
    }

    /// `receiver.name(...)`: a method of this module uses its declaration.
    fn method(&mut self, name: &Ident) {
        let input = self.input;
        match self.method_targets.get(&name.span) {
            Some(&MethodTarget::Function(id)) => {
                if self.is_own(input.functions[id as usize].module) {
                    self.uses.insert(Decl::Function(id));
                } else {
                    self.external.insert(Decl::Function(id));
                }
            }
            Some(_) => {}
            None => self.unresolved = true,
        }
    }

    /// `{value}`: the `toString` the interpolation calls is used like a method call, and an
    /// explicit `.toString()` as the last call is a second spelling of the same text.
    fn interpolated(&mut self, value: &'a Expr, single: bool) {
        if let Some(&MethodTarget::Function(id)) = self.interpolations.get(&value.span) {
            if self.is_own(self.input.functions[id as usize].module) {
                self.uses.insert(Decl::Function(id));
            } else {
                self.external.insert(Decl::Function(id));
            }
        }
        // A string that is only `{n.toString()}` is already an error of its own, whose fix
        // (`n.toString()`) is right.
        if single {
            return;
        }
        let ExprKind::Call { callee, args } = &strip(value).kind else {
            return;
        };
        let ExprKind::Field { target, field } = &callee.kind else {
            return;
        };
        if field.name != "toString" || !args.is_empty() {
            return;
        }
        if !matches!(
            self.method_targets.get(&field.span),
            Some(MethodTarget::Native(_) | MethodTarget::Function(_))
        ) {
            return;
        }
        let help = match self.quote(strip(target).span) {
            Some(text) => format!("write `{{{text}}}` (SPEC 2.6)"),
            None => "remove `.toString()` (SPEC 2.6)".to_string(),
        };
        self.diagnostics.push(
            Diagnostic::new("interpolation already calls `toString`", field.span)
                .with_label("called by the interpolation too")
                .with_help(help),
        );
    }

    /// `module::name`: the prefix uses an import, and a private name of another module is
    /// already an error.
    fn qualified(&mut self, module: &'a Ident, name: &Ident) {
        self.prefix(module);
        let target = self.module.imports.iter().find(|i| i.name == module.name);
        if let Some(ImportTarget::Project(index)) = target.map(|i| i.target) {
            let symbols = &self.input.symbols[index];
            if let Some(&(id, _)) = symbols.functions.get(&name.name) {
                self.external.insert(Decl::Function(id));
            } else if let Some(&(id, _)) = symbols.constants.get(&name.name) {
                self.external.insert(Decl::Constant(id));
            }
        }
    }

    fn prefix(&mut self, module: &'a Ident) {
        if self.module.imports.iter().any(|i| i.name == module.name) {
            self.prefixes.insert(&module.name);
        } else if stdlib::module(&module.name).is_none() {
            // Stdlib modules need no import (decision 0028); any other prefix without an
            // import is an error already reported.
            self.unresolved = true;
        }
    }

    // ----- Nothing left over (SPEC 1) ---------------------------------------------------------

    /// An import whose module is never written as a prefix and whose type is never named.
    fn unused_imports(&mut self) {
        let ast = &self.module.ast;
        let mut types: HashSet<&str> = HashSet::new();
        if let Some(decl) = &ast.type_decl {
            for field in decl.constructors.iter().flat_map(|c| &c.fields) {
                type_names(&field.ty, &mut types);
            }
        }
        for decl in &ast.consts {
            type_names(&decl.ty, &mut types);
        }
        for decl in &ast.functions {
            for param in &decl.params {
                type_names(&param.ty, &mut types);
            }
            type_names(&decl.return_type, &mut types);
        }
        for (import, resolved) in ast.imports.iter().zip(&self.module.imports) {
            let used = self.prefixes.contains(resolved.name.as_str())
                || match resolved.target {
                    ImportTarget::Invalid => true,
                    ImportTarget::Project(index) => self.input.modules[index]
                        .ast
                        .type_decl
                        .as_ref()
                        .is_some_and(|decl| types.contains(decl.name.name.as_str())),
                };
            if !used {
                self.diagnostics.push(
                    Diagnostic::new(
                        format!("`{}` is imported but never used", import.path_text()),
                        import.span,
                    )
                    .with_label("never used")
                    .with_help(
                        "remove this import (method calls and constructors in patterns need no import, SPEC 4.3)",
                    ),
                );
            }
        }
    }

    // ----- Forwarding lambdas (SPEC 4.8) ------------------------------------------------------

    /// `fn(x) { f(x) }` is `f`, `fn(n) { n.toString() }` is `int::toString` and
    /// `fn(x) { counter.step(x) }` is `counter.step`: the body is only a call that receives the
    /// lambda's parameters, all of them and in order.
    fn forwarding(&mut self, params: &[LambdaParam], body: &'a ast::Block, span: Span) {
        if !body.lines.is_empty() {
            return;
        }
        let ExprKind::Call { callee, args } = &strip(&body.result).kind else {
            return;
        };
        let mut spans = Vec::with_capacity(params.len());
        for param in params {
            match param {
                LambdaParam::Name(ident) => spans.push(ident.span),
                LambdaParam::Ignored(_) => return,
            }
        }
        let input = self.input;
        let names = self.names;
        let is_param = |expr: &Expr, param: Span| {
            matches!(&strip(expr).kind, ExprKind::Name(ident)
                if names.get(&ident.span) == Some(&NameRef::Local(param)))
        };
        let passes = |args: &[Expr], params: &[Span]| {
            args.len() == params.len() && args.iter().zip(params).all(|(a, p)| is_param(a, *p))
        };
        let callee = strip(callee);
        let (function, import) = match &callee.kind {
            ExprKind::Name(ident) | ExprKind::Qualified { name: ident, .. } => {
                if !passes(args, &spans) {
                    return;
                }
                let function = match names.get(&ident.span) {
                    Some(&NameRef::Function(id)) if !input.functions[id as usize].method => {
                        self.text(callee.span).to_string()
                    }
                    Some(&NameRef::Native(id)) if !stdlib::native_function(id).method => {
                        self.text(callee.span).to_string()
                    }
                    Some(NameRef::Local(binding)) if !spans.contains(binding) => {
                        self.text(callee.span).to_string()
                    }
                    _ => return,
                };
                (function, None)
            }
            ExprKind::Field { target, field } => match self.method_targets.get(&field.span) {
                Some(MethodTarget::Field) => {
                    if !passes(args, &spans) || !self.fixed_receiver(target, &spans) {
                        return;
                    }
                    (self.text(callee.span).to_string(), None)
                }
                Some(&MethodTarget::Native(id)) => {
                    let Some((first, rest)) = spans.split_first() else {
                        return;
                    };
                    if !is_param(target, *first) || !passes(args, rest) {
                        return;
                    }
                    // Stdlib modules need no import (decision 0028).
                    let module = stdlib::MODULES[id.module as usize].name;
                    let function = format!("{module}::{}", stdlib::native_function(id).name);
                    (function, None)
                }
                Some(&MethodTarget::Function(id)) => {
                    let Some((first, rest)) = spans.split_first() else {
                        return;
                    };
                    if !is_param(target, *first) || !passes(args, rest) {
                        return;
                    }
                    let def = &input.functions[id as usize];
                    let owner = def.module as usize;
                    if owner == self.m {
                        (def.name.clone(), None)
                    } else {
                        let owner_module = &input.modules[owner];
                        let imported =
                            self.module.imports.iter().any(
                                |i| matches!(i.target, ImportTarget::Project(m) if m == owner),
                            );
                        let function = format!("{}::{}", owner_module.name(), def.name);
                        (function, (!imported).then(|| owner_module.path.clone()))
                    }
                }
                None => return,
            },
            _ => return,
        };
        let help = match import {
            Some(module) => {
                format!("pass `{function}` directly, and add `import {module}` (SPEC 4.8)")
            }
            None => format!("pass `{function}` directly (SPEC 4.8)"),
        };
        self.diagnostics.push(
            Diagnostic::new(
                format!("this lambda only passes its parameters on to `{function}`"),
                span,
            )
            .with_label(format!("the same as `{function}`"))
            .with_help(help),
        );
    }

    /// Whether `expr` is a value that does not depend on the lambda's parameters and costs
    /// nothing to evaluate: a name or a chain of field reads (`counter`, `game.rules`).
    fn fixed_receiver(&self, expr: &Expr, params: &[Span]) -> bool {
        match &strip(expr).kind {
            ExprKind::Name(ident) => match self.names.get(&ident.span) {
                Some(NameRef::Local(binding)) => !params.contains(binding),
                Some(_) => true,
                None => false,
            },
            ExprKind::Qualified { .. } => true,
            ExprKind::Field { target, .. } => self.fixed_receiver(target, params),
            _ => false,
        }
    }

    // ----- Functions that only build a value (SPEC 4.6) ---------------------------------------

    /// `pub fn new(x: Int, y: Int) -> Point { Point(x: x, y: y) }` and `pub fn empty() -> Tree {
    /// Leaf }`: the body is only a constructor of the module's type, and each field is given
    /// the parameter in the same position, all of them. The constructor is the one way to build
    /// that value: `pub` when other modules need it (decision 0029). This mirrors forwarding
    /// lambdas (SPEC 4.8).
    fn forwarding_constructor(&mut self, decl: &'a ast::FnDecl) {
        let body = &decl.body;
        if !body.lines.is_empty() {
            return;
        }
        let ExprKind::Constructor {
            module: None,
            name,
            args,
        } = &strip(&body.result).kind
        else {
            return;
        };
        let symbols = &self.input.symbols[self.m];
        let Some(ty) = &symbols.ty else {
            return;
        };
        let Some(&ctor) = ty.constructors.get(&name.name) else {
            return;
        };
        if self.names.get(&name.span) != Some(&NameRef::Constructor(ctor)) {
            return;
        }
        let declared = self
            .module
            .ast
            .type_decl
            .as_ref()
            .and_then(|decl| decl.constructors.iter().find(|c| c.name.name == name.name))
            .map_or(0, |c| c.fields.len());
        let names = self.names;
        let forwards = match args {
            ConstructorArgs::None => decl.params.is_empty(),
            ConstructorArgs::Fields { base: None, fields } => {
                fields.len() == decl.params.len()
                    && fields.len() == declared
                    && fields.iter().zip(&decl.params).all(|(field, param)| {
                        matches!(&strip(&field.value).kind, ExprKind::Name(ident)
                            if names.get(&ident.span) == Some(&NameRef::Local(param.name.span)))
                    })
            }
            _ => false,
        };
        if !forwards {
            return;
        }
        let constructor = &name.name;
        let written = match args {
            ConstructorArgs::Fields { fields, .. } => {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|f| format!("{}: ...", f.name.name))
                    .collect();
                format!("{constructor}({})", fields.join(", "))
            }
            _ => constructor.clone(),
        };
        let module = self.module.name();
        let help = if decl.public {
            let mark = if ty.public_constructors.contains(constructor) {
                ""
            } else {
                "mark the constructor `pub` and "
            };
            format!("{mark}call `{module}::{written}` (SPEC 4.6)")
        } else {
            format!("call the constructor directly: `{written}` (SPEC 4.6)")
        };
        self.diagnostics.push(
            Diagnostic::new(
                format!(
                    "`{}` only passes its parameters on to the constructor `{constructor}`",
                    decl.name.name
                ),
                decl.name.span,
            )
            .with_label(format!("the same as `{constructor}`"))
            .with_help(help),
        );
    }

    // ----- Propagating a failure (SPEC 5.6) ---------------------------------------------------

    /// An arm `Err(e) -> Err(e)` or `None -> None`: the failure matched by one of its patterns,
    /// rebuilt unchanged.
    fn propagation(&mut self, arms: &'a [ast::Arm]) {
        let names = self.names;
        let prelude = |name: &str| self.input.prelude.get(name).copied();
        let (Some(err), Some(none)) = (prelude("Err"), prelude("None")) else {
            return;
        };
        let constructor = |ident: &Ident| match names.get(&ident.span) {
            Some(&NameRef::Constructor(id)) => Some(id),
            _ => None,
        };
        for arm in arms {
            let ArmBody::Expr(body) = &arm.body else {
                continue;
            };
            let ExprKind::Constructor {
                module: None,
                name,
                args,
            } = &strip(body).kind
            else {
                continue;
            };
            let Some(ctor) = constructor(name) else {
                continue;
            };
            let propagates = if ctor == none {
                arm.patterns.iter().any(|p| {
                    matches!(&p.kind, PatternKind::Constructor { module: None, name, .. }
                        if constructor(name) == Some(none))
                })
            } else if ctor == err
                && let ConstructorArgs::Positional(value) = args
                && let ExprKind::Name(value) = &strip(value).kind
                && let Some(&NameRef::Local(binding)) = names.get(&value.span)
            {
                arm.patterns.iter().any(|p| {
                    matches!(&p.kind, PatternKind::Constructor {
                        module: None,
                        name,
                        args: PatternArgs::Positional(inner),
                    } if constructor(name) == Some(err)
                        && matches!(&inner.kind, PatternKind::Bind(bound) if bound.span == binding))
                })
            } else {
                false
            };
            if !propagates {
                continue;
            }
            let message = match self.quote(arm.span) {
                Some(text) => format!("the arm `{text}` only propagates the failure"),
                None => "this arm only propagates the failure".to_string(),
            };
            self.diagnostics.push(
                Diagnostic::new(message, arm.span)
                    .with_label("rebuilds the failure it matched")
                    .with_help(
                        "use `?` instead: `let value = subject?` returns the failure from the function and gives the value inside (SPEC 5.6)",
                    ),
            );
        }
    }

    // ----- Redundant nesting (SPEC 5.3) -------------------------------------------------------

    /// Every arm is a `match` on the same expressions, which use nothing the arm's patterns
    /// bind: one `match` with both sets of subjects says the same.
    fn nesting(&mut self, subjects: &'a [Expr], arms: &'a [ast::Arm]) {
        let mut first: Option<&'a [Expr]> = None;
        for arm in arms {
            let ArmBody::Expr(body) = &arm.body else {
                return;
            };
            let ExprKind::Match {
                subjects: inner, ..
            } = &strip(body).kind
            else {
                return;
            };
            match first {
                None => first = Some(inner),
                Some(first) => {
                    if first.len() != inner.len()
                        || !first.iter().zip(inner).all(|(a, b)| same_expr(a, b))
                    {
                        return;
                    }
                }
            }
            let mut bound = HashSet::new();
            for pattern in &arm.patterns {
                pattern_bindings(pattern, &mut bound);
            }
            let mut uses_bound = false;
            for subject in inner {
                visit_names(subject, &mut |ident| {
                    if let Some(NameRef::Local(binding)) = self.names.get(&ident.span)
                        && bound.contains(binding)
                    {
                        uses_bound = true;
                    }
                });
            }
            if uses_bound {
                return;
            }
        }
        let (Some(inner), Some(outer_first), Some(outer_last)) =
            (first, subjects.first(), subjects.last())
        else {
            return;
        };
        let (Some(inner_first), Some(inner_last)) = (inner.first(), inner.last()) else {
            return;
        };
        let inner_span = inner_first.span.to(inner_last.span);
        let outer_span = outer_first.span.to(outer_last.span);
        let inner_text = self.quote(inner_span).unwrap_or("...");
        let outer_text = self.quote(outer_span).unwrap_or("...");
        self.diagnostics.push(
            Diagnostic::new(
                format!("every arm of this `match` matches `{inner_text}` again"),
                inner_span,
            )
            .with_label("the same `match` in every arm")
            .with_secondary(outer_span, "the outer `match`")
            .with_help(format!(
                "write a single `match` with multiple subjects: `match {outer_text}, {inner_text} {{ ... }}` (SPEC 5.3)"
            )),
        );
    }
}

/// `expr` without the parentheses around it.
fn strip(mut expr: &Expr) -> &Expr {
    while let ExprKind::Group(inner) = &expr.kind {
        expr = inner;
    }
    expr
}

/// The type names written in a type expression.
fn type_names<'a>(ty: &'a TypeExpr, out: &mut HashSet<&'a str>) {
    match &ty.kind {
        TypeExprKind::Named { name, args } => {
            out.insert(&name.name);
            for arg in args {
                type_names(arg, out);
            }
        }
        TypeExprKind::Function { params, ret } => {
            for param in params {
                type_names(param, out);
            }
            type_names(ret, out);
        }
        TypeExprKind::Error => {}
    }
}

/// The spans of the names a pattern binds.
fn pattern_bindings(pattern: &ast::Pattern, out: &mut HashSet<Span>) {
    match &pattern.kind {
        PatternKind::Bind(ident) => {
            out.insert(ident.span);
        }
        PatternKind::Constructor { args, .. } => match args {
            PatternArgs::None => {}
            PatternArgs::Positional(inner) => pattern_bindings(inner, out),
            PatternArgs::Fields(fields) => {
                for field in fields {
                    pattern_bindings(&field.pattern, out);
                }
            }
        },
        PatternKind::List { items, rest } => {
            for item in items {
                pattern_bindings(item, out);
            }
            if let Some(rest) = rest {
                pattern_bindings(rest, out);
            }
        }
        PatternKind::Wildcard
        | PatternKind::Int(_)
        | PatternKind::String(_)
        | PatternKind::Error => {}
    }
}

/// Calls `f` on every name without prefix in `expr`.
fn visit_names(expr: &Expr, f: &mut dyn FnMut(&Ident)) {
    match &expr.kind {
        ExprKind::Name(ident) => f(ident),
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Qualified { .. } | ExprKind::Error => {}
        ExprKind::String(parts) => {
            for part in parts {
                if let StringPart::Interpolation(inner) = part {
                    visit_names(inner, f);
                }
            }
        }
        ExprKind::Constructor { args, .. } => match args {
            ConstructorArgs::None => {}
            ConstructorArgs::Positional(value) => visit_names(value, f),
            ConstructorArgs::Fields { base, fields } => {
                if let Some(base) = base {
                    visit_names(base, f);
                }
                for field in fields {
                    visit_names(&field.value, f);
                }
            }
        },
        ExprKind::List { items, rest } => {
            for item in items {
                visit_names(item, f);
            }
            if let Some(rest) = rest {
                visit_names(rest, f);
            }
        }
        ExprKind::Lambda { body, .. } => visit_block_names(body, f),
        ExprKind::Match { subjects, arms } => {
            for subject in subjects {
                visit_names(subject, f);
            }
            for arm in arms {
                match &arm.body {
                    ArmBody::Expr(body) => visit_names(body, f),
                    ArmBody::Block(body) => visit_block_names(body, f),
                }
            }
        }
        ExprKind::Call { callee, args } => {
            visit_names(callee, f);
            for arg in args {
                visit_names(arg, f);
            }
        }
        ExprKind::Field { target, .. } => visit_names(target, f),
        ExprKind::Try(inner) | ExprKind::Group(inner) => visit_names(inner, f),
        ExprKind::Unary { operand, .. } => visit_names(operand, f),
        ExprKind::Binary { left, right, .. } => {
            visit_names(left, f);
            visit_names(right, f);
        }
    }
}

fn visit_block_names(block: &ast::Block, f: &mut dyn FnMut(&Ident)) {
    for line in &block.lines {
        match line {
            ast::Line::Let { value, .. } => visit_names(value, f),
            ast::Line::Expr(expr) => visit_names(expr, f),
        }
    }
    visit_names(&block.result, f);
}

/// Whether two expressions are written the same, apart from spaces, line breaks and
/// parentheses. Lambdas and `match`es are never the same (a nested `match` on them is rare, and
/// telling is not worth the code).
fn same_expr(a: &Expr, b: &Expr) -> bool {
    let (a, b) = (strip(a), strip(b));
    let same_ident = |x: &Ident, y: &Ident| x.name == y.name;
    let all = |xs: &[Expr], ys: &[Expr]| {
        xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| same_expr(x, y))
    };
    match (&a.kind, &b.kind) {
        (ExprKind::Int(x), ExprKind::Int(y)) | (ExprKind::Float(x), ExprKind::Float(y)) => x == y,
        (ExprKind::String(xs), ExprKind::String(ys)) => {
            xs.len() == ys.len()
                && xs.iter().zip(ys).all(|pair| match pair {
                    (StringPart::Text(x), StringPart::Text(y)) => x == y,
                    (StringPart::Interpolation(x), StringPart::Interpolation(y)) => same_expr(x, y),
                    _ => false,
                })
        }
        (ExprKind::Name(x), ExprKind::Name(y)) => same_ident(x, y),
        (
            ExprKind::Qualified { module: m, name: n },
            ExprKind::Qualified {
                module: m2,
                name: n2,
            },
        ) => same_ident(m, m2) && same_ident(n, n2),
        (
            ExprKind::Constructor {
                module: m,
                name: n,
                args: x,
            },
            ExprKind::Constructor {
                module: m2,
                name: n2,
                args: y,
            },
        ) => {
            let same_module = match (m, m2) {
                (None, None) => true,
                (Some(m), Some(m2)) => same_ident(m, m2),
                _ => false,
            };
            same_module
                && same_ident(n, n2)
                && match (x, y) {
                    (ConstructorArgs::None, ConstructorArgs::None) => true,
                    (ConstructorArgs::Positional(x), ConstructorArgs::Positional(y)) => {
                        same_expr(x, y)
                    }
                    (
                        ConstructorArgs::Fields {
                            base: bx,
                            fields: fx,
                        },
                        ConstructorArgs::Fields {
                            base: by,
                            fields: fy,
                        },
                    ) => {
                        let same_base = match (bx, by) {
                            (None, None) => true,
                            (Some(x), Some(y)) => same_expr(x, y),
                            _ => false,
                        };
                        same_base
                            && fx.len() == fy.len()
                            && fx.iter().zip(fy).all(|(x, y)| {
                                same_ident(&x.name, &y.name) && same_expr(&x.value, &y.value)
                            })
                    }
                    _ => false,
                }
        }
        (ExprKind::List { items: x, rest: rx }, ExprKind::List { items: y, rest: ry }) => {
            all(x, y)
                && match (rx, ry) {
                    (None, None) => true,
                    (Some(x), Some(y)) => same_expr(x, y),
                    _ => false,
                }
        }
        (
            ExprKind::Call { callee: c, args: x },
            ExprKind::Call {
                callee: c2,
                args: y,
            },
        ) => same_expr(c, c2) && all(x, y),
        (
            ExprKind::Field {
                target: t,
                field: f,
            },
            ExprKind::Field {
                target: t2,
                field: f2,
            },
        ) => same_ident(f, f2) && same_expr(t, t2),
        (ExprKind::Try(x), ExprKind::Try(y)) => same_expr(x, y),
        (
            ExprKind::Unary { op, operand: x },
            ExprKind::Unary {
                op: op2,
                operand: y,
            },
        ) => op == op2 && same_expr(x, y),
        (
            ExprKind::Binary {
                op,
                left: l,
                right: r,
            },
            ExprKind::Binary {
                op: op2,
                left: l2,
                right: r2,
            },
        ) => op == op2 && same_expr(l, l2) && same_expr(r, r2),
        _ => false,
    }
}
