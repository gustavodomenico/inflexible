//! Checking function bodies: inference by unification inside one top-level function at a time.

use std::collections::{HashMap, HashSet};

use inflexible_syntax::ast::{
    self, ArmBody, BinaryOp, ConstructorArgs, Expr, ExprKind, FnDecl, Ident, LambdaParam,
    PatternArgs, PatternKind, StringPart, UnaryOp,
};
use inflexible_syntax::{Diagnostic, Span};

use num_bigint::BigInt;

use super::convert::plural;
use super::data::{self, Problem, Source};
use super::exhaustive::{self, Pat, Printer};
use super::ty::{FieldInfo, Methods, Type, TypeInfo, builtin};
use super::{Comparable, Env, MethodTarget, holds_capability, holds_function, show_type};
use crate::ir::{ConstId, CtorId, Decoder, FunctionId, NativeId};
use crate::resolve::{NameRef, Names};
use crate::stdlib::{self, MODULES};

/// The type an expression must have, and why (for the error message).
#[derive(Debug, Clone)]
struct Expected {
    ty: Type,
    origin: Origin,
}

impl Expected {
    fn new(ty: Type, origin: Origin) -> Self {
        Self { ty, origin }
    }
}

/// Where an expected type comes from.
#[derive(Debug, Clone)]
enum Origin {
    /// The declared return type of the top-level function `name`.
    Return { name: String, span: Span },
    /// The declared type of the constant `name`.
    Constant { name: String, span: Span },
    /// Argument `index` (from 1, as written) of `callee`, with the declared parameter when it is
    /// in the same file.
    Argument {
        callee: String,
        index: usize,
        param: Option<(String, Span)>,
    },
    /// The receiver of the method `callee`.
    Receiver { callee: String },
    /// A field of a constructor, with its declaration when it is in the same file.
    Field {
        ctor: String,
        field: String,
        decl: Option<Span>,
    },
    /// `..base` in a copy with changes.
    Base,
    /// The first arm of a `match`, at the span of its result.
    FirstArm(Span),
    /// The first element of a list.
    FirstElement(Span),
    /// `..rest` in a list.
    Rest,
    /// A line of a block that is not the last one.
    Discarded,
    /// The result of a lambda passed to `callee` (or written elsewhere).
    LambdaReturn { callee: Option<String> },
    /// An operand of `and`, `or` or `not`.
    Logic(&'static str),
}

/// The function a `?` returns from.
#[derive(Debug, Clone)]
struct ReturnCtx {
    ty: Type,
    /// The return type annotation and the function's name (top-level functions).
    annotation: Option<(Span, String)>,
}

/// A field access or method call on a value whose type is not known yet: checked when it is.
enum Deferred<'a> {
    Field {
        receiver: Type,
        target: &'a Expr,
        field: &'a Ident,
        result: Type,
    },
    Method {
        receiver: Type,
        target: &'a Expr,
        name: &'a Ident,
        args: &'a [Expr],
        span: Span,
        result: Type,
        returns: Vec<ReturnCtx>,
    },
    Try {
        operand: Type,
        target: &'a Expr,
        span: Span,
        result: Type,
        returns: Vec<ReturnCtx>,
    },
    /// `{value}` in a string, whose type is not known yet: a `String`, or a type with a
    /// `toString` the interpolation calls (decision 0029).
    Interpolation {
        ty: Type,
        value: &'a Expr,
        string: &'a Expr,
        single: bool,
    },
    /// A constructor pattern matching a value whose type is not known yet: its constructor is
    /// found from that type (decision 0028). Its sub-patterns were checked against `args`, one
    /// fresh type per sub-pattern as written.
    Pattern {
        subject: Type,
        pattern: &'a ast::Pattern,
        subject_span: Option<Span>,
        args: Vec<Type>,
        /// The span of the `match` the pattern belongs to.
        site: Option<Span>,
    },
}

impl Deferred<'_> {
    fn receiver(&self) -> &Type {
        match self {
            Deferred::Field { receiver, .. } | Deferred::Method { receiver, .. } => receiver,
            Deferred::Try { operand, .. } => operand,
            Deferred::Pattern { subject, .. } => subject,
            Deferred::Interpolation { ty, .. } => ty,
        }
    }
}

/// A function whose signature has type variables, used in the function being checked.
enum Callee {
    Function(FunctionId),
    Native(NativeId),
}

struct Instance {
    callee: Callee,
    /// The fresh variables that stand for the callee's type variables at this use.
    vars: Vec<Type>,
    span: Span,
    name: String,
    /// The span of the whole call, when the function is called right where it is named.
    call: Option<Span>,
}

/// A `match` without errors in its subjects and patterns, checked for exhaustiveness and
/// reachability at the end of the top-level function, when the subjects' types are known.
struct MatchSite<'a> {
    /// The whole `match`.
    span: Span,
    /// From `match` to the last subject.
    head: Span,
    subjects: Vec<Type>,
    arms: &'a [ast::Arm],
}

struct Var {
    value: Option<Type>,
    /// The name of the type variable this one instantiates, to show it while unsolved.
    hint: Option<String>,
}

pub(super) struct Checker<'e, 'a> {
    env: &'e Env<'a>,
    module: usize,
    names: &'a Names,
    source: &'a str,
    pub diagnostics: Vec<Diagnostic>,
    /// What each method call of the module resolved to, by the span of the method's name.
    pub method_targets: HashMap<Span, MethodTarget>,
    /// How each `decode` call of the module reads its type, by the span of the call.
    pub decodes: HashMap<Span, Decoder>,
    /// The constructor of each pattern found from the type it matches, by the span of the
    /// constructor's name (decision 0028).
    pub pattern_ctors: HashMap<Span, CtorId>,
    /// The `toString` each interpolation of a value that is not a `String` calls, by the span of
    /// the interpolated expression (decision 0029).
    pub interpolations: HashMap<Span, MethodTarget>,
    comparable: &'e mut Comparable,

    // State of the top-level declaration being checked.
    current: Option<FunctionId>,
    /// Whether the value being checked is a constant's, where no call may be written.
    in_constant: bool,
    rigid: Vec<String>,
    vars: Vec<Var>,
    bindings: HashMap<Span, Type>,
    returns: Vec<ReturnCtx>,
    deferred: Vec<Deferred<'a>>,
    /// `==` and `!=`: the compared type and the span of the comparison.
    equalities: Vec<(Type, Span)>,
    /// Operands of arithmetic or ordering whose type was not known: they must be `Int` or
    /// `Float`.
    numeric: Vec<(Type, Span, &'static str)>,
    /// `map` calls: what the function returns, the method name and the stdlib module.
    maps: Vec<(Type, Span, &'static str)>,
    instances: Vec<Instance>,
    matches: Vec<MatchSite<'a>>,
    /// The `match` whose patterns are being checked.
    current_match: Option<Span>,
    /// The `match`es with an error in a pattern checked late (deferred): not checked for
    /// missing cases.
    dirty_matches: HashSet<Span>,
    /// Set when unification fails because a type would contain itself.
    infinite: bool,
}

impl<'e, 'a> Checker<'e, 'a> {
    pub fn new(env: &'e Env<'a>, module: usize, comparable: &'e mut Comparable) -> Self {
        let input = env.input;
        Checker {
            env,
            module,
            names: &input.names[module],
            source: input.modules[module].source.text(),
            diagnostics: Vec::new(),
            method_targets: HashMap::new(),
            decodes: HashMap::new(),
            pattern_ctors: HashMap::new(),
            interpolations: HashMap::new(),
            comparable,
            current: None,
            in_constant: false,
            rigid: Vec::new(),
            vars: Vec::new(),
            bindings: HashMap::new(),
            returns: Vec::new(),
            deferred: Vec::new(),
            equalities: Vec::new(),
            numeric: Vec::new(),
            maps: Vec::new(),
            instances: Vec::new(),
            matches: Vec::new(),
            current_match: None,
            dirty_matches: HashSet::new(),
            infinite: false,
        }
    }

    pub fn check_module(&mut self) {
        let input = self.env.input;
        let module = &input.modules[self.module];
        let symbols = &input.symbols[self.module];
        for decl in &module.ast.consts {
            if let Some(&(id, _)) = symbols.constants.get(&decl.name.name)
                && input.constants[id as usize].span == decl.span
            {
                self.check_constant(id, decl);
            }
        }
        for decl in &module.ast.functions {
            if let Some(&(id, _)) = symbols.functions.get(&decl.name.name)
                && input.functions[id as usize].span == decl.span
            {
                self.check_function(id, decl);
            }
        }
    }

    fn begin(&mut self, current: Option<FunctionId>, rigid: Vec<String>) {
        self.current = current;
        self.rigid = rigid;
        self.vars.clear();
        self.bindings.clear();
        self.returns.clear();
        self.deferred.clear();
        self.equalities.clear();
        self.numeric.clear();
        self.maps.clear();
        self.instances.clear();
        self.matches.clear();
    }

    fn check_function(&mut self, id: FunctionId, decl: &'a FnDecl) {
        let env = self.env;
        let Some(scheme) = &env.fn_schemes[id as usize] else {
            return;
        };
        self.begin(Some(id), scheme.vars.clone());
        let rigid: Vec<Type> = (0..scheme.vars.len() as u32).map(Type::Rigid).collect();
        let Type::Fn(params, ret) = scheme.ty.instantiate(&rigid) else {
            return;
        };
        let module = &self.env.input.modules[self.module];
        let entry = if module.is_test() {
            decl.public
        } else {
            decl.name.name == "main"
        };
        for (param, ty) in decl.params.iter().zip(params) {
            // `system: System` in `main` or a test is the form before decision 0029, already
            // reported with its fix: what the body does with it is not reported as well.
            let old_system = entry
                && matches!(ty, Type::Rigid(_))
                && matches!(&param.ty.kind, ast::TypeExprKind::Named { name, args }
                    if name.name == "System" && args.is_empty());
            let ty = if old_system { Type::Error } else { ty };
            self.bindings.insert(param.name.span, ty);
        }
        let annotation = (decl.return_type.span, decl.name.name.clone());
        self.returns.push(ReturnCtx {
            ty: (*ret).clone(),
            annotation: Some(annotation),
        });
        let expected = Expected::new(
            *ret,
            Origin::Return {
                name: decl.name.name.clone(),
                span: decl.return_type.span,
            },
        );
        self.block(&decl.body, Some(&expected));
        self.returns.pop();
        self.finish();
    }

    fn check_constant(&mut self, id: ConstId, decl: &'a ast::ConstDecl) {
        let env = self.env;
        let Some(scheme) = &env.const_schemes[id as usize] else {
            return;
        };
        self.begin(None, scheme.vars.clone());
        let rigid: Vec<Type> = (0..scheme.vars.len() as u32).map(Type::Rigid).collect();
        let expected = Expected::new(
            scheme.ty.instantiate(&rigid),
            Origin::Constant {
                name: decl.name.name.clone(),
                span: decl.ty.span,
            },
        );
        self.in_constant = true;
        self.expr(&decl.value, Some(&expected));
        self.in_constant = false;
        self.finish();
    }

    // ----- Unification ------------------------------------------------------------------------

    fn fresh(&mut self, hint: Option<&str>) -> Type {
        self.vars.push(Var {
            value: None,
            hint: hint.map(str::to_string),
        });
        Type::Var((self.vars.len() - 1) as u32)
    }

    /// Follows solved variables at the top of `ty`.
    fn resolve(&self, ty: &Type) -> Type {
        let mut current = ty;
        while let Type::Var(v) = current {
            match &self.vars[*v as usize].value {
                Some(value) => current = value,
                None => break,
            }
        }
        current.clone()
    }

    /// Replaces every solved variable inside `ty`.
    fn zonk(&self, ty: &Type) -> Type {
        match ty {
            Type::Var(v) => match &self.vars[*v as usize].value {
                Some(value) => self.zonk(value),
                None => ty.clone(),
            },
            Type::Con(id, args) => Type::Con(*id, args.iter().map(|t| self.zonk(t)).collect()),
            Type::Fn(params, ret) => Type::Fn(
                params.iter().map(|t| self.zonk(t)).collect(),
                Box::new(self.zonk(ret)),
            ),
            other => other.clone(),
        }
    }

    fn occurs(&self, var: u32, ty: &Type) -> bool {
        match self.resolve(ty) {
            Type::Var(v) => v == var,
            Type::Con(_, args) => args.iter().any(|t| self.occurs(var, t)),
            Type::Fn(params, ret) => {
                params.iter().any(|t| self.occurs(var, t)) || self.occurs(var, &ret)
            }
            _ => false,
        }
    }

    fn unify(&mut self, a: &Type, b: &Type) -> bool {
        let a = self.resolve(a);
        let b = self.resolve(b);
        match (&a, &b) {
            (Type::Error, _) | (_, Type::Error) => true,
            (Type::Var(x), Type::Var(y)) if x == y => true,
            (Type::Var(x), other) | (other, Type::Var(x)) => {
                if self.occurs(*x, other) {
                    self.infinite = true;
                    return false;
                }
                if let Type::Var(y) = other
                    && self.vars[*y as usize].hint.is_none()
                {
                    self.vars[*y as usize].hint = self.vars[*x as usize].hint.clone();
                }
                self.vars[*x as usize].value = Some(other.clone());
                true
            }
            (Type::Con(i, xs), Type::Con(j, ys)) => {
                if i != j || xs.len() != ys.len() {
                    return false;
                }
                let mut ok = true;
                for (x, y) in xs.iter().zip(ys) {
                    ok &= self.unify(x, y);
                }
                ok
            }
            (Type::Fn(ps, r), Type::Fn(qs, s)) => {
                if ps.len() != qs.len() {
                    return false;
                }
                let mut ok = true;
                for (p, q) in ps.iter().zip(qs) {
                    ok &= self.unify(p, q);
                }
                ok && self.unify(r, s)
            }
            (Type::Rigid(i), Type::Rigid(j)) => i == j,
            _ => false,
        }
    }

    /// Makes an unsolved variable an error, so nothing more is reported about it.
    fn poison(&mut self, ty: &Type) {
        if let Type::Var(v) = self.resolve(ty) {
            self.vars[v as usize].value = Some(Type::Error);
        }
    }

    // ----- Messages ---------------------------------------------------------------------------

    fn error(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    fn show(&self, ty: &Type) -> String {
        let ty = self.zonk(ty);
        show_type(&self.env.types, &ty, &|var| match var {
            Type::Rigid(n) => self
                .rigid
                .get(*n as usize)
                .cloned()
                .unwrap_or_else(|| "_".into()),
            Type::Var(v) => self.vars[*v as usize]
                .hint
                .clone()
                .unwrap_or_else(|| "_".into()),
            _ => "_".into(),
        })
    }

    fn text(&self, span: Span) -> &'a str {
        self.source.get(span.range()).unwrap_or("")
    }

    /// How an expression is quoted in a message, or `None` when it is too long.
    fn quote(&self, expr: &Expr) -> Option<&'a str> {
        let text = self.text(expr.span);
        (text.len() <= 40 && !text.contains('\n')).then_some(text)
    }

    fn info(&self, ty: &Type) -> Option<&'e TypeInfo> {
        let env = self.env;
        match ty {
            Type::Con(id, _) => Some(&env.types[*id as usize]),
            _ => None,
        }
    }

    /// Whether values of `ty` have a method `name` (to suggest it).
    fn has_method(&self, ty: &Type, name: &str) -> bool {
        match self.info(&self.zonk(ty)).map(|info| info.methods) {
            Some(Methods::Native(m)) => MODULES[m].function(name).is_some_and(|(_, f)| f.method),
            Some(Methods::Project(m)) => {
                let input = self.env.input;
                input.symbols[m]
                    .functions
                    .get(name)
                    .is_some_and(|&(id, public)| {
                        input.functions[id as usize].method && (public || m == self.module)
                    })
            }
            _ => false,
        }
    }

    fn expect(&mut self, actual: &Type, expected: &Expected, span: Span) -> bool {
        self.infinite = false;
        if self.unify(actual, &expected.ty) {
            return true;
        }
        let mut diagnostic = self.mismatch(actual, expected, span);
        if self.infinite {
            diagnostic = diagnostic.with_help(
                "the type would have to contain itself, as when a function is passed to itself",
            );
        }
        self.error(diagnostic);
        false
    }

    fn mismatch(&self, actual: &Type, expected: &Expected, span: Span) -> Diagnostic {
        let a = self.show(actual);
        let e = self.show(&expected.ty);
        let mut secondary: Option<(Span, String)> = None;
        let mut origin_help: Option<String> = None;
        let message = match &expected.origin {
            Origin::Return { name, span } => {
                secondary = Some((*span, "return type declared here".into()));
                format!("`{name}` returns `{e}`, but this is `{a}`")
            }
            Origin::Constant { name, span } => {
                secondary = Some((*span, "type declared here".into()));
                format!("`{name}` is declared as `{e}`, but its value is `{a}`")
            }
            Origin::Argument {
                callee,
                index,
                param,
            } => {
                if let Some((name, span)) = param {
                    secondary = Some((*span, format!("parameter `{name}`")));
                }
                format!("argument {index} of `{callee}` must be `{e}`, found `{a}`")
            }
            Origin::Receiver { callee } => {
                format!("`{callee}` is called on a `{e}`, but this is `{a}`")
            }
            Origin::Field { ctor, field, decl } => {
                if let Some(span) = decl {
                    secondary = Some((*span, "field declared here".into()));
                }
                if matches!(ctor.as_str(), "Some" | "Ok" | "Err") {
                    format!("the value in `{ctor}` must be `{e}` here, found `{a}`")
                } else {
                    format!("field `{field}` of `{ctor}` is `{e}`, found `{a}`")
                }
            }
            Origin::Base => format!("the value after `..` must be a `{e}`, found `{a}`"),
            Origin::FirstArm(span) => {
                secondary = Some((*span, format!("the first arm is `{e}`")));
                origin_help = Some("every arm of a `match` produces the same type".into());
                format!("this arm is `{a}`, but the first arm is `{e}`")
            }
            Origin::FirstElement(span) => {
                secondary = Some((*span, format!("the first element is `{e}`")));
                origin_help = Some("all the elements of a list have the same type".into());
                format!("this element is `{a}`, but the first element is `{e}`")
            }
            Origin::Rest => format!("the list after `..` must be `{e}`, found `{a}`"),
            Origin::Discarded => {
                origin_help = Some(
                    "a line before the last must be a `let` or have type `Unit`: bind the value with `let`, or remove the line"
                        .into(),
                );
                format!("the value of this line is never used: it is `{a}`, not `Unit`")
            }
            Origin::LambdaReturn { callee } => match callee {
                Some(callee) => {
                    format!("the function passed to `{callee}` must return `{e}`, found `{a}`")
                }
                None => format!("this function must return `{e}`, found `{a}`"),
            },
            Origin::Logic(op) => format!("`{op}` works on `Bool` values, found `{a}`"),
        };
        let mut diagnostic = Diagnostic::new(message, span).with_label(format!("`{a}`"));
        if let Some((span, label)) = secondary {
            diagnostic = diagnostic.with_secondary(span, label);
        }
        if let Some(help) = self.mismatch_help(actual, &expected.ty).or(origin_help) {
            diagnostic = diagnostic.with_help(help);
        }
        diagnostic
    }

    /// A hint for common mismatches.
    fn mismatch_help(&self, actual: &Type, expected: &Type) -> Option<String> {
        let actual = self.zonk(actual);
        let expected = self.zonk(expected);
        let is = |ty: &Type, id| ty.is_con(id);
        if is(&expected, builtin::FLOAT) && is(&actual, builtin::INT) {
            return Some("there is no implicit conversion: convert it with `.toFloat()`".into());
        }
        if is(&expected, builtin::INT) && is(&actual, builtin::FLOAT) {
            return Some(
                "there is no implicit conversion: use `.round()`, `.floor()`, `.ceiling()` or `.truncate()`"
                    .into(),
            );
        }
        if is(&expected, builtin::STRING) && self.has_method(&actual, "toString") {
            return Some("convert it with `.toString()`".into());
        }
        if let (Type::Rigid(n), _) | (_, Type::Rigid(n)) = (&actual, &expected)
            && !matches!((&actual, &expected), (Type::Rigid(_), Type::Rigid(_)))
        {
            let name = &self.rigid[*n as usize];
            return Some(format!(
                "`{name}` is a type variable: the function works for every type `{name}`, so it cannot assume a particular one"
            ));
        }
        match (&expected, &actual) {
            (Type::Con(id, args), other)
                if *id == builtin::OPTION && args.first() == Some(other) =>
            {
                return Some("wrap it: `Some(...)`".into());
            }
            (Type::Con(id, args), other)
                if *id == builtin::RESULT && args.first() == Some(other) =>
            {
                return Some("wrap it: `Ok(...)`".into());
            }
            (other, Type::Con(id, args))
                if *id == builtin::OPTION && args.first() == Some(other) =>
            {
                return Some(
                    "the value may be missing: read it with `match`, `.withDefault(...)` or `?`"
                        .into(),
                );
            }
            (other, Type::Con(id, args))
                if *id == builtin::RESULT && args.first() == Some(other) =>
            {
                return Some("the operation may fail: read the value with `match` or `?`".into());
            }
            _ => {}
        }
        None
    }

    // ----- Declarations' end ------------------------------------------------------------------

    /// Settles what waited for the end of the top-level function.
    fn finish(&mut self) {
        self.process_deferred(true);

        for (ty, span, op) in std::mem::take(&mut self.numeric) {
            match self.resolve(&ty) {
                Type::Var(_) => {
                    self.error(
                        Diagnostic::new(
                            format!("cannot infer the type of the values of `{op}`"),
                            span,
                        )
                        .with_label("`Int` or `Float`?")
                        .with_help(format!(
                            "`{op}` works on `Int` and on `Float`: use the values somewhere their type is known"
                        )),
                    );
                    self.poison(&ty);
                }
                other => {
                    if !is_numeric(&other) {
                        let diagnostic = self.not_numeric(op, &other, span);
                        self.error(diagnostic);
                    }
                }
            }
        }

        for (ty, span) in std::mem::take(&mut self.equalities) {
            let ty = self.zonk(&ty);
            if holds_function(&self.env.types, &ty) {
                let shown = self.show(&ty);
                let what = if matches!(ty, Type::Fn(..)) {
                    "functions".to_string()
                } else {
                    format!("`{shown}` holds functions, and functions")
                };
                self.error(
                    Diagnostic::new(format!("{what} cannot be compared"), span)
                        .with_label(format!("compares two `{shown}`"))
                        .with_help(
                            "`==` and `!=` compare data; functions have no equality (SPEC 3.5)",
                        ),
                );
            } else if holds_capability(&self.env.types, &ty) {
                let shown = self.show(&ty);
                let message = self.capabilities_cannot_be_compared(&ty);
                self.error(
                    Diagnostic::new(message, span)
                        .with_label(format!("compares two `{shown}`"))
                        .with_help(CAPABILITY_EQUALITY_HELP),
                );
            }
            self.mark_compared(&ty);
        }

        for (ty, span, module) in std::mem::take(&mut self.maps) {
            if self.resolve(&ty).is_con(builtin::UNIT) {
                let help = match module {
                    "list" => "to run an effect for each element, use `each`: `xs.each(f)`",
                    _ => "`map` builds a new value; to run an effect, use `match`",
                };
                self.error(
                    Diagnostic::new("`map` with a function that returns `Unit`", span)
                        .with_label("the function returns `Unit`")
                        .with_help(help),
                );
            }
        }

        for instance in std::mem::take(&mut self.instances) {
            self.settle_instance(instance);
        }

        for site in std::mem::take(&mut self.matches) {
            self.check_match(site);
        }
    }

    /// Records that the current function compares values of the type variables inside `ty`.
    fn mark_compared(&mut self, ty: &Type) {
        let Some(current) = self.current else {
            return;
        };
        let mut found = Vec::new();
        ty.visit(&mut |t| {
            if let Type::Rigid(n) = t {
                found.push(*n);
            }
        });
        for n in found {
            self.comparable.direct.push((current, n));
        }
    }

    /// Checks the comparable variables of a generic function used here (SPEC 3.5).
    fn settle_instance(&mut self, instance: Instance) {
        let env = self.env;
        match instance.callee {
            Callee::Native(id) => {
                let signature = &env.natives.functions[id.module as usize][id.index as usize];
                for &n in &signature.comparable {
                    let ty = self.zonk(&instance.vars[n as usize]);
                    let var = &signature.scheme.vars[n as usize];
                    if holds_function(&env.types, &ty) {
                        let diagnostic = self.compares_function(&instance, var, &ty);
                        self.error(diagnostic);
                    } else if holds_capability(&env.types, &ty) {
                        let diagnostic = self.compares_capability(&instance, var, &ty);
                        self.error(diagnostic);
                    }
                    self.mark_compared(&ty);
                }
                for &n in &signature.data {
                    let ty = self.zonk(&instance.vars[n as usize]);
                    self.settle_data(&instance, id, &ty);
                }
            }
            Callee::Function(callee) => {
                let Some(scheme) = &env.fn_schemes[callee as usize] else {
                    return;
                };
                for (n, var) in instance.vars.iter().enumerate() {
                    let ty = self.zonk(var);
                    let key = (callee, n as u32);
                    if let Some(current) = self.current {
                        ty.visit(&mut |t| {
                            if let Type::Rigid(r) = t {
                                self.comparable.edges.push((key, (current, *r)));
                            }
                        });
                    }
                    if holds_function(&env.types, &ty) {
                        let diagnostic = self.compares_function(&instance, &scheme.vars[n], &ty);
                        self.comparable.pending.push((key, self.module, diagnostic));
                    } else if holds_capability(&env.types, &ty) {
                        let diagnostic = self.compares_capability(&instance, &scheme.vars[n], &ty);
                        self.comparable.pending.push((key, self.module, diagnostic));
                    }
                }
            }
        }
    }

    /// Checks that the type a data function works on is a data type, and records how `decode`
    /// reads it (decision 0024).
    fn settle_data(&mut self, instance: &Instance, id: NativeId, ty: &Type) {
        let module = MODULES[id.module as usize].name;
        let function = MODULES[id.module as usize].functions[id.index as usize].name;
        let reads = function == "decode";
        let shown = self.show(ty);
        let name = &instance.name;
        let diagnostic = match data::data_problem(self.env, ty) {
            None => None,
            Some(Problem::Unknown) => Some(
                Diagnostic::new(
                    format!("cannot infer the type that `{name}` {}", if reads { "reads" } else { "writes" }),
                    instance.span,
                )
                .with_label("which type?")
                .with_help(if reads {
                    "the type comes from where the result is used: return it from a function that declares it, such as `Result(User, String)`"
                } else {
                    "use the value somewhere its type is known"
                }),
            ),
            Some(Problem::Reason(reason) | Problem::Endless(reason)) => Some(
                Diagnostic::new(
                    format!("`{name}` works on data, but `{shown}` is not data"),
                    instance.span,
                )
                .with_label("not a data type")
                .with_help(format!(
                    "{reason}; {}",
                    data::data_types_help(&self.env.types)
                )),
            ),
        };
        if let Some(diagnostic) = diagnostic {
            self.error(diagnostic);
            return;
        }
        if !reads {
            return;
        }
        let Some(call) = instance.call else {
            self.error(
                Diagnostic::new(
                    format!("`{name}` must be called where it is named"),
                    instance.span,
                )
                .with_label("used as a value")
                .with_help("write `document.decode()`: the type it reads comes from the call"),
            );
            return;
        };
        let source = if module == "json" {
            Source::Json
        } else {
            Source::Resource
        };
        match data::decoder(self.env, self.module, source, ty) {
            Ok(decoder) => {
                self.decodes.insert(call, decoder);
            }
            Err(error) => {
                self.error(
                    Diagnostic::new(error.message, instance.span)
                        .with_label(format!("reads `{shown}`"))
                        .with_help(error.help),
                );
            }
        }
    }

    /// Why `==` on `ty`, which is or holds a capability, is an error (SPEC 3.5).
    fn capabilities_cannot_be_compared(&self, ty: &Type) -> String {
        let shown = self.show(ty);
        match ty {
            Type::Con(id, _) if self.env.types[*id as usize].constructors.is_empty() => {
                format!(
                    "a `{shown}` is a capability, not a value: two capabilities cannot be compared"
                )
            }
            _ => format!(
                "`{shown}` holds a capability, and a capability is not a value: two capabilities cannot be compared"
            ),
        }
    }

    fn compares_capability(&self, instance: &Instance, var: &str, ty: &Type) -> Diagnostic {
        let shown = self.show(ty);
        Diagnostic::new(
            format!(
                "`{}` compares its `{var}` values, but here `{var}` is `{shown}`: {}",
                instance.name,
                self.capabilities_cannot_be_compared(ty)
            ),
            instance.span,
        )
        .with_label("capabilities cannot be compared")
        .with_help(format!(
            "`{}` uses `==` on values of type `{var}` (directly or through the functions it calls); {CAPABILITY_EQUALITY_HELP}",
            instance.name
        ))
    }

    fn compares_function(&self, instance: &Instance, var: &str, ty: &Type) -> Diagnostic {
        let shown = self.show(ty);
        Diagnostic::new(
            format!(
                "`{}` compares its `{var}` values, but here `{var}` is `{shown}`",
                instance.name
            ),
            instance.span,
        )
        .with_label("functions cannot be compared")
        .with_help(format!(
            "`{}` uses `==` on values of type `{var}` (directly or through the functions it calls), so `{var}` cannot be a type that holds functions (SPEC 3.5)",
            instance.name
        ))
    }

    /// Checks the deferred field accesses and method calls whose receiver is now known. At the
    /// end of the function (`last`), the ones still unknown are errors.
    fn process_deferred(&mut self, last: bool) {
        loop {
            let mut progress = false;
            for item in std::mem::take(&mut self.deferred) {
                if matches!(self.resolve(item.receiver()), Type::Var(_)) {
                    self.deferred.push(item);
                } else {
                    progress = true;
                    self.run_deferred(item);
                }
            }
            if !progress || self.deferred.is_empty() {
                break;
            }
        }
        if !last {
            return;
        }
        while !self.deferred.is_empty() {
            for item in std::mem::take(&mut self.deferred) {
                if let Deferred::Pattern {
                    subject,
                    pattern,
                    args,
                    site,
                    ..
                } = &item
                    && matches!(self.resolve(subject), Type::Var(_))
                {
                    self.unknown_pattern_type(pattern, *site);
                    self.poison(subject);
                    for arg in args {
                        self.poison(arg);
                    }
                    continue;
                }
                if matches!(self.resolve(item.receiver()), Type::Var(_)) {
                    let target = match &item {
                        Deferred::Field { target, .. }
                        | Deferred::Method { target, .. }
                        | Deferred::Try { target, .. } => *target,
                        Deferred::Interpolation { value, .. } => *value,
                        Deferred::Pattern { .. } => unreachable!("handled above"),
                    };
                    let what = match self.quote(target) {
                        Some(text) => format!("`{text}`"),
                        None => "this value".to_string(),
                    };
                    let reading = match &item {
                        Deferred::Field { field, .. } => format!("reading `.{}`", field.name),
                        Deferred::Method { name, .. } => format!("calling `.{}(...)`", name.name),
                        Deferred::Try { .. } => "using `?`".to_string(),
                        Deferred::Interpolation { .. } => "interpolating it".to_string(),
                        Deferred::Pattern { .. } => unreachable!("handled above"),
                    };
                    let diagnostic = Diagnostic::new(
                        format!("cannot infer the type of {what}"),
                        target.span,
                    )
                    .with_label(format!("type not known when {reading}"))
                    .with_help(
                        "the type must be known where it is used: a lambda gets the types of its parameters from the call it is passed to, so pass it directly to that call",
                    );
                    self.error(diagnostic);
                    self.poison(item.receiver());
                }
                self.run_deferred(item);
            }
        }
    }

    /// A constructor pattern whose matched type is still unknown at the end of the function.
    fn unknown_pattern_type(&mut self, pattern: &ast::Pattern, site: Option<Span>) {
        let name = match &pattern.kind {
            PatternKind::Constructor { name, .. } => name.name.as_str(),
            _ => "",
        };
        self.error(
            Diagnostic::new(
                format!("cannot infer the type of the value matched by `{name}`"),
                pattern.span,
            )
            .with_label("type not known when matching this pattern")
            .with_help(
                "a constructor in a pattern is found from the type of the value it matches (SPEC 5.4), so that type must be known: a lambda gets the types of its parameters from the call it is passed to, so pass it directly to that call",
            ),
        );
        if let Some(site) = site {
            self.dirty_matches.insert(site);
        }
    }

    fn run_deferred(&mut self, item: Deferred<'a>) {
        if let Deferred::Pattern {
            subject,
            pattern,
            subject_span,
            args,
            site,
        } = item
        {
            let before = self.diagnostics.len();
            let resolved = self.resolve(&subject);
            self.pattern_from_type(&resolved, pattern, &subject, subject_span, Some(&args));
            if self.diagnostics.len() != before
                && let Some(site) = site
            {
                self.dirty_matches.insert(site);
            }
            return;
        }
        if let Deferred::Interpolation {
            ty,
            value,
            string,
            single,
        } = item
        {
            let resolved = self.resolve(&ty);
            self.interpolation_on(&resolved, value, string, single);
            return;
        }
        let (ty, result, span) = match item {
            Deferred::Field {
                receiver,
                target,
                field,
                result,
            } => {
                let receiver = self.resolve(&receiver);
                (self.field_on(&receiver, target, field), result, field.span)
            }
            Deferred::Method {
                receiver,
                target,
                name,
                args,
                span,
                result,
                returns,
            } => {
                let receiver = self.resolve(&receiver);
                let saved = std::mem::replace(&mut self.returns, returns);
                let ty = self.method_on(&receiver, target, name, args, span);
                self.returns = saved;
                (ty, result, name.span)
            }
            Deferred::Try {
                operand,
                target,
                span,
                result,
                returns,
            } => {
                let saved = std::mem::replace(&mut self.returns, returns);
                let ty = self.try_on(&operand, target, span);
                self.returns = saved;
                (ty, result, span)
            }
            Deferred::Pattern { .. } | Deferred::Interpolation { .. } => {
                unreachable!("handled above")
            }
        };
        if !self.unify(&result, &ty) {
            let expected = self.show(&result);
            let found = self.show(&ty);
            self.error(
                Diagnostic::new(format!("expected `{expected}`, found `{found}`"), span)
                    .with_label(format!("`{found}`")),
            );
        }
    }

    // ----- Blocks and expressions -------------------------------------------------------------

    fn block(&mut self, block: &'a ast::Block, expected: Option<&Expected>) -> Type {
        for line in &block.lines {
            match line {
                ast::Line::Let { name, value, .. } => {
                    let ty = self.expr(value, None);
                    self.bindings.insert(name.span, ty);
                }
                ast::Line::Expr(expr) => {
                    let ty = self.expr(expr, None);
                    self.expect(
                        &ty,
                        &Expected::new(Type::unit(), Origin::Discarded),
                        expr.span,
                    );
                }
            }
            self.process_deferred(false);
        }
        self.expr(&block.result, expected)
    }

    /// Checks `expr`, against `expected` when given, and returns its type.
    fn expr(&mut self, expr: &'a Expr, expected: Option<&Expected>) -> Type {
        match &expr.kind {
            ExprKind::Group(inner) => self.expr(inner, expected),
            ExprKind::Match { subjects, arms } => {
                // Arms are checked against a known expected type, so each wrong arm is
                // reported; otherwise against the first arm.
                let pushed = expected.filter(|e| !matches!(self.resolve(&e.ty), Type::Var(_)));
                let ty = self.match_expr(subjects, arms, pushed, expr.span);
                if pushed.is_none()
                    && let Some(expected) = expected
                {
                    self.expect(&ty, expected, expr.span);
                }
                ty
            }
            ExprKind::Lambda { params, body } => {
                let ty = self.lambda(params, body, expr.span, expected);
                if let Some(expected) = expected
                    && ty != Type::Error
                {
                    self.expect(&ty, expected, expr.span);
                }
                ty
            }
            ExprKind::Constructor { name, args, .. } => {
                let ty = self.constructor(name, args, expected);
                if let Some(expected) = expected {
                    self.expect(&ty, expected, expr.span);
                }
                ty
            }
            _ => {
                let ty = self.infer(expr);
                if let Some(expected) = expected {
                    self.expect(&ty, expected, expr.span);
                }
                ty
            }
        }
    }

    /// `{value}` in a string whose type is known: a `String` is inserted as it is, and a value of
    /// any other type through the `toString` method of its module, which must return `String`
    /// (SPEC 2.6, decision 0029). A string that is only one interpolation is a second spelling
    /// of the value, or of its `toString()`.
    fn interpolation_on(&mut self, ty: &Type, value: &'a Expr, string: &'a Expr, single: bool) {
        if matches!(ty, Type::Error) {
            return;
        }
        if ty.is_con(builtin::STRING) {
            if single {
                self.only_interpolation(string, value, None);
            }
            return;
        }
        match self.interpolated_conversion(ty, value) {
            Ok(target) => {
                self.interpolations.insert(value.span, target);
                // A constant cannot call `toString()` (SPEC 4.9), so there `"{limit}"` is the
                // one way to write the text of a constant.
                if single && !self.in_constant {
                    self.only_interpolation(string, value, Some(ty));
                }
            }
            Err(diagnostic) => self.error(diagnostic),
        }
    }

    /// `"{name}"` is `name`, and `"{n}"` is `n.toString()` (SPEC 2.6).
    fn only_interpolation(&mut self, string: &Expr, value: &Expr, converted: Option<&Type>) {
        let (message, help) = match converted {
            None => (
                "a string that is only an interpolation of a `String` is that `String`".to_string(),
                match self.quote(value) {
                    Some(text) => format!("write `{text}`"),
                    None => "write the expression without the quotes and braces".to_string(),
                },
            ),
            Some(ty) => (
                format!(
                    "a string that is only an interpolation of `{}` is its `toString()`",
                    self.show(ty)
                ),
                match self.receiver_quote(value) {
                    Some(text) => format!("write `{text}.toString()`"),
                    None => "call `toString()` on the expression instead".to_string(),
                },
            ),
        };
        self.error(
            Diagnostic::new(message, string.span)
                .with_label("only an interpolation")
                .with_help(help),
        );
    }

    /// How an expression is quoted as the receiver of a method call: in parentheses when it is
    /// an operation (`(a + b).toString()`).
    fn receiver_quote(&self, expr: &Expr) -> Option<String> {
        let text = self.quote(expr)?;
        Some(match &expr.kind {
            ExprKind::Binary { .. } | ExprKind::Unary { .. } => format!("({text})"),
            _ => text.to_string(),
        })
    }

    /// The `toString` an interpolation of a value of type `ty` calls: a method of the type's
    /// module that takes the value and returns `String`. Otherwise, the error that explains how
    /// to turn the value into text.
    fn interpolated_conversion(
        &mut self,
        ty: &Type,
        value: &Expr,
    ) -> Result<MethodTarget, Diagnostic> {
        let env = self.env;
        let input = env.input;
        let shown = self.show(ty);
        let methods = self.info(ty).map_or(Methods::None, |info| info.methods);
        let (target, callee, signature) = match methods {
            Methods::Native(m) => match MODULES[m].function("toString") {
                Some((index, function)) if function.method => {
                    let id = NativeId {
                        module: m as u16,
                        index: index as u16,
                    };
                    let callee = native_name(id);
                    let signature = self.instantiate_native(id, value.span, callee.clone());
                    (MethodTarget::Native(id), callee, signature)
                }
                _ => return Err(self.no_to_string(ty, value)),
            },
            Methods::Project(m) => {
                let module = &input.modules[m];
                match input.symbols[m].functions.get("toString") {
                    Some(&(id, public)) if input.functions[id as usize].method => {
                        let callee = format!("{}::toString", module.name());
                        if !public && m != self.module {
                            return Err(Diagnostic::new(
                                format!(
                                    "`{callee}` is private, so a `{shown}` cannot be interpolated here"
                                ),
                                value.span,
                            )
                            .with_label(format!("`{shown}`"))
                            .with_help(format!(
                                "interpolation calls the `toString` of the value's module: mark it `pub` in `{}`",
                                module.source.name()
                            )));
                        }
                        let signature = self.instantiate_function(id, value.span, callee.clone());
                        (MethodTarget::Function(id), callee, signature)
                    }
                    _ => return Err(self.no_to_string(ty, value)),
                }
            }
            Methods::None => return Err(self.no_to_string(ty, value)),
        };
        let Type::Fn(params, ret) = signature else {
            return Err(self.no_to_string(ty, value));
        };
        if let Some(first) = params.first() {
            self.unify(first, ty);
        }
        let ret = self.zonk(&ret);
        if ret.is_con(builtin::STRING) || ret == Type::Error {
            return Ok(target);
        }
        let returns = self.show(&ret);
        let help = match shown.as_str() {
            "Json" => format!(
                "`toString` reads the text of a JSON string, and fails on any other value: take the text out first with `?` (`let text = {}.toString()?`), or write the whole document as JSON text with `json::serialize`",
                self.receiver_quote(value).unwrap_or_else(|| "value".into())
            ),
            "Resource" => format!(
                "`toString` reads the text of a string in the resource, and fails on any other value: take the text out first with `?` (`let text = {}.toString()?`)",
                self.receiver_quote(value).unwrap_or_else(|| "value".into())
            ),
            _ => "interpolation calls a `toString` that returns `String`: call this one yourself and handle what it returns first".to_string(),
        };
        Err(Diagnostic::new(
            format!(
                "`{callee}` returns `{returns}`, not `String`, so interpolation cannot call it"
            ),
            value.span,
        )
        .with_label(format!("`{shown}`"))
        .with_help(help))
    }

    /// The error for interpolating a value whose type has no `toString`, with the way to turn
    /// it into text.
    fn no_to_string(&self, ty: &Type, value: &Expr) -> Diagnostic {
        let env = self.env;
        let shown = self.show(ty);
        let text = self
            .receiver_quote(value)
            .unwrap_or_else(|| "value".to_string());
        let help = match ty {
            Type::Fn(..) => {
                "a function has no text: call it, and interpolate what it returns".to_string()
            }
            Type::Rigid(_) => format!(
                "`{shown}` is a type variable: the function works for every type, so its values have no `toString`; take the conversion as a parameter, such as `show: fn({shown}) -> String`, and interpolate `show({text})`"
            ),
            Type::Con(id, args) => {
                let info = &env.types[*id as usize];
                match info.name.as_str() {
                    "Bool" => format!(
                        "say what each value means with a `match`: `match {text} {{ True -> \"yes\" False -> \"no\" }}`"
                    ),
                    "Unit" => "`Unit` holds nothing to show: remove the interpolation".to_string(),
                    "List" => match args.first().map(|t| self.zonk(t)) {
                        Some(element) if element.is_con(builtin::STRING) => {
                            format!("join the elements into one `String`: `{text}.join(\", \")`")
                        }
                        Some(element) => match self.conversion_name(&element) {
                            Some(function) => format!(
                                "turn each element into a `String` and join them: `{text}.map({function}).join(\", \")`"
                            ),
                            None => "turn each element into a `String` with `map`, and join them with `join`".to_string(),
                        },
                        None => "turn each element into a `String` with `map`, and join them with `join`".to_string(),
                    },
                    "Option" => "say what to show for `None`: `match` on it, or give a default with `withDefault`".to_string(),
                    "Result" => "say what to show for each case with a `match`, or take the value out with `?` first".to_string(),
                    "Dict" | "Set" => "turn it into a `List` with `toList`, then each element into a `String` with `map`, and join them with `join`".to_string(),
                    "Order" => format!(
                        "say what each value means with a `match`: `match {text} {{ Less -> ... Equal -> ... Greater -> ... }}`"
                    ),
                    name if crate::stdlib::CAPABILITIES.contains(&name) => {
                        "a capability is a permission to reach the world, not data: it has no text".to_string()
                    }
                    name => {
                        let field = match info.constructors.as_slice() {
                            [only] => only.fields.first().map(|f| f.name.clone()),
                            _ => None,
                        };
                        let fields = match &field {
                            Some(field) => format!("interpolate its fields, such as `{{{text}.{field}}}`"),
                            None => "turn it into text with a `match`".to_string(),
                        };
                        match info.module {
                            Some(m) => format!(
                                "add `pub fn toString(value: {name}) -> String` to module `{}`, or {fields}",
                                env.input.modules[m].name()
                            ),
                            None => fields,
                        }
                    }
                }
            }
            _ => "the type of the value must be known and have a `toString`".to_string(),
        };
        Diagnostic::new(
            format!("`{shown}` has no `toString`, so it cannot be interpolated"),
            value.span,
        )
        .with_label(format!("`{shown}`"))
        .with_help(help)
    }

    /// The name of the `toString` of the elements of a list, to pass to `map`, when they have
    /// one that returns `String`.
    fn conversion_name(&self, ty: &Type) -> Option<String> {
        let input = self.env.input;
        match self.info(ty)?.methods {
            Methods::Native(m) => {
                let (index, function) = MODULES[m].function("toString")?;
                let id = NativeId {
                    module: m as u16,
                    index: index as u16,
                };
                let returns_string = matches!(
                    &self.env.natives.functions[m][index].scheme.ty,
                    Type::Fn(_, ret) if ret.is_con(builtin::STRING)
                );
                (function.method && returns_string).then(|| native_name(id))
            }
            Methods::Project(m) => {
                let &(id, public) = input.symbols[m].functions.get("toString")?;
                (input.functions[id as usize].method && (public || m == self.module)).then(|| {
                    match m == self.module {
                        true => "toString".to_string(),
                        false => format!("{}::toString", input.modules[m].name()),
                    }
                })
            }
            Methods::None => None,
        }
    }

    fn infer(&mut self, expr: &'a Expr) -> Type {
        match &expr.kind {
            ExprKind::Int(_) => Type::int(),
            ExprKind::Float(_) => Type::float(),
            ExprKind::String(parts) => {
                for part in parts {
                    if let StringPart::Interpolation(value) = part {
                        let ty = self.expr(value, None);
                        let single = parts.len() == 1;
                        match self.resolve(&ty) {
                            Type::Var(_) => self.deferred.push(Deferred::Interpolation {
                                ty,
                                value,
                                string: expr,
                                single,
                            }),
                            resolved => self.interpolation_on(&resolved, value, expr, single),
                        }
                    }
                }
                Type::string()
            }
            ExprKind::Name(ident) => self.name(ident.span),
            ExprKind::Qualified { name, .. } => self.name(name.span),
            ExprKind::Constructor { name, args, .. } => self.constructor(name, args, None),
            ExprKind::List { items, rest } => self.list(items, rest.as_deref()),
            ExprKind::Call { callee, args } => self.call(callee, args, expr.span),
            ExprKind::Field { target, field } => self.field_access(target, field),
            ExprKind::Try(operand) => self.try_expr(operand, expr.span),
            ExprKind::Unary { op, operand } => match op {
                UnaryOp::Not => {
                    self.expr(
                        operand,
                        Some(&Expected::new(Type::bool(), Origin::Logic("not"))),
                    );
                    Type::bool()
                }
                UnaryOp::Negate => {
                    let ty = self.expr(operand, None);
                    if self.numeric(&ty, operand.span, "-") {
                        ty
                    } else {
                        Type::Error
                    }
                }
            },
            ExprKind::Binary { op, left, right } => self.binary(*op, left, right, expr.span),
            ExprKind::Group(_) | ExprKind::Match { .. } | ExprKind::Lambda { .. } => {
                self.expr(expr, None)
            }
            ExprKind::Error => Type::Error,
        }
    }

    /// The type of a name, as resolved by the resolver.
    fn name(&mut self, span: Span) -> Type {
        let env = self.env;
        match self.names.get(&span) {
            Some(NameRef::Local(binding)) => {
                self.bindings.get(binding).cloned().unwrap_or(Type::Error)
            }
            Some(&NameRef::Function(id)) => {
                let name = self.text(span).to_string();
                self.instantiate_function(id, span, name)
            }
            Some(&NameRef::Constant(id)) => match &env.const_schemes[id as usize] {
                Some(scheme) => {
                    let args: Vec<Type> = scheme.vars.iter().map(|v| self.fresh(Some(v))).collect();
                    scheme.ty.instantiate(&args)
                }
                None => Type::Error,
            },
            Some(&NameRef::Native(id)) => {
                let name = native_name(id);
                if let Some((why, help)) = resolved_by_the_compiler(&name) {
                    self.error(
                        Diagnostic::new(
                            format!("`{name}` {why}, so it cannot be passed as a value"),
                            span,
                        )
                        .with_label("used as a value")
                        .with_help(help),
                    );
                    return Type::Error;
                }
                self.instantiate_native(id, span, name)
            }
            Some(&NameRef::NativeConstant(id)) => {
                env.natives.constants[id.module as usize][id.index as usize].clone()
            }
            Some(NameRef::Constructor(_) | NameRef::PatternConstructor) | None => Type::Error,
        }
    }

    fn instantiate_function(&mut self, id: FunctionId, span: Span, name: String) -> Type {
        let env = self.env;
        let Some(scheme) = &env.fn_schemes[id as usize] else {
            return Type::Error;
        };
        if scheme.vars.is_empty() {
            return scheme.ty.clone();
        }
        let vars: Vec<Type> = scheme.vars.iter().map(|v| self.fresh(Some(v))).collect();
        let ty = scheme.ty.instantiate(&vars);
        self.instances.push(Instance {
            callee: Callee::Function(id),
            vars,
            span,
            name,
            call: None,
        });
        ty
    }

    fn instantiate_native(&mut self, id: NativeId, span: Span, name: String) -> Type {
        let env = self.env;
        let signature = &env.natives.functions[id.module as usize][id.index as usize];
        let scheme = &signature.scheme;
        if scheme.vars.is_empty() {
            return scheme.ty.clone();
        }
        let vars: Vec<Type> = scheme.vars.iter().map(|v| self.fresh(Some(v))).collect();
        let ty = scheme.ty.instantiate(&vars);
        if !signature.comparable.is_empty() || !signature.data.is_empty() {
            self.instances.push(Instance {
                callee: Callee::Native(id),
                vars,
                span,
                name,
                call: None,
            });
        }
        ty
    }

    fn list(&mut self, items: &'a [Expr], rest: Option<&'a Expr>) -> Type {
        let element = match items.split_first() {
            None => self.fresh(None),
            Some((first, others)) => {
                let ty = self.expr(first, None);
                let expected = Expected::new(ty.clone(), Origin::FirstElement(first.span));
                for item in others {
                    self.expr(item, Some(&expected));
                }
                ty
            }
        };
        let list = Type::list(element);
        if let Some(rest) = rest {
            self.expr(rest, Some(&Expected::new(list.clone(), Origin::Rest)));
        }
        list
    }

    /// A constructor call. When the expected type is the constructor's type, its arguments are
    /// known first, so a wrong field is reported at the field.
    fn constructor(
        &mut self,
        name: &Ident,
        args: &'a ConstructorArgs,
        expected: Option<&Expected>,
    ) -> Type {
        let env = self.env;
        let resolved = match self.names.get(&name.span) {
            Some(NameRef::Constructor(id)) => env.ctors.get(id).copied(),
            _ => None,
        };
        let Some((type_id, index)) = resolved else {
            self.constructor_args(args);
            return Type::Error;
        };
        let info = &env.types[type_id as usize];
        let fresh: Vec<Type> = info.params.iter().map(|p| self.fresh(Some(p))).collect();
        let result = Type::Con(type_id, fresh.clone());
        if let Some(expected) = expected
            && let Type::Con(expected_id, expected_args) = self.resolve(&expected.ty)
            && expected_id == type_id
        {
            for (var, arg) in fresh.iter().zip(&expected_args) {
                self.unify(var, arg);
            }
        }
        let ctor = &info.constructors[index];
        let own = info.module == Some(self.module);
        let field_expected = |field: &FieldInfo| {
            Expected::new(
                field.ty.instantiate(&fresh),
                Origin::Field {
                    ctor: ctor.name.clone(),
                    field: field.name.clone(),
                    decl: if own { field.span } else { None },
                },
            )
        };
        match args {
            ConstructorArgs::None => {}
            ConstructorArgs::Positional(value) => match ctor.fields.first() {
                Some(field) => {
                    self.expr(value, Some(&field_expected(field)));
                }
                None => {
                    self.expr(value, None);
                }
            },
            ConstructorArgs::Fields { base, fields } => {
                if let Some(base) = base {
                    self.expr(base, Some(&Expected::new(result.clone(), Origin::Base)));
                    if info.constructors.len() > 1 {
                        // `Circle(..s, radius: 2.0)` would fail at run time when `s` is a
                        // `Rect`: copies with changes are for records.
                        let count = info.constructors.len();
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "a copy with changes needs a type with one constructor, but `{}` has {count}",
                                    info.name
                                ),
                                name.span.to(base.span),
                            )
                            .with_label(format!("the value may not be a `{}`", ctor.name))
                            .with_help(format!(
                                "`match` on the value and build the new one with every field: `{}(...) -> {}(...)`",
                                ctor.name, ctor.name
                            )),
                        );
                    }
                }
                for arg in fields {
                    match ctor.fields.iter().find(|f| f.name == arg.name.name) {
                        Some(field) => {
                            self.expr(&arg.value, Some(&field_expected(field)));
                        }
                        None => {
                            self.expr(&arg.value, None);
                        }
                    }
                }
            }
        }
        result
    }

    /// Checks the values given to a constructor that could not be resolved.
    fn constructor_args(&mut self, args: &'a ConstructorArgs) {
        match args {
            ConstructorArgs::None => {}
            ConstructorArgs::Positional(value) => {
                self.expr(value, None);
            }
            ConstructorArgs::Fields { base, fields } => {
                if let Some(base) = base {
                    self.expr(base, None);
                }
                for arg in fields {
                    self.expr(&arg.value, None);
                }
            }
        }
    }

    fn lambda(
        &mut self,
        params: &'a [LambdaParam],
        body: &'a ast::Block,
        span: Span,
        expected: Option<&Expected>,
    ) -> Type {
        let hint = expected.map(|e| self.resolve(&e.ty));
        let callee = expected.and_then(|e| match &e.origin {
            Origin::Argument { callee, .. } => Some(callee.clone()),
            _ => None,
        });
        let mut arity_error = false;
        let (param_types, ret) = match hint {
            Some(Type::Fn(expected_params, ret)) if expected_params.len() == params.len() => {
                (expected_params, *ret)
            }
            Some(Type::Fn(expected_params, ret)) => {
                arity_error = true;
                let header = Span {
                    start: span.start,
                    end: body.span.start.max(span.start),
                };
                let wanted = plural(expected_params.len(), "parameter");
                let message = match &callee {
                    Some(callee) => format!(
                        "the function passed to `{callee}` takes {wanted}, but this one takes {}",
                        params.len()
                    ),
                    None => format!(
                        "expected a function that takes {wanted}, but this one takes {}",
                        params.len()
                    ),
                };
                let expected_type = self.show(&Type::Fn(expected_params, ret));
                self.error(
                    Diagnostic::new(message, header)
                        .with_label(plural(params.len(), "parameter"))
                        .with_help(format!(
                            "the expected type is `{expected_type}`; name an unused parameter `_`"
                        )),
                );
                let fresh = params.iter().map(|_| self.fresh(None)).collect();
                (fresh, self.fresh(None))
            }
            _ => {
                let fresh = params.iter().map(|_| self.fresh(None)).collect();
                (fresh, self.fresh(None))
            }
        };
        for (param, ty) in params.iter().zip(&param_types) {
            if let LambdaParam::Name(ident) = param {
                self.bindings.insert(ident.span, ty.clone());
            }
        }
        self.returns.push(ReturnCtx {
            ty: ret.clone(),
            annotation: None,
        });
        let expected_ret = Expected::new(ret.clone(), Origin::LambdaReturn { callee });
        self.block(body, Some(&expected_ret));
        self.returns.pop();
        if arity_error {
            return Type::Error;
        }
        Type::Fn(param_types, Box::new(ret))
    }

    fn match_expr(
        &mut self,
        subjects: &'a [Expr],
        arms: &'a [ast::Arm],
        expected: Option<&Expected>,
        match_span: Span,
    ) -> Type {
        let before = self.diagnostics.len();
        let subject_types: Vec<Type> = subjects.iter().map(|s| self.expr(s, None)).collect();
        // A mistake in the subjects or the patterns is reported once, not again as a missing
        // case or an unreachable arm.
        let mut clean = self.diagnostics.len() == before;
        let mut first: Option<(Type, Span)> = None;
        for arm in arms {
            clean &= arm.patterns.len() == subjects.len();
            for (index, pattern) in arm.patterns.iter().enumerate() {
                let (ty, span) = match subject_types.get(index) {
                    Some(ty) => (ty.clone(), Some(subjects[index].span)),
                    None => (Type::Error, None),
                };
                let before = self.diagnostics.len();
                let saved = self.current_match.replace(match_span);
                self.pattern(pattern, &ty, span);
                self.current_match = saved;
                clean &= self.diagnostics.len() == before;
            }
            let result_span = match &arm.body {
                ArmBody::Expr(expr) => expr.span,
                ArmBody::Block(block) => block.result.span,
            };
            match (expected, &first) {
                (Some(expected), _) => {
                    self.arm_body(&arm.body, Some(expected));
                }
                (None, None) => {
                    let ty = self.arm_body(&arm.body, None);
                    first = Some((ty, result_span));
                }
                (None, Some((ty, span))) => {
                    let expected = Expected::new(ty.clone(), Origin::FirstArm(*span));
                    self.arm_body(&arm.body, Some(&expected));
                }
            }
        }
        if clean && let Some(last) = subjects.last() {
            self.matches.push(MatchSite {
                span: match_span,
                head: Span {
                    start: match_span.start,
                    end: last.span.end,
                },
                subjects: subject_types,
                arms,
            });
        }
        match (expected, first) {
            (Some(expected), _) => expected.ty.clone(),
            (None, Some((ty, _))) => ty,
            (None, None) => Type::Error,
        }
    }

    fn arm_body(&mut self, body: &'a ArmBody, expected: Option<&Expected>) -> Type {
        match body {
            ArmBody::Expr(expr) => self.expr(expr, expected),
            ArmBody::Block(block) => self.block(block, expected),
        }
    }

    // ----- Patterns ---------------------------------------------------------------------------

    fn pattern(&mut self, pattern: &'a ast::Pattern, subject: &Type, subject_span: Option<Span>) {
        match &pattern.kind {
            PatternKind::Wildcard | PatternKind::Error => {}
            PatternKind::Bind(ident) => {
                self.bindings.insert(ident.span, subject.clone());
            }
            PatternKind::Int(_) => {
                self.pattern_type(&Type::int(), subject, pattern.span, subject_span);
            }
            PatternKind::String(_) => {
                self.pattern_type(&Type::string(), subject, pattern.span, subject_span);
            }
            PatternKind::List { items, rest } => {
                let element = self.fresh(None);
                let list = Type::list(element.clone());
                self.pattern_type(&list, subject, pattern.span, subject_span);
                for item in items {
                    self.pattern(item, &element, None);
                }
                if let Some(rest) = rest
                    && let PatternKind::Bind(ident) = &rest.kind
                {
                    self.bindings.insert(ident.span, list);
                }
            }
            PatternKind::Constructor { name, args, .. } => {
                let env = self.env;
                match self.names.get(&name.span) {
                    // A prelude constructor, resolved by its name.
                    Some(NameRef::Constructor(id)) => match env.ctors.get(id) {
                        Some(&(type_id, index)) => {
                            self.constructor_pattern(
                                type_id,
                                index,
                                pattern,
                                subject,
                                subject_span,
                                None,
                            );
                        }
                        None => self.pattern_args(args, |_| Type::Error),
                    },
                    // Any other constructor, found from the type of the value matched.
                    Some(NameRef::PatternConstructor) => match self.resolve(subject) {
                        Type::Var(_) => {
                            let written = sub_patterns(args);
                            let types: Vec<Type> =
                                written.iter().map(|_| self.fresh(None)).collect();
                            for (inner, ty) in written.iter().zip(&types) {
                                self.pattern(inner, ty, None);
                            }
                            self.deferred.push(Deferred::Pattern {
                                subject: subject.clone(),
                                pattern,
                                subject_span,
                                args: types,
                                site: self.current_match,
                            });
                        }
                        resolved => {
                            self.pattern_from_type(&resolved, pattern, subject, subject_span, None);
                        }
                    },
                    _ => self.pattern_args(args, |_| Type::Error),
                }
            }
        }
    }

    /// A constructor pattern whose constructor is found from `resolved`, the type of the value
    /// it matches (decision 0028). `args`, when the pattern was deferred, are the types its
    /// sub-patterns were already checked against.
    fn pattern_from_type(
        &mut self,
        resolved: &Type,
        pattern: &'a ast::Pattern,
        subject: &Type,
        subject_span: Option<Span>,
        args: Option<&[Type]>,
    ) {
        let PatternKind::Constructor {
            name,
            args: written,
            ..
        } = &pattern.kind
        else {
            return;
        };
        let env = self.env;
        let found = match resolved {
            Type::Con(id, _) => env.types[*id as usize]
                .constructors
                .iter()
                .position(|c| c.name == name.name)
                .map(|index| (*id, index)),
            _ => None,
        };
        let problem = match found {
            Some((type_id, index)) => {
                let private = self.private_type(type_id, name.span);
                if !private && let Some(&ctor) = env.ctor_ids.get(&(type_id, index)) {
                    self.pattern_ctors.insert(name.span, ctor);
                    self.constructor_pattern(type_id, index, pattern, subject, subject_span, args);
                    return;
                }
                private
            }
            None => false,
        };
        if !problem && *resolved != Type::Error {
            let diagnostic = self.not_a_constructor_of(resolved, name, subject_span);
            self.error(diagnostic);
        }
        match args {
            None => self.pattern_args(written, |_| Type::Error),
            Some(types) => {
                for ty in types {
                    self.poison(ty);
                }
            }
        }
    }

    /// Reports a pattern on a type that is private to another module; returns whether it is.
    fn private_type(&mut self, type_id: super::ty::TypeId, at: Span) -> bool {
        let env = self.env;
        let info = &env.types[type_id as usize];
        let Some(owner) = info.module else {
            return false;
        };
        let module = &env.input.modules[owner];
        if owner == self.module || module.ast.type_decl.as_ref().is_none_or(|d| d.public) {
            return false;
        }
        self.error(
            Diagnostic::new(
                format!(
                    "type `{}` is private to module `{}`",
                    info.name, module.path
                ),
                at,
            )
            .with_label("not `pub`")
            .with_help(format!(
                "mark the type `pub` in `{}` to use it here",
                module.source.name()
            )),
        );
        true
    }

    /// `name` in a pattern is not a constructor of `ty`, the type of the value matched.
    fn not_a_constructor_of(
        &self,
        ty: &Type,
        name: &Ident,
        subject_span: Option<Span>,
    ) -> Diagnostic {
        let (shown, constructors) = match ty {
            Type::Con(id, _) => {
                let info = &self.env.types[*id as usize];
                let names: Vec<String> = info
                    .constructors
                    .iter()
                    .map(|c| format!("`{}`", c.name))
                    .collect();
                (info.name.clone(), names)
            }
            other => (self.show(other), Vec::new()),
        };
        let help = if !constructors.is_empty() {
            format!(
                "the {} of `{shown}` {} {}",
                if constructors.len() == 1 {
                    "constructor"
                } else {
                    "constructors"
                },
                if constructors.len() == 1 { "is" } else { "are" },
                join_words(&constructors)
            )
        } else if ty.is_con(builtin::INT) || ty.is_con(builtin::STRING) {
            format!("`{shown}` has no constructors: match it with a literal, a name or `_`")
        } else if ty.is_con(builtin::LIST) {
            "a list has no constructors: match it with `[]`, `[x, ..rest]`, a name or `_`"
                .to_string()
        } else if ty.is_con(builtin::FLOAT) {
            "floats are not patterns: compare with `<`, `>` or `.compare(...)` and match the result"
                .to_string()
        } else {
            format!("`{shown}` has no constructors: match it with a name or `_`")
        };
        let mut diagnostic = Diagnostic::new(
            format!("`{shown}` has no constructor `{}`", name.name),
            name.span,
        )
        .with_label(format!("not a constructor of `{shown}`"))
        .with_help(help);
        if let Some(subject_span) = subject_span {
            diagnostic =
                diagnostic.with_secondary(subject_span, format!("this is `{}`", self.show(ty)));
        }
        diagnostic
    }

    /// Checks a constructor pattern of a known constructor against the value it matches, and
    /// its sub-patterns against the constructor's fields. `args`, when the pattern was
    /// deferred, are the types its sub-patterns were already checked against.
    fn constructor_pattern(
        &mut self,
        type_id: super::ty::TypeId,
        index: usize,
        pattern: &'a ast::Pattern,
        subject: &Type,
        subject_span: Option<Span>,
        args: Option<&[Type]>,
    ) {
        let PatternKind::Constructor { args: written, .. } = &pattern.kind else {
            return;
        };
        let env = self.env;
        let info = &env.types[type_id as usize];
        let fresh: Vec<Type> = info.params.iter().map(|p| self.fresh(Some(p))).collect();
        let ty = Type::Con(type_id, fresh.clone());
        self.pattern_type(&ty, subject, pattern.span, subject_span);
        let ctor = &info.constructors[index];
        let fields: Vec<(&'a ast::Pattern, Type)> = match written {
            PatternArgs::None => Vec::new(),
            PatternArgs::Positional(inner) => {
                let field = ctor
                    .fields
                    .first()
                    .map_or(Type::Error, |f| f.ty.instantiate(&fresh));
                vec![(&**inner, field)]
            }
            PatternArgs::Fields(fields) => fields
                .iter()
                .map(|field| {
                    let ty = ctor
                        .fields
                        .iter()
                        .find(|f| f.name == field.name.name)
                        .map_or(Type::Error, |f| f.ty.instantiate(&fresh));
                    (&field.pattern, ty)
                })
                .collect(),
        };
        for (position, (inner, field)) in fields.into_iter().enumerate() {
            match args.and_then(|types| types.get(position)) {
                None => self.pattern(inner, &field, None),
                Some(checked) => self.pattern_type(checked, &field, inner.span, None),
            }
        }
    }

    fn pattern_args(&mut self, args: &'a PatternArgs, ty: impl Fn(&str) -> Type) {
        match args {
            PatternArgs::None => {}
            PatternArgs::Positional(inner) => self.pattern(inner, &ty(""), None),
            PatternArgs::Fields(fields) => {
                for field in fields {
                    self.pattern(&field.pattern, &ty(&field.name.name), None);
                }
            }
        }
    }

    fn pattern_type(
        &mut self,
        pattern: &Type,
        subject: &Type,
        span: Span,
        subject_span: Option<Span>,
    ) {
        if self.unify(pattern, subject) {
            return;
        }
        let p = self.show(pattern);
        let s = self.show(subject);
        let mut diagnostic = Diagnostic::new(
            format!("this pattern matches `{p}` values, but the value matched is `{s}`"),
            span,
        )
        .with_label(format!("`{p}`"));
        if let Some(subject_span) = subject_span {
            diagnostic = diagnostic.with_secondary(subject_span, format!("this is `{s}`"));
        }
        if subject.is_con(builtin::FLOAT) || self.resolve(subject).is_con(builtin::FLOAT) {
            diagnostic = diagnostic.with_help(
                "floats are not patterns: compare with `<`, `>` or `.compare(...)` and match the result",
            );
        }
        self.error(diagnostic);
    }

    // ----- Exhaustiveness and reachability -----------------------------------------------------

    /// The pattern as the exhaustiveness check sees it, or `None` when it has an error that the
    /// resolver reports (an unknown constructor, fields that do not match its declaration).
    fn pat(&self, pattern: &ast::Pattern) -> Option<Pat> {
        Some(match &pattern.kind {
            PatternKind::Wildcard | PatternKind::Bind(_) => Pat::Wild,
            PatternKind::Error => return None,
            PatternKind::Int(digits) => Pat::Int(digits.parse::<BigInt>().ok()?),
            PatternKind::String(text) => Pat::String(text.clone()),
            PatternKind::List { items, rest } => {
                let items = items.iter().map(|p| self.pat(p)).collect::<Option<_>>()?;
                match rest {
                    Some(_) => Pat::Rest(items),
                    None => Pat::List(items),
                }
            }
            PatternKind::Constructor { name, args, .. } => {
                let id = match self.names.get(&name.span) {
                    Some(NameRef::Constructor(id)) => id,
                    Some(NameRef::PatternConstructor) => self.pattern_ctors.get(&name.span)?,
                    _ => return None,
                };
                let &(type_id, index) = self.env.ctors.get(id)?;
                let fields = &self.env.types[type_id as usize].constructors[index].fields;
                let args = match args {
                    PatternArgs::None if fields.is_empty() => Vec::new(),
                    PatternArgs::Positional(inner) if fields.len() == 1 => vec![self.pat(inner)?],
                    PatternArgs::Fields(given) if given.len() == fields.len() => {
                        let mut args = vec![None; fields.len()];
                        for field in given {
                            let position = fields.iter().position(|f| f.name == field.name.name)?;
                            if args[position].is_some() {
                                return None;
                            }
                            args[position] = Some(self.pat(&field.pattern)?);
                        }
                        args.into_iter().collect::<Option<_>>()?
                    }
                    _ => return None,
                };
                Pat::Variant(type_id, index as u32, args)
            }
        })
    }

    /// Reports the values a `match` misses and its arms that can never match (SPEC 5.3).
    fn check_match(&mut self, site: MatchSite<'a>) {
        let mut has_error = false;
        for ty in &site.subjects {
            self.zonk(ty).visit(&mut |t| has_error |= *t == Type::Error);
        }
        if has_error || self.dirty_matches.contains(&site.span) {
            return;
        }
        let rows: Option<Vec<Vec<Pat>>> = site
            .arms
            .iter()
            .map(|arm| arm.patterns.iter().map(|p| self.pat(p)).collect())
            .collect();
        let Some(rows) = rows else {
            return;
        };
        let env = self.env;
        let Some(report) = exhaustive::check(&env.types, &rows) else {
            return;
        };
        let printer = Printer { types: &env.types };
        let patterns_span = |arm: &ast::Arm| match (arm.patterns.first(), arm.patterns.last()) {
            (Some(first), Some(last)) => first.span.to(last.span),
            _ => arm.span,
        };
        for &(index, cover) in &report.unreachable {
            let arm = &site.arms[index];
            let mut diagnostic = Diagnostic::new(
                "this arm can never match: earlier arms cover every value it matches",
                patterns_span(arm),
            )
            .with_label("unreachable arm");
            if let Some(cover) = cover {
                diagnostic = diagnostic.with_secondary(
                    patterns_span(&site.arms[cover]),
                    "this arm already matches all of them",
                );
            }
            self.error(diagnostic.with_help(
                "remove the arm; if it should handle some values differently, move it above the arms that match them",
            ));
        }
        if report.missing.is_empty() {
            return;
        }
        let catch_all = vec!["_"; site.subjects.len()].join(", ");
        let shown: Vec<String> = report
            .missing
            .iter()
            .take(3)
            .map(|row| format!("`{}`", printer.row(row)))
            .collect();
        let others = report.missing.len() - shown.len();
        let list = match (others, report.more) {
            (0, false) => join_words(&shown),
            (_, true) => format!("{} and more", shown.join(", ")),
            (n, false) => format!("{} and {n} more", shown.join(", ")),
        };
        let only_wildcards = report.missing.len() == 1
            && report.missing[0]
                .iter()
                .all(|w| *w == exhaustive::Witness::Wild);
        let diagnostic = if only_wildcards {
            let message = match site.subjects.as_slice() {
                [subject] => format!("this `match` does not cover every `{}`", self.show(subject)),
                _ => "this `match` does not cover every value".to_string(),
            };
            Diagnostic::new(message, site.head)
                .with_label("no arm matches the other values")
                .with_help(format!(
                    "add a last arm `{catch_all} -> ...` (or a name instead of `_`) for the values the other arms do not match"
                ))
        } else if report.missing.len() == 1 {
            let case = printer.row(&report.missing[0]);
            Diagnostic::new(format!("this `match` does not cover `{case}`"), site.head)
                .with_label(format!("no arm matches `{case}`"))
                .with_help(format!("add an arm `{case} -> ...`"))
        } else {
            Diagnostic::new(format!("this `match` does not cover {list}"), site.head)
                .with_label("no arm matches these values")
                .with_help(format!(
                    "add an arm for each missing case, or a last arm `{catch_all} -> ...` if they are all handled the same way"
                ))
        };
        self.error(diagnostic);
    }

    // ----- Operators --------------------------------------------------------------------------

    /// Requires an operand of an arithmetic or ordering operator to be `Int` or `Float`; a type
    /// not known yet is checked at the end of the function.
    fn numeric(&mut self, ty: &Type, span: Span, op: &'static str) -> bool {
        match self.resolve(ty) {
            Type::Var(_) => {
                self.numeric.push((ty.clone(), span, op));
                true
            }
            other if is_numeric(&other) => true,
            other => {
                let diagnostic = self.not_numeric(op, &other, span);
                self.error(diagnostic);
                false
            }
        }
    }

    fn not_numeric(&self, op: &str, ty: &Type, span: Span) -> Diagnostic {
        let shown = self.show(ty);
        let mut diagnostic = Diagnostic::new(
            format!("`{op}` only works on `Int` and `Float`, found `{shown}`"),
            span,
        )
        .with_label(format!("`{shown}`"));
        let ordering = matches!(op, "<" | "<=" | ">" | ">=");
        let help = if ordering && self.has_method(ty, "compare") {
            Some("order other values with `.compare(...)`, which returns an `Order` (SPEC 3.5)")
        } else if op == "+" && ty.is_con(builtin::STRING) {
            Some("text is built with interpolation: `\"{a}{b}\"`")
        } else if op == "+" && ty.is_con(builtin::LIST) {
            Some("join two lists with `.append(...)`")
        } else {
            None
        };
        if let Some(help) = help {
            diagnostic = diagnostic.with_help(help);
        }
        diagnostic
    }

    fn binary(&mut self, op: BinaryOp, left: &'a Expr, right: &'a Expr, span: Span) -> Type {
        let symbol = op.symbol();
        match op {
            BinaryOp::And | BinaryOp::Or => {
                let expected = Expected::new(Type::bool(), Origin::Logic(symbol));
                self.expr(left, Some(&expected));
                self.expr(right, Some(&expected));
                Type::bool()
            }
            BinaryOp::Equal | BinaryOp::NotEqual => {
                let l = self.expr(left, None);
                let r = self.expr(right, None);
                if self.unify(&l, &r) {
                    self.equalities.push((l, span));
                } else {
                    let diagnostic = self.operands_differ(symbol, &l, &r, left, right, "compares");
                    self.error(diagnostic);
                }
                Type::bool()
            }
            _ => {
                let arithmetic = matches!(
                    op,
                    BinaryOp::Add
                        | BinaryOp::Subtract
                        | BinaryOp::Multiply
                        | BinaryOp::Divide
                        | BinaryOp::Remainder
                );
                let l = self.expr(left, None);
                let r = self.expr(right, None);
                let ok = if self.unify(&l, &r) {
                    self.numeric(&l, span, symbol)
                } else {
                    let diagnostic = self.operands_differ(symbol, &l, &r, left, right, "needs");
                    self.error(diagnostic);
                    false
                };
                match (arithmetic, ok) {
                    (true, true) => l,
                    (true, false) => Type::Error,
                    (false, _) => Type::bool(),
                }
            }
        }
    }

    fn operands_differ(
        &self,
        op: &str,
        l: &Type,
        r: &Type,
        left: &Expr,
        right: &Expr,
        verb: &str,
    ) -> Diagnostic {
        let ls = self.show(l);
        let rs = self.show(r);
        let message = if verb == "compares" {
            format!("`{op}` compares values of the same type, found `{ls}` and `{rs}`")
        } else {
            format!("`{op}` needs two values of the same type, found `{ls}` and `{rs}`")
        };
        let mut diagnostic = Diagnostic::new(message, right.span)
            .with_label(format!("`{rs}`"))
            .with_secondary(left.span, format!("`{ls}`"));
        let numbers = |a: &Type, b: &Type| {
            self.resolve(a).is_con(builtin::INT) && self.resolve(b).is_con(builtin::FLOAT)
        };
        if numbers(l, r) || numbers(r, l) {
            diagnostic = diagnostic.with_help(
                "operators never mix types: convert one side, with `.toFloat()` on the `Int` or `.round()` on the `Float`",
            );
        }
        diagnostic
    }

    // ----- `?` --------------------------------------------------------------------------------

    fn try_expr(&mut self, operand: &'a Expr, span: Span) -> Type {
        let ty = self.expr(operand, None);
        if self.returns.is_empty() {
            // In a constant: already reported by the resolver.
            return Type::Error;
        }
        if let Type::Var(_) = self.resolve(&ty) {
            let result = self.fresh(None);
            self.deferred.push(Deferred::Try {
                operand: ty,
                target: operand,
                span,
                result: result.clone(),
                returns: self.returns.clone(),
            });
            return result;
        }
        self.try_on(&ty, operand, span)
    }

    fn try_on(&mut self, operand: &Type, target: &Expr, span: Span) -> Type {
        let Some(ret) = self.returns.last().cloned() else {
            return Type::Error;
        };
        let operand = self.resolve(operand);
        let returned = self.resolve(&ret.ty);
        let shown_ret = self.show(&returned);
        let function = match &ret.annotation {
            Some((_, name)) => format!("`{name}`"),
            None => "this function".to_string(),
        };
        let with_annotation = |diagnostic: Diagnostic| match &ret.annotation {
            Some((span, name)) => {
                diagnostic.with_secondary(*span, format!("`{name}` returns `{shown_ret}`"))
            }
            None => diagnostic,
        };
        match &operand {
            Type::Error => Type::Error,
            Type::Con(id, args) if *id == builtin::RESULT && args.len() == 2 => {
                let (value, error) = (args[0].clone(), args[1].clone());
                match &returned {
                    Type::Con(rid, rargs) if *rid == builtin::RESULT && rargs.len() == 2 => {
                        let expected_error = rargs[1].clone();
                        if !self.unify(&error, &expected_error) {
                            let found = self.show(&error);
                            let wanted = self.show(&expected_error);
                            let diagnostic = Diagnostic::new(
                                format!(
                                    "`?` returns this error from {function}, but its error type is `{found}`, not `{wanted}`"
                                ),
                                span,
                            )
                            .with_label(format!("an error of type `{found}`"))
                            .with_help(format!(
                                "convert the error with `.mapError(...)`, from `{found}` to `{wanted}`, before `?`"
                            ));
                            self.error(with_annotation(diagnostic));
                        }
                    }
                    Type::Var(_) => {
                        let value = self.fresh(None);
                        self.unify(&returned, &Type::result(value, error));
                    }
                    Type::Error => {}
                    Type::Con(rid, _) if *rid == builtin::OPTION => {
                        let diagnostic = Diagnostic::new(
                            format!("`?` on a `Result` inside {function}, which returns an `Option`"),
                            span,
                        )
                        .with_label("a `Result`")
                        .with_help(
                            "`?` does not mix `Option` and `Result`: convert this value with `.toOption()`",
                        );
                        self.error(with_annotation(diagnostic));
                    }
                    _ => {
                        let diagnostic = Diagnostic::new(
                            format!(
                                "`?` on a `Result` needs {function} to return a `Result`, but it returns `{shown_ret}`"
                            ),
                            span,
                        )
                        .with_label("returns the error from the function")
                        .with_help("read the value with `match` instead, or make the function return a `Result`");
                        self.error(with_annotation(diagnostic));
                    }
                }
                value
            }
            Type::Con(id, args) if *id == builtin::OPTION && args.len() == 1 => {
                let value = args[0].clone();
                match &returned {
                    Type::Con(rid, _) if *rid == builtin::OPTION => {}
                    Type::Var(_) => {
                        let inner = self.fresh(None);
                        self.unify(&returned, &Type::option(inner));
                    }
                    Type::Error => {}
                    Type::Con(rid, _) if *rid == builtin::RESULT => {
                        let diagnostic = Diagnostic::new(
                            format!("`?` on an `Option` inside {function}, which returns a `Result`"),
                            span,
                        )
                        .with_label("an `Option`")
                        .with_help(
                            "`?` does not mix `Option` and `Result`: convert this value with `.toResult(error)`",
                        );
                        self.error(with_annotation(diagnostic));
                    }
                    _ => {
                        let diagnostic = Diagnostic::new(
                            format!(
                                "`?` on an `Option` needs {function} to return an `Option`, but it returns `{shown_ret}`"
                            ),
                            span,
                        )
                        .with_label("returns `None` from the function")
                        .with_help("read the value with `match` or `.withDefault(...)` instead, or make the function return an `Option`");
                        self.error(with_annotation(diagnostic));
                    }
                }
                value
            }
            other => {
                let shown = self.show(other);
                self.error(
                    Diagnostic::new(
                        format!("`?` works on `Result` and `Option` values, found `{shown}`"),
                        target.span,
                    )
                    .with_label(format!("`{shown}`")),
                );
                Type::Error
            }
        }
    }

    // ----- Fields and calls -------------------------------------------------------------------

    fn field_access(&mut self, target: &'a Expr, field: &'a Ident) -> Type {
        let ty = self.expr(target, None);
        match self.resolve(&ty) {
            Type::Var(_) => {
                let result = self.fresh(None);
                self.deferred.push(Deferred::Field {
                    receiver: ty,
                    target,
                    field,
                    result: result.clone(),
                });
                result
            }
            receiver => self.field_on(&receiver, target, field),
        }
    }

    /// The type of the field `field` of a value of type `receiver`, when every constructor of
    /// the type has it.
    fn field_on(&mut self, receiver: &Type, target: &Expr, field: &Ident) -> Type {
        let name = field.name.as_str();
        match receiver {
            Type::Error | Type::Var(_) => Type::Error,
            Type::Con(id, args) => {
                let env = self.env;
                let info = &env.types[*id as usize];
                let having: Vec<(&str, &FieldInfo)> = info
                    .constructors
                    .iter()
                    .filter_map(|c| {
                        c.fields
                            .iter()
                            .find(|f| f.name == name)
                            .map(|f| (c.name.as_str(), f))
                    })
                    .collect();
                if !having.is_empty() && having.len() == info.constructors.len() {
                    let ty = having[0].1.ty.instantiate(args);
                    for (_, other) in &having[1..] {
                        let other = other.ty.instantiate(args);
                        if !self.unify(&ty, &other) {
                            let shown = self.show(receiver);
                            self.error(
                                Diagnostic::new(
                                    format!(
                                        "field `{name}` has a different type in each constructor of `{shown}`"
                                    ),
                                    field.span,
                                )
                                .with_help("read it in a `match` arm"),
                            );
                            return Type::Error;
                        }
                    }
                    return ty;
                }
                let shown = self.show(receiver);
                if !having.is_empty() {
                    let owners: Vec<String> =
                        having.iter().map(|(ctor, _)| format!("`{ctor}`")).collect();
                    let example = having[0].0;
                    self.error(
                        Diagnostic::new(
                            format!(
                                "not every `{shown}` has a field `{name}`: only {} {}",
                                join_words(&owners),
                                if owners.len() == 1 { "does" } else { "do" }
                            ),
                            field.span,
                        )
                        .with_label("not in every constructor")
                        .with_help(format!(
                            "read it in a `match` arm that matches `{example}(...)`"
                        )),
                    );
                    return Type::Error;
                }
                let target_text = self.quote(target).unwrap_or("value");
                let mut diagnostic =
                    Diagnostic::new(format!("`{shown}` has no field `{name}`"), field.span)
                        .with_label("unknown field");
                if self.has_method(receiver, name) {
                    diagnostic = diagnostic.with_help(format!(
                        "`{name}` is a method: call it, `{target_text}.{name}()`; to pass it to another function, wrap the call in a lambda"
                    ));
                } else if let Some(ctor) = info.constructors.first()
                    && !ctor.fields.is_empty()
                {
                    let fields: Vec<String> = ctor
                        .fields
                        .iter()
                        .map(|f| format!("`{}`", f.name))
                        .collect();
                    diagnostic = diagnostic
                        .with_help(format!("the fields of `{shown}` are {}", fields.join(", ")));
                }
                self.error(diagnostic);
                Type::Error
            }
            Type::Fn(..) => {
                self.error(
                    Diagnostic::new(format!("a function has no field `{name}`"), field.span)
                        .with_label("unknown field"),
                );
                Type::Error
            }
            Type::Rigid(n) => {
                let var = self.rigid[*n as usize].clone();
                self.error(
                    Diagnostic::new(
                        format!("a value of type `{var}` has no field `{name}`"),
                        field.span,
                    )
                    .with_label("unknown field")
                    .with_help(format!(
                        "`{var}` is a type variable: the function works for every type, so nothing is known about its values"
                    )),
                );
                Type::Error
            }
            Type::Gen(_) => Type::Error,
        }
    }

    fn call(&mut self, callee: &'a Expr, args: &'a [Expr], span: Span) -> Type {
        let env = self.env;
        let ident = match &callee.kind {
            ExprKind::Field { target, field } => {
                return self.method_call(target, field, args, span);
            }
            ExprKind::Name(ident) | ExprKind::Qualified { name: ident, .. } => Some(ident),
            _ => None,
        };
        if let Some(ident) = ident {
            let written = self.text(callee.span).to_string();
            match self.names.get(&ident.span) {
                Some(&NameRef::Function(id)) => {
                    let ty = self.instantiate_function(id, callee.span, written.clone());
                    let decl = env.fn_decls[id as usize]
                        .filter(|(m, _)| *m == self.module)
                        .map(|(_, decl)| decl);
                    if let Type::Fn(params, ret) = ty {
                        self.check_args(&params, args, &written, decl, 0, span);
                        return *ret;
                    }
                    self.loose_args(args);
                    return Type::Error;
                }
                Some(&NameRef::Native(id)) => {
                    let ty = self.instantiate_native(id, callee.span, native_name(id));
                    if let Some(instance) = self.instances.last_mut()
                        && instance.span == callee.span
                    {
                        instance.call = Some(span);
                    }
                    if let Type::Fn(params, ret) = ty {
                        self.check_args(&params, args, &native_name(id), None, 0, span);
                        return *ret;
                    }
                }
                _ => {}
            }
        }
        let ty = self.expr(callee, None);
        self.call_value(&ty, args, callee, span)
    }

    /// Checks arguments without expected types (after an error).
    fn loose_args(&mut self, args: &'a [Expr]) {
        for arg in args {
            self.expr(arg, None);
        }
    }

    /// Checks the arguments of a call against the parameter types. `decl` is the declaration of
    /// the callee when it is in this file, and `skip` the number of its parameters already
    /// given (the receiver of a method).
    fn check_args(
        &mut self,
        params: &[Type],
        args: &'a [Expr],
        callee: &str,
        decl: Option<&FnDecl>,
        skip: usize,
        span: Span,
    ) {
        if params.len() != args.len() {
            let takes = match params.len() {
                0 => "no arguments".to_string(),
                n => plural(n, "argument"),
            };
            let mut diagnostic = Diagnostic::new(
                format!(
                    "`{callee}` takes {takes}, but {} given",
                    match args.len() {
                        1 => "1 was".to_string(),
                        n => format!("{n} were"),
                    }
                ),
                span,
            )
            .with_label("wrong number of arguments");
            if let Some(decl) = decl {
                diagnostic = diagnostic.with_secondary(decl.name.span, "declared here");
            }
            if !params.is_empty() {
                let types: Vec<String> = params.iter().map(|p| self.show(p)).collect();
                diagnostic = diagnostic.with_help(format!(
                    "the arguments of `{callee}` are ({})",
                    types.join(", ")
                ));
            }
            self.error(diagnostic);
        }
        for (index, arg) in args.iter().enumerate() {
            match params.get(index) {
                Some(param) => {
                    let declared = decl
                        .and_then(|d| d.params.get(index + skip))
                        .map(|p| (p.name.name.clone(), p.name.span));
                    let expected = Expected::new(
                        param.clone(),
                        Origin::Argument {
                            callee: callee.to_string(),
                            index: index + 1,
                            param: declared,
                        },
                    );
                    self.expr(arg, Some(&expected));
                }
                None => {
                    self.expr(arg, None);
                }
            }
        }
    }

    /// A call of a value: a parameter, a `let`, a field (`counter.step(1)`).
    fn call_value(&mut self, ty: &Type, args: &'a [Expr], callee: &Expr, span: Span) -> Type {
        let name = match self.quote(callee) {
            Some(text) => text.to_string(),
            None => "this function".to_string(),
        };
        match self.resolve(ty) {
            Type::Fn(params, ret) => {
                self.check_args(&params, args, &name, None, 0, span);
                *ret
            }
            Type::Var(_) => {
                let params: Vec<Type> = args.iter().map(|arg| self.expr(arg, None)).collect();
                let ret = self.fresh(None);
                self.unify(ty, &Type::Fn(params, Box::new(ret.clone())));
                ret
            }
            Type::Error => {
                self.loose_args(args);
                Type::Error
            }
            other => {
                let shown = self.show(&other);
                self.error(
                    Diagnostic::new(format!("`{name}` is not a function"), callee.span)
                        .with_label(format!("`{shown}`, not a function"))
                        .with_help("only functions can be called"),
                );
                self.loose_args(args);
                Type::Error
            }
        }
    }

    fn method_call(
        &mut self,
        target: &'a Expr,
        name: &'a Ident,
        args: &'a [Expr],
        span: Span,
    ) -> Type {
        let ty = self.expr(target, None);
        match self.resolve(&ty) {
            Type::Var(_) => {
                let result = self.fresh(None);
                self.deferred.push(Deferred::Method {
                    receiver: ty,
                    target,
                    name,
                    args,
                    span,
                    result: result.clone(),
                    returns: self.returns.clone(),
                });
                result
            }
            receiver => self.method_on(&receiver, target, name, args, span),
        }
    }

    /// `receiver.name(args)`: a function stored in a field, or a method of the receiver's
    /// module (decision 0015).
    fn method_on(
        &mut self,
        receiver: &Type,
        target: &'a Expr,
        name: &'a Ident,
        args: &'a [Expr],
        span: Span,
    ) -> Type {
        let env = self.env;
        let input = env.input;
        if matches!(receiver, Type::Error | Type::Var(_)) {
            self.loose_args(args);
            return Type::Error;
        }
        // A function stored in a field.
        if let Type::Con(id, _) = receiver {
            let info = &env.types[*id as usize];
            let in_every = !info.constructors.is_empty()
                && info
                    .constructors
                    .iter()
                    .all(|c| c.fields.iter().any(|f| f.name == name.name));
            if in_every {
                self.method_targets.insert(name.span, MethodTarget::Field);
                let field = self.field_on(receiver, target, name);
                let callee = Expr {
                    kind: ExprKind::Error,
                    span: target.span.to(name.span),
                };
                return self.call_value(&field, args, &callee, span);
            }
        }
        let methods = self
            .info(receiver)
            .map_or(Methods::None, |info| info.methods);
        match methods {
            Methods::Native(m) => {
                if let Some((index, function)) = MODULES[m].function(&name.name)
                    && function.method
                {
                    let id = NativeId {
                        module: m as u16,
                        index: index as u16,
                    };
                    self.method_targets
                        .insert(name.span, MethodTarget::Native(id));
                    let callee = native_name(id);
                    let ty = self.instantiate_native(id, name.span, callee.clone());
                    if let Some(instance) = self.instances.last_mut()
                        && instance.span == name.span
                    {
                        instance.call = Some(span);
                    }
                    if function.name == "map"
                        && let Type::Fn(_, ret) = &ty
                        && let Type::Con(_, ret_args) = ret.as_ref()
                        && let Some(mapped) = ret_args.first()
                    {
                        self.maps.push((mapped.clone(), name.span, MODULES[m].name));
                    }
                    return self.apply_method(ty, receiver, target, args, &callee, None, span);
                }
            }
            Methods::Project(m) => {
                let symbols = &input.symbols[m];
                if let Some(&(id, public)) = symbols.functions.get(&name.name)
                    && input.functions[id as usize].method
                {
                    self.method_targets
                        .insert(name.span, MethodTarget::Function(id));
                    let module = &input.modules[m];
                    if !public && m != self.module {
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "method `{}` is private to module `{}`",
                                    name.name, module.path
                                ),
                                name.span,
                            )
                            .with_label("not `pub`")
                            .with_help(format!(
                                "mark it `pub` in `{}` to call it here",
                                module.source.name()
                            )),
                        );
                    }
                    let callee = if m == self.module {
                        name.name.clone()
                    } else {
                        format!("{}::{}", module.name(), name.name)
                    };
                    let ty = self.instantiate_function(id, name.span, callee.clone());
                    let decl = env.fn_decls[id as usize]
                        .filter(|(dm, _)| *dm == self.module)
                        .map(|(_, d)| d);
                    return self.apply_method(ty, receiver, target, args, &callee, decl, span);
                }
                if symbols.incomplete {
                    self.loose_args(args);
                    return Type::Error;
                }
            }
            Methods::None => {}
        }
        let diagnostic = self.unknown_method(receiver, name);
        self.error(diagnostic);
        self.loose_args(args);
        Type::Error
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_method(
        &mut self,
        ty: Type,
        receiver: &Type,
        target: &'a Expr,
        args: &'a [Expr],
        callee: &str,
        decl: Option<&FnDecl>,
        span: Span,
    ) -> Type {
        let Type::Fn(params, ret) = ty else {
            self.loose_args(args);
            return Type::Error;
        };
        if let Some(first) = params.first() {
            let expected = Expected::new(
                first.clone(),
                Origin::Receiver {
                    callee: callee.to_string(),
                },
            );
            self.expect(receiver, &expected, target.span);
        }
        let rest = params.get(1..).unwrap_or(&[]);
        self.check_args(rest, args, callee, decl, 1, span);
        *ret
    }

    fn unknown_method(&self, receiver: &Type, name: &Ident) -> Diagnostic {
        let env = self.env;
        let input = env.input;
        let shown = self.show(receiver);
        let wanted = name.name.as_str();
        let base = Diagnostic::new(format!("`{shown}` has no method `{wanted}`"), name.span)
            .with_label("unknown method");
        match receiver {
            Type::Fn(..) => {
                return Diagnostic::new(format!("a function has no method `{wanted}`"), name.span)
                    .with_label("unknown method")
                    .with_help("call the function itself: `f(...)`");
            }
            Type::Rigid(_) => {
                return base.with_help(format!(
                    "`{shown}` is a type variable: the function works for every type, so its values have no methods; take the operation as a parameter, such as `f: fn({shown}) -> String`"
                ));
            }
            Type::Con(id, _) if env.types[*id as usize].methods == Methods::None => {
                return base.with_help(format!(
                    "`{shown}` has no methods: `match` on its values instead"
                ));
            }
            _ => {}
        }
        // The same name in the receiver's module, as a function without a receiver.
        let module_function = match self.info(receiver).map(|info| info.methods) {
            Some(Methods::Native(m)) => MODULES[m]
                .function(wanted)
                .map(|_| MODULES[m].name.to_string()),
            Some(Methods::Project(m)) => input.symbols[m]
                .functions
                .get(wanted)
                .map(|_| input.modules[m].name().to_string()),
            _ => None,
        };
        if let Some(module) = module_function {
            return base.with_help(format!(
                "`{module}::{wanted}` does not take a `{shown}` first: write `{module}::{wanted}(...)`"
            ));
        }
        // A similar method of the same type.
        let candidates: Vec<String> = match self.info(receiver).map(|info| info.methods) {
            Some(Methods::Native(m)) => MODULES[m]
                .functions
                .iter()
                .filter(|f| f.method)
                .map(|f| f.name.to_string())
                .collect(),
            Some(Methods::Project(m)) => input.symbols[m]
                .functions
                .iter()
                .filter(|(_, (id, public))| {
                    input.functions[*id as usize].method && (*public || m == self.module)
                })
                .map(|(name, _)| name.clone())
                .collect(),
            _ => Vec::new(),
        };
        if let Some(similar) = candidates
            .iter()
            .filter(|c| edit_distance(c, wanted) <= 2)
            .min_by_key(|c| (edit_distance(c, wanted), c.as_str()))
        {
            return base.with_help(format!("did you mean `{similar}`?"));
        }
        // A function without a receiver somewhere else, such as `list::range`.
        let elsewhere = MODULES
            .iter()
            .find(|m| !m.tests_only && m.function(wanted).is_some_and(|(_, f)| !f.method))
            .map(|m| m.name.to_string())
            .or_else(|| {
                input.symbols.iter().enumerate().find_map(|(m, symbols)| {
                    let &(id, public) = symbols.functions.get(wanted)?;
                    (!input.functions[id as usize].method && (public || m == self.module))
                        .then(|| input.modules[m].name().to_string())
                })
            });
        if let Some(module) = elsewhere {
            return base.with_help(format!(
                "`{module}::{wanted}` does not take a receiver: write `{module}::{wanted}(...)`"
            ));
        }
        // Types that have it.
        let mut owners: Vec<String> = Vec::new();
        for (m, module) in MODULES.iter().enumerate() {
            if module.function(wanted).is_some_and(|(_, f)| f.method)
                && let Some(ty) = env
                    .types
                    .iter()
                    .find(|t| t.methods == Methods::Native(m) && t.module.is_none())
            {
                owners.push(format!("`{}`", ty.name));
            }
        }
        for (m, symbols) in input.symbols.iter().enumerate() {
            if let Some(&(id, public)) = symbols.functions.get(wanted)
                && input.functions[id as usize].method
                && (public || m == self.module)
                && let Some(ty) = env.module_types[m]
            {
                owners.push(format!("`{}`", env.types[ty as usize].name));
            }
        }
        owners.dedup();
        if owners.is_empty() || owners.len() > 4 {
            return base;
        }
        base.with_help(format!("`{wanted}` is a method of {}", join_words(&owners)))
    }
}

fn is_numeric(ty: &Type) -> bool {
    matches!(ty, Type::Error) || ty.is_con(builtin::INT) || ty.is_con(builtin::FLOAT)
}

/// `list::map`
/// Why a native function that the compiler replaces before the program runs cannot be used as
/// a value, and what to write instead: a call that names its literal right where it is written
/// (SPEC 4.7).
fn resolved_by_the_compiler(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "regex::pattern" => Some((
            "takes a string literal that the compiler checks",
            "call it with a literal where the `Regex` is needed: `regex::pattern(\"a+\")`",
        )),
        "resource::load" => Some((
            "reads a file of `resources/` that the compiler embeds",
            "call it with a literal where the `Resource` is needed: `resource::load(\"config.yaml\")`",
        )),
        _ => None,
    }
}

/// What to do instead of comparing capabilities (SPEC 3.5).
const CAPABILITY_EQUALITY_HELP: &str = "a capability is a permission to reach the world, not data, so it has no equality (SPEC 3.5); compare what was done through it instead (in a test, read the fake: `test::output(console)`, `files.read(path)`, `test::exitCode(process)`), or compare the other data of the type that holds it";

fn native_name(id: NativeId) -> String {
    let module = MODULES[id.module as usize];
    format!("{}::{}", module.name, stdlib::native_function(id).name)
}

/// The number of single-character edits between two names.
fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut current = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let substitution = previous[j] + usize::from(ca != *cb);
            current.push(substitution.min(previous[j + 1] + 1).min(current[j] + 1));
        }
        previous = current;
    }
    previous[b.len()]
}

/// `a`, `a and b`, `a, b and c`.
fn join_words(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The sub-patterns of a constructor pattern, in the order they are written.
fn sub_patterns(args: &PatternArgs) -> Vec<&ast::Pattern> {
    match args {
        PatternArgs::None => Vec::new(),
        PatternArgs::Positional(inner) => vec![&**inner],
        PatternArgs::Fields(fields) => fields.iter().map(|f| &f.pattern).collect(),
    }
}
