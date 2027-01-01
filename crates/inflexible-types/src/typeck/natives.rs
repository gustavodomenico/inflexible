//! The types of the standard library, parsed once from the declarations in
//! [`crate::stdlib`] (their signatures are written in the language's own type syntax).

use std::collections::HashMap;
use std::sync::OnceLock;

use inflexible_syntax::{SourceFile, parse_file, parse_type};

use super::convert::{Converter, Lookup, Vars};
use super::ty::{CtorInfo, FieldInfo, Methods, Scheme, Type, TypeId, TypeInfo, builtin};
use crate::stdlib::{self, MODULES, PRELUDE_TYPES};

/// A stdlib function's type.
#[derive(Debug)]
pub(crate) struct NativeSignature {
    pub scheme: Scheme,
    /// The variables (indices into `scheme.vars`) whose values the function compares.
    pub comparable: Vec<u32>,
    /// The variables that must be data types (decision 0024).
    pub data: Vec<u32>,
}

#[derive(Debug)]
pub(crate) struct Natives {
    /// Built-in, prelude and stdlib types, by [`TypeId`]: the start of every type table.
    pub types: Vec<TypeInfo>,
    /// Type name to id, for every type above.
    pub by_name: HashMap<String, TypeId>,
    /// By stdlib module index, then function index.
    pub functions: Vec<Vec<NativeSignature>>,
    /// By stdlib module index, then constant index.
    pub constants: Vec<Vec<Type>>,
}

/// The stdlib types, built on first use.
pub(crate) fn natives() -> &'static Natives {
    static NATIVES: OnceLock<Natives> = OnceLock::new();
    NATIVES.get_or_init(build)
}

fn build() -> Natives {
    let mut types: Vec<TypeInfo> = Vec::new();
    let module_index = |name: &str| {
        MODULES
            .iter()
            .position(|m| m.name == name)
            .expect("built-in types have stdlib modules")
    };
    for (name, params, module) in builtin::TYPES {
        types.push(TypeInfo {
            name: name.to_string(),
            params: params.iter().map(|p| p.to_string()).collect(),
            constructors: Vec::new(),
            methods: Methods::Native(module_index(module)),
            module: None,
            has_function: false,
        });
    }

    // Declared types: the prelude, then each stdlib module's type, in order.
    let mut declared: Vec<(&stdlib::Type, Methods)> = Vec::new();
    for ty in PRELUDE_TYPES {
        let methods = match ty.name {
            "Option" => Methods::Native(module_index("option")),
            "Result" => Methods::Native(module_index("result")),
            _ => Methods::None,
        };
        declared.push((ty, methods));
    }
    for (index, module) in MODULES.iter().enumerate() {
        for ty in module.types {
            declared.push((ty, Methods::Native(index)));
        }
    }
    let mut decls = Vec::new();
    for (ty, methods) in &declared {
        let source = SourceFile::new(format!("<stdlib {}>", ty.name), ty.definition);
        let (module, errors) = parse_file(&source);
        assert!(errors.is_empty(), "stdlib type {}: {errors:?}", ty.name);
        let decl = module
            .type_decl
            .unwrap_or_else(|| panic!("stdlib type {} has a declaration", ty.name));
        assert!(
            decl.constructors
                .iter()
                .all(|c| c.public == ty.public_constructors),
            "stdlib type {}: `pub` on its constructors must agree with `public_constructors`",
            ty.name
        );
        types.push(TypeInfo {
            name: ty.name.to_string(),
            params: decl.params.iter().map(|p| p.name.clone()).collect(),
            constructors: Vec::new(),
            methods: *methods,
            module: None,
            has_function: false,
        });
        decls.push(decl);
    }
    for (id, name) in builtin::CAPABILITIES.iter().zip(stdlib::CAPABILITIES) {
        assert_eq!(types[*id as usize].name, *name);
    }
    assert_eq!(types[builtin::BOOL as usize].name, "Bool");
    assert_eq!(types[builtin::UNIT as usize].name, "Unit");
    assert_eq!(types[builtin::OPTION as usize].name, "Option");
    assert_eq!(types[builtin::RESULT as usize].name, "Result");

    let by_name: HashMap<String, TypeId> = types
        .iter()
        .enumerate()
        .map(|(id, ty)| (ty.name.clone(), id as TypeId))
        .collect();
    let lookup = |name: &str| match by_name.get(name) {
        Some(&id) => Lookup::Type(id),
        None => Lookup::Unknown,
    };

    let first_declared = builtin::TYPES.len();
    let mut constructors = Vec::new();
    for decl in &decls {
        let params: Vec<String> = decl.params.iter().map(|p| p.name.clone()).collect();
        let mut converter = Converter {
            types: &types,
            lookup: &lookup,
            vars: Vars::Params {
                type_name: &decl.name.name,
                params: &params,
            },
            errors: Vec::new(),
        };
        let ctors: Vec<CtorInfo> = decl
            .constructors
            .iter()
            .map(|c| CtorInfo {
                name: c.name.name.clone(),
                fields: c
                    .fields
                    .iter()
                    .map(|f| FieldInfo {
                        name: f.name.name.clone(),
                        ty: converter.convert(&f.ty),
                        span: None,
                    })
                    .collect(),
            })
            .collect();
        assert!(
            converter.errors.is_empty(),
            "stdlib type {}: {:?}",
            decl.name.name,
            converter.errors
        );
        constructors.push(ctors);
    }
    for (offset, ctors) in constructors.into_iter().enumerate() {
        types[first_declared + offset].constructors = ctors;
    }

    let signature = |text: &str, comparable: &[&str], data: &[&str]| -> NativeSignature {
        let expr = parse_type(text).unwrap_or_else(|e| panic!("stdlib signature {text}: {e:?}"));
        let mut converter = Converter {
            types: &types,
            lookup: &lookup,
            vars: Vars::Introduce(Vec::new()),
            errors: Vec::new(),
        };
        let ty = converter.convert(&expr);
        assert!(
            converter.errors.is_empty(),
            "stdlib signature {text}: {:?}",
            converter.errors
        );
        let Vars::Introduce(vars) = converter.vars else {
            unreachable!("signatures introduce variables")
        };
        let indices = |names: &[&str]| -> Vec<u32> {
            names
                .iter()
                .map(|name| {
                    vars.iter()
                        .position(|v| v == name)
                        .unwrap_or_else(|| panic!("{text} has no variable {name}"))
                        as u32
                })
                .collect()
        };
        let comparable = indices(comparable);
        let data = indices(data);
        NativeSignature {
            scheme: Scheme { vars, ty },
            comparable,
            data,
        }
    };
    let functions = MODULES
        .iter()
        .map(|module| {
            module
                .functions
                .iter()
                .map(|f| signature(f.signature, f.comparable, f.data))
                .collect()
        })
        .collect();
    let constants = MODULES
        .iter()
        .map(|module| {
            module
                .constants
                .iter()
                .map(|c| signature(c.ty, &[], &[]).scheme.ty)
                .collect()
        })
        .collect();

    Natives {
        types,
        by_name,
        functions,
        constants,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The declarations agree with the field names the resolver and the interpreter use, and
    /// every signature agrees with the arity and method flag of its function.
    #[test]
    fn declarations_are_consistent() {
        let natives = natives();
        let all_types = PRELUDE_TYPES
            .iter()
            .chain(MODULES.iter().flat_map(|m| m.types));
        for ty in all_types {
            let info = &natives.types[natives.by_name[ty.name] as usize];
            let ctors: Vec<(String, Vec<String>)> = info
                .constructors
                .iter()
                .map(|c| {
                    (
                        c.name.clone(),
                        c.fields.iter().map(|f| f.name.clone()).collect(),
                    )
                })
                .collect();
            let declared: Vec<(String, Vec<String>)> = ty
                .constructors
                .iter()
                .map(|(name, fields)| {
                    (
                        name.to_string(),
                        fields.iter().map(|f| f.to_string()).collect(),
                    )
                })
                .collect();
            assert_eq!(ctors, declared, "type {}", ty.name);
        }
        for (m, module) in MODULES.iter().enumerate() {
            let own = module
                .types
                .first()
                .map(|t| natives.by_name[t.name])
                .or(match module.name {
                    "int" => Some(builtin::INT),
                    "float" => Some(builtin::FLOAT),
                    "string" => Some(builtin::STRING),
                    "list" => Some(builtin::LIST),
                    "dict" => Some(builtin::DICT),
                    "set" => Some(builtin::SET),
                    "option" => Some(builtin::OPTION),
                    "result" => Some(builtin::RESULT),
                    "console" => Some(natives.by_name["Console"]),
                    "files" => Some(natives.by_name["Files"]),
                    "env" => Some(natives.by_name["Env"]),
                    "clock" => Some(natives.by_name["Clock"]),
                    _ => None,
                });
            for (f, function) in module.functions.iter().enumerate() {
                let Type::Fn(params, _) = &natives.functions[m][f].scheme.ty else {
                    panic!("{}::{} has a function type", module.name, function.name);
                };
                assert_eq!(
                    params.len(),
                    function.arity,
                    "{}::{}",
                    module.name,
                    function.name
                );
                let takes_own = matches!((params.first(), own), (Some(Type::Con(id, _)), Some(own)) if *id == own);
                // `decode` takes a document but builds a value of the caller's type, so it is
                // written with its module, like a constructor (decision 0024).
                if function.name != "decode" {
                    assert_eq!(
                        takes_own, function.method,
                        "{}::{} method flag",
                        module.name, function.name
                    );
                }
            }
        }
    }
}
