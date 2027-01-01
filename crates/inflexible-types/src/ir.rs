//! The resolved program: what resolution produces and the interpreter runs.
//!
//! Loading (`loader`) parses every module and resolution (`resolve`) turns the syntax tree into
//! this IR, where every name is already resolved:
//!
//! - local values (parameters, `let`s, pattern bindings, captured values) are numbered slots of
//!   the current function's frame;
//! - top-level functions, lambdas, constants and constructors are indices into the tables of
//!   [`Program`];
//! - native functions and constants are indices into the stdlib interface
//!   ([`crate::stdlib::MODULES`]), which the interpreter's own tables mirror (decision 0016).
//!
//! The IR owns plain data only (no `Rc`), so a [`Program`] is `Send + Sync`: it can be loaded on
//! one thread and run on another, or by several runs at once. Runtime values that need
//! reference counting (literals, constructor names) are created by the interpreter at the
//! start of each run.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use inflexible_syntax::{SourceFile, Span};
use num_bigint::BigInt;

/// Index of a project module in [`Program::modules`].
pub type ModuleId = u32;
/// Index of a function (top-level or lambda) in [`Program::functions`].
pub type FunctionId = u32;
/// Index of a constant in [`Program::constants`].
pub type ConstId = u32;
/// Index of a constructor in [`Program::constructors`].
pub type CtorId = u32;
/// Index of a literal in [`Program::literals`].
pub type LitId = u32;
/// Index of a local value in the frame of the current function.
pub type Slot = u32;
/// Index of a stdlib module in [`crate::stdlib::MODULES`].
pub type NativeModuleId = u16;

/// A function or constant of a stdlib module: the module's index in [`crate::stdlib::MODULES`]
/// and the member's index in its `functions` or `constants`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NativeId {
    pub module: NativeModuleId,
    pub index: u16,
}

/// A loaded program: every module reachable from the entry file, resolved and ready to run.
#[derive(Debug, Default)]
pub struct Program {
    pub sources: BTreeMap<String, SourceFile>,
    pub modules: Vec<Module>,
    pub entry: ModuleId,
    pub functions: Vec<FunctionDef>,
    pub constants: Vec<ConstantDef>,
    pub constructors: Vec<ConstructorDef>,
    pub literals: Vec<Literal>,
    /// The module of every type built by constructors (prelude, stdlib and project types), by
    /// type name: where `value.name(...)` looks for `name` (decision 0015). Type names are
    /// unique in a program.
    pub type_modules: HashMap<String, TypeModule>,
    /// How each call of `json::decode` and `resource::decode` reads its type, by the module that
    /// holds the call and the span of the call (decision 0024). The type checker knows the type
    /// at the call site; the interpreter does not, so it reads it here.
    pub decodes: HashMap<(ModuleId, Span), Decoder>,
}

/// How one call of `json::decode` or `resource::decode` reads a document into a value.
#[derive(Debug, Clone)]
pub struct Decoder {
    /// The type being read: `Result(T, String)` holds a `T`.
    pub root: Shape,
    /// The project and stdlib types read field by field, each once: [`Shape::Named`] indexes
    /// this list, so recursive types are finite.
    pub types: Vec<DecodeType>,
}

/// The shape of what a document is read into.
#[derive(Debug, Clone)]
pub enum Shape {
    Bool,
    Int,
    Float,
    String,
    List(Box<Shape>),
    /// `null` or absent is `None`.
    Option(Box<Shape>),
    /// An object with `String` keys: the shape of its values.
    Dict(Box<Shape>),
    /// A `Json` or a `Resource`: the document itself.
    Document,
    /// Text read by the type's own parser: dates, times, instants and zones.
    Text(TextKind),
    /// A record or a sum type of the module of the call (or of the stdlib), read field by field:
    /// an index into [`Decoder::types`].
    Named(usize),
    /// A type of another module, read by that module's conversion (`fromJson` or
    /// `fromResource`), so the module validates its own values.
    Foreign {
        function: FunctionId,
        /// The type name, for error messages.
        type_name: String,
    },
}

/// The types read from text (`date::fromString`, `zone::fromString`...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    Date,
    Time,
    Instant,
    Zone,
}

/// A type read field by field.
#[derive(Debug, Clone)]
pub struct DecodeType {
    pub name: String,
    pub constructors: Vec<DecodeCtor>,
}

#[derive(Debug, Clone)]
pub struct DecodeCtor {
    pub name: String,
    /// Field names with their shapes, in declaration order.
    pub fields: Vec<(String, Shape)>,
}

/// The module whose functions are the methods of a type.
#[derive(Debug, Clone, Copy)]
pub enum TypeModule {
    Native(NativeModuleId),
    Project(ModuleId),
}

impl Program {
    /// The source of a project module, by module path (`user`, `geometry::shape`).
    pub fn source(&self, module: &str) -> Option<&SourceFile> {
        self.sources.get(module)
    }

    /// The index of a project module, by module path.
    pub fn module_id(&self, path: &str) -> Option<ModuleId> {
        self.modules
            .iter()
            .position(|module| module.path == path)
            .map(|index| index as ModuleId)
    }

    /// The path of a project module, by index.
    pub fn module_path(&self, id: ModuleId) -> &str {
        &self.modules[id as usize].path
    }
}

/// A project module (a `.ifx` file).
#[derive(Debug)]
pub struct Module {
    /// The module path, such as `user` or `tests::userTest`.
    pub path: String,
    /// Top-level functions by name.
    pub functions: BTreeMap<String, FunctionId>,
    /// Names of the `pub` functions.
    pub public: BTreeSet<String>,
    /// The capabilities each `pub` function takes, by type name (`Console`, `Clock`...), for the
    /// `pub` functions whose parameters are all capabilities: the host passes them to `main` and
    /// to tests (SPEC 4.10, 12.2; decision 0029).
    pub capabilities: BTreeMap<String, Vec<String>>,
}

/// A top-level function or a lambda.
///
/// Frame layout: parameters take slots `0..arity`; every other binding (and every captured
/// value, at the slots listed in `capture_slots`) takes the following slots.
#[derive(Debug)]
pub struct FunctionDef {
    /// The name, such as `fib`, or `fib` followed by `::<lambda>` for lambdas.
    pub name: String,
    pub module: ModuleId,
    pub arity: u32,
    /// Whether the first parameter is the module's own type: the function is called as a
    /// method, `value.name(...)` (decision 0015). Always false for lambdas.
    pub method: bool,
    pub frame_size: u32,
    /// Where each captured value is stored when the closure is called (lambdas only).
    pub capture_slots: Vec<Slot>,
    pub body: Expr,
    pub span: Span,
}

/// A top-level constant, evaluated once, the first time it is used.
#[derive(Debug)]
pub struct ConstantDef {
    pub name: String,
    pub module: ModuleId,
    pub frame_size: u32,
    pub body: Expr,
    pub span: Span,
}

/// A constructor of a prelude, stdlib or project type.
#[derive(Debug)]
pub struct ConstructorDef {
    pub type_name: String,
    pub name: String,
    /// Field names in declaration order.
    pub fields: Vec<String>,
}

#[derive(Debug)]
pub enum Literal {
    Int(BigInt),
    Float(f64),
    String(String),
}

/// An expression. Kept at 16 bytes: everything larger is boxed.
#[derive(Debug)]
pub enum Expr {
    Literal(LitId),
    Local(Slot),
    /// A top-level function used as a value.
    Function(FunctionId),
    /// A native function used as a value.
    Native(NativeId),
    Constant(ConstId, Span),
    NativeConstant(NativeId),
    /// `Circle(radius: r)`, `Some(x)`, `None`: field values in declaration order.
    Construct(Box<Construct>),
    /// `User(..u, age: 31)`.
    Update(Box<Update>),
    List(Box<List>),
    Lambda(Box<Lambda>),
    Match(Box<Match>),
    Call(Box<Call>),
    Field(Box<Field>),
    Try(Box<Unary>),
    Not(Box<Unary>),
    Negate(Box<Unary>),
    Binary(Box<Binary>),
    And(Box<Binary>),
    Or(Box<Binary>),
    Interpolation(Box<Interpolation>),
    Block(Box<Block>),
}

#[derive(Debug)]
pub struct Construct {
    pub ctor: CtorId,
    pub fields: Vec<Expr>,
}

#[derive(Debug)]
pub struct Update {
    pub ctor: CtorId,
    pub base: Expr,
    /// Field index and new value.
    pub updates: Vec<(u32, Expr)>,
    pub span: Span,
}

/// `[a, b]` or `[a, ..rest]`.
#[derive(Debug)]
pub struct List {
    pub items: Vec<Expr>,
    pub rest: Option<Expr>,
    pub rest_span: Span,
}

#[derive(Debug)]
pub struct Lambda {
    pub function: FunctionId,
    /// Slots of the enclosing frame whose values the closure captures, in the order of
    /// [`FunctionDef::capture_slots`].
    pub captures: Vec<Slot>,
}

#[derive(Debug)]
pub struct Match {
    pub subjects: Vec<Expr>,
    pub arms: Vec<Arm>,
    pub span: Span,
}

#[derive(Debug)]
pub struct Arm {
    /// One pattern per subject.
    pub patterns: Vec<Pattern>,
    pub body: Expr,
}

#[derive(Debug)]
pub struct Call {
    pub callee: Callee,
    pub args: Vec<Expr>,
    pub span: Span,
}

#[derive(Debug)]
pub enum Callee {
    /// A top-level function called by name: no closure value is created.
    Function(FunctionId),
    Native(NativeId),
    /// Any other expression that evaluates to a function.
    Value(Expr),
    /// `receiver.name(args)`: the receiver is the first of [`Call::args`]. Resolved at run time
    /// from the receiver: a field called `name` holding a function, or else the function
    /// `name` of the receiver type's module, called with the receiver first (decision 0015).
    Method(String),
}

#[derive(Debug)]
pub struct Field {
    pub target: Expr,
    pub name: String,
    pub span: Span,
}

#[derive(Debug)]
pub struct Unary {
    pub operand: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "/",
            BinaryOp::Remainder => "%",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual => "!=",
            BinaryOp::Less => "<",
            BinaryOp::LessEqual => "<=",
            BinaryOp::Greater => ">",
            BinaryOp::GreaterEqual => ">=",
        }
    }
}

/// A binary operator. `left_span`/`right_span` locate operand type errors.
#[derive(Debug)]
pub struct Binary {
    pub op: BinaryOp,
    pub left: Expr,
    pub right: Expr,
    pub left_span: Span,
    pub right_span: Span,
    pub span: Span,
}

#[derive(Debug)]
pub struct Interpolation {
    pub parts: Vec<Part>,
}

#[derive(Debug)]
pub enum Part {
    Text(String),
    Expr(Expr, Span),
}

/// Lines, then the result.
#[derive(Debug)]
pub struct Block {
    pub lines: Vec<Line>,
    pub result: Expr,
}

#[derive(Debug)]
pub enum Line {
    Let(Slot, Expr),
    Expr(Expr),
}

#[derive(Debug)]
pub enum Pattern {
    Wildcard,
    Bind(Slot),
    /// An Int or String literal.
    Literal(LitId),
    /// Sub-patterns by field index.
    Constructor {
        ctor: CtorId,
        fields: Vec<(u32, Pattern)>,
    },
    List {
        items: Vec<Pattern>,
        rest: Option<Rest>,
    },
    /// A constructor pattern whose constructor is found from the type of the value it matches
    /// (decision 0028). Resolution leaves it for the type checker and replaces it before the
    /// program is built: a [`Program`] never holds one.
    Pending(u32),
}

/// The `..rest` of a list pattern.
#[derive(Debug, Clone, Copy)]
pub enum Rest {
    Ignore,
    Bind(Slot),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expressions_stay_small() {
        assert!(std::mem::size_of::<Expr>() <= 16);
    }

    #[test]
    fn programs_can_move_between_threads() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Program>();
    }
}
