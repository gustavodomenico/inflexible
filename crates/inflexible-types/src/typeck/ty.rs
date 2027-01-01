//! Types as the checker sees them, the table of named types, and type schemes.

use inflexible_syntax::Span;

/// Index of a named type in the type table: built-in, prelude and stdlib types first, in a fixed
/// order (see [`builtin`]), then the types of the project.
pub(crate) type TypeId = u32;

/// The ids of the types the checker itself needs to name.
pub(crate) mod builtin {
    use super::TypeId;

    pub const INT: TypeId = 0;
    pub const FLOAT: TypeId = 1;
    pub const STRING: TypeId = 2;
    pub const LIST: TypeId = 3;
    #[cfg_attr(not(test), allow(dead_code))]
    pub const DICT: TypeId = 4;
    #[cfg_attr(not(test), allow(dead_code))]
    pub const SET: TypeId = 5;
    pub const CONSOLE: TypeId = 6;
    pub const FILES: TypeId = 7;
    pub const ENV: TypeId = 8;
    pub const CLOCK: TypeId = 9;
    pub const RANDOM: TypeId = 10;
    pub const PROCESS: TypeId = 11;
    pub const NET: TypeId = 12;
    pub const BOOL: TypeId = 13;
    pub const UNIT: TypeId = 14;
    pub const OPTION: TypeId = 15;
    pub const RESULT: TypeId = 16;

    /// The capabilities, in the one order `main` and tests list them (SPEC 4.10).
    pub const CAPABILITIES: [TypeId; 7] = [CONSOLE, FILES, ENV, CLOCK, RANDOM, PROCESS, NET];

    /// Types without constructors, built into the checker, with their parameters and the stdlib
    /// module that holds their methods. Their ids are their positions.
    pub const TYPES: &[(&str, &[&str], &str)] = &[
        ("Int", &[], "int"),
        ("Float", &[], "float"),
        ("String", &[], "string"),
        ("List", &["T"], "list"),
        ("Dict", &["K", "V"], "dict"),
        ("Set", &["T"], "set"),
        ("Console", &[], "console"),
        ("Files", &[], "files"),
        ("Env", &[], "env"),
        ("Clock", &[], "clock"),
        ("Random", &[], "random"),
        ("Process", &[], "process"),
        ("Net", &[], "net"),
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Type {
    /// A named type with its arguments: `Int`, `List(String)`, `User`.
    Con(TypeId, Vec<Type>),
    /// `fn(Int, String) -> Bool`
    Fn(Vec<Type>, Box<Type>),
    /// An inference variable of the function being checked, solved by unification.
    Var(u32),
    /// The `n`-th quantified variable of a [`Scheme`] (or a type parameter in a field type).
    Gen(u32),
    /// The `n`-th type variable of the signature of the function being checked: it stands for
    /// any type, so it only equals itself.
    Rigid(u32),
    /// The type of an expression that already has an error: it unifies with anything, so one
    /// mistake is reported once.
    Error,
}

impl Type {
    pub fn con(id: TypeId) -> Type {
        Type::Con(id, Vec::new())
    }

    pub fn int() -> Type {
        Type::con(builtin::INT)
    }

    pub fn float() -> Type {
        Type::con(builtin::FLOAT)
    }

    pub fn string() -> Type {
        Type::con(builtin::STRING)
    }

    pub fn bool() -> Type {
        Type::con(builtin::BOOL)
    }

    pub fn unit() -> Type {
        Type::con(builtin::UNIT)
    }

    pub fn list(element: Type) -> Type {
        Type::Con(builtin::LIST, vec![element])
    }

    pub fn option(value: Type) -> Type {
        Type::Con(builtin::OPTION, vec![value])
    }

    pub fn result(value: Type, error: Type) -> Type {
        Type::Con(builtin::RESULT, vec![value, error])
    }

    pub fn is_con(&self, id: TypeId) -> bool {
        matches!(self, Type::Con(found, _) if *found == id)
    }

    /// Replaces every `Gen(n)` with `args[n]`.
    pub fn instantiate(&self, args: &[Type]) -> Type {
        match self {
            Type::Gen(n) => args.get(*n as usize).cloned().unwrap_or(Type::Error),
            Type::Con(id, items) => {
                Type::Con(*id, items.iter().map(|t| t.instantiate(args)).collect())
            }
            Type::Fn(params, ret) => Type::Fn(
                params.iter().map(|t| t.instantiate(args)).collect(),
                Box::new(ret.instantiate(args)),
            ),
            other => other.clone(),
        }
    }

    /// Calls `f` on every type inside this one, this one included.
    pub fn visit(&self, f: &mut impl FnMut(&Type)) {
        f(self);
        match self {
            Type::Con(_, items) => items.iter().for_each(|t| t.visit(f)),
            Type::Fn(params, ret) => {
                params.iter().for_each(|t| t.visit(f));
                ret.visit(f);
            }
            _ => {}
        }
    }
}

/// A type with quantified variables (`Gen`): the signature of a top-level function or the type
/// of a constant. Each use instantiates the variables with fresh inference variables.
#[derive(Debug, Clone)]
pub(crate) struct Scheme {
    /// The names of the variables, as written (`T`, `Element`), by index.
    pub vars: Vec<String>,
    pub ty: Type,
}

/// The module whose functions are the methods of a type (decision 0015).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Methods {
    /// `Bool`, `Unit`: no methods.
    None,
    /// A stdlib module, by index in [`crate::stdlib::MODULES`].
    Native(usize),
    /// A project module, by index.
    Project(usize),
}

#[derive(Debug, Clone)]
pub(crate) struct FieldInfo {
    pub name: String,
    /// In terms of the type's parameters (`Gen(n)` is the `n`-th parameter).
    pub ty: Type,
    /// Where the field is declared (project types).
    pub span: Option<Span>,
}

#[derive(Debug, Clone)]
pub(crate) struct CtorInfo {
    pub name: String,
    pub fields: Vec<FieldInfo>,
}

#[derive(Debug, Clone)]
pub(crate) struct TypeInfo {
    pub name: String,
    pub params: Vec<String>,
    pub constructors: Vec<CtorInfo>,
    pub methods: Methods,
    /// The project module that declares the type, if any.
    pub module: Option<usize>,
    /// Whether some value of the type holds a function, ignoring its type arguments: such
    /// values cannot be compared (SPEC 3.5).
    pub has_function: bool,
    /// Whether the type is a capability or some value of it holds one, ignoring its type
    /// arguments: a capability is not data, so such values cannot be compared (SPEC 3.5).
    pub has_capability: bool,
}
