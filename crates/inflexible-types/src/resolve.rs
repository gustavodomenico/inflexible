//! Name resolution: turns the syntax tree of every loaded module into the IR (`ir`).
//!
//! This is the only place that decides what a name means, for `check` and for running alike
//! (decision 0016). Every name is resolved here, once: locals become frame slots, top-level
//! names become table indices, `module::name` must refer to an imported module and a `pub`
//! member, constructors must exist and list valid fields, and values of a project type can only
//! be built inside its module (SPEC 4.3, 4.4, 4.6).
//!
//! The resolver also records what every name means ([`NameRef`], keyed by the span of the name)
//! so the type checker (`typeck`), which runs next on the syntax tree, does not resolve names a
//! second time (decision 0018).
//!
//! Some "one way" rules live here too, because they need the scopes (decision 0021): a name
//! cannot be bound again while it is in scope (SPEC 5.2), every parameter, `let` and pattern
//! binding is used, a constant is made of literals, constructors and operators over other
//! constants (SPEC 4.9), and a module's type has the module's name (SPEC 4.1). The rules that
//! need the method each call resolves to run after the type checker ([`crate::oneway`]).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::str::FromStr;

use inflexible_syntax::ast::{self, ExprKind, Ident, PatternKind};
use inflexible_syntax::{Diagnostic, Span};
use num_bigint::BigInt;

use crate::ir::{
    self, Arm, Binary, BinaryOp, Block, Call, Callee, ConstId, ConstantDef, Construct,
    ConstructorDef, CtorId, Expr, Field, FunctionDef, FunctionId, Interpolation, Lambda, Line,
    List, Literal, Match, NativeId, Part, Pattern, Program, Rest, Slot, TypeModule, Unary, Update,
};
use crate::loader::{ImportTarget, Loaded, ParsedModule};
use crate::pattern;
use crate::stdlib::{
    self, Module as NativeModule, PRELUDE_TYPES, Type as NativeType, module_id as native_module_id,
};
use crate::yaml::{self, Doc};
use crate::{FileErrors, SourceProvider};

/// What a name written in the source refers to, recorded by the resolver for the type checker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameRef {
    /// A parameter, `let` or pattern binding, by the span of the name where it is bound.
    Local(Span),
    Function(FunctionId),
    Constant(ConstId),
    Native(NativeId),
    NativeConstant(NativeId),
    Constructor(CtorId),
    /// A constructor in a pattern, other than a prelude one: found from the type of the value
    /// it matches, so the type checker resolves it (decision 0028).
    PatternConstructor,
}

/// The names of one module, keyed by the span of the identifier: of the name itself for
/// `total`, of the member for `list::map` and of the constructor name for `Some(x)` or
/// `shape::Circle(radius: r)`. Spans of identifiers never overlap, so a span identifies one name
/// of the file. A name that could not be resolved has no entry (its error is already reported).
pub(crate) type Names = HashMap<Span, NameRef>;

/// Resolves every module. Returns the program, or the errors of every file that has any
/// (syntax errors included).
pub(crate) fn resolve(
    loaded: Loaded,
    sources: &dyn SourceProvider,
) -> Result<Program, Vec<FileErrors>> {
    let mut modules = loaded.modules;
    let mut builder = Builder::default();
    let mut resources = Resources::default();

    let prelude = register_types(&mut builder, PRELUDE_TYPES);
    // Every stdlib module is available without an import (decision 0028).
    let natives: HashMap<&'static str, TypeSymbols> = stdlib::MODULES
        .iter()
        .filter(|native| !native.types.is_empty())
        .map(|native| (native.name, native_type_symbols(&mut builder, native)))
        .collect();

    // Pass 1: the top-level names of every module.
    let mut symbols = Vec::new();
    let mut declaration_errors = Vec::new();
    for (index, module) in modules.iter().enumerate() {
        let (module_symbols, errors) =
            declare_module(&mut builder, index as ir::ModuleId, module, &prelude);
        symbols.push(module_symbols);
        declaration_errors.push(errors);
    }
    for (module, errors) in modules.iter_mut().zip(declaration_errors) {
        module.diagnostics.extend(errors);
    }
    let type_modules = type_modules(&mut modules);

    // Pass 2: bodies, in modules without syntax errors (decision 0013).
    let mut names: Vec<Names> = Vec::with_capacity(modules.len());
    let mut pending: Vec<Option<PendingPattern>> = Vec::new();
    for index in 0..modules.len() {
        if modules[index].has_syntax_errors {
            names.push(Names::new());
            continue;
        }
        let mut lowerer = Lowerer {
            builder: &mut builder,
            symbols: &symbols,
            modules: &modules,
            natives: &natives,
            prelude: &prelude,
            module: index,
            sources,
            resources: &mut resources,
            pending: &mut pending,
            diagnostics: Vec::new(),
            scopes: Vec::new(),
            function_name: String::new(),
            in_constant: false,
            constant_refs: Vec::new(),
            names: Names::new(),
            bindings: Vec::new(),
            used: HashSet::new(),
            excused: HashSet::new(),
            unresolved: false,
        };
        lowerer.lower_module();
        let diagnostics = lowerer.diagnostics;
        names.push(lowerer.names);
        modules[index].diagnostics.extend(diagnostics);
    }

    // Pass 3: types, on the syntax tree, with the names resolved above.
    let checked = crate::typeck::check(&crate::typeck::Input {
        modules: &modules,
        symbols: &symbols,
        names: &names,
        functions: &builder.functions,
        constants: &builder.constants,
        natives: &natives,
        prelude: &prelude,
    });

    // Pass 4: the "one way" rules that need the names and the method each call resolves to.
    let rule_errors = crate::oneway::check(&crate::oneway::Input {
        modules: &modules,
        symbols: &symbols,
        names: &names,
        method_targets: &checked.method_targets,
        interpolations: &checked.interpolations,
        functions: &builder.functions,
        constants: &builder.constants,
        prelude: &prelude,
    });
    let mut decodes = HashMap::new();
    for (module, found) in checked.decodes.into_iter().enumerate() {
        for (span, decoder) in found {
            decodes.insert((module as ir::ModuleId, span), decoder);
        }
    }
    for ((module, errors), rules) in modules.iter_mut().zip(checked.errors).zip(rule_errors) {
        module.diagnostics.extend(errors);
        module.diagnostics.extend(rules);
    }

    // Pass 5: the constructor patterns the type checker resolved from the types they match, and
    // the `toString` each interpolation calls.
    finish_patterns(&mut builder, pending, &checked.pattern_ctors, &mut modules);
    call_to_string(&mut builder, &checked.interpolations);

    let mut errors: Vec<FileErrors> = Vec::new();
    for module in &mut modules {
        if !module.diagnostics.is_empty() || !module.format_diagnostics.is_empty() {
            let mut diagnostics = std::mem::take(&mut module.diagnostics);
            diagnostics.sort_by_key(|d| (d.primary.span.start, d.primary.span.end));
            // Layout comes last: the errors about what the program means matter more.
            diagnostics.append(&mut module.format_diagnostics);
            errors.push(FileErrors {
                source: module.source.clone(),
                diagnostics,
            });
        }
    }
    // The YAML files that did not parse: the errors point into them.
    errors.extend(resources.errors.into_values());
    if !errors.is_empty() {
        errors.sort_by(|a, b| a.source.name().cmp(b.source.name()));
        return Err(errors);
    }

    let mut program = Program {
        functions: builder.functions,
        constants: builder.constants,
        constructors: builder.constructors,
        literals: builder.literals,
        type_modules,
        decodes,
        entry: 0,
        ..Program::default()
    };
    for (module, module_symbols) in modules.into_iter().zip(symbols) {
        let mut functions = BTreeMap::new();
        let mut public = BTreeSet::new();
        for (name, (id, is_public)) in module_symbols.functions {
            if is_public {
                public.insert(name.clone());
            }
            functions.insert(name, id);
        }
        let capabilities = entry_capabilities(&module);
        program.modules.push(ir::Module {
            path: module.path.clone(),
            functions,
            public,
            capabilities,
        });
        program.sources.insert(module.path, module.source);
    }
    Ok(program)
}

/// Maps every type name to the module that holds its methods, and reports project types whose
/// name is already taken: `value.name(...)` finds the module from the type of `value`, so a
/// type name means one type in the whole program (decision 0015).
fn type_modules(modules: &mut [ParsedModule]) -> HashMap<String, TypeModule> {
    let mut table: HashMap<String, TypeModule> = HashMap::new();
    table.insert(
        "Option".into(),
        TypeModule::Native(native_module_id("option")),
    );
    table.insert(
        "Result".into(),
        TypeModule::Native(native_module_id("result")),
    );
    // The capabilities have no module of their own to import: their methods are always there.
    for name in stdlib::CAPABILITIES {
        let module = name.to_ascii_lowercase();
        table.insert(
            (*name).into(),
            TypeModule::Native(native_module_id(&module)),
        );
    }
    for (index, native) in stdlib::MODULES.iter().enumerate() {
        for ty in native.types {
            table.insert(
                ty.name.into(),
                TypeModule::Native(index as ir::NativeModuleId),
            );
        }
    }
    let mut declared: HashMap<String, usize> = HashMap::new();
    for index in 0..modules.len() {
        let Some(decl) = &modules[index].ast.type_decl else {
            continue;
        };
        let name = &decl.name;
        let builtin = PRELUDE_TYPES.iter().any(|t| t.name == name.name)
            || (table.contains_key(&name.name) && !declared.contains_key(&name.name));
        let diagnostic = if builtin {
            Some(
                Diagnostic::new(
                    format!(
                        "type `{}` already exists in the standard library",
                        name.name
                    ),
                    name.span,
                )
                .with_label("taken")
                .with_help("choose another name for this type"),
            )
        } else if let Some(&first) = declared.get(&name.name) {
            Some(
                Diagnostic::new(
                    format!(
                        "type `{}` is also declared in module `{}`",
                        name.name, modules[first].path
                    ),
                    name.span,
                )
                .with_label("second declaration")
                .with_help("a type name means one type in the whole program: rename one of them"),
            )
        } else {
            declared.insert(name.name.clone(), index);
            table.insert(
                name.name.clone(),
                TypeModule::Project(index as ir::ModuleId),
            );
            None
        };
        if let Some(diagnostic) = diagnostic {
            modules[index].diagnostics.push(diagnostic);
        }
    }
    table
}

// ----- Tables ---------------------------------------------------------------------------------

#[derive(Default)]
struct Builder {
    functions: Vec<FunctionDef>,
    constants: Vec<ConstantDef>,
    constructors: Vec<ConstructorDef>,
    literals: Vec<Literal>,
}

impl Builder {
    fn constructor(&mut self, type_name: &str, name: &str, fields: Vec<String>) -> CtorId {
        self.constructors.push(ConstructorDef {
            type_name: type_name.to_string(),
            name: name.to_string(),
            fields,
        });
        (self.constructors.len() - 1) as CtorId
    }

    fn literal(&mut self, literal: Literal) -> ir::LitId {
        self.literals.push(literal);
        (self.literals.len() - 1) as ir::LitId
    }
}

/// The type of a module: its name, visibility and constructors.
pub(crate) struct TypeSymbols {
    pub name: String,
    pub public: bool,
    pub constructors: HashMap<String, CtorId>,
    /// The constructors marked `pub`, which other modules may use with the module prefix to
    /// build and copy values (decision 0029).
    pub public_constructors: HashSet<String>,
}

/// The top-level names of a project module.
#[derive(Default)]
pub(crate) struct ModuleSymbols {
    /// Name to id and whether it is `pub`.
    pub functions: HashMap<String, (FunctionId, bool)>,
    pub constants: HashMap<String, (ConstId, bool)>,
    pub ty: Option<TypeSymbols>,
    /// The module has syntax errors, so some declarations may be missing: references to names
    /// it does not have are not reported.
    pub incomplete: bool,
}

/// Registers the constructors of native types (prelude or stdlib).
fn register_types(builder: &mut Builder, types: &[NativeType]) -> HashMap<String, CtorId> {
    let mut constructors = HashMap::new();
    for ty in types {
        for (name, fields) in ty.constructors {
            let fields = fields.iter().map(|f| f.to_string()).collect();
            let id = builder.constructor(ty.name, name, fields);
            constructors.insert(name.to_string(), id);
        }
    }
    constructors
}

fn native_type_symbols(builder: &mut Builder, native: &NativeModule) -> TypeSymbols {
    TypeSymbols {
        name: native
            .types
            .first()
            .map(|t| t.name.to_string())
            .unwrap_or_default(),
        public: true,
        constructors: register_types(builder, native.types),
        public_constructors: native
            .types
            .iter()
            .filter(|ty| ty.public_constructors)
            .flat_map(|ty| ty.constructors.iter().map(|(name, _)| name.to_string()))
            .collect(),
    }
}

/// Pass 1: assigns ids to the functions, constants and constructors of a module, and reports
/// names declared twice.
fn declare_module(
    builder: &mut Builder,
    module_id: ir::ModuleId,
    module: &ParsedModule,
    prelude: &HashMap<String, CtorId>,
) -> (ModuleSymbols, Vec<Diagnostic>) {
    let mut symbols = ModuleSymbols {
        incomplete: module.has_syntax_errors,
        ..ModuleSymbols::default()
    };
    let mut errors = Vec::new();
    let mut seen: HashMap<String, Span> = HashMap::new();
    let mut declare = |ident: &Ident, errors: &mut Vec<Diagnostic>| -> bool {
        if let Some(first) = seen.get(&ident.name) {
            errors.push(
                Diagnostic::new(format!("`{}` is declared twice", ident.name), ident.span)
                    .with_label("second declaration")
                    .with_secondary(*first, "first declared here")
                    .with_help("rename or remove one of them"),
            );
            return false;
        }
        seen.insert(ident.name.clone(), ident.span);
        true
    };

    if let Some(decl) = &module.ast.type_decl {
        let expected = type_name_for(module.name());
        // A file with syntax errors only reports those (decision 0013).
        if decl.name.name != expected && !module.has_syntax_errors {
            let own_file = format!(
                "{}{}.ifx",
                decl.name.name[..1].to_ascii_lowercase(),
                &decl.name.name[1..]
            );
            errors.push(
                Diagnostic::new(
                    format!("the type of module `{}` must be named `{expected}`", module.name()),
                    decl.name.span,
                )
                .with_label(format!("not `{expected}`"))
                .with_help(format!(
                    "a module's type has the module's name (SPEC 4.1): rename it to `{expected}`, or move it to its own file, `{own_file}`"
                )),
            );
        }
        // A record is a type with a single constructor, named after the type (SPEC 4.6).
        if let [only] = decl.constructors.as_slice()
            && only.name.name != decl.name.name
            && !module.has_syntax_errors
        {
            errors.push(
                Diagnostic::new(
                    format!(
                        "the only constructor of `{}` is named `{}`",
                        decl.name.name, only.name.name
                    ),
                    only.name.span,
                )
                .with_label(format!("not `{}`", decl.name.name))
                .with_help(format!(
                    "a type with a single constructor is a record (SPEC 4.6): rename the constructor to `{}`, or add another constructor",
                    decl.name.name
                )),
            );
        }
        let mut constructors = HashMap::new();
        let mut public_constructors = HashSet::new();
        let mut constructor_spans: HashMap<&str, Span> = HashMap::new();
        for constructor in &decl.constructors {
            let name = &constructor.name;
            if constructor.public {
                public_constructors.insert(name.name.clone());
            }
            if prelude.contains_key(&name.name) {
                errors.push(
                    Diagnostic::new(
                        format!("`{}` is a prelude constructor", name.name),
                        name.span,
                    )
                    .with_help("choose another name for this constructor"),
                );
            } else if let Some(first) = constructor_spans.get(name.name.as_str()) {
                errors.push(
                    Diagnostic::new(
                        format!("constructor `{}` is declared twice", name.name),
                        name.span,
                    )
                    .with_secondary(*first, "first declared here")
                    .with_help("rename or remove one of them"),
                );
            }
            constructor_spans.insert(&name.name, name.span);

            let mut field_spans: HashMap<&str, Span> = HashMap::new();
            for field in &constructor.fields {
                if let Some(first) = field_spans.get(field.name.name.as_str()) {
                    errors.push(
                        Diagnostic::new(
                            format!("field `{}` is declared twice", field.name.name),
                            field.name.span,
                        )
                        .with_secondary(*first, "first declared here")
                        .with_help("rename or remove one of them"),
                    );
                }
                field_spans.insert(&field.name.name, field.name.span);
            }
            let fields = constructor
                .fields
                .iter()
                .map(|f| f.name.name.clone())
                .collect();
            let id = builder.constructor(&decl.name.name, &name.name, fields);
            constructors.entry(name.name.clone()).or_insert(id);
        }
        symbols.ty = Some(TypeSymbols {
            name: decl.name.name.clone(),
            public: decl.public,
            constructors,
            public_constructors,
        });
    }

    for constant in &module.ast.consts {
        if declare(&constant.name, &mut errors) {
            builder.constants.push(ConstantDef {
                name: constant.name.name.clone(),
                module: module_id,
                frame_size: 0,
                body: Expr::Local(0),
                span: constant.span,
            });
            let id = (builder.constants.len() - 1) as ConstId;
            symbols
                .constants
                .insert(constant.name.name.clone(), (id, constant.public));
        }
    }

    let type_decl = module.ast.type_decl.as_ref();
    for function in &module.ast.functions {
        let method = type_decl.is_some_and(|decl| takes_receiver(function, decl));
        if method && let Some(decl) = type_decl {
            let field = decl
                .constructors
                .iter()
                .flat_map(|c| &c.fields)
                .find(|f| f.name.name == function.name.name);
            if let Some(field) = field {
                errors.push(
                    Diagnostic::new(
                        format!(
                            "method `{}` has the same name as a field of `{}`",
                            function.name.name, decl.name.name
                        ),
                        function.name.span,
                    )
                    .with_label("method")
                    .with_secondary(field.name.span, "field declared here")
                    .with_help(format!(
                        "`value.{}` would mean two things: rename the function or the field",
                        function.name.name
                    )),
                );
            }
        }
        if declare(&function.name, &mut errors) {
            builder.functions.push(FunctionDef {
                name: function.name.name.clone(),
                module: module_id,
                arity: function.params.len() as u32,
                method,
                frame_size: 0,
                capture_slots: Vec::new(),
                body: Expr::Local(0),
                span: function.span,
            });
            let id = (builder.functions.len() - 1) as FunctionId;
            symbols
                .functions
                .insert(function.name.name.clone(), (id, function.public));
        }
    }

    (symbols, errors)
}

/// The capabilities each `pub` function of `module` takes, when every parameter is one: what
/// the host passes to `main` and to tests (SPEC 4.10, 12.2). The type checker has already
/// checked their order, so the names written are enough.
fn entry_capabilities(module: &ParsedModule) -> BTreeMap<String, Vec<String>> {
    let mut capabilities = BTreeMap::new();
    for function in module.ast.functions.iter().filter(|f| f.public) {
        let names: Option<Vec<String>> = function
            .params
            .iter()
            .map(|param| match &param.ty.kind {
                ast::TypeExprKind::Named { name, args }
                    if args.is_empty() && stdlib::CAPABILITIES.contains(&name.name.as_str()) =>
                {
                    Some(name.name.clone())
                }
                _ => None,
            })
            .collect();
        if let Some(names) = names {
            capabilities.insert(function.name.name.clone(), names);
        }
    }
    capabilities
}

/// The name of the type of a module: its name in PascalCase (`user` defines `User`).
fn type_name_for(module: &str) -> String {
    let mut chars = module.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// Whether the first parameter of `function` has the module's own type (`fn contact(user:
/// User)` in the module of `User`): such a function is a method (decision 0015).
fn takes_receiver(function: &ast::FnDecl, decl: &ast::TypeDecl) -> bool {
    function.params.first().is_some_and(|param| {
        matches!(&param.ty.kind, ast::TypeExprKind::Named { name, .. } if name.name == decl.name.name)
    })
}

// ----- Bodies ---------------------------------------------------------------------------------

/// The local names of one function (top-level, lambda or constant) being lowered.
#[derive(Default)]
struct FnScope {
    /// Visible bindings, innermost last, with the span of the name where each is bound.
    bindings: Vec<(String, Slot, Span)>,
    next_slot: Slot,
    captures: Vec<Capture>,
}

/// A value of an enclosing function used by a lambda.
struct Capture {
    name: String,
    /// Where the captured value is bound.
    binding: Span,
    /// Where the value lives in the lambda's frame.
    slot: Slot,
    /// Where it lives in the enclosing frame.
    source: Slot,
}

impl FnScope {
    fn new_slot(&mut self) -> Slot {
        let slot = self.next_slot;
        self.next_slot += 1;
        slot
    }
}

/// Who owns a constructor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Owner {
    Prelude,
    /// A stdlib module, by name.
    Native(&'static str),
    /// A project module, by index.
    Project(usize),
}

/// The message, label and help of a resource that cannot be used.
type ResourceProblem = (String, String, String);

/// The YAML files read by `resource::load`, parsed once each (decision 0024).
#[derive(Default)]
struct Resources {
    /// By path inside `resources/`: the document, or the message, label and help of the error
    /// at each `resource::load` of a file that is missing or invalid.
    docs: BTreeMap<String, Result<Rc<Doc>, ResourceProblem>>,
    /// The errors inside the YAML files, by file name.
    errors: BTreeMap<String, FileErrors>,
}

/// Whether `id` is `resource::load`.
fn is_resource_load(id: NativeId) -> bool {
    let module = &stdlib::MODULES[id.module as usize];
    module.name == "resource" && module.functions[id.index as usize].name == "load"
}

/// Whether `id` is `regex::pattern`.
fn is_regex_pattern(id: NativeId) -> bool {
    let module = &stdlib::MODULES[id.module as usize];
    module.name == "regex" && module.functions[id.index as usize].name == "pattern"
}

/// What a `module::` prefix refers to.
enum ModuleRef {
    Native(&'static NativeModule),
    Project(usize),
}

struct Lowerer<'a> {
    builder: &'a mut Builder,
    symbols: &'a [ModuleSymbols],
    modules: &'a [ParsedModule],
    natives: &'a HashMap<&'static str, TypeSymbols>,
    prelude: &'a HashMap<String, CtorId>,
    /// The module being lowered.
    module: usize,
    /// Where `resource::load` reads the files of `resources/`.
    sources: &'a dyn SourceProvider,
    resources: &'a mut Resources,
    /// The constructor patterns left for the type checker, by index ([`Pattern::Pending`]).
    pending: &'a mut Vec<Option<PendingPattern>>,
    diagnostics: Vec<Diagnostic>,
    scopes: Vec<FnScope>,
    /// The top-level function or constant being lowered (to name lambdas).
    function_name: String,
    in_constant: bool,
    /// Own-module constants referenced by the constant being lowered.
    constant_refs: Vec<(ConstId, Span)>,
    /// What each name of the module refers to, for the type checker.
    names: Names,
    /// Every local binding of the top-level declaration being lowered, for the unused check.
    bindings: Vec<(Ident, BindingKind)>,
    /// The local bindings that some name refers to.
    used: HashSet<Span>,
    /// Bindings already part of another error (a name declared twice, or bound again): not
    /// reported as unused too.
    excused: HashSet<Span>,
    /// The declaration being lowered has an unknown name, which may be a misspelled local: its
    /// unused bindings are not reported.
    unresolved: bool,
}

/// What introduced a local name, which decides how an unused one is fixed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BindingKind {
    Param,
    Let,
    LambdaParam,
    Pattern,
    /// `..rest` in a list pattern.
    Rest,
}

impl Lowerer<'_> {
    fn current(&self) -> &ParsedModule {
        &self.modules[self.module]
    }

    fn own_symbols(&self) -> &ModuleSymbols {
        &self.symbols[self.module]
    }

    fn error(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    /// An expression standing in for one that has an error (the program never runs).
    fn placeholder(&self) -> Expr {
        Expr::Local(0)
    }

    fn lower_module(&mut self) {
        let modules = self.modules;
        let ast = &modules[self.module].ast;

        let mut dependencies: Vec<(ConstId, Vec<(ConstId, Span)>)> = Vec::new();
        for decl in &ast.consts {
            let Some(&(id, _)) = self.own_symbols().constants.get(&decl.name.name) else {
                continue;
            };
            self.function_name = decl.name.name.clone();
            self.in_constant = true;
            self.scopes.push(FnScope::default());
            let body = self.lower_expr(&decl.value);
            let scope = self.scopes.pop().unwrap_or_default();
            self.in_constant = false;
            self.check_constant_value(&decl.value);
            // A constant has no parameters or `let`s; the names a wrong value binds (in a lambda
            // or a `match`, already reported) are not checked for use.
            self.bindings.clear();
            self.used.clear();
            self.excused.clear();
            self.unresolved = false;
            let constant = &mut self.builder.constants[id as usize];
            if constant.span == decl.span {
                constant.body = body;
                constant.frame_size = scope.next_slot;
            }
            dependencies.push((id, std::mem::take(&mut self.constant_refs)));
        }
        self.check_constant_cycles(&dependencies);

        for decl in &ast.functions {
            let Some(&(id, _)) = self.own_symbols().functions.get(&decl.name.name) else {
                continue;
            };
            if self.builder.functions[id as usize].span != decl.span {
                // A second declaration with the same name (already reported).
                continue;
            }
            self.function_name = decl.name.name.clone();
            self.scopes.push(FnScope::default());
            let mut params: HashMap<&str, Span> = HashMap::new();
            for param in &decl.params {
                if let Some(first) = params.get(param.name.name.as_str()) {
                    self.error(
                        Diagnostic::new(
                            format!("parameter `{}` is declared twice", param.name.name),
                            param.name.span,
                        )
                        .with_secondary(*first, "first declared here")
                        .with_help("give each parameter its own name"),
                    );
                    self.excused.insert(*first);
                    self.bind_unchecked(&param.name, BindingKind::Param);
                } else {
                    self.bind(&param.name, BindingKind::Param);
                }
                params.insert(&param.name.name, param.name.span);
            }
            let body = self.lower_block(&decl.body);
            let scope = self.scopes.pop().unwrap_or_default();
            let function = &mut self.builder.functions[id as usize];
            function.body = body;
            function.frame_size = scope.next_slot;
            self.report_unused_bindings();
        }
    }

    /// Reports the bindings of the declaration just lowered that nothing uses (SPEC 1: nothing
    /// may be left over), unless the declaration has an unknown name, which may be a misspelled
    /// use of one of them.
    fn report_unused_bindings(&mut self) {
        let bindings = std::mem::take(&mut self.bindings);
        if !std::mem::take(&mut self.unresolved) {
            for (ident, kind) in &bindings {
                if !self.used.contains(&ident.span) && !self.excused.contains(&ident.span) {
                    self.diagnostics.push(unused_binding(ident, *kind));
                }
            }
        }
        self.used.clear();
        self.excused.clear();
    }

    /// A constant is made of literals, constructors and operators over other constants (SPEC
    /// 4.9): no calls, lambdas, `match`, field reads or functions as values. Reports the
    /// outermost part of the value that is not.
    fn check_constant_value(&mut self, expr: &ast::Expr) {
        let reason = match &expr.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Error | ExprKind::Try(_) => None,
            ExprKind::String(parts) => {
                for part in parts {
                    if let ast::StringPart::Interpolation(inner) = part {
                        self.check_constant_value(inner);
                    }
                }
                None
            }
            ExprKind::Name(ident) | ExprKind::Qualified { name: ident, .. } => {
                match self.names.get(&ident.span) {
                    Some(NameRef::Function(_) | NameRef::Native(_)) => Some((
                        format!("`{}` is a function, not a constant", self.text(expr.span)),
                        "a function",
                    )),
                    _ => None,
                }
            }
            ExprKind::Constructor { args, .. } => {
                match args {
                    ast::ConstructorArgs::None => {}
                    ast::ConstructorArgs::Positional(value) => self.check_constant_value(value),
                    ast::ConstructorArgs::Fields { base, fields } => {
                        if let Some(base) = base {
                            self.check_constant_value(base);
                        }
                        for field in fields {
                            self.check_constant_value(&field.value);
                        }
                    }
                }
                None
            }
            ExprKind::List { items, rest } => {
                for item in items {
                    self.check_constant_value(item);
                }
                if let Some(rest) = rest {
                    self.check_constant_value(rest);
                }
                None
            }
            ExprKind::Unary { operand, .. } => {
                self.check_constant_value(operand);
                None
            }
            ExprKind::Binary { left, right, .. } => {
                self.check_constant_value(left);
                self.check_constant_value(right);
                None
            }
            ExprKind::Group(inner) => {
                self.check_constant_value(inner);
                None
            }
            ExprKind::Call { .. } => {
                Some(("a constant cannot call a function".to_string(), "a call"))
            }
            ExprKind::Lambda { .. } => {
                Some(("a constant cannot be a lambda".to_string(), "a lambda"))
            }
            ExprKind::Match { .. } => {
                Some(("a constant cannot use `match`".to_string(), "a `match`"))
            }
            ExprKind::Field { .. } => {
                Some(("a constant cannot read a field".to_string(), "a field read"))
            }
        };
        if let Some((message, label)) = reason {
            self.error(
                Diagnostic::new(message, expr.span)
                    .with_label(format!("{label} in a constant"))
                    .with_help(
                        "a constant is made only of literals, constructors and operators over other constants (SPEC 4.9); to compute a value, write a function",
                    ),
            );
        }
    }

    /// A constant cannot depend on itself, directly or through other constants.
    fn check_constant_cycles(&mut self, dependencies: &[(ConstId, Vec<(ConstId, Span)>)]) {
        let edges: HashMap<ConstId, &Vec<(ConstId, Span)>> =
            dependencies.iter().map(|(id, refs)| (*id, refs)).collect();
        for (start, refs) in dependencies {
            // Depth-first search for a path from `start` back to itself.
            let mut stack: Vec<(ConstId, Vec<ConstId>)> =
                refs.iter().map(|(id, _)| (*id, vec![*id])).collect();
            let mut visited = BTreeSet::new();
            while let Some((id, path)) = stack.pop() {
                if id == *start {
                    let constant = &self.builder.constants[*start as usize];
                    let names: Vec<&str> = std::iter::once(*start)
                        .chain(path)
                        .map(|c| self.builder.constants[c as usize].name.as_str())
                        .collect();
                    let span = refs.first().map(|(_, span)| *span).unwrap_or(constant.span);
                    let diagnostic = Diagnostic::new(
                        format!("constant `{}` depends on itself", constant.name),
                        span,
                    )
                    .with_help(format!("break the cycle {}", names.join(" -> ")));
                    self.error(diagnostic);
                    break;
                }
                if !visited.insert(id) {
                    continue;
                }
                if let Some(next) = edges.get(&id) {
                    for (next_id, _) in next.iter() {
                        let mut next_path = path.clone();
                        next_path.push(*next_id);
                        stack.push((*next_id, next_path));
                    }
                }
            }
        }
    }

    // ----- Scopes ---------------------------------------------------------------------------

    fn scope(&mut self) -> &mut FnScope {
        self.scopes
            .last_mut()
            .expect("lowering always happens inside a scope")
    }

    /// Binds a local name, reporting it when the name is already in scope (SPEC 5.2: no
    /// shadowing, not even in lambdas and `match` arms).
    fn bind(&mut self, name: &Ident, kind: BindingKind) -> Slot {
        let local = self
            .scopes
            .iter()
            .rev()
            .find_map(|scope| {
                scope
                    .bindings
                    .iter()
                    .rev()
                    .find(|(n, _, _)| *n == name.name)
            })
            .map(|(_, _, span)| *span);
        if let Some(first) = local {
            self.excused.insert(first);
            self.error(
                Diagnostic::new(format!("`{}` is already bound", name.name), name.span)
                    .with_label("bound again")
                    .with_secondary(first, "first bound here")
                    .with_help(
                        "choose another name: a name cannot be bound again while it is in scope, not even in a lambda or a `match` arm (SPEC 5.2)",
                    ),
            );
        } else if let Some((what, span)) = self.top_level_named(&name.name) {
            self.error(
                Diagnostic::new(
                    format!("`{}` is already the name of a {what} of this module", name.name),
                    name.span,
                )
                .with_label("bound again")
                .with_secondary(span, format!("{what} declared here"))
                .with_help(
                    "choose another name: a local name cannot hide a function or constant of its module (SPEC 5.2)",
                ),
            );
        }
        self.bind_unchecked(name, kind)
    }

    /// Binds a local name whose clash is already reported.
    fn bind_unchecked(&mut self, name: &Ident, kind: BindingKind) -> Slot {
        self.bindings.push((name.clone(), kind));
        let scope = self.scope();
        let slot = scope.new_slot();
        scope.bindings.push((name.name.clone(), slot, name.span));
        slot
    }

    /// A function or constant of the current module called `name`: what it is and where its
    /// name is declared.
    fn top_level_named(&self, name: &str) -> Option<(&'static str, Span)> {
        let ast = &self.current().ast;
        if let Some(decl) = ast.functions.iter().find(|f| f.name.name == name) {
            return Some(("function", decl.name.span));
        }
        ast.consts
            .iter()
            .find(|c| c.name.name == name)
            .map(|decl| ("constant", decl.name.span))
    }

    fn mark(&mut self) -> usize {
        self.scope().bindings.len()
    }

    fn reset(&mut self, mark: usize) {
        self.scope().bindings.truncate(mark);
    }

    /// Finds a local value, capturing it from enclosing functions when needed. Returns its
    /// slot and where it is bound.
    fn lookup_local(&mut self, name: &str, depth: usize) -> Option<(Slot, Span)> {
        let scope = &self.scopes[depth];
        if let Some((_, slot, span)) = scope.bindings.iter().rev().find(|(n, _, _)| n == name) {
            return Some((*slot, *span));
        }
        if let Some(capture) = scope.captures.iter().find(|c| c.name == name) {
            return Some((capture.slot, capture.binding));
        }
        if depth == 0 {
            return None;
        }
        let (source, binding) = self.lookup_local(name, depth - 1)?;
        let scope = &mut self.scopes[depth];
        let slot = scope.new_slot();
        scope.captures.push(Capture {
            name: name.to_string(),
            binding,
            slot,
            source,
        });
        Some((slot, binding))
    }

    // ----- Blocks and expressions -----------------------------------------------------------

    fn lower_block(&mut self, block: &ast::Block) -> Expr {
        let mark = self.mark();
        let mut lines = Vec::new();
        for line in &block.lines {
            match line {
                ast::Line::Let { name, value, .. } => {
                    let value = self.lower_expr(value);
                    let slot = self.bind(name, BindingKind::Let);
                    lines.push(Line::Let(slot, value));
                }
                ast::Line::Expr(expr) => lines.push(Line::Expr(self.lower_expr(expr))),
            }
        }
        let result = self.lower_expr(&block.result);
        self.reset(mark);
        if lines.is_empty() {
            result
        } else {
            Expr::Block(Box::new(Block { lines, result }))
        }
    }

    fn lower_exprs(&mut self, exprs: &[ast::Expr]) -> Vec<Expr> {
        exprs.iter().map(|e| self.lower_expr(e)).collect()
    }

    fn lower_expr(&mut self, expr: &ast::Expr) -> Expr {
        match &expr.kind {
            ExprKind::Int(digits) => match BigInt::from_str(digits) {
                Ok(n) => Expr::Literal(self.builder.literal(Literal::Int(n))),
                Err(_) => {
                    self.error(Diagnostic::new("invalid integer literal", expr.span));
                    self.placeholder()
                }
            },
            ExprKind::Float(text) => match f64::from_str(text) {
                Ok(x) if x.is_finite() => Expr::Literal(self.builder.literal(Literal::Float(x))),
                _ => {
                    self.error(
                        Diagnostic::new("float literal is too large", expr.span)
                            .with_help("a Float must be a finite 64-bit number"),
                    );
                    self.placeholder()
                }
            },
            ExprKind::String(parts) => self.lower_string(parts),
            ExprKind::Name(ident) => self.lower_name(ident),
            ExprKind::Qualified { module, name } => self.lower_qualified(module, name),
            ExprKind::Constructor { module, name, args } => {
                self.lower_constructor(module.as_ref(), name, args, expr.span)
            }
            ExprKind::List { items, rest } => {
                let items = self.lower_exprs(items);
                let rest_span = rest.as_ref().map_or(expr.span, |r| r.span);
                let rest = rest.as_ref().map(|r| self.lower_expr(r));
                Expr::List(Box::new(List {
                    items,
                    rest,
                    rest_span,
                }))
            }
            ExprKind::Lambda { params, body } => self.lower_lambda(params, body, expr.span),
            ExprKind::Match { subjects, arms } => self.lower_match(subjects, arms, expr.span),
            ExprKind::Call { callee, args } => self.lower_call(callee, args, expr.span),
            ExprKind::Field { target, field } => Expr::Field(Box::new(Field {
                target: self.lower_expr(target),
                name: field.name.clone(),
                span: field.span,
            })),
            ExprKind::Try(operand) => {
                if self.in_constant && self.scopes.len() == 1 {
                    self.error(
                        Diagnostic::new("`?` can only be used inside a function", expr.span)
                            .with_help("a constant has no function to return from"),
                    );
                }
                Expr::Try(Box::new(Unary {
                    operand: self.lower_expr(operand),
                    span: expr.span,
                }))
            }
            ExprKind::Unary { op, operand } => {
                let unary = Box::new(Unary {
                    operand: self.lower_expr(operand),
                    span: expr.span,
                });
                match op {
                    ast::UnaryOp::Not => Expr::Not(unary),
                    ast::UnaryOp::Negate => Expr::Negate(unary),
                }
            }
            ExprKind::Binary { op, left, right } => {
                let binary = |op, lowerer: &mut Self| {
                    Box::new(Binary {
                        op,
                        left: lowerer.lower_expr(left),
                        right: lowerer.lower_expr(right),
                        left_span: left.span,
                        right_span: right.span,
                        span: expr.span,
                    })
                };
                match op {
                    ast::BinaryOp::And => Expr::And(binary(BinaryOp::Equal, self)),
                    ast::BinaryOp::Or => Expr::Or(binary(BinaryOp::Equal, self)),
                    ast::BinaryOp::Add => Expr::Binary(binary(BinaryOp::Add, self)),
                    ast::BinaryOp::Subtract => Expr::Binary(binary(BinaryOp::Subtract, self)),
                    ast::BinaryOp::Multiply => Expr::Binary(binary(BinaryOp::Multiply, self)),
                    ast::BinaryOp::Divide => Expr::Binary(binary(BinaryOp::Divide, self)),
                    ast::BinaryOp::Remainder => Expr::Binary(binary(BinaryOp::Remainder, self)),
                    ast::BinaryOp::Equal => Expr::Binary(binary(BinaryOp::Equal, self)),
                    ast::BinaryOp::NotEqual => Expr::Binary(binary(BinaryOp::NotEqual, self)),
                    ast::BinaryOp::Less => Expr::Binary(binary(BinaryOp::Less, self)),
                    ast::BinaryOp::LessEqual => Expr::Binary(binary(BinaryOp::LessEqual, self)),
                    ast::BinaryOp::Greater => Expr::Binary(binary(BinaryOp::Greater, self)),
                    ast::BinaryOp::GreaterEqual => {
                        Expr::Binary(binary(BinaryOp::GreaterEqual, self))
                    }
                }
            }
            ExprKind::Group(inner) => self.lower_expr(inner),
            ExprKind::Error => self.placeholder(),
        }
    }

    // ----- Calls and methods (decision 0015) -------------------------------------------------

    fn lower_call(&mut self, callee: &ast::Expr, args: &[ast::Expr], span: Span) -> Expr {
        if let ExprKind::Field { target, field } = &callee.kind {
            let mut lowered = Vec::with_capacity(args.len() + 1);
            lowered.push(self.lower_expr(target));
            for arg in args {
                lowered.push(self.lower_expr(arg));
            }
            return Expr::Call(Box::new(Call {
                callee: Callee::Method(field.name.clone()),
                args: lowered,
                span,
            }));
        }
        if let ExprKind::Group(inner) = &callee.kind
            && let ExprKind::Field { target, field } = &inner.kind
        {
            let receiver = self.receiver_text(target);
            let rest = self.args_text(args);
            self.error(
                Diagnostic::new(
                    "a function stored in a field is called like a method",
                    callee.span,
                )
                .with_label("parentheses not needed")
                .with_help(format!("write `{receiver}.{}({rest})`", field.name)),
            );
        }
        let callee_expr = self.lower_expr(callee);
        let callee = match callee_expr {
            Expr::Function(id) => {
                let def = &self.builder.functions[id as usize];
                if def.method {
                    let name = def.name.clone();
                    self.method_called_as_function(callee, &name, args);
                }
                Callee::Function(id)
            }
            Expr::Native(id) => {
                let native = stdlib::native_function(id);
                if native.method {
                    self.method_called_as_function(callee, native.name, args);
                }
                if is_resource_load(id) {
                    return self.lower_resource_load(args, span);
                }
                if is_regex_pattern(id) {
                    return self.lower_regex_pattern(args);
                }
                Callee::Native(id)
            }
            other => Callee::Value(other),
        };
        let args = self.lower_exprs(args);
        Expr::Call(Box::new(Call { callee, args, span }))
    }

    /// `resource::load("config.yaml")`: the compiler reads and checks the file, and the call
    /// becomes the `Resource` value it holds, so loading cannot fail at run time.
    fn lower_resource_load(&mut self, args: &[ast::Expr], span: Span) -> Expr {
        let [arg] = args else {
            // The type checker reports the wrong number of arguments.
            self.lower_exprs(args);
            return self.placeholder();
        };
        let ExprKind::String(parts) = &arg.kind else {
            self.lower_expr(arg);
            self.error(not_a_literal(arg.span));
            return self.placeholder();
        };
        let mut path = String::new();
        for part in parts {
            match part {
                ast::StringPart::Text(text) => path.push_str(text),
                ast::StringPart::Interpolation(value) => {
                    self.lower_expr(value);
                    self.error(not_a_literal(arg.span));
                    return self.placeholder();
                }
            }
        }
        if let Some(problem) = resource_path_problem(&path) {
            self.error(
                Diagnostic::new(format!("`{path}` is not a resource path"), arg.span)
                    .with_label("invalid path")
                    .with_help(problem),
            );
            return self.placeholder();
        }
        let Some(doc) = self.load_resource(&path, arg.span) else {
            return self.placeholder();
        };
        self.resource_expr(&doc, span)
    }

    /// `regex::pattern("^\\d+$")`: the compiler checks the pattern, and the call becomes the
    /// `Regex` value that holds its text, so building a pattern cannot fail at run time
    /// (decision 0036).
    fn lower_regex_pattern(&mut self, args: &[ast::Expr]) -> Expr {
        let [arg] = args else {
            // The type checker reports the wrong number of arguments.
            self.lower_exprs(args);
            return self.placeholder();
        };
        let ExprKind::String(parts) = &arg.kind else {
            self.lower_expr(arg);
            self.error(not_a_literal_pattern(arg.span));
            return self.placeholder();
        };
        let mut text = String::new();
        for part in parts {
            match part {
                ast::StringPart::Text(part) => text.push_str(part),
                ast::StringPart::Interpolation(value) => {
                    self.lower_expr(value);
                    self.error(not_a_literal_pattern(arg.span));
                    return self.placeholder();
                }
            }
        }
        if let Err(problem) = pattern::check(&text) {
            let at = self.pattern_span(arg.span, problem.start, problem.end);
            self.error(
                Diagnostic::new(problem.message, at)
                    .with_label(problem.label)
                    .with_help(problem.help),
            );
            return self.placeholder();
        }
        let ctor = self.natives["regex"].constructors["Regex"];
        let source = Expr::Literal(self.builder.literal(Literal::String(text)));
        Expr::Construct(Box::new(Construct {
            ctor,
            fields: vec![source],
        }))
    }

    /// The part of the source, inside the string literal at `literal`, that the characters
    /// `start..end` of its decoded text came from. The escapes are the only difference between
    /// the two (`\\` is one character of the text), and a literal with no interpolation has
    /// nothing else.
    fn pattern_span(&self, literal: Span, start: usize, end: usize) -> Span {
        let source = self.current().source.text();
        let inner = literal.start as usize + 1..(literal.end as usize).saturating_sub(1);
        let Some(written) = source.get(inner.clone()) else {
            return literal;
        };
        let mut places: Vec<(usize, usize)> = Vec::new();
        let mut chars = written.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            let mut stop = at + c.len_utf8();
            if c == '\\'
                && let Some((next, escaped)) = chars.next()
            {
                stop = next + escaped.len_utf8();
            }
            places.push((inner.start + at, inner.start + stop));
        }
        match (places.get(start), places.get(end.wrapping_sub(1))) {
            (Some(first), Some(last)) if start < end => Span::new(first.0, last.1),
            _ => literal,
        }
    }

    /// The parsed document of `resources/<path>`, or `None` after reporting why not.
    fn load_resource(&mut self, path: &str, at: Span) -> Option<Rc<Doc>> {
        if !self.resources.docs.contains_key(path) {
            let loaded = self.read_resource(path);
            self.resources.docs.insert(path.to_string(), loaded);
        }
        match self.resources.docs[path].clone() {
            Ok(doc) => Some(doc),
            Err((message, label, help)) => {
                self.error(
                    Diagnostic::new(message, at)
                        .with_label(label)
                        .with_help(help),
                );
                None
            }
        }
    }

    fn read_resource(&mut self, path: &str) -> Result<Rc<Doc>, (String, String, String)> {
        let file = format!("resources/{path}");
        let Some(text) = self.sources.read(&file) else {
            return Err((
                format!("resource `{path}` not found"),
                format!("no file `{file}`"),
                "resources are files of the `resources` folder at the project root, the folder that holds the entry file".into(),
            ));
        };
        match yaml::parse(&text) {
            Ok(doc) => Ok(Rc::new(doc)),
            Err(diagnostic) => {
                let message = format!("`{file}` is not valid YAML: {}", diagnostic.message);
                self.resources.errors.insert(
                    file.clone(),
                    FileErrors {
                        source: inflexible_syntax::SourceFile::new(&file, text),
                        diagnostics: vec![diagnostic],
                    },
                );
                Err((
                    message,
                    "the error is in the file".into(),
                    "fix the YAML file; resources use a strict subset of YAML (SPEC 13.2)".into(),
                ))
            }
        }
    }

    /// The expression that builds the `Resource` value of a document.
    fn resource_expr(&mut self, doc: &Doc, span: Span) -> Expr {
        let ctor = |lowerer: &Self, name: &str| -> CtorId {
            lowerer.natives["resource"].constructors[name]
        };
        let construct =
            |ctor: CtorId, fields: Vec<Expr>| Expr::Construct(Box::new(Construct { ctor, fields }));
        match doc {
            Doc::Null => construct(ctor(self, "Null"), Vec::new()),
            Doc::Bool(value) => {
                let value = construct(
                    self.prelude[if *value { "True" } else { "False" }],
                    Vec::new(),
                );
                construct(ctor(self, "Bool"), vec![value])
            }
            Doc::Int(value) => {
                let literal = Expr::Literal(self.builder.literal(Literal::Int(value.clone())));
                construct(ctor(self, "Int"), vec![literal])
            }
            Doc::Float(value) => {
                let literal = Expr::Literal(self.builder.literal(Literal::Float(*value)));
                construct(ctor(self, "Float"), vec![literal])
            }
            Doc::String(value) => {
                let literal = Expr::Literal(self.builder.literal(Literal::String(value.clone())));
                construct(ctor(self, "String"), vec![literal])
            }
            Doc::List(items) => {
                let items = items
                    .iter()
                    .map(|item| self.resource_expr(item, span))
                    .collect();
                let list = self.list_expr(items, span);
                construct(ctor(self, "List"), vec![list])
            }
            Doc::Object(fields) => {
                let entry = self.natives["entry"].constructors["Entry"];
                let mut entries = Vec::new();
                for (key, value) in fields {
                    let key = Expr::Literal(self.builder.literal(Literal::String(key.clone())));
                    let value = self.resource_expr(value, span);
                    entries.push(construct(entry, vec![key, value]));
                }
                let list = self.list_expr(entries, span);
                construct(ctor(self, "Object"), vec![list])
            }
        }
    }

    fn list_expr(&self, items: Vec<Expr>, span: Span) -> Expr {
        Expr::List(Box::new(List {
            items,
            rest: None,
            rest_span: span,
        }))
    }

    /// `user::contact(u)` or `contact(u)` where `contact` takes the module's type first: the
    /// only way to call it is `u.contact()`.
    fn method_called_as_function(&mut self, callee: &ast::Expr, name: &str, args: &[ast::Expr]) {
        let written = self.text(callee.span).to_string();
        let help = match args.split_first() {
            Some((receiver, rest)) => format!(
                "write `{}.{name}({})`",
                self.receiver_text(receiver),
                self.args_text(rest)
            ),
            None => format!("write `value.{name}(...)`"),
        };
        self.error(
            Diagnostic::new(
                format!("`{written}` is a method: call it on its first argument"),
                callee.span,
            )
            .with_label("called as a function")
            .with_help(help),
        );
    }

    fn text(&self, span: Span) -> &str {
        self.current()
            .source
            .text()
            .get(span.start as usize..span.end as usize)
            .unwrap_or("")
    }

    /// How a receiver is written in a help message: parenthesized when needed, `value` when too
    /// long to quote.
    fn receiver_text(&self, receiver: &ast::Expr) -> String {
        let text = self.text(receiver.span);
        if text.len() > 40 || text.contains('\n') {
            return "value".to_string();
        }
        match receiver.kind {
            ExprKind::Binary { .. }
            | ExprKind::Unary { .. }
            | ExprKind::Lambda { .. }
            | ExprKind::Match { .. } => format!("({text})"),
            _ => text.to_string(),
        }
    }

    /// The arguments of a call as written, or `...` when too long to quote.
    fn args_text(&self, args: &[ast::Expr]) -> String {
        let texts: Vec<&str> = args.iter().map(|arg| self.text(arg.span)).collect();
        let joined = texts.join(", ");
        if joined.len() > 60 || joined.contains('\n') {
            "...".to_string()
        } else {
            joined
        }
    }

    fn lower_string(&mut self, parts: &[ast::StringPart]) -> Expr {
        match parts {
            [] => Expr::Literal(self.builder.literal(Literal::String(String::new()))),
            [ast::StringPart::Text(text)] => {
                Expr::Literal(self.builder.literal(Literal::String(text.clone())))
            }
            _ => {
                let parts = parts
                    .iter()
                    .map(|part| match part {
                        ast::StringPart::Text(text) => Part::Text(text.clone()),
                        ast::StringPart::Interpolation(expr) => {
                            Part::Expr(self.lower_expr(expr), expr.span)
                        }
                    })
                    .collect();
                Expr::Interpolation(Box::new(Interpolation { parts }))
            }
        }
    }

    fn lower_name(&mut self, ident: &Ident) -> Expr {
        let depth = self.scopes.len() - 1;
        if let Some((slot, binding)) = self.lookup_local(&ident.name, depth) {
            self.used.insert(binding);
            self.names.insert(ident.span, NameRef::Local(binding));
            return Expr::Local(slot);
        }
        if let Some(&(id, _)) = self.own_symbols().functions.get(&ident.name) {
            self.names.insert(ident.span, NameRef::Function(id));
            return Expr::Function(id);
        }
        if let Some(&(id, _)) = self.own_symbols().constants.get(&ident.name) {
            if self.in_constant {
                self.constant_refs.push((id, ident.span));
            }
            self.names.insert(ident.span, NameRef::Constant(id));
            return Expr::Constant(id, ident.span);
        }
        if self.own_symbols().incomplete {
            return self.placeholder();
        }
        self.unresolved = true;
        let mut diagnostic = Diagnostic::new(format!("unknown name `{}`", ident.name), ident.span)
            .with_label("not defined");
        if let Some(module) = self.imported_module_with(&ident.name) {
            diagnostic = diagnostic.with_help(format!(
                "names of other modules take the module prefix: `{module}::{}`",
                ident.name
            ));
        }
        self.error(diagnostic);
        self.placeholder()
    }

    /// An imported module that has a public function or constant called `name`, or else a
    /// stdlib module with a function (not a method) or constant of that name.
    fn imported_module_with(&self, name: &str) -> Option<String> {
        let imported = self.current().imports.iter().find_map(|import| {
            let found = match import.target {
                ImportTarget::Project(index) => {
                    let symbols = &self.symbols[index];
                    symbols
                        .functions
                        .get(name)
                        .is_some_and(|(_, public)| *public)
                        || symbols
                            .constants
                            .get(name)
                            .is_some_and(|(_, public)| *public)
                }
                ImportTarget::Invalid => false,
            };
            found.then(|| import.name.clone())
        });
        let is_test = self.current().is_test();
        imported.or_else(|| {
            stdlib::MODULES
                .iter()
                .filter(|native| is_test || !native.tests_only)
                .find(|native| {
                    native.function(name).is_some_and(|(_, f)| !f.method)
                        || native.constant(name).is_some()
                })
                .map(|native| native.name.to_string())
        })
    }

    /// Resolves a `module::` prefix. `None` means an error was reported, or the import itself
    /// is invalid.
    fn module_ref(&mut self, module: &Ident, member: &str) -> Option<ModuleRef> {
        // Stdlib modules need no import (decision 0028); a project module cannot take their
        // names, so the prefix alone says which module it is.
        if let Some((_, native)) = stdlib::module(&module.name) {
            if native.tests_only && !self.current().is_test() {
                self.error(
                    Diagnostic::new(
                        format!("the `{}` module can only be used by tests", module.name),
                        module.span,
                    )
                    .with_label("not inside `tests/`")
                    .with_help("move the tests to a file inside the `tests/` folder"),
                );
                return None;
            }
            return Some(ModuleRef::Native(native));
        }
        if let Some(import) = self
            .current()
            .imports
            .iter()
            .find(|i| i.name == module.name)
        {
            return match import.target {
                ImportTarget::Project(index) => Some(ModuleRef::Project(index)),
                ImportTarget::Invalid => None,
            };
        }
        if module.name == self.current().name() {
            self.error(
                Diagnostic::new(
                    format!(
                        "inside module `{}`, its own names are written without a prefix",
                        module.name
                    ),
                    module.span,
                )
                .with_label("own module")
                .with_help(format!("write `{member}`")),
            );
        } else {
            self.error(
                Diagnostic::new(
                    format!("module `{}` is not imported", module.name),
                    module.span,
                )
                .with_label("unknown module")
                .with_help(format!(
                    "add `import {}` at the top of the file",
                    module.name
                )),
            );
        }
        None
    }

    fn lower_qualified(&mut self, module: &Ident, name: &Ident) -> Expr {
        match self.module_ref(module, &name.name) {
            Some(ModuleRef::Native(native)) => {
                let id = |index: usize| NativeId {
                    module: native_module_id(native.name),
                    index: index as u16,
                };
                if let Some((index, _)) = native.function(&name.name) {
                    self.names.insert(name.span, NameRef::Native(id(index)));
                    Expr::Native(id(index))
                } else if let Some(index) = native.constant(&name.name) {
                    self.names
                        .insert(name.span, NameRef::NativeConstant(id(index)));
                    Expr::NativeConstant(id(index))
                } else {
                    self.error(
                        Diagnostic::new(
                            format!(
                                "module `{}` has no function or constant `{}`",
                                module.name, name.name
                            ),
                            name.span,
                        )
                        .with_label("not found"),
                    );
                    self.placeholder()
                }
            }
            Some(ModuleRef::Project(index)) => {
                let symbols = &self.symbols[index];
                let found = symbols
                    .functions
                    .get(&name.name)
                    .map(|&(id, public)| (Expr::Function(id), public, "function"))
                    .or_else(|| {
                        symbols.constants.get(&name.name).map(|&(id, public)| {
                            (Expr::Constant(id, name.span), public, "constant")
                        })
                    });
                match found {
                    Some((expr, true, _)) => {
                        let name_ref = match expr {
                            Expr::Function(id) => NameRef::Function(id),
                            Expr::Constant(id, _) => NameRef::Constant(id),
                            _ => unreachable!("only functions and constants are found"),
                        };
                        self.names.insert(name.span, name_ref);
                        expr
                    }
                    Some((_, false, kind)) => {
                        let file = self.modules[index].source.name().to_string();
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "{kind} `{}` is private to module `{}`",
                                    name.name, module.name
                                ),
                                name.span,
                            )
                            .with_label("not `pub`")
                            .with_help(format!("mark it `pub` in `{file}` to use it here")),
                        );
                        self.placeholder()
                    }
                    None if symbols.incomplete => self.placeholder(),
                    None => {
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "module `{}` has no function or constant `{}`",
                                    module.name, name.name
                                ),
                                name.span,
                            )
                            .with_label("not found"),
                        );
                        self.placeholder()
                    }
                }
            }
            None => self.placeholder(),
        }
    }

    /// Resolves a constructor name, reporting unknown names and invalid prefixes, and records
    /// it for the type checker.
    fn resolve_constructor(
        &mut self,
        module: Option<&Ident>,
        name: &Ident,
    ) -> Option<(CtorId, Owner)> {
        let resolved = self.find_constructor(module, name);
        if let Some((id, _)) = resolved {
            self.names.insert(name.span, NameRef::Constructor(id));
        }
        resolved
    }

    /// A constructor in an expression (building a value). Constructors in patterns are found
    /// from the type they match instead (decision 0028).
    fn find_constructor(
        &mut self,
        module: Option<&Ident>,
        name: &Ident,
    ) -> Option<(CtorId, Owner)> {
        let Some(module) = module else {
            if let Some(&id) = self.prelude.get(&name.name) {
                return Some((id, Owner::Prelude));
            }
            if let Some(ty) = &self.own_symbols().ty
                && let Some(&id) = ty.constructors.get(&name.name)
            {
                return Some((id, Owner::Project(self.module)));
            }
            if self.own_symbols().incomplete {
                return None;
            }
            let mut diagnostic =
                Diagnostic::new(format!("unknown constructor `{}`", name.name), name.span)
                    .with_label("not defined");
            if stdlib::CAPABILITIES.contains(&name.name.as_str()) {
                diagnostic = diagnostic.with_help(format!(
                    "`{}` is a capability, and no program can build one: `main` and tests ask for it as a parameter, and the host gives it (SPEC 4.10)",
                    name.name
                ));
            } else if let Some((owner, public)) = self.module_with_constructor(&name.name) {
                diagnostic = diagnostic.with_help(if public {
                    format!(
                        "`{}` belongs to module `{owner}`: write `{owner}::{}`",
                        name.name, name.name
                    )
                } else {
                    format!(
                        "`{}` belongs to module `{owner}`: values of its type are created by functions of `{owner}`",
                        name.name
                    )
                });
            }
            self.error(diagnostic);
            return None;
        };

        if self.prelude.contains_key(&name.name) {
            self.error(
                Diagnostic::new(
                    format!(
                        "prelude constructors never take a prefix: write `{}`",
                        name.name
                    ),
                    module.span.to(name.span),
                )
                .with_help(format!("remove `{}::`", module.name)),
            );
            return None;
        }
        match self.module_ref(module, &name.name)? {
            ModuleRef::Native(native) => {
                let found = self
                    .natives
                    .get(native.name)
                    .and_then(|ty| ty.constructors.get(&name.name).copied());
                match found {
                    Some(id) => Some((id, Owner::Native(native.name))),
                    None => {
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "module `{}` has no constructor `{}`",
                                    module.name, name.name
                                ),
                                name.span,
                            )
                            .with_label("not found"),
                        );
                        None
                    }
                }
            }
            ModuleRef::Project(index) => {
                let symbols = &self.symbols[index];
                match symbols
                    .ty
                    .as_ref()
                    .map(|ty| (ty, ty.constructors.get(&name.name)))
                {
                    Some((ty, Some(&id))) => {
                        if !ty.public {
                            let message = format!(
                                "type `{}` is private to module `{}`",
                                ty.name, module.name
                            );
                            let file = self.modules[index].source.name().to_string();
                            self.error(
                                Diagnostic::new(message, module.span.to(name.span))
                                    .with_label("not `pub`")
                                    .with_help(format!(
                                        "mark the type `pub` in `{file}` to use it here"
                                    )),
                            );
                            return None;
                        }
                        Some((id, Owner::Project(index)))
                    }
                    _ if symbols.incomplete => None,
                    _ => {
                        self.error(
                            Diagnostic::new(
                                format!(
                                    "module `{}` has no constructor `{}`",
                                    module.name, name.name
                                ),
                                name.span,
                            )
                            .with_label("not found"),
                        );
                        None
                    }
                }
            }
        }
    }

    /// An imported module, or else a stdlib module, whose type has a constructor called `name`,
    /// and whether that constructor is `pub`.
    fn module_with_constructor(&self, name: &str) -> Option<(String, bool)> {
        let imported = self
            .current()
            .imports
            .iter()
            .find_map(|import| match import.target {
                ImportTarget::Project(index) => self.symbols[index]
                    .ty
                    .as_ref()
                    .filter(|ty| ty.constructors.contains_key(name))
                    .map(|ty| (import.name.clone(), ty.public_constructors.contains(name))),
                ImportTarget::Invalid => None,
            });
        imported.or_else(|| {
            stdlib::MODULES.iter().find_map(|native| {
                self.natives
                    .get(native.name)
                    .filter(|ty| ty.constructors.contains_key(name))
                    .map(|ty| {
                        (
                            native.name.to_string(),
                            ty.public_constructors.contains(name),
                        )
                    })
            })
        })
    }

    fn lower_constructor(
        &mut self,
        module: Option<&Ident>,
        name: &Ident,
        args: &ast::ConstructorArgs,
        span: Span,
    ) -> Expr {
        let resolved = self.resolve_constructor(module, name);
        // Lower the arguments even when the constructor is wrong, to report their errors too.
        let lowered = match args {
            ast::ConstructorArgs::None => LoweredArgs::None,
            ast::ConstructorArgs::Positional(value) => {
                LoweredArgs::Positional(self.lower_expr(value))
            }
            ast::ConstructorArgs::Fields { base, fields } => LoweredArgs::Fields {
                base: base.as_ref().map(|b| self.lower_expr(b)),
                fields: fields
                    .iter()
                    .map(|field| (&field.name, self.lower_expr(&field.value)))
                    .collect(),
            },
        };
        let Some((id, owner)) = resolved else {
            return self.placeholder();
        };

        // Outside its module, only a `pub` constructor builds or copies a value (decision 0029).
        let outside = match owner {
            Owner::Native(native) => self
                .natives
                .get(native)
                .map(|ty| (ty.public_constructors.contains(&name.name), None)),
            Owner::Project(index) if index != self.module => {
                self.symbols[index].ty.as_ref().map(|ty| {
                    let file = self.modules[index].source.name().to_string();
                    (ty.public_constructors.contains(&name.name), Some(file))
                })
            }
            _ => None,
        };
        if let Some((false, file)) = outside {
            let ty = &self.builder.constructors[id as usize].type_name;
            let owner_name = module.map_or(String::new(), |m| m.name.clone());
            let copy = matches!(lowered, LoweredArgs::Fields { base: Some(_), .. });
            let help = match file {
                Some(file) => format!(
                    "call a function of `{owner_name}` that creates the value, or mark the constructor `pub` in `{file}` (`pub {}`) to use it here (SPEC 4.6)",
                    name.name
                ),
                None => format!(
                    "call a function of `{owner_name}` that creates the value: `{ty}` checks its values (SPEC 4.6)"
                ),
            };
            self.error(
                Diagnostic::new(
                    format!(
                        "values of type `{ty}` can only be {} inside module `{owner_name}`",
                        if copy { "copied" } else { "constructed" }
                    ),
                    span,
                )
                .with_label("the constructor is not `pub`")
                .with_help(help),
            );
            return self.placeholder();
        }

        let fields = self.builder.constructors[id as usize].fields.clone();
        let positional = owner == Owner::Prelude;
        let ctor_name = &name.name;
        match lowered {
            LoweredArgs::None if fields.is_empty() => Expr::Construct(Box::new(Construct {
                ctor: id,
                fields: Vec::new(),
            })),
            LoweredArgs::None => {
                let help = if positional {
                    format!("write `{ctor_name}(...)`")
                } else {
                    format!("write `{ctor_name}({})`", field_list(&fields, ": ..."))
                };
                self.error(
                    Diagnostic::new(format!("`{ctor_name}` needs a value for each field"), span)
                        .with_help(help),
                );
                self.placeholder()
            }
            LoweredArgs::Positional(_) if fields.is_empty() => {
                self.error(
                    Diagnostic::new(format!("`{ctor_name}` takes no values"), span)
                        .with_help(format!("write `{ctor_name}`")),
                );
                self.placeholder()
            }
            LoweredArgs::Positional(value) if positional => Expr::Construct(Box::new(Construct {
                ctor: id,
                fields: vec![value],
            })),
            LoweredArgs::Positional(_) => {
                self.error(
                    Diagnostic::new(format!("the fields of `{ctor_name}` must be named"), span)
                        .with_help(format!(
                            "write `{ctor_name}({})`",
                            field_list(&fields, ": ...")
                        )),
                );
                self.placeholder()
            }
            LoweredArgs::Fields { .. } if positional => {
                self.error(
                    Diagnostic::new("prelude constructors take their value without a name", span)
                        .with_help(format!("write `{ctor_name}(...)`")),
                );
                self.placeholder()
            }
            LoweredArgs::Fields { .. } if fields.is_empty() => {
                self.error(
                    Diagnostic::new(format!("`{ctor_name}` has no fields"), span)
                        .with_help(format!("write `{ctor_name}`")),
                );
                self.placeholder()
            }
            LoweredArgs::Fields {
                base,
                fields: given,
            } => {
                let mut values: Vec<Option<Expr>> = fields.iter().map(|_| None).collect();
                let mut ok = true;
                let mut order = Vec::new();
                for (ident, value) in given {
                    match fields.iter().position(|f| *f == ident.name) {
                        Some(index) if values[index].is_some() => {
                            ok = false;
                            self.error(
                                Diagnostic::new(
                                    format!("field `{}` is given twice", ident.name),
                                    ident.span,
                                )
                                .with_help("remove one of them"),
                            );
                        }
                        Some(index) => {
                            values[index] = Some(value);
                            order.push(index);
                        }
                        None => {
                            ok = false;
                            self.error(unknown_field(ctor_name, &ident.name, ident.span, &fields));
                        }
                    }
                }
                // Checked only once every field is known and given once, so the order is the one
                // problem left.
                let (base_span, written) = match args {
                    ast::ConstructorArgs::Fields { base, fields } => (
                        base.as_ref().map(|base| base.span),
                        fields.iter().map(|f| f.span).collect(),
                    ),
                    _ => (None, Vec::new()),
                };
                match base {
                    Some(base) => {
                        if !ok {
                            return self.placeholder();
                        }
                        self.check_field_order(
                            &constructor_head(module, name),
                            &fields,
                            base_span,
                            &written,
                            &order,
                            false,
                        );
                        let updates = values
                            .into_iter()
                            .enumerate()
                            .filter_map(|(index, value)| value.map(|v| (index as u32, v)))
                            .collect();
                        Expr::Update(Box::new(Update {
                            ctor: id,
                            base,
                            updates,
                            span,
                        }))
                    }
                    None => {
                        let missing: Vec<&str> = fields
                            .iter()
                            .zip(&values)
                            .filter(|(_, value)| value.is_none())
                            .map(|(field, _)| field.as_str())
                            .collect();
                        if !missing.is_empty() {
                            let list: Vec<String> =
                                missing.iter().map(|f| format!("`{f}`")).collect();
                            self.error(
                                Diagnostic::new(
                                    format!(
                                        "missing {} {} in `{ctor_name}`",
                                        if missing.len() == 1 { "field" } else { "fields" },
                                        list.join(", ")
                                    ),
                                    span,
                                )
                                .with_help("every field is given a value; to copy a value with changes, write `..value` first"),
                            );
                            return self.placeholder();
                        }
                        if !ok {
                            return self.placeholder();
                        }
                        self.check_field_order(
                            &constructor_head(module, name),
                            &fields,
                            None,
                            &written,
                            &order,
                            false,
                        );
                        let fields = values
                            .into_iter()
                            .map(|v| v.unwrap_or(Expr::Local(0)))
                            .collect();
                        Expr::Construct(Box::new(Construct { ctor: id, fields }))
                    }
                }
            }
        }
    }

    fn lower_lambda(&mut self, params: &[ast::LambdaParam], body: &ast::Block, span: Span) -> Expr {
        self.scopes.push(FnScope::default());
        let mut names: HashMap<&str, Span> = HashMap::new();
        for param in params {
            match param {
                ast::LambdaParam::Name(ident) => {
                    if let Some(first) = names.get(ident.name.as_str()) {
                        self.error(
                            Diagnostic::new(
                                format!("parameter `{}` is declared twice", ident.name),
                                ident.span,
                            )
                            .with_secondary(*first, "first declared here")
                            .with_help("give each parameter its own name"),
                        );
                        self.excused.insert(*first);
                        self.bind_unchecked(ident, BindingKind::LambdaParam);
                    } else {
                        self.bind(ident, BindingKind::LambdaParam);
                    }
                    names.insert(&ident.name, ident.span);
                }
                ast::LambdaParam::Ignored(_) => {
                    self.scope().new_slot();
                }
            }
        }
        let body = self.lower_block(body);
        let scope = self.scopes.pop().unwrap_or_default();
        self.builder.functions.push(FunctionDef {
            name: format!("{}::<lambda>", self.function_name),
            module: self.module as ir::ModuleId,
            arity: params.len() as u32,
            method: false,
            frame_size: scope.next_slot,
            capture_slots: scope.captures.iter().map(|c| c.slot).collect(),
            body,
            span,
        });
        Expr::Lambda(Box::new(Lambda {
            function: (self.builder.functions.len() - 1) as FunctionId,
            captures: scope.captures.iter().map(|c| c.source).collect(),
        }))
    }

    fn lower_match(&mut self, subjects: &[ast::Expr], arms: &[ast::Arm], span: Span) -> Expr {
        let subjects = self.lower_exprs(subjects);
        let mut lowered = Vec::new();
        for arm in arms {
            if arm.patterns.len() != subjects.len() {
                let first = arm.patterns.first().map_or(arm.span, |p| p.span);
                let last = arm.patterns.last().map_or(arm.span, |p| p.span);
                self.error(
                    Diagnostic::new(
                        format!(
                            "this `match` has {} but the arm has {}",
                            plural(subjects.len(), "subject"),
                            plural(arm.patterns.len(), "pattern")
                        ),
                        first.to(last),
                    )
                    .with_help("write one pattern per subject, separated by commas"),
                );
            }
            let mark = self.mark();
            let mut bound: HashMap<String, Span> = HashMap::new();
            let patterns = arm
                .patterns
                .iter()
                .map(|p| self.lower_pattern(p, &mut bound))
                .collect();
            let body = match &arm.body {
                ast::ArmBody::Expr(expr) => self.lower_expr(expr),
                ast::ArmBody::Block(block) => self.lower_block(block),
            };
            self.reset(mark);
            lowered.push(Arm { patterns, body });
        }
        Expr::Match(Box::new(Match {
            subjects,
            arms: lowered,
            span,
        }))
    }

    // ----- Patterns -------------------------------------------------------------------------

    fn bind_pattern_name(
        &mut self,
        ident: &Ident,
        kind: BindingKind,
        bound: &mut HashMap<String, Span>,
    ) -> Slot {
        let slot = if let Some(&first) = bound.get(&ident.name) {
            self.error(
                Diagnostic::new(
                    format!("`{}` is bound twice in this arm", ident.name),
                    ident.span,
                )
                .with_secondary(first, "first bound here")
                .with_help("give each binding its own name"),
            );
            self.excused.insert(first);
            self.bind_unchecked(ident, kind)
        } else {
            self.bind(ident, kind)
        };
        bound.insert(ident.name.clone(), ident.span);
        slot
    }

    fn lower_pattern(
        &mut self,
        pattern: &ast::Pattern,
        bound: &mut HashMap<String, Span>,
    ) -> Pattern {
        match &pattern.kind {
            PatternKind::Wildcard | PatternKind::Error => Pattern::Wildcard,
            PatternKind::Bind(ident) => {
                Pattern::Bind(self.bind_pattern_name(ident, BindingKind::Pattern, bound))
            }
            PatternKind::Int(digits) => match BigInt::from_str(digits) {
                Ok(n) => Pattern::Literal(self.builder.literal(Literal::Int(n))),
                Err(_) => {
                    self.error(Diagnostic::new("invalid integer literal", pattern.span));
                    Pattern::Wildcard
                }
            },
            PatternKind::String(text) => {
                Pattern::Literal(self.builder.literal(Literal::String(text.clone())))
            }
            PatternKind::List { items, rest } => {
                let items = items.iter().map(|p| self.lower_pattern(p, bound)).collect();
                let rest = rest.as_ref().map(|rest| match &rest.kind {
                    PatternKind::Bind(ident) => {
                        Rest::Bind(self.bind_pattern_name(ident, BindingKind::Rest, bound))
                    }
                    _ => Rest::Ignore,
                });
                Pattern::List { items, rest }
            }
            PatternKind::Constructor { module, name, args } => {
                self.lower_constructor_pattern(pattern, module.as_ref(), name, args, bound)
            }
        }
    }

    /// A constructor in a pattern. A prelude constructor is resolved here, by its name; any
    /// other is found from the type of the value it matches, which only the type checker knows
    /// (decision 0028): the pattern is left pending and finished after type checking
    /// ([`finish_patterns`]).
    fn lower_constructor_pattern(
        &mut self,
        pattern: &ast::Pattern,
        module: Option<&Ident>,
        name: &Ident,
        args: &ast::PatternArgs,
        bound: &mut HashMap<String, Span>,
    ) -> Pattern {
        if let Some(module) = module {
            let written = self.unprefixed(pattern);
            self.error(
                Diagnostic::new(
                    "a constructor in a pattern takes no module prefix",
                    module.span.to(name.span),
                )
                .with_label(format!("remove `{}::`", module.name))
                .with_help(format!(
                    "write `{written}`: the constructor is found from the type of the value it matches (SPEC 5.4)"
                )),
            );
        }
        let written: Vec<Span> = match args {
            ast::PatternArgs::Fields(fields) => fields.iter().map(|f| f.span).collect(),
            _ => Vec::new(),
        };
        let lowered = match args {
            ast::PatternArgs::None => PatternArgs::None,
            ast::PatternArgs::Positional(p) => {
                PatternArgs::Positional(self.lower_pattern(p, bound))
            }
            ast::PatternArgs::Fields(fields) => PatternArgs::Fields(
                fields
                    .iter()
                    .map(|f| (f.name.clone(), self.lower_pattern(&f.pattern, bound)))
                    .collect(),
            ),
        };
        if let Some(&id) = self.prelude.get(&name.name) {
            self.names.insert(name.span, NameRef::Constructor(id));
            return finish_constructor_pattern(
                &self.builder.constructors,
                id,
                true,
                name,
                lowered,
                PatternSite {
                    span: pattern.span,
                    written: &written,
                    text: self.modules[self.module].source.text(),
                },
                &mut self.diagnostics,
            );
        }
        self.names.insert(name.span, NameRef::PatternConstructor);
        self.pending.push(Some(PendingPattern {
            module: self.module,
            name: name.clone(),
            span: pattern.span,
            args: lowered,
            written,
        }));
        Pattern::Pending((self.pending.len() - 1) as u32)
    }

    /// Reports fields written out of the order of the declaration in a construction or a copy
    /// with changes (SPEC 4.6); see [`field_order_problem`].
    fn check_field_order(
        &mut self,
        head: &str,
        fields: &[String],
        base: Option<Span>,
        written: &[Span],
        order: &[usize],
        pattern: bool,
    ) {
        let problem = field_order_problem(
            self.current().source.text(),
            head,
            fields,
            base,
            written,
            order,
            pattern,
        );
        if let Some(diagnostic) = problem {
            self.error(diagnostic);
        }
    }

    /// A pattern as written, without the module prefixes of its constructors, to quote in a
    /// help message; shortened when it is long.
    fn unprefixed(&self, pattern: &ast::Pattern) -> String {
        let mut prefixes = Vec::new();
        collect_prefixes(pattern, &mut prefixes);
        let mut out = String::new();
        let mut at = pattern.span.start;
        for (start, end) in prefixes {
            out.push_str(self.text(Span {
                start: at,
                end: start,
            }));
            at = end;
        }
        out.push_str(self.text(Span {
            start: at,
            end: pattern.span.end,
        }));
        if out.len() <= 60 && !out.contains('\n') {
            return out;
        }
        match &pattern.kind {
            PatternKind::Constructor { name, args, .. } => match args {
                ast::PatternArgs::None => name.name.clone(),
                _ => format!("{}(...)", name.name),
            },
            _ => "...".to_string(),
        }
    }
}

/// Where the `module::` prefixes of the constructors of a pattern are: from the start of the
/// module name to the start of the constructor name.
fn collect_prefixes(pattern: &ast::Pattern, out: &mut Vec<(u32, u32)>) {
    match &pattern.kind {
        PatternKind::Constructor { module, name, args } => {
            if let Some(module) = module {
                out.push((module.span.start, name.span.start));
            }
            match args {
                ast::PatternArgs::None => {}
                ast::PatternArgs::Positional(inner) => collect_prefixes(inner, out),
                ast::PatternArgs::Fields(fields) => {
                    for field in fields {
                        collect_prefixes(&field.pattern, out);
                    }
                }
            }
        }
        PatternKind::List { items, .. } => {
            for item in items {
                collect_prefixes(item, out);
            }
        }
        _ => {}
    }
}

/// The sub-patterns of a constructor pattern, as written.
enum PatternArgs {
    None,
    Positional(Pattern),
    Fields(Vec<(Ident, Pattern)>),
}

/// A constructor pattern waiting for the type checker to find its constructor.
struct PendingPattern {
    module: usize,
    name: Ident,
    span: Span,
    args: PatternArgs,
    /// The span of each named field as written (`radius: r`), for the order check.
    written: Vec<Span>,
}

/// Where a constructor pattern is written: its span, the span of each named field as written,
/// and the text of its file (to quote the fields in the field order help).
struct PatternSite<'a> {
    span: Span,
    written: &'a [Span],
    text: &'a str,
}

/// Checks the fields of a constructor pattern against its constructor and builds the pattern,
/// or reports what does not match and gives a wildcard (the program will not run).
fn finish_constructor_pattern(
    constructors: &[ConstructorDef],
    id: CtorId,
    positional: bool,
    name: &Ident,
    lowered: PatternArgs,
    site: PatternSite,
    diagnostics: &mut Vec<Diagnostic>,
) -> Pattern {
    let PatternSite {
        span,
        written,
        text,
    } = site;
    let fields = &constructors[id as usize].fields;
    let ctor_name = &name.name;
    let constructor = |fields| Pattern::Constructor { ctor: id, fields };
    match lowered {
        PatternArgs::None if fields.is_empty() => constructor(Vec::new()),
        PatternArgs::None => {
            let help = if positional {
                format!("write `{ctor_name}(_)` to ignore the value")
            } else {
                format!("write `{ctor_name}({})`", field_list(fields, ": _"))
            };
            diagnostics.push(
                Diagnostic::new(
                    format!("the pattern `{ctor_name}` must list its fields"),
                    span,
                )
                .with_help(help),
            );
            Pattern::Wildcard
        }
        PatternArgs::Positional(_) if fields.is_empty() => {
            diagnostics.push(
                Diagnostic::new(format!("`{ctor_name}` has no values to match"), span)
                    .with_help(format!("write `{ctor_name}`")),
            );
            Pattern::Wildcard
        }
        PatternArgs::Positional(p) if positional => constructor(vec![(0, p)]),
        PatternArgs::Positional(_) => {
            diagnostics.push(
                Diagnostic::new(format!("the fields of `{ctor_name}` must be named"), span)
                    .with_help(format!(
                        "write `{ctor_name}({})`",
                        field_list(fields, ": ...")
                    )),
            );
            Pattern::Wildcard
        }
        PatternArgs::Fields(_) if positional => {
            diagnostics.push(
                Diagnostic::new(
                    "prelude constructors match their value without a name",
                    span,
                )
                .with_help(format!("write `{ctor_name}(...)`")),
            );
            Pattern::Wildcard
        }
        PatternArgs::Fields(_) if fields.is_empty() => {
            diagnostics.push(
                Diagnostic::new(format!("`{ctor_name}` has no fields"), span)
                    .with_help(format!("write `{ctor_name}`")),
            );
            Pattern::Wildcard
        }
        PatternArgs::Fields(given) => {
            let mut seen = vec![false; fields.len()];
            let mut lowered = Vec::new();
            let mut ok = true;
            for (ident, p) in given {
                match fields.iter().position(|f| *f == ident.name) {
                    Some(index) if seen[index] => {
                        ok = false;
                        diagnostics.push(
                            Diagnostic::new(
                                format!("field `{}` is listed twice", ident.name),
                                ident.span,
                            )
                            .with_help("remove one of them"),
                        );
                    }
                    Some(index) => {
                        seen[index] = true;
                        lowered.push((index as u32, p));
                    }
                    None => {
                        ok = false;
                        diagnostics.push(unknown_field(ctor_name, &ident.name, ident.span, fields));
                    }
                }
            }
            let missing: Vec<String> = fields
                .iter()
                .zip(&seen)
                .filter(|(_, seen)| !**seen)
                .map(|(field, _)| format!("`{field}`"))
                .collect();
            if !missing.is_empty() {
                diagnostics.push(
                    Diagnostic::new(
                        format!(
                            "missing {} {} in the pattern `{ctor_name}`",
                            if missing.len() == 1 {
                                "field"
                            } else {
                                "fields"
                            },
                            missing.join(", ")
                        ),
                        span,
                    )
                    .with_help("a constructor pattern lists every field; use `_` to ignore one"),
                );
                return Pattern::Wildcard;
            }
            if !ok {
                return Pattern::Wildcard;
            }
            let order: Vec<usize> = lowered.iter().map(|(index, _)| *index as usize).collect();
            diagnostics.extend(field_order_problem(
                text, ctor_name, fields, None, written, &order, true,
            ));
            constructor(lowered)
        }
    }
}

/// Pass 5: replaces every pending constructor pattern with the constructor the type checker
/// found for it from the type it matches (decision 0028), checking its fields. Errors go to the
/// module of the pattern.
fn finish_patterns(
    builder: &mut Builder,
    pending: Vec<Option<PendingPattern>>,
    found: &[HashMap<Span, CtorId>],
    modules: &mut [ParsedModule],
) {
    if pending.is_empty() {
        return;
    }
    let mut finisher = Finisher {
        constructors: &builder.constructors,
        pending,
        found,
        modules,
    };
    for function in &mut builder.functions {
        finisher.expr(&mut function.body);
    }
    for constant in &mut builder.constants {
        finisher.expr(&mut constant.body);
    }
}

struct Finisher<'a> {
    constructors: &'a [ConstructorDef],
    pending: Vec<Option<PendingPattern>>,
    found: &'a [HashMap<Span, CtorId>],
    modules: &'a mut [ParsedModule],
}

impl Finisher<'_> {
    fn expr(&mut self, expr: &mut Expr) {
        match expr {
            Expr::Literal(_)
            | Expr::Local(_)
            | Expr::Function(_)
            | Expr::Native(_)
            | Expr::Constant(..)
            | Expr::NativeConstant(_)
            | Expr::Lambda(_) => {}
            Expr::Construct(construct) => {
                for field in &mut construct.fields {
                    self.expr(field);
                }
            }
            Expr::Update(update) => {
                self.expr(&mut update.base);
                for (_, value) in &mut update.updates {
                    self.expr(value);
                }
            }
            Expr::List(list) => {
                for item in &mut list.items {
                    self.expr(item);
                }
                if let Some(rest) = &mut list.rest {
                    self.expr(rest);
                }
            }
            Expr::Match(m) => {
                for subject in &mut m.subjects {
                    self.expr(subject);
                }
                for arm in &mut m.arms {
                    for pattern in &mut arm.patterns {
                        self.pattern(pattern);
                    }
                    self.expr(&mut arm.body);
                }
            }
            Expr::Call(call) => {
                if let Callee::Value(callee) = &mut call.callee {
                    self.expr(callee);
                }
                for arg in &mut call.args {
                    self.expr(arg);
                }
            }
            Expr::Field(field) => self.expr(&mut field.target),
            Expr::Try(unary) | Expr::Not(unary) | Expr::Negate(unary) => {
                self.expr(&mut unary.operand);
            }
            Expr::Binary(binary) | Expr::And(binary) | Expr::Or(binary) => {
                self.expr(&mut binary.left);
                self.expr(&mut binary.right);
            }
            Expr::Interpolation(interpolation) => {
                for part in &mut interpolation.parts {
                    if let Part::Expr(value, _) = part {
                        self.expr(value);
                    }
                }
            }
            Expr::Block(block) => {
                for line in &mut block.lines {
                    match line {
                        Line::Let(_, value) | Line::Expr(value) => self.expr(value),
                    }
                }
                self.expr(&mut block.result);
            }
        }
    }

    fn pattern(&mut self, pattern: &mut Pattern) {
        match pattern {
            Pattern::Pending(index) => {
                let index = *index as usize;
                *pattern = self.finish(index);
            }
            Pattern::Constructor { fields, .. } => {
                for (_, field) in fields {
                    self.pattern(field);
                }
            }
            Pattern::List { items, .. } => {
                for item in items {
                    self.pattern(item);
                }
            }
            Pattern::Wildcard | Pattern::Bind(_) | Pattern::Literal(_) => {}
        }
    }

    fn finish(&mut self, index: usize) -> Pattern {
        let Some(PendingPattern {
            module,
            name,
            span,
            mut args,
            written,
        }) = self.pending.get_mut(index).and_then(Option::take)
        else {
            return Pattern::Wildcard;
        };
        match &mut args {
            PatternArgs::None => {}
            PatternArgs::Positional(inner) => self.pattern(inner),
            PatternArgs::Fields(fields) => {
                for (_, field) in fields {
                    self.pattern(field);
                }
            }
        }
        let ParsedModule {
            source,
            diagnostics,
            ..
        } = &mut self.modules[module];
        match self.found[module].get(&name.span) {
            Some(&id) => finish_constructor_pattern(
                self.constructors,
                id,
                false,
                &name,
                args,
                PatternSite {
                    span,
                    written: &written,
                    text: source.text(),
                },
                diagnostics,
            ),
            None => {
                // The type checker reports why it found no constructor; this only keeps a
                // pattern it could not reach from running as a wildcard.
                if diagnostics.is_empty() {
                    diagnostics.push(
                        Diagnostic::new(
                            format!("cannot find the constructor `{}`", name.name),
                            name.span,
                        )
                        .with_label("type not known")
                        .with_help("a constructor in a pattern is found from the type of the value it matches (SPEC 5.4)"),
                    );
                }
                Pattern::Wildcard
            }
        }
    }
}

/// Replaces every interpolated value that is not a `String` with a call to the `toString` the
/// type checker found for it (decision 0029), so the interpreter only joins strings.
fn call_to_string(builder: &mut Builder, interpolations: &[crate::typeck::MethodTargets]) {
    if interpolations.iter().all(HashMap::is_empty) {
        return;
    }
    for function in &mut builder.functions {
        let found = &interpolations[function.module as usize];
        to_string_calls(&mut function.body, found);
    }
    for constant in &mut builder.constants {
        let found = &interpolations[constant.module as usize];
        to_string_calls(&mut constant.body, found);
    }
}

fn to_string_calls(expr: &mut Expr, found: &crate::typeck::MethodTargets) {
    use crate::typeck::MethodTarget;
    let mut each = |expr: &mut Expr| to_string_calls(expr, found);
    match expr {
        Expr::Literal(_)
        | Expr::Local(_)
        | Expr::Function(_)
        | Expr::Native(_)
        | Expr::Constant(..)
        | Expr::NativeConstant(_)
        | Expr::Lambda(_) => {}
        Expr::Construct(construct) => construct.fields.iter_mut().for_each(each),
        Expr::Update(update) => {
            each(&mut update.base);
            for (_, value) in &mut update.updates {
                each(value);
            }
        }
        Expr::List(list) => {
            list.items.iter_mut().for_each(&mut each);
            if let Some(rest) = &mut list.rest {
                each(rest);
            }
        }
        Expr::Match(m) => {
            m.subjects.iter_mut().for_each(&mut each);
            for arm in &mut m.arms {
                each(&mut arm.body);
            }
        }
        Expr::Call(call) => {
            if let Callee::Value(callee) = &mut call.callee {
                each(callee);
            }
            call.args.iter_mut().for_each(each);
        }
        Expr::Field(field) => each(&mut field.target),
        Expr::Try(unary) | Expr::Not(unary) | Expr::Negate(unary) => each(&mut unary.operand),
        Expr::Binary(binary) | Expr::And(binary) | Expr::Or(binary) => {
            each(&mut binary.left);
            each(&mut binary.right);
        }
        Expr::Interpolation(interpolation) => {
            for part in &mut interpolation.parts {
                let Part::Expr(value, span) = part else {
                    continue;
                };
                each(value);
                let callee = match found.get(span) {
                    Some(&MethodTarget::Native(id)) => Callee::Native(id),
                    Some(&MethodTarget::Function(id)) => Callee::Function(id),
                    Some(MethodTarget::Field) | None => continue,
                };
                let value = std::mem::replace(value, Expr::Local(0));
                *part = Part::Expr(
                    Expr::Call(Box::new(Call {
                        callee,
                        args: vec![value],
                        span: *span,
                    })),
                    *span,
                );
            }
        }
        Expr::Block(block) => {
            for line in &mut block.lines {
                match line {
                    Line::Let(_, value) | Line::Expr(value) => each(value),
                }
            }
            each(&mut block.result);
        }
    }
}

enum LoweredArgs<'a> {
    None,
    Positional(Expr),
    Fields {
        base: Option<Expr>,
        fields: Vec<(&'a Ident, Expr)>,
    },
}

fn not_a_literal(span: Span) -> Diagnostic {
    Diagnostic::new("`resource::load` takes a string literal", span)
        .with_label("not a literal path")
        .with_help(
            "the compiler reads the file, so the path is written in the source: `resource::load(\"config.yaml\")`",
        )
}

fn not_a_literal_pattern(span: Span) -> Diagnostic {
    Diagnostic::new("`regex::pattern` takes a string literal", span)
        .with_label("not a literal pattern")
        .with_help(
            "the compiler checks the pattern, so it is written in the source: `regex::pattern(\"^\\\\d+$\")`",
        )
}

/// Why `path` cannot name a file of `resources/`, or `None` when it can.
fn resource_path_problem(path: &str) -> Option<&'static str> {
    if !path.ends_with(".yaml") || path == ".yaml" {
        Some("a resource is a `.yaml` file")
    } else if path.starts_with('/')
        || path.contains('\\')
        || path.split('/').any(|part| part == ".." || part.is_empty())
    {
        Some(
            "the path is relative to the `resources` folder and stays inside it: `config.yaml`, `texts/welcome.yaml`",
        )
    } else {
        None
    }
}

/// Fields are written in the order of the declaration, in a construction, a copy with changes
/// and a pattern alike (SPEC 4.6, 5.4): `Point(y: 2, x: 1)` is an error. `written` holds the
/// span of each field as written (`y: 2`) in `text` and `order` its index in the declaration;
/// `base` is the span of `..value` in a copy.
fn field_order_problem(
    text: &str,
    head: &str,
    fields: &[String],
    base: Option<Span>,
    written: &[Span],
    order: &[usize],
    pattern: bool,
) -> Option<Diagnostic> {
    let misplaced = (1..order.len()).find(|&i| order[i] < order[i - 1])?;
    let before = order[..misplaced].iter().copied().max().unwrap_or(0);
    let quote = |span: Span| -> &str {
        text.get(span.start as usize..span.end as usize)
            .unwrap_or("")
    };
    let mut sorted: Vec<(usize, Span)> =
        order.iter().copied().zip(written.iter().copied()).collect();
    sorted.sort_by_key(|(index, _)| *index);
    let mut parts: Vec<String> = base
        .map(|b| format!("..{}", quote(b)))
        .into_iter()
        .collect();
    parts.extend(sorted.iter().map(|(_, span)| quote(*span).to_string()));
    let mut fix = format!("{head}({})", parts.join(", "));
    if fix.len() > 60 || fix.contains('\n') {
        let names: Vec<String> = sorted
            .iter()
            .map(|(index, _)| fields[*index].clone())
            .collect();
        let copy = if base.is_some() { "..value, " } else { "" };
        fix = format!("{head}({copy}{})", field_list(&names, ": ..."));
    }
    let (what, section) = if pattern {
        ("a pattern lists", "5.4")
    } else {
        ("a constructor takes", "4.6")
    };
    let field = &fields[order[misplaced]];
    let span = *written.get(misplaced)?;
    let help = format!(
        "write `{fix}`: {what} its fields in the order of the declaration (SPEC {section})"
    );
    Some(
        Diagnostic::new(format!("field `{field}` is out of order"), span)
            .with_label(format!("declared before `{}`", fields[before]))
            .with_help(help),
    )
}

/// `shape::Circle` or `Circle`, as written.
fn constructor_head(module: Option<&Ident>, name: &Ident) -> String {
    match module {
        Some(module) => format!("{}::{}", module.name, name.name),
        None => name.name.clone(),
    }
}

fn unknown_field(ctor: &str, field: &str, span: Span, fields: &[String]) -> Diagnostic {
    let list: Vec<String> = fields.iter().map(|f| format!("`{f}`")).collect();
    Diagnostic::new(format!("`{ctor}` has no field `{field}`"), span)
        .with_label("unknown field")
        .with_help(format!("the fields of `{ctor}` are {}", list.join(", ")))
}

/// `radius: ..., height: ...`
fn field_list(fields: &[String], suffix: &str) -> String {
    let parts: Vec<String> = fields.iter().map(|f| format!("{f}{suffix}")).collect();
    parts.join(", ")
}

/// An unused local name, with the fix that fits what introduced it.
fn unused_binding(ident: &Ident, kind: BindingKind) -> Diagnostic {
    let name = &ident.name;
    let (message, help) = match kind {
        BindingKind::Param => (
            format!("parameter `{name}` is never used"),
            "remove it, or use it: a top-level function has no unused parameters (SPEC 1)"
                .to_string(),
        ),
        BindingKind::Let => (
            format!("`{name}` is never used"),
            format!("remove the `let`, or use `{name}`"),
        ),
        BindingKind::LambdaParam => (
            format!("parameter `{name}` is never used"),
            "rename it to `_`: a lambda names the parameters it does not use `_` (SPEC 4.8)"
                .to_string(),
        ),
        BindingKind::Pattern => (
            format!("`{name}` is never used"),
            format!("write `_` instead of `{name}`, or use it"),
        ),
        BindingKind::Rest => (
            format!("`{name}` is never used"),
            format!("write `.._` instead of `..{name}`, or use it"),
        ),
    };
    Diagnostic::new(message, ident.span)
        .with_label("never used")
        .with_help(help)
}

fn plural(count: usize, word: &str) -> String {
    if count == 1 {
        format!("1 {word}")
    } else {
        format!("{count} {word}s")
    }
}
