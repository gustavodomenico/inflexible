//! Data types and decoding (decision 0024).
//!
//! `json::serialize`, `j.decode()` and `r.decode()` work on *data types*: Bool, Int,
//! Float, String, List, Option, Dict with String keys, Pair, Entry, the date types, `Json` and
//! `Resource`, and the project types made only of those. A type that holds a function is not one
//! (like the comparable constraint of SPEC 3.5, it is an implicit constraint of the stdlib
//! functions), and neither are `Set`, `Duration`, `Unit` and `Result`, which have no data form.
//!
//! For `decode` the checker also builds the [`Decoder`] of the call: how to read the type it
//! infers at the call, which the interpreter cannot know. A type of another module is read by
//! that module's `fromJson` or `fromResource`, so each module validates its own values.

use std::collections::HashMap;

use super::ty::{Type, TypeId, builtin};
use super::{Env, show_type};
use crate::ir::{DecodeCtor, DecodeType, Decoder, FunctionId, Shape, TextKind};

/// What a document is read from: the module of the `decode` function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    Json,
    Resource,
}

impl Source {
    /// The name of the type of the document.
    fn document(self) -> &'static str {
        match self {
            Source::Json => "Json",
            Source::Resource => "Resource",
        }
    }

    /// The conversion a module writes to be read from this source.
    pub fn conversion(self) -> &'static str {
        match self {
            Source::Json => "fromJson",
            Source::Resource => "fromResource",
        }
    }
}

/// Why a type cannot be used as data.
pub(super) enum Problem {
    /// The type has a part that inference has not solved.
    Unknown,
    /// A sentence that completes "cannot be data because ...".
    Reason(String),
    /// Like `Reason`, for a type that holds itself with ever larger type arguments: it is not
    /// prefixed with the fields that lead to it, which would only repeat the same field.
    Endless(String),
}

/// The stdlib types that are data and are written or read as text.
fn text_kind(name: &str) -> Option<TextKind> {
    match name {
        "Date" => Some(TextKind::Date),
        "Time" => Some(TextKind::Time),
        "Instant" => Some(TextKind::Instant),
        "Zone" => Some(TextKind::Zone),
        _ => None,
    }
}

/// Stdlib types without a data form.
fn has_no_data_form(name: &str) -> Option<&'static str> {
    match name {
        "Set" => Some("a `Set` has no data form: use a `List`"),
        "Duration" => {
            Some("a `Duration` has no data form: use its number of seconds or a `String`")
        }
        "Regex" => Some(
            "a `Regex` has no data form: a pattern is only built from the source, so keep its text in a `String`",
        ),
        "Unit" => Some("`Unit` holds no data"),
        "Result" => Some("a `Result` is a way to report failure, not data"),
        _ if crate::stdlib::CAPABILITIES.contains(&name) => Some(
            "a capability is a permission to reach the world, not data: it cannot be written or read",
        ),
        _ => None,
    }
}

/// The names of the stdlib types that are data: every built-in, prelude and stdlib type that
/// has a data form, in the order of their ids. The error help lists these, so it cannot go
/// stale, and a test compares them with the list of SPEC 13.2.
pub(super) fn data_type_names(types: &[super::ty::TypeInfo]) -> Vec<&str> {
    types
        .iter()
        .filter(|info| info.module.is_none() && has_no_data_form(&info.name).is_none())
        .map(|info| info.name.as_str())
        .collect()
}

/// The end of the help of an error about a type that is not data.
pub(super) fn data_types_help(types: &[super::ty::TypeInfo]) -> String {
    let names: Vec<String> = data_type_names(types)
        .into_iter()
        .map(|name| match name {
            "Dict" => "Dict with String keys".to_string(),
            name => name.to_string(),
        })
        .collect();
    format!(
        "data types are {} and project types made only of those",
        names.join(", ")
    )
}

/// How many instances of one type, with different type arguments, the check of a data type
/// follows inside each other before it decides that the type grows without end.
const MAX_INSTANCES: usize = 16;

/// Whether `ty` is a data type, or why not.
pub(super) fn data_problem(env: &Env, ty: &Type) -> Option<Problem> {
    let mut visiting = Vec::new();
    match check(env, ty, &mut visiting) {
        Some(Problem::Endless(reason)) => Some(Problem::Reason(reason)),
        problem => problem,
    }
}

fn check(env: &Env, ty: &Type, visiting: &mut Vec<(TypeId, Vec<Type>)>) -> Option<Problem> {
    match ty {
        Type::Var(_) => Some(Problem::Unknown),
        Type::Error => None,
        Type::Gen(_) | Type::Rigid(_) => Some(Problem::Reason(
            "its type is a type variable, so it is not known to be data".into(),
        )),
        Type::Fn(..) => Some(Problem::Reason("it holds a function".into())),
        Type::Con(id, args) => {
            let info = &env.types[*id as usize];
            if info.module.is_none() {
                if let Some(reason) = has_no_data_form(&info.name) {
                    return Some(Problem::Reason(reason.into()));
                }
                if *id == builtin::DICT && args[0] != Type::string() {
                    let shown = show_type(&env.types, &args[0], &|_| "_".into());
                    return Some(Problem::Reason(format!(
                        "a `Dict` is an object, so its keys are `String`, not `{shown}`"
                    )));
                }
            }
            for arg in args {
                if let Some(problem) = check(env, arg, visiting) {
                    return Some(problem);
                }
            }
            let key = (*id, args.clone());
            if visiting.contains(&key) {
                return None;
            }
            // A type that holds itself with other type arguments, such as a field
            // `next: Loop(List(T))` in `Loop(T)`, would be checked with ever larger arguments
            // and never end; the decoder could not describe it either. A regular recursive type
            // repeats its arguments after a few steps.
            if visiting.iter().filter(|(seen, _)| seen == id).count() >= MAX_INSTANCES {
                return Some(Problem::Endless(format!(
                    "`{}` holds itself with ever larger type arguments, so it has no finite data form",
                    info.name
                )));
            }
            visiting.push(key);
            let mut found = None;
            'fields: for ctor in &info.constructors {
                for field in &ctor.fields {
                    let field_ty = field.ty.instantiate(args);
                    // Type arguments were checked above; only what the type adds is left.
                    if let Some(problem) = check(env, &field_ty, visiting) {
                        found = Some(match problem {
                            Problem::Unknown => Problem::Unknown,
                            Problem::Endless(reason) => Problem::Endless(reason),
                            Problem::Reason(reason) => Problem::Reason(format!(
                                "field `{}` of `{}`: {reason}",
                                field.name, info.name
                            )),
                        });
                        break 'fields;
                    }
                }
            }
            visiting.pop();
            found
        }
    }
}

/// Why `decode` cannot build `ty` here, as a message and help.
pub(super) struct DecodeError {
    pub message: String,
    pub help: String,
}

/// Builds the decoder of a call in project module `module` that reads `ty` from `source`.
pub(super) fn decoder(
    env: &Env,
    module: usize,
    source: Source,
    ty: &Type,
) -> Result<Decoder, DecodeError> {
    let mut builder = Builder {
        env,
        module,
        source,
        types: Vec::new(),
        index: HashMap::new(),
    };
    builder.root_is_own(ty)?;
    let root = builder.shape(ty)?;
    Ok(Decoder {
        root,
        types: builder.types,
    })
}

struct Builder<'e, 'a> {
    env: &'e Env<'a>,
    module: usize,
    source: Source,
    types: Vec<DecodeType>,
    index: HashMap<(TypeId, Vec<Type>), usize>,
}

impl Builder<'_, '_> {
    fn show(&self, ty: &Type) -> String {
        show_type(&self.env.types, ty, &|_| "_".into())
    }

    /// `decode` builds values, so it only builds the types of the module it is written in
    /// (SPEC 4.6): a project type of another module is read by calling that module.
    fn root_is_own(&self, ty: &Type) -> Result<(), DecodeError> {
        let Type::Con(id, args) = ty else {
            return Ok(());
        };
        let info = &self.env.types[*id as usize];
        if let Some(owner) = info.module {
            if owner != self.module {
                let owner_module = &self.env.input.modules[owner];
                let conversion = self.source.conversion();
                return Err(DecodeError {
                    message: format!(
                        "`decode` can only build the type of the module it is written in, but `{}` belongs to module `{}`",
                        info.name, owner_module.path
                    ),
                    help: format!(
                        "values of a type are only built inside its module (SPEC 4.6): call `{}::{conversion}` instead",
                        owner_module.name()
                    ),
                });
            }
            return Ok(());
        }
        if *id == builtin::LIST
            || *id == builtin::OPTION
            || *id == builtin::DICT
            || info.name == "Pair"
            || info.name == "Entry"
        {
            for arg in args {
                self.root_is_own(arg)?;
            }
        }
        Ok(())
    }

    fn shape(&mut self, ty: &Type) -> Result<Shape, DecodeError> {
        let Type::Con(id, args) = ty else {
            return Err(self.cannot(ty, "it is not a data type"));
        };
        let id = *id;
        let env = self.env;
        let info = &env.types[id as usize];
        let name = info.name.as_str();
        if info.module.is_none() {
            match id {
                builtin::INT => return Ok(Shape::Int),
                builtin::FLOAT => return Ok(Shape::Float),
                builtin::STRING => return Ok(Shape::String),
                builtin::BOOL => return Ok(Shape::Bool),
                builtin::LIST => return Ok(Shape::List(Box::new(self.shape(&args[0])?))),
                builtin::OPTION => return Ok(Shape::Option(Box::new(self.shape(&args[0])?))),
                builtin::DICT => return Ok(Shape::Dict(Box::new(self.shape(&args[1])?))),
                _ => {}
            }
            if let Some(kind) = text_kind(name) {
                return Ok(Shape::Text(kind));
            }
            if name == "Json" || name == "Resource" {
                if name == self.source.document() {
                    return Ok(Shape::Document);
                }
                return Err(self.cannot(
                    ty,
                    &format!(
                        "a `{name}` cannot be read from a `{}`",
                        self.source.document()
                    ),
                ));
            }
        }
        if let Some(owner) = info.module
            && owner != self.module
        {
            return self.foreign(ty, owner);
        }
        let key = (id, args.clone());
        if let Some(&index) = self.index.get(&key) {
            return Ok(Shape::Named(index));
        }
        let index = self.types.len();
        self.index.insert(key, index);
        self.types.push(DecodeType {
            name: name.to_string(),
            constructors: Vec::new(),
        });
        let mut constructors = Vec::new();
        for ctor in &info.constructors {
            let mut fields = Vec::new();
            for field in &ctor.fields {
                let field_ty = field.ty.instantiate(args);
                fields.push((field.name.clone(), self.shape(&field_ty)?));
            }
            constructors.push(DecodeCtor {
                name: ctor.name.clone(),
                fields,
            });
        }
        self.types[index].constructors = constructors;
        Ok(Shape::Named(index))
    }

    /// A type of another module, read by that module's conversion.
    fn foreign(&self, ty: &Type, owner: usize) -> Result<Shape, DecodeError> {
        let env = self.env;
        let owner_module = &env.input.modules[owner];
        let conversion = self.source.conversion();
        let shown = self.show(ty);
        let module = owner_module.name();
        let missing = |why: &str| DecodeError {
            message: format!("`{shown}` is read by `{module}::{conversion}`, but {why}"),
            help: format!(
                "a type of another module is read by that module's conversion, so it validates its own values: write `pub fn {conversion}(d: {}) -> Result({shown}, String)` in `{}`",
                self.source.document(),
                owner_module.path
            ),
        };
        let Some(&(function, public)) = env.input.symbols[owner].functions.get(conversion) else {
            return Err(missing(&format!(
                "module `{}` has no `{conversion}`",
                owner_module.path
            )));
        };
        if !public {
            return Err(missing(&format!("`{conversion}` is not `pub`")));
        }
        let returns_result = env.fn_schemes[function as usize]
            .as_ref()
            .is_some_and(|scheme| {
                matches!(
                    &scheme.ty,
                    Type::Fn(params, ret) if params.len() == 1
                        && matches!(&**ret, Type::Con(r, items) if *r == builtin::RESULT
                            && items.len() == 2
                            && items[1] == Type::string())
                )
            });
        if !returns_result {
            return Err(missing(&format!(
                "`{conversion}` does not return `Result({shown}, String)`"
            )));
        }
        let Type::Con(id, _) = ty else {
            unreachable!("foreign types are named")
        };
        Ok(Shape::Foreign {
            function: function as FunctionId,
            type_name: env.types[*id as usize].name.clone(),
        })
    }

    fn cannot(&self, ty: &Type, why: &str) -> DecodeError {
        let shown = self.show(ty);
        DecodeError {
            message: format!("`decode` cannot read `{shown}`: {why}"),
            help: data_types_help(&self.env.types),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{data_type_names, data_types_help};
    use crate::typeck::natives::natives;

    /// The names in backticks of the paragraph "Data types" of SPEC 13.2, up to "and project
    /// types": the types that `serialize` and `decode` work on.
    fn spec_data_types() -> BTreeSet<String> {
        let spec =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/SPEC.md"))
                .expect("SPEC.md is readable");
        let start = spec
            .find("**Data types.**")
            .expect("SPEC 13.2 has a paragraph of data types");
        let paragraph = &spec[start..];
        let end = paragraph
            .find("and project types")
            .expect("the list ends with the project types");
        paragraph[..end]
            .split('`')
            .skip(1)
            .step_by(2)
            // `serialize` and `decode` in the first sentence are functions, not types.
            .filter(|name| name.starts_with(|c: char| c.is_ascii_uppercase()))
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn the_data_types_of_the_spec_are_those_of_the_checker() {
        let types = &natives().types;
        let checker: BTreeSet<String> = data_type_names(types)
            .into_iter()
            .map(str::to_string)
            .collect();
        assert_eq!(
            spec_data_types(),
            checker,
            "SPEC 13.2 (Data types) and the stdlib types that have a data form differ: a type \
             was added to one and not to the other"
        );
    }

    #[test]
    fn the_help_lists_every_data_type() {
        let help = data_types_help(&natives().types);
        for name in spec_data_types() {
            let shown = if name == "Dict" {
                "Dict with String keys".to_string()
            } else {
                name.clone()
            };
            assert!(
                help.contains(&shown),
                "the help leaves out `{name}`: {help}"
            );
        }
        for name in [
            "RegexMatch",
            "Order",
            "Weekday",
            "ProcessOutput",
            "HttpRequest",
        ] {
            assert!(help.contains(name), "{help}");
        }
        for name in ["Regex,", "Duration", "Set", "Console", "Result", "Unit"] {
            assert!(!help.contains(name), "{name} is not data: {help}");
        }
    }
}
