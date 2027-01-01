//! Abstract syntax tree produced by the parser.
//!
//! The tree mirrors the grammar in `docs/SPEC.md` (section 10) and keeps a `Span` on every node,
//! so later stages can point errors at the exact source. It knows nothing about types or name
//! resolution: the type checker builds its own typed tree from this one.

mod dump;

pub use dump::dump;

use crate::span::Span;

/// A name together with where it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

/// A whole `.ifx` file, with declarations grouped in the order the language requires.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Module {
    pub imports: Vec<Import>,
    pub type_decl: Option<TypeDecl>,
    pub consts: Vec<ConstDecl>,
    pub functions: Vec<FnDecl>,
}

/// `import geometry::shape`
#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    pub path: Vec<Ident>,
    pub span: Span,
}

impl Import {
    /// The import path as written, such as `geometry::shape`.
    pub fn path_text(&self) -> String {
        let names: Vec<&str> = self.path.iter().map(|ident| ident.name.as_str()).collect();
        names.join("::")
    }
}

/// `pub type Shape { Circle(radius: Float) ... }`
#[derive(Debug, Clone, PartialEq)]
pub struct TypeDecl {
    pub doc: Option<String>,
    pub public: bool,
    pub name: Ident,
    pub params: Vec<Ident>,
    pub constructors: Vec<Constructor>,
    pub span: Span,
}

/// One constructor of a type, such as `Rect(width: Float, height: Float)`, or
/// `pub MissingSide(label: String)` for one that other modules may use (decision 0029).
#[derive(Debug, Clone, PartialEq)]
pub struct Constructor {
    pub public: bool,
    pub name: Ident,
    pub fields: Vec<FieldDecl>,
    pub span: Span,
}

/// `radius: Float`
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub name: Ident,
    pub ty: TypeExpr,
    pub span: Span,
}

/// `pub let maxAge: Int = 150`
#[derive(Debug, Clone, PartialEq)]
pub struct ConstDecl {
    pub doc: Option<String>,
    pub public: bool,
    pub name: Ident,
    pub ty: TypeExpr,
    pub value: Expr,
    pub span: Span,
}

/// `pub fn area(s: Shape) -> Float { ... }`
#[derive(Debug, Clone, PartialEq)]
pub struct FnDecl {
    pub doc: Option<String>,
    pub public: bool,
    pub name: Ident,
    pub params: Vec<Param>,
    pub return_type: TypeExpr,
    pub body: Block,
    pub span: Span,
}

/// `s: Shape`
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: Ident,
    pub ty: TypeExpr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExprKind {
    /// `Int`, `T`, `List(String)`, `Result(User, String)`
    Named { name: Ident, args: Vec<TypeExpr> },
    /// `fn(Int, Int) -> Bool`
    Function {
        params: Vec<TypeExpr>,
        ret: Box<TypeExpr>,
    },
    /// Placeholder for a type that could not be parsed.
    Error,
}

/// A sequence of lines whose value is the value of the last one.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub lines: Vec<Line>,
    pub result: Box<Expr>,
    pub span: Span,
}

/// A line of a block that is not the last one.
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// `let total = price * quantity`
    Let {
        name: Ident,
        value: Expr,
        span: Span,
    },
    /// An expression evaluated for its effect (it must have type `Unit`).
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    /// Decimal digits without separators, such as `10000`.
    Int(String),
    /// `digits.digits` without separators, such as `1.5`.
    Float(String),
    String(Vec<StringPart>),
    /// A local value or a name of the current module: `total`, `validateAge`.
    Name(Ident),
    /// A function or constant of another module: `list::map`.
    Qualified {
        module: Ident,
        name: Ident,
    },
    /// `Some(x)`, `User(name: n, age: a)`, `shape::Circle(radius: r)`, `None`.
    Constructor {
        module: Option<Ident>,
        name: Ident,
        args: ConstructorArgs,
    },
    /// `[a, b]` or `[x, ..xs]`.
    List {
        items: Vec<Expr>,
        rest: Option<Box<Expr>>,
    },
    /// `fn(acc, x) { acc + x }`
    Lambda {
        params: Vec<LambdaParam>,
        body: Block,
    },
    Match {
        subjects: Vec<Expr>,
        arms: Vec<Arm>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `u.age`
    Field {
        target: Box<Expr>,
        field: Ident,
    },
    /// `value?`
    Try(Box<Expr>),
    Unary {
        op: UnaryOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `(expr)`, kept so the formatter can tell which parentheses were written.
    Group(Box<Expr>),
    /// Placeholder for an expression that could not be parsed.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StringPart {
    /// Literal text, with escapes already resolved.
    Text(String),
    /// `{expr}`
    Interpolation(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConstructorArgs {
    /// `None`, `True`
    None,
    /// Prelude constructors: `Some(x)`, `Ok(value)`.
    Positional(Box<Expr>),
    /// `User(name: n, age: a)`, or a copy with changes: `User(..u, age: 31)`.
    Fields {
        base: Option<Box<Expr>>,
        fields: Vec<FieldArg>,
    },
}

/// `age: 31`
#[derive(Debug, Clone, PartialEq)]
pub struct FieldArg {
    pub name: Ident,
    pub value: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LambdaParam {
    Name(Ident),
    /// `_`, an unused parameter.
    Ignored(Span),
}

/// `pattern, pattern -> body`
#[derive(Debug, Clone, PartialEq)]
pub struct Arm {
    pub patterns: Vec<Pattern>,
    pub body: ArmBody,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ArmBody {
    Expr(Expr),
    /// Only allowed when the block has at least one `let`.
    Block(Block),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// `not`
    Not,
    /// `-`
    Negate,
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
    And,
    Or,
}

impl BinaryOp {
    /// The operator as written in source code.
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
            BinaryOp::And => "and",
            BinaryOp::Or => "or",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternKind {
    /// `_`
    Wildcard,
    /// `name`
    Bind(Ident),
    /// `42`, `-1`: decimal digits, with a leading `-` when negative.
    Int(String),
    /// `"text"` (no interpolation).
    String(String),
    /// `Some(x)`, `Circle(radius: r)`, `shape::Circle(radius: _)`, `None`.
    Constructor {
        module: Option<Ident>,
        name: Ident,
        args: PatternArgs,
    },
    /// `[a, b]` or `[head, ..tail]`; `rest` is a `Bind` or a `Wildcard`.
    List {
        items: Vec<Pattern>,
        rest: Option<Box<Pattern>>,
    },
    /// Placeholder for a pattern that could not be parsed.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternArgs {
    None,
    /// Prelude constructors: `Some(x)`.
    Positional(Box<Pattern>),
    /// `Circle(radius: r)`
    Fields(Vec<FieldPattern>),
}

/// `radius: r`
#[derive(Debug, Clone, PartialEq)]
pub struct FieldPattern {
    pub name: Ident,
    pub pattern: Pattern,
    pub span: Span,
}
