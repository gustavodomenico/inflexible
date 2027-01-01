//! Type checking (SPEC 3, 5; decision 0018).
//!
//! The checker runs after name resolution, on the syntax tree, so every error points at the
//! exact source. It does not resolve names again: the resolver records what each name means
//! ([`Names`]), and the checker reads it.
//!
//! - Top-level functions and constants have mandatory annotations. Their type variables (SPEC
//!   3.2) are quantified: each use instantiates them with fresh inference variables, and inside
//!   the function itself they are rigid (they only equal themselves).
//! - Inside a function, `let`s and lambdas are inferred by unification, without
//!   let-polymorphism. Lambdas take their parameter types from the type expected where they are
//!   written (`xs.map(fn(x) { x.name })`), and a field access or method call on a value whose
//!   type is not known yet is deferred to the end of the enclosing top-level function.
//! - Method calls are resolved from the receiver's type (decision 0015).
//! - `==` on a type variable makes the variable *comparable*; the constraint flows through
//!   generic calls, and instantiating a comparable variable with a type that holds a function
//!   is an error at that call (SPEC 3.5).
//! - At the end of each top-level function, every `match` whose subjects and patterns have no
//!   errors is checked for missing cases and unreachable arms ([`exhaustive`], decision 0020).
//! - It returns what each method call resolved to, for the "one way" rules that run next
//!   (`oneway`, decision 0021).

mod convert;
mod data;
mod exhaustive;
mod infer;
mod natives;
mod ty;

use std::collections::{HashMap, HashSet, VecDeque};

use inflexible_syntax::ast::{FnDecl, Param, TypeExpr, TypeExprKind};
use inflexible_syntax::{Diagnostic, Span};

use crate::ir::{ConstantDef, CtorId, Decoder, FunctionDef, FunctionId, NativeId};
use crate::loader::{ImportTarget, ParsedModule};
use crate::resolve::{ModuleSymbols, Names, TypeSymbols};
use crate::stdlib::{self, PRELUDE_TYPES};

use convert::{Converter, Lookup, Vars};
use natives::Natives;
use ty::{CtorInfo, FieldInfo, Methods, Scheme, Type, TypeId, TypeInfo, builtin};

/// What the resolver knows, for the type checker.
pub(crate) struct Input<'a> {
    pub modules: &'a [ParsedModule],
    pub symbols: &'a [ModuleSymbols],
    pub names: &'a [Names],
    pub functions: &'a [FunctionDef],
    pub constants: &'a [ConstantDef],
    /// The types of the imported stdlib modules, with their constructor ids.
    pub natives: &'a HashMap<&'static str, TypeSymbols>,
    /// Prelude constructor ids, by name.
    pub prelude: &'a HashMap<String, CtorId>,
}

/// Everything known about the program before function bodies are checked.
pub(crate) struct Env<'a> {
    input: &'a Input<'a>,
    natives: &'static Natives,
    types: Vec<TypeInfo>,
    /// The type declared by each project module.
    module_types: Vec<Option<TypeId>>,
    /// By function id (top-level functions only): its module and declaration.
    fn_decls: Vec<Option<(usize, &'a FnDecl)>>,
    fn_schemes: Vec<Option<Scheme>>,
    const_schemes: Vec<Option<Scheme>>,
    /// Constructor id to its type and its index among the type's constructors.
    ctors: HashMap<CtorId, (TypeId, usize)>,
    /// The other way: a type and the index of one of its constructors to the constructor id.
    ctor_ids: HashMap<(TypeId, usize), CtorId>,
}

/// What generic functions compare, collected while checking bodies (SPEC 3.5).
#[derive(Default)]
pub(crate) struct Comparable {
    /// `(function, variable)`: the body compares values of the variable.
    direct: Vec<(FunctionId, u32)>,
    /// `(callee, variable) -> (caller, variable)`: the caller passes values of its variable where
    /// the callee's variable is expected, so if the callee compares them, so does the caller.
    edges: Vec<((FunctionId, u32), (FunctionId, u32))>,
    /// An error in a module that holds if the callee's variable turns out to be compared.
    pending: Vec<((FunctionId, u32), usize, Diagnostic)>,
}

/// What a call written `receiver.name(...)` resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MethodTarget {
    /// A function stored in a field (`counter.step(1)`).
    Field,
    /// A method of a stdlib module.
    Native(NativeId),
    /// A method of a project module.
    Function(FunctionId),
}

/// What each method call of a module resolved to, keyed by the span of the method's name. A
/// call with no entry did not resolve (its error is reported).
pub(crate) type MethodTargets = HashMap<Span, MethodTarget>;

/// The result of checking: the errors of each module and what its method calls resolved to,
/// by module index.
pub(crate) struct Checked {
    pub errors: Vec<Vec<Diagnostic>>,
    pub method_targets: Vec<MethodTargets>,
    /// How each `decode` call reads its type, by module index and the span of the call
    /// (decision 0024).
    pub decodes: Vec<HashMap<Span, Decoder>>,
    /// The constructor of each pattern found from the type it matches, by module index and the
    /// span of the constructor's name (decision 0028).
    pub pattern_ctors: Vec<HashMap<Span, CtorId>>,
    /// The `toString` each interpolation of a value that is not a `String` calls, by module
    /// index and the span of the interpolated expression (decision 0029).
    pub interpolations: Vec<MethodTargets>,
}

/// Checks the types of every module without syntax errors.
pub(crate) fn check(input: &Input) -> Checked {
    let natives = natives::natives();
    let modules = input.modules;
    let mut errors: Vec<Vec<Diagnostic>> = vec![Vec::new(); modules.len()];
    let mut types = natives.types.clone();

    // Project types: names first, so field types can refer to any of them.
    let mut module_types = vec![None; modules.len()];
    for (m, module) in modules.iter().enumerate() {
        if let Some(decl) = &module.ast.type_decl {
            module_types[m] = Some(types.len() as TypeId);
            types.push(TypeInfo {
                name: decl.name.name.clone(),
                params: decl.params.iter().map(|p| p.name.clone()).collect(),
                constructors: Vec::new(),
                methods: Methods::Project(m),
                module: Some(m),
                has_function: false,
                has_capability: false,
            });
        }
    }

    // Where each type name lives, to tell "not imported" from "a type variable".
    let mut homes: HashMap<String, String> = HashMap::new();
    for module in stdlib::MODULES {
        for ty in module.types {
            homes.insert(ty.name.to_string(), module.name.to_string());
        }
    }
    for module in modules {
        if let Some(decl) = &module.ast.type_decl {
            homes
                .entry(decl.name.name.clone())
                .or_insert_with(|| module.path.clone());
        }
    }
    let namespaces: Vec<HashMap<String, Lookup>> = (0..modules.len())
        .map(|m| namespace(m, modules, &module_types, &types, natives))
        .collect();
    let lookup_in = |m: usize| {
        let namespace = &namespaces[m];
        let homes = &homes;
        move |name: &str| match namespace.get(name) {
            Some(Lookup::Type(id)) => Lookup::Type(*id),
            Some(Lookup::Private(id, module)) => Lookup::Private(*id, module.clone()),
            _ => match homes.get(name) {
                Some(home) => Lookup::NotImported(home.clone()),
                None => Lookup::Unknown,
            },
        }
    };

    // Constructor fields.
    for (m, module) in modules.iter().enumerate() {
        let (Some(decl), Some(id)) = (&module.ast.type_decl, module_types[m]) else {
            continue;
        };
        let params: Vec<String> = decl.params.iter().map(|p| p.name.clone()).collect();
        let mut seen: HashMap<&str, Span> = HashMap::new();
        for param in &decl.params {
            if let Some(first) = seen.get(param.name.as_str()) {
                errors[m].push(
                    Diagnostic::new(
                        format!("type parameter `{}` is declared twice", param.name),
                        param.span,
                    )
                    .with_secondary(*first, "first declared here")
                    .with_help("give each type parameter its own name"),
                );
            } else if namespaces[m].contains_key(&param.name) || homes.contains_key(&param.name) {
                errors[m].push(
                    Diagnostic::new(
                        format!("type parameter `{}` has the name of a type", param.name),
                        param.span,
                    )
                    .with_label("already a type")
                    .with_help(
                        "a type variable cannot have the name of a type: rename it, such as `T`",
                    ),
                );
            }
            seen.insert(&param.name, param.span);
        }
        let lookup = lookup_in(m);
        let mut converter = Converter {
            types: &types,
            lookup: &lookup,
            vars: Vars::Params {
                type_name: &decl.name.name,
                params: &params,
            },
            errors: Vec::new(),
        };
        let constructors: Vec<CtorInfo> = decl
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
                        span: Some(f.name.span),
                    })
                    .collect(),
            })
            .collect();
        errors[m].extend(converter.errors);
        types[id as usize].constructors = constructors;
    }
    compute_holds(&mut types);

    // Constructor ids.
    let mut ctors: HashMap<CtorId, (TypeId, usize)> = HashMap::new();
    let position = |types: &[TypeInfo], id: TypeId, name: &str| {
        types[id as usize]
            .constructors
            .iter()
            .position(|c| c.name == name)
    };
    for ty in PRELUDE_TYPES {
        let id = natives.by_name[ty.name];
        for (name, _) in ty.constructors {
            if let (Some(&ctor), Some(index)) =
                (input.prelude.get(*name), position(&types, id, name))
            {
                ctors.insert(ctor, (id, index));
            }
        }
    }
    for symbols in input.natives.values() {
        let Some(&id) = natives.by_name.get(&symbols.name) else {
            continue;
        };
        for (name, &ctor) in &symbols.constructors {
            if let Some(index) = position(&types, id, name) {
                ctors.insert(ctor, (id, index));
            }
        }
    }
    for (m, symbols) in input.symbols.iter().enumerate() {
        let (Some(ty), Some(id)) = (&symbols.ty, module_types[m]) else {
            continue;
        };
        for (name, &ctor) in &ty.constructors {
            if let Some(index) = position(&types, id, name) {
                ctors.insert(ctor, (id, index));
            }
        }
    }

    // Signatures of top-level functions and constants.
    let mut fn_decls = vec![None; input.functions.len()];
    let mut fn_schemes = vec![None; input.functions.len()];
    let mut const_schemes = vec![None; input.constants.len()];
    for (m, module) in modules.iter().enumerate() {
        let lookup = lookup_in(m);
        let mut signature_errors = Vec::new();
        for decl in &module.ast.functions {
            let Some(&(id, _)) = input.symbols[m].functions.get(&decl.name.name) else {
                continue;
            };
            if input.functions[id as usize].span != decl.span {
                continue;
            }
            let mut converter = Converter {
                types: &types,
                lookup: &lookup,
                vars: Vars::Introduce(Vec::new()),
                errors: Vec::new(),
            };
            let params: Vec<Type> = decl
                .params
                .iter()
                .map(|p| converter.convert(&p.ty))
                .collect();
            let ret = converter.convert(&decl.return_type);
            signature_errors.extend(converter.errors);
            let Vars::Introduce(vars) = converter.vars else {
                unreachable!("signatures introduce variables")
            };
            fn_decls[id as usize] = Some((m, decl));
            fn_schemes[id as usize] = Some(Scheme {
                vars,
                ty: Type::Fn(params, Box::new(ret)),
            });
        }
        for decl in &module.ast.consts {
            let Some(&(id, _)) = input.symbols[m].constants.get(&decl.name.name) else {
                continue;
            };
            if input.constants[id as usize].span != decl.span {
                continue;
            }
            let mut converter = Converter {
                types: &types,
                lookup: &lookup,
                vars: Vars::Introduce(Vec::new()),
                errors: Vec::new(),
            };
            let ty = converter.convert(&decl.ty);
            signature_errors.extend(converter.errors);
            let Vars::Introduce(vars) = converter.vars else {
                unreachable!("signatures introduce variables")
            };
            const_schemes[id as usize] = Some(Scheme { vars, ty });
        }
        // A file with syntax errors only reports those (decision 0013).
        if !module.has_syntax_errors {
            errors[m].extend(signature_errors);
        }
    }

    let ctor_ids = ctors.iter().map(|(&id, &place)| (place, id)).collect();
    let env = Env {
        input,
        natives,
        types,
        module_types,
        fn_decls,
        fn_schemes,
        const_schemes,
        ctors,
        ctor_ids,
    };

    for (m, module) in modules.iter().enumerate() {
        if !module.has_syntax_errors {
            signature_rules(&env, m, &mut errors[m]);
        }
    }
    conversion_pairs(&env, &mut errors);

    let mut comparable = Comparable::default();
    let mut method_targets = vec![MethodTargets::new(); modules.len()];
    let mut decodes: Vec<HashMap<Span, Decoder>> = vec![HashMap::new(); modules.len()];
    let mut pattern_ctors: Vec<HashMap<Span, CtorId>> = vec![HashMap::new(); modules.len()];
    let mut interpolations = vec![MethodTargets::new(); modules.len()];
    for (m, module) in modules.iter().enumerate() {
        if module.has_syntax_errors {
            continue;
        }
        let mut checker = infer::Checker::new(&env, m, &mut comparable);
        checker.check_module();
        errors[m].extend(checker.diagnostics);
        method_targets[m] = checker.method_targets;
        decodes[m] = checker.decodes;
        pattern_ctors[m] = checker.pattern_ctors;
        interpolations[m] = checker.interpolations;
    }

    // Which variables are compared, through any chain of generic calls.
    let mut compared: HashSet<(FunctionId, u32)> = HashSet::new();
    let mut queue: VecDeque<(FunctionId, u32)> = VecDeque::new();
    for var in comparable.direct {
        if compared.insert(var) {
            queue.push_back(var);
        }
    }
    let mut callers: HashMap<(FunctionId, u32), Vec<(FunctionId, u32)>> = HashMap::new();
    for (callee, caller) in comparable.edges {
        callers.entry(callee).or_default().push(caller);
    }
    while let Some(var) = queue.pop_front() {
        for &caller in callers.get(&var).into_iter().flatten() {
            if compared.insert(caller) {
                queue.push_back(caller);
            }
        }
    }
    for (var, module, diagnostic) in comparable.pending {
        if compared.contains(&var) {
            errors[module].push(diagnostic);
        }
    }
    Checked {
        errors,
        method_targets,
        decodes,
        pattern_ctors,
        interpolations,
    }
}

/// The type names usable in module `m`, in the order of SPEC 3.2: built-in types, the module's
/// own type, the types of stdlib modules (always available, decision 0028), the types of
/// imported project modules.
fn namespace(
    m: usize,
    modules: &[ParsedModule],
    module_types: &[Option<TypeId>],
    types: &[TypeInfo],
    natives: &Natives,
) -> HashMap<String, Lookup> {
    let mut names = HashMap::new();
    for native in stdlib::MODULES {
        for ty in native.types {
            names.insert(ty.name.to_string(), Lookup::Type(natives.by_name[ty.name]));
        }
    }
    for import in &modules[m].imports {
        match import.target {
            ImportTarget::Project(index) => {
                if let (Some(id), Some(decl)) = (module_types[index], &modules[index].ast.type_decl)
                {
                    let lookup = if decl.public {
                        Lookup::Type(id)
                    } else {
                        Lookup::Private(id, modules[index].path.clone())
                    };
                    names.insert(types[id as usize].name.clone(), lookup);
                }
            }
            ImportTarget::Invalid => {}
        }
    }
    if let Some(id) = module_types[m] {
        names.insert(types[id as usize].name.clone(), Lookup::Type(id));
    }
    for (name, _, _) in builtin::TYPES {
        names.insert(name.to_string(), Lookup::Type(natives.by_name[*name]));
    }
    for ty in PRELUDE_TYPES {
        names.insert(ty.name.to_string(), Lookup::Type(natives.by_name[ty.name]));
    }
    names
}

/// Marks the types some of whose values hold a function, and those that are a capability or
/// hold one.
fn compute_holds(types: &mut [TypeInfo]) {
    loop {
        let mut changed = false;
        for index in 0..types.len() {
            let fields = || types[index].constructors.iter().flat_map(|c| &c.fields);
            let function =
                !types[index].has_function && fields().any(|f| holds_function(types, &f.ty));
            let capability =
                !types[index].has_capability && fields().any(|f| holds_capability(types, &f.ty));
            if function {
                types[index].has_function = true;
            }
            if capability {
                types[index].has_capability = true;
            }
            changed |= function || capability;
        }
        if !changed {
            break;
        }
    }
}

/// Whether values of `ty` can hold a function (type variables count as not).
pub(crate) fn holds_function(types: &[TypeInfo], ty: &Type) -> bool {
    match ty {
        Type::Fn(..) => true,
        Type::Con(id, args) => {
            types[*id as usize].has_function || args.iter().any(|t| holds_function(types, t))
        }
        _ => false,
    }
}

/// Whether values of `ty` are capabilities or can hold one (type variables count as not): a
/// capability has no equality (SPEC 3.5).
pub(crate) fn holds_capability(types: &[TypeInfo], ty: &Type) -> bool {
    match ty {
        Type::Con(id, args) => {
            types[*id as usize].has_capability || args.iter().any(|t| holds_capability(types, t))
        }
        _ => false,
    }
}

/// Writes a type the way users write it. `var` names variables.
pub(crate) fn show_type(types: &[TypeInfo], ty: &Type, var: &dyn Fn(&Type) -> String) -> String {
    let mut out = String::new();
    write_type(types, ty, var, &mut out);
    out
}

fn write_type(types: &[TypeInfo], ty: &Type, var: &dyn Fn(&Type) -> String, out: &mut String) {
    match ty {
        Type::Con(id, args) => {
            out.push_str(&types[*id as usize].name);
            if !args.is_empty() {
                out.push('(');
                for (index, arg) in args.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    write_type(types, arg, var, out);
                }
                out.push(')');
            }
        }
        Type::Fn(params, ret) => {
            out.push_str("fn(");
            for (index, param) in params.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_type(types, param, var, out);
            }
            out.push_str(") -> ");
            write_type(types, ret, var, out);
        }
        Type::Error => out.push('_'),
        other => out.push_str(&var(other)),
    }
}

/// `main` and tests have fixed signatures (SPEC 4.10, 12.2); conversions follow SPEC 3.4.
fn signature_rules(env: &Env, m: usize, errors: &mut Vec<Diagnostic>) {
    let module = &env.input.modules[m];
    for decl in &module.ast.functions {
        let Some(&(id, _)) = env.input.symbols[m].functions.get(&decl.name.name) else {
            continue;
        };
        let Some(scheme) = &env.fn_schemes[id as usize] else {
            continue;
        };
        if env.fn_decls[id as usize].is_none_or(|(_, d)| !std::ptr::eq(d, decl)) {
            continue;
        }
        let Type::Fn(params, ret) = &scheme.ty else {
            continue;
        };
        let entry = if module.is_test() {
            decl.public.then_some(Entry::Test)
        } else {
            (decl.name.name == "main").then_some(Entry::Main)
        };
        if let Some(entry) = entry
            && let Some(diagnostic) = entry_signature(env, module, decl, params, ret, entry)
        {
            errors.push(diagnostic);
        }
        conversion_rule(env, m, decl, params, ret, errors);
    }
}

/// A function the host calls: `main`, or a test (a `pub fn` of a file inside `tests/`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Entry {
    Main,
    Test,
}

/// `main` takes the capabilities it uses, each at most once, in the order of
/// [`stdlib::CAPABILITIES`] (`Console`, `Files`, `Env`, `Clock`, `Random`, `Process`, `Net`), and
/// nothing else; a test takes no parameters (it builds the capabilities it uses, decision 0032);
/// `main` returns `Unit` and a test `Result(Unit, String)` (SPEC 4.10, 12.2; decisions 0029,
/// 0030, 0031 and 0032). The first problem is reported, with the signature that fixes
/// every problem of the declaration.
fn entry_signature(
    env: &Env,
    module: &ParsedModule,
    decl: &FnDecl,
    params: &[Type],
    ret: &Type,
    entry: Entry,
) -> Option<Diagnostic> {
    if params.iter().chain([ret]).any(|t| *t == Type::Error) {
        return None;
    }
    let order = |ty: &Type| {
        builtin::CAPABILITIES
            .iter()
            .position(|&id| matches!(ty, Type::Con(found, args) if *found == id && args.is_empty()))
    };
    let names = stdlib::CAPABILITIES;
    let order_text = stdlib::CAPABILITY_ORDER;
    if entry == Entry::Test
        && let Some((param, ty)) = decl.params.iter().zip(params).next()
    {
        return Some(test_parameter(decl, param, order(ty)));
    }
    let subject = match entry {
        Entry::Main => "`main`".to_string(),
        Entry::Test => format!("the test `{}`", decl.name.name),
    };
    let returns = match entry {
        Entry::Main => "Unit",
        Entry::Test => "Result(Unit, String)",
    };
    let returns_right = match entry {
        Entry::Main => ret.is_con(builtin::UNIT),
        Entry::Test => is_test_result(ret),
    };

    // The signature that fixes everything: the capabilities written, once each, in order. A
    // parameter written `System` (before decision 0029) becomes the capabilities the body takes
    // from it.
    let body = module
        .source
        .text()
        .get(decl.body.span.range())
        .unwrap_or("");
    let mut wanted: Vec<(usize, String)> = Vec::new();
    for (param, ty) in decl.params.iter().zip(params) {
        if let Some(index) = order(ty) {
            wanted.push((index, param.name.name.clone()));
        } else if old_system(&param.ty, ty) {
            for (index, method) in ["console", "files", "env", "clock"].iter().enumerate() {
                if body.contains(&format!("{}.{method}()", param.name.name)) {
                    wanted.push((index, (*method).to_string()));
                }
            }
        }
    }
    wanted.sort_by_key(|(index, _)| *index);
    wanted.dedup_by_key(|(index, _)| *index);
    let written: Vec<String> = wanted
        .iter()
        .map(|(index, name)| format!("{name}: {}", names[*index]))
        .collect();
    let signature = format!(
        "pub fn {}({}) -> {returns}",
        decl.name.name,
        written.join(", ")
    );
    let spec = match entry {
        Entry::Main => "SPEC 4.10",
        Entry::Test => "SPEC 12.2",
    };
    let mut help = format!("write `{signature}` ({spec})");
    if entry == Entry::Test {
        help.push_str(", or remove `pub` if it is a helper");
    }

    let mut seen: Vec<(usize, Span)> = Vec::new();
    for (param, ty) in decl.params.iter().zip(params) {
        let problem = match order(ty) {
            None if old_system(&param.ty, ty) => Some((
                "there is no `System` any more".to_string(),
                "not a type".to_string(),
                format!(
                    "{subject} asks for the capabilities it uses as parameters, in the order {order_text} (decision 0029): {help}, and use them directly (`console.print(...)`, not `system.console().print(...)`)"
                ),
                None,
            )),
            None => Some((
                format!(
                    "{subject} takes only capabilities, but `{}` is `{}`",
                    param.name.name,
                    show_type(&env.types, ty, &|_| type_text(&param.ty))
                ),
                "not a capability".to_string(),
                format!(
                    "the parameters of {subject} are the capabilities it uses, in the order {order_text}: {help}"
                ),
                None,
            )),
            Some(index) => {
                if let Some((_, first)) = seen.iter().find(|(i, _)| *i == index) {
                    Some((
                        format!("{subject} takes `{}` twice", names[index]),
                        "second time".to_string(),
                        format!("each capability is taken at most once: {help}"),
                        Some((*first, "first time".to_string())),
                    ))
                } else if let Some((later, span)) = seen.iter().find(|(i, _)| *i > index) {
                    Some((
                        format!(
                            "`{}` comes before `{}` in the parameters of {subject}",
                            names[index], names[*later]
                        ),
                        "out of order".to_string(),
                        format!("capabilities are taken in the order {order_text}: {help}"),
                        Some((*span, format!("`{}` is here", names[*later]))),
                    ))
                } else {
                    seen.push((index, param.ty.span));
                    None
                }
            }
        };
        if let Some((message, label, help, secondary)) = problem {
            let mut diagnostic = Diagnostic::new(message, param.ty.span)
                .with_label(label)
                .with_help(help);
            if let Some((span, label)) = secondary {
                diagnostic = diagnostic.with_secondary(span, label);
            }
            return Some(diagnostic);
        }
    }
    if !returns_right {
        return Some(
            Diagnostic::new(
                format!("{subject} must return `{returns}`"),
                decl.return_type.span,
            )
            .with_label(format!("not `{returns}`"))
            .with_help(help),
        );
    }
    None
}

/// The error for a test that has a parameter: a test takes none (decision 0032), and one that
/// asks for a capability is told which function of the `test` module builds it.
fn test_parameter(decl: &FnDecl, param: &Param, capability: Option<usize>) -> Diagnostic {
    let test = &decl.name.name;
    match capability {
        Some(index) => {
            let name = stdlib::CAPABILITIES[index];
            let builder = match name {
                "Console" => "test::console([])",
                "Files" => "test::files([])",
                "Env" => "test::env([], [])",
                "Clock" => "test::clock(now, zone)",
                "Random" => "test::random([], [])",
                "Process" => "test::process([])",
                _ => "test::net([])",
            };
            Diagnostic::new(
                format!("the test `{test}` asks for the capability `{name}` as a parameter"),
                param.ty.span,
            )
            .with_label("a test takes no parameters")
            .with_help(format!(
                "a test builds the capabilities it uses: write `let {} = {builder}` in the body and write `pub fn {test}() -> Result(Unit, String)` (decision 0032, SPEC 12.2), or remove `pub` if it is a helper that the tests call",
                param.name.name
            ))
        }
        None => Diagnostic::new(
            format!("the test `{test}` takes a parameter, but a test takes none"),
            param.ty.span,
        )
        .with_label(format!("`{}`", type_text(&param.ty)))
        .with_help(format!(
            "write `pub fn {test}() -> Result(Unit, String)` (SPEC 12.2), or remove `pub` if it is a helper that the tests call; the type here is `{}`",
            type_text(&param.ty)
        )),
    }
}

/// Whether a type is written as the single name `name`, with no arguments.
/// A parameter written `System`, the type `main` and tests took before decision 0029, when no
/// type of the project has that name (so it is read as a type variable, or is an error when the
/// file has other problems).
fn old_system(written: &TypeExpr, ty: &Type) -> bool {
    matches!(ty, Type::Gen(_) | Type::Rigid(_) | Type::Error) && is_named(written, "System")
}

fn is_named(ty: &TypeExpr, name: &str) -> bool {
    matches!(&ty.kind, TypeExprKind::Named { name: found, args } if found.name == name && args.is_empty())
}

/// A type as written, for a message.
fn type_text(ty: &TypeExpr) -> String {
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
        TypeExprKind::Error => "_".to_string(),
    }
}

fn is_test_result(ty: &Type) -> bool {
    matches!(ty, Type::Con(id, args) if *id == builtin::RESULT
        && args.len() == 2
        && args[0].is_con(builtin::UNIT)
        && args[1].is_con(builtin::STRING))
}

/// `toX` or `fromX`, and `X`.
fn conversion_name(name: &str) -> Option<(&'static str, &str)> {
    for prefix in ["to", "from"] {
        if let Some(rest) = name.strip_prefix(prefix)
            && rest.starts_with(|c: char| c.is_ascii_uppercase())
        {
            return Some((prefix, rest));
        }
    }
    None
}

/// The name of a named type.
fn type_name<'t>(env: &'t Env, ty: &Type) -> Option<&'t str> {
    match ty {
        Type::Con(id, _) => Some(&env.types[*id as usize].name),
        _ => None,
    }
}

/// Whether `ty` is the type named `name`, or an `Option` or `Result` of it.
fn converts_to(env: &Env, ty: &Type, name: &str) -> bool {
    if type_name(env, ty) == Some(name) {
        return true;
    }
    match ty {
        Type::Con(id, args) if *id == builtin::OPTION || *id == builtin::RESULT => {
            args.first().and_then(|t| type_name(env, t)) == Some(name)
        }
        _ => false,
    }
}

fn conversion_rule(
    env: &Env,
    m: usize,
    decl: &FnDecl,
    params: &[Type],
    ret: &Type,
    errors: &mut Vec<Diagnostic>,
) {
    let Some((prefix, target)) = conversion_name(&decl.name.name) else {
        return;
    };
    let name = &decl.name.name;
    let module = &env.input.modules[m];
    let own = env.module_types[m].map(|id| env.types[id as usize].name.as_str());
    let has_error = params.iter().chain([ret]).any(|t| *t == Type::Error);
    if has_error {
        return;
    }
    let is_type = env.types.iter().any(|t| t.name == target);
    if !is_type {
        errors.push(
            Diagnostic::new(
                format!("`{name}` is named like a conversion, but `{target}` is not a type"),
                decl.name.span,
            )
            .with_label("conversion name")
            .with_help(format!(
                "names that start with `{prefix}` and a capital letter are conversions {} the type that follows (SPEC 3.4); a function that keeps the type is named without `{prefix}`, as `string::uppercase`",
                if prefix == "to" { "to" } else { "from" }
            )),
        );
        return;
    }
    if prefix == "to" {
        let Some(own) = own else {
            errors.push(
                Diagnostic::new(
                    format!(
                        "`{name}` is a conversion, but module `{}` has no type to convert from",
                        module.path
                    ),
                    decl.name.span,
                )
                .with_label("conversion")
                .with_help(format!(
                    "a function named `to{target}` converts the module's own type to `{target}` (SPEC 3.4): move it to the module of the type it converts, or rename it"
                )),
            );
            return;
        };
        if params.first().and_then(|t| type_name(env, t)) != Some(own) {
            let span = decl.params.first().map_or(decl.name.span, |p| p.ty.span);
            errors.push(
                Diagnostic::new(
                    format!("`{name}` is a conversion from `{own}`, so it takes a `{own}` first"),
                    span,
                )
                .with_label(format!("must be `{own}`"))
                .with_help(format!(
                    "a function named `to{target}` converts the module's own type to `{target}` (SPEC 3.4): write `fn {name}(value: {own}) -> {target}`, or rename it"
                )),
            );
        }
        if !converts_to(env, ret, target) {
            errors.push(
                Diagnostic::new(
                    format!(
                        "`{name}` must return `{target}`, `Option({target})` or `Result({target}, E)`"
                    ),
                    decl.return_type.span,
                )
                .with_label("not a conversion to `{target}`".replace("{target}", target))
                .with_help(format!(
                    "a function named `to{target}` converts to `{target}` (SPEC 3.4); rename it if it does something else"
                )),
            );
        }
    } else {
        let Some(own) = own else {
            errors.push(
                Diagnostic::new(
                    format!(
                        "`{name}` is a conversion, but module `{}` has no type to convert to",
                        module.path
                    ),
                    decl.name.span,
                )
                .with_label("conversion")
                .with_help(format!(
                    "a function named `from{target}` converts from `{target}` to the module's own type (SPEC 3.4): move it to the module of the type it creates, or rename it"
                )),
            );
            return;
        };
        if target == own {
            errors.push(
                Diagnostic::new(
                    format!("`{name}` converts `{own}` to `{own}`, which is not a conversion"),
                    decl.name.span,
                )
                .with_label(format!("`{own}` is this module's own type"))
                .with_help(format!(
                    "`from{target}` only exists when the source module is not yours (SPEC 3.4): a function that takes and returns `{own}` is an ordinary function, so give it a name that says what it does, such as `normalize`"
                )),
            );
            return;
        }
        let takes_target =
            params.len() == 1 && params.first().and_then(|t| type_name(env, t)) == Some(target);
        if !takes_target {
            let span = decl.params.first().map_or(decl.name.span, |p| p.span);
            errors.push(
                Diagnostic::new(
                    format!("`{name}` is a conversion from `{target}`, so it takes one `{target}`"),
                    span,
                )
                .with_label(format!("must be one `{target}`"))
                .with_help(format!(
                    "a function named `from{target}` converts from `{target}` to the module's own type (SPEC 3.4); rename it if it does something else"
                )),
            );
        }
        if !converts_to(env, ret, own) {
            errors.push(
                Diagnostic::new(
                    format!("`{name}` must return `{own}`, `Option({own})` or `Result({own}, E)`"),
                    decl.return_type.span,
                )
                .with_label(format!("not a conversion to `{own}`"))
                .with_help(format!(
                    "a function named `from{target}` converts to the module's own type (SPEC 3.4); rename it if it does something else"
                )),
            );
        }
    }
}

/// `a::toB` and `b::fromA` cannot both exist (SPEC 3.4).
fn conversion_pairs(env: &Env, errors: &mut [Vec<Diagnostic>]) {
    // (source type, target type) -> module of `toTarget`.
    let mut to: HashMap<(&str, &str), usize> = HashMap::new();
    for (m, module) in env.input.modules.iter().enumerate() {
        let Some(own) = env.module_types[m] else {
            continue;
        };
        for decl in &module.ast.functions {
            if let Some(("to", target)) = conversion_name(&decl.name.name) {
                to.insert((&env.types[own as usize].name, target), m);
            }
        }
    }
    for (m, module) in env.input.modules.iter().enumerate() {
        let Some(own) = env.module_types[m] else {
            continue;
        };
        if module.has_syntax_errors {
            continue;
        }
        let own = env.types[own as usize].name.as_str();
        for decl in &module.ast.functions {
            if let Some(("from", source)) = conversion_name(&decl.name.name)
                && let Some(&other) = to.get(&(source, own))
            {
                let other = &env.input.modules[other];
                errors[m].push(
                    Diagnostic::new(
                        format!(
                            "`{}::{}` and `{}::to{own}` are the same conversion",
                            module.name(),
                            decl.name.name,
                            other.name()
                        ),
                        decl.name.span,
                    )
                    .with_label("second way to convert")
                    .with_help(format!(
                        "each conversion exists exactly once (SPEC 3.4): keep `{}::to{own}`, in the module of the source type, and remove this one",
                        other.name()
                    )),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
