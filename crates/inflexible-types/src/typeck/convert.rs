//! Type expressions as written (`List(T)`, `fn(Int) -> Bool`) to [`Type`]s (SPEC 3.2).

use inflexible_syntax::Diagnostic;
use inflexible_syntax::ast::{TypeExpr, TypeExprKind};

use super::ty::{Type, TypeId, TypeInfo};

/// What a PascalCase name in type position refers to, in one module.
pub(crate) enum Lookup {
    Type(TypeId),
    /// The type of an imported project module that is not `pub`: the module path.
    Private(TypeId, String),
    /// The type of a module that is not imported: the import path that would make it available.
    NotImported(String),
    /// Not a type: a type variable.
    Unknown,
}

/// How names that are not types are treated.
pub(crate) enum Vars<'a> {
    /// In a signature, they are type variables introduced by being used (SPEC 3.2); they are
    /// collected here, and the `n`-th one becomes `Gen(n)`.
    Introduce(Vec<String>),
    /// In a type declaration, only the declared parameters (`type Box(T)`) can be used.
    Params {
        type_name: &'a str,
        params: &'a [String],
    },
}

pub(crate) struct Converter<'a> {
    pub types: &'a [TypeInfo],
    pub lookup: &'a dyn Fn(&str) -> Lookup,
    pub vars: Vars<'a>,
    pub errors: Vec<Diagnostic>,
}

impl Converter<'_> {
    pub fn convert(&mut self, expr: &TypeExpr) -> Type {
        match &expr.kind {
            TypeExprKind::Error => Type::Error,
            TypeExprKind::Function { params, ret } => Type::Fn(
                params.iter().map(|p| self.convert(p)).collect(),
                Box::new(self.convert(ret)),
            ),
            TypeExprKind::Named { name, args } => {
                let converted: Vec<Type> = args.iter().map(|a| self.convert(a)).collect();
                match (self.lookup)(&name.name) {
                    Lookup::Type(id) => {
                        let info = &self.types[id as usize];
                        if info.params.len() != converted.len() {
                            self.errors.push(arity_error(info, converted.len(), expr));
                            return Type::Error;
                        }
                        Type::Con(id, converted)
                    }
                    Lookup::Private(id, module) => {
                        self.errors.push(
                            Diagnostic::new(
                                format!(
                                    "type `{}` is private to module `{module}`",
                                    self.types[id as usize].name
                                ),
                                name.span,
                            )
                            .with_label("not `pub`")
                            .with_help(format!(
                                "mark the type `pub` in module `{module}` to use it here"
                            )),
                        );
                        Type::Error
                    }
                    Lookup::NotImported(module) => {
                        self.errors.push(
                            Diagnostic::new(
                                format!(
                                    "type `{}` belongs to module `{module}`, which is not imported",
                                    name.name
                                ),
                                name.span,
                            )
                            .with_label("not imported")
                            .with_help(format!(
                                "add `import {module}` at the top of the file: importing a module makes its type available by name"
                            )),
                        );
                        Type::Error
                    }
                    Lookup::Unknown => {
                        if !args.is_empty() {
                            self.errors.push(
                                Diagnostic::new(
                                    format!("unknown type `{}`", name.name),
                                    name.span,
                                )
                                .with_label("not a type")
                                .with_help(format!(
                                    "a name that is not a type is a type variable, and type variables take no parameters: write `{}`",
                                    name.name
                                )),
                            );
                            return Type::Error;
                        }
                        self.variable(&name.name, name.span)
                    }
                }
            }
        }
    }

    fn variable(&mut self, name: &str, span: inflexible_syntax::Span) -> Type {
        match &mut self.vars {
            Vars::Introduce(names) => {
                let index = match names.iter().position(|n| n == name) {
                    Some(index) => index,
                    None => {
                        names.push(name.to_string());
                        names.len() - 1
                    }
                };
                Type::Gen(index as u32)
            }
            Vars::Params { type_name, params } => match params.iter().position(|p| p == name) {
                Some(index) => Type::Gen(index as u32),
                None => {
                    let help = format!(
                        "if `{name}` is a type variable, declare it as a parameter: `type {type_name}({})`",
                        params
                            .iter()
                            .map(String::as_str)
                            .chain([name])
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    self.errors.push(
                        Diagnostic::new(format!("unknown type `{name}`"), span)
                            .with_label("not a type or a parameter")
                            .with_help(help),
                    );
                    Type::Error
                }
            },
        }
    }
}

fn arity_error(info: &TypeInfo, given: usize, expr: &TypeExpr) -> Diagnostic {
    let expected = info.params.len();
    let (message, help) = if expected == 0 {
        (
            format!("type `{}` takes no type parameters", info.name),
            format!("write `{}`", info.name),
        )
    } else {
        (
            format!(
                "type `{}` takes {}, but {} given",
                info.name,
                plural(expected, "type parameter"),
                match given {
                    0 => "none was".to_string(),
                    1 => "1 was".to_string(),
                    n => format!("{n} were"),
                }
            ),
            format!("write `{}({})`", info.name, info.params.join(", ")),
        )
    };
    let label = if expected == 0 {
        "no parameters"
    } else {
        "wrong number of parameters"
    };
    Diagnostic::new(message, expr.span)
        .with_label(label)
        .with_help(help)
}

pub(crate) fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("1 {word}")
    } else {
        format!("{count} {word}s")
    }
}
