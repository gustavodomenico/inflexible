//! The interface of the standard library (SPEC 13): every module with its functions,
//! constants and types, and the prelude types (SPEC 3.1).
//!
//! Resolution and type checking only need to know what exists and its type, not how it runs,
//! so the declarations live here and the implementations live in the interpreter
//! (`inflexible-eval`). The interpreter's tables list the same modules, functions and constants
//! in the same order, so the IR can refer to a native by its indices
//! ([`NativeId`](crate::ir::NativeId)); a test in `inflexible-eval` checks that the two stay
//! identical.
//!
//! Types are written as text in the language's own syntax: a function's signature is a function
//! type (`"fn(List(T), fn(T) -> U) -> List(U)"`) and a type is its declaration (`"type Entry(K,
//! V) { Entry(key: K, value: V) }"`, on several lines). The type checker parses them once, with
//! the parser of the language (decision 0018).

use crate::ir::{NativeId, NativeModuleId};

/// A function of a stdlib module.
#[derive(Debug)]
pub struct Function {
    /// The function name, such as `map`.
    pub name: &'static str,
    pub arity: usize,
    /// Whether the first parameter is the module's own type (`String` for `string::trim`).
    /// Such a function is called as a method, `text.trim()`, and never as `string::trim(text)`
    /// (decision 0015).
    pub method: bool,
    /// The type of the function, such as `fn(List(T), fn(T) -> U) -> List(U)`. A PascalCase
    /// name that is not a prelude or stdlib type is a type variable (SPEC 3.2).
    pub signature: &'static str,
    /// The type variables of [`Function::signature`] whose values the function compares with
    /// `==` (dictionary keys, set elements, `list::has`): they cannot contain functions
    /// (SPEC 3.5).
    pub comparable: &'static [&'static str],
    /// The type variables of [`Function::signature`] that must be *data types* (decision 0024):
    /// the values `json::serialize` writes and `j.decode()` and `r.decode()` read. A
    /// data type cannot hold a function, a `Set`, a `Duration`, a `Unit` or a `Result`.
    pub data: &'static [&'static str],
}

impl Function {
    /// Marks type variables of the signature as compared by the function.
    const fn comparable(self, names: &'static [&'static str]) -> Function {
        Function {
            comparable: names,
            ..self
        }
    }

    /// Marks type variables of the signature as data types (decision 0024).
    const fn data(self, names: &'static [&'static str]) -> Function {
        Function {
            data: names,
            ..self
        }
    }
}

/// A constant of a stdlib module, such as `float::pi`.
#[derive(Debug)]
pub struct Constant {
    pub name: &'static str,
    /// Its type, such as `Float`.
    pub ty: &'static str,
}

/// A type defined by the prelude or by a stdlib module, such as `order::Order`.
#[derive(Debug)]
pub struct Type {
    pub name: &'static str,
    /// Constructors with their field names, such as `("Entry", &["key", "value"])`.
    pub constructors: &'static [(&'static str, &'static [&'static str])],
    /// The declaration of the type in the language's syntax, with the types of the fields:
    /// `type Entry(K, V) {\n  pub Entry(key: K, value: V)\n}\n`. A test checks that it
    /// declares the same constructors and fields as [`Type::constructors`], and marks them `pub`
    /// exactly when [`Type::public_constructors`] says so.
    pub definition: &'static str,
    /// Whether the constructors are `pub` (decision 0029): other modules build values with them,
    /// with the module prefix (`order::Less`, `pair::Pair(first: 1, second: 2)`). A type with
    /// invariants (`Date`, `Json`...) keeps them private, and its values come from its functions.
    pub public_constructors: bool,
}

#[derive(Debug)]
pub struct Module {
    /// The import name, such as `list`.
    pub name: &'static str,
    pub functions: &'static [Function],
    pub constants: &'static [Constant],
    /// At most one (SPEC 4.1).
    pub types: &'static [Type],
    /// Whether the module can only be imported by files inside `tests/` (the `test` module).
    pub tests_only: bool,
}

impl Module {
    /// The function `name` and its index in [`Module::functions`].
    pub fn function(&self, name: &str) -> Option<(usize, &'static Function)> {
        let functions: &'static [Function] = self.functions;
        functions
            .iter()
            .enumerate()
            .find(|(_, function)| function.name == name)
    }

    /// The index of the constant `name` in [`Module::constants`].
    pub fn constant(&self, name: &str) -> Option<usize> {
        self.constants
            .iter()
            .position(|constant| constant.name == name)
    }
}

/// Every stdlib module, in alphabetical order.
pub static MODULES: &[&Module] = &[
    &CLOCK,
    &CONSOLE,
    &DATE,
    &DICT,
    &DURATION,
    &ENTRY,
    &ENV,
    &FILES,
    &FLOAT,
    &HTTP_METHOD,
    &HTTP_REQUEST,
    &HTTP_RESPONSE,
    &INSTANT,
    &INT,
    &JSON,
    &LIST,
    &NET,
    &OPTION,
    &ORDER,
    &PAIR,
    &PROCESS,
    &PROCESS_OUTPUT,
    &RANDOM,
    &REGEX,
    &REGEX_MATCH,
    &RESOURCE,
    &RESULT,
    &SET,
    &STRING,
    &TEST,
    &TIME,
    &WEEKDAY,
    &ZONE,
];

/// The stdlib module imported as `name` and its index in [`MODULES`], if any.
pub fn module(name: &str) -> Option<(usize, &'static Module)> {
    MODULES
        .iter()
        .copied()
        .enumerate()
        .find(|(_, module)| module.name == name)
}

/// The index in [`MODULES`] of the stdlib module `name`, which must exist.
pub(crate) fn module_id(name: &str) -> NativeModuleId {
    let index = MODULES
        .iter()
        .position(|module| module.name == name)
        .expect("only called with names of stdlib modules");
    index as NativeModuleId
}

/// The stdlib function that `id` refers to.
pub fn native_function(id: NativeId) -> &'static Function {
    &MODULES[id.module as usize].functions[id.index as usize]
}

/// The stdlib constant that `id` refers to.
pub fn native_constant(id: NativeId) -> &'static Constant {
    &MODULES[id.module as usize].constants[id.index as usize]
}

/// Types available everywhere without import (SPEC 3.1). The interpreter builds `Some`, `Ok`
/// and `Err` values with these field names. `Int`, `Float`, `String`, `List`, `Dict` and `Set`
/// are built into the type checker: they have no constructors.
pub const PRELUDE_TYPES: &[Type] = &[
    Type {
        name: "Bool",
        constructors: &[("True", &[]), ("False", &[])],
        definition: "type Bool {\n  True\n  False\n}\n",
        public_constructors: false,
    },
    Type {
        name: "Unit",
        constructors: &[("Unit", &[])],
        definition: "type Unit {\n  Unit\n}\n",
        public_constructors: false,
    },
    Type {
        name: "Option",
        constructors: &[("Some", &["value"]), ("None", &[])],
        definition: "type Option(T) {\n  Some(value: T)\n  None\n}\n",
        public_constructors: false,
    },
    Type {
        name: "Result",
        constructors: &[("Ok", &["value"]), ("Err", &["error"])],
        definition: "type Result(T, E) {\n  Ok(value: T)\n  Err(error: E)\n}\n",
        public_constructors: false,
    },
];

/// The capabilities (decisions 0027, 0029, 0030 and 0031): prelude types without constructors, so
/// no program can build one; only the host makes them, and hands them to `main` and to tests as
/// parameters. Each has a stdlib module of the same name, in lowercase, that holds its methods.
/// This is also the one order in which `main` and a test list the ones they take (SPEC 4.10).
pub const CAPABILITIES: &[&str] = &[
    "Console", "Files", "Env", "Clock", "Random", "Process", "Net",
];

/// [`CAPABILITIES`] in their order, as the error messages and help texts list them.
pub const CAPABILITY_ORDER: &str = "`Console`, `Files`, `Env`, `Clock`, `Random`, `Process`, `Net`";

/// A function called as `module::name(...)`.
const fn function(name: &'static str, arity: usize, signature: &'static str) -> Function {
    Function {
        name,
        arity,
        method: false,
        signature,
        comparable: &[],
        data: &[],
    }
}

/// A function whose first parameter is the module's type, called as `receiver.name(...)`
/// (decision 0015). `arity` counts the receiver.
const fn method(name: &'static str, arity: usize, signature: &'static str) -> Function {
    Function {
        name,
        arity,
        method: true,
        signature,
        comparable: &[],
        data: &[],
    }
}

/// The methods of `Clock`, a capability (decision 0027).
pub static CLOCK: Module = Module {
    name: "clock",
    functions: &[
        method("now", 1, "fn(Clock) -> Instant"),
        method("zone", 1, "fn(Clock) -> Zone"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// The methods of `Console`, a capability (decisions 0027 and 0030).
pub static CONSOLE: Module = Module {
    name: "console",
    functions: &[
        method("print", 2, "fn(Console, String) -> Unit"),
        method("printError", 2, "fn(Console, String) -> Unit"),
        method("readLine", 1, "fn(Console) -> Option(String)"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static DATE: Module = Module {
    name: "date",
    functions: &[
        function("new", 3, "fn(Int, Int, Int) -> Result(Date, String)"),
        function("fromString", 1, "fn(String) -> Result(Date, String)"),
        method("toString", 1, "fn(Date) -> String"),
        method("addDays", 2, "fn(Date, Int) -> Date"),
        method("addMonths", 2, "fn(Date, Int) -> Date"),
        method("daysUntil", 2, "fn(Date, Date) -> Int"),
        method("weekday", 1, "fn(Date) -> Weekday"),
        method("at", 3, "fn(Date, Time, Zone) -> Instant"),
        method("compare", 2, "fn(Date, Date) -> Order"),
    ],
    constants: &[],
    types: &[Type {
        name: "Date",
        constructors: &[("Date", &["year", "month", "day"])],
        definition: "type Date {\n  Date(year: Int, month: Int, day: Int)\n}\n",
        public_constructors: false,
    }],
    tests_only: false,
};

pub static DICT: Module = Module {
    name: "dict",
    functions: &[
        function("empty", 0, "fn() -> Dict(K, V)"),
        function("fromList", 1, "fn(List(Entry(K, V))) -> Dict(K, V)").comparable(&["K"]),
        method("toList", 1, "fn(Dict(K, V)) -> List(Entry(K, V))"),
        method("get", 2, "fn(Dict(K, V), K) -> Option(V)").comparable(&["K"]),
        method("has", 2, "fn(Dict(K, V), K) -> Bool").comparable(&["K"]),
        method("insert", 3, "fn(Dict(K, V), K, V) -> Dict(K, V)").comparable(&["K"]),
        method("remove", 2, "fn(Dict(K, V), K) -> Dict(K, V)").comparable(&["K"]),
        method("keys", 1, "fn(Dict(K, V)) -> List(K)"),
        method("values", 1, "fn(Dict(K, V)) -> List(V)"),
        method("length", 1, "fn(Dict(K, V)) -> Int"),
        method("isEmpty", 1, "fn(Dict(K, V)) -> Bool"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static DURATION: Module = Module {
    name: "duration",
    functions: &[
        function("milliseconds", 1, "fn(Int) -> Duration"),
        function("seconds", 1, "fn(Int) -> Duration"),
        function("minutes", 1, "fn(Int) -> Duration"),
        function("hours", 1, "fn(Int) -> Duration"),
        method("toString", 1, "fn(Duration) -> String"),
        method("add", 2, "fn(Duration, Duration) -> Duration"),
        method("compare", 2, "fn(Duration, Duration) -> Order"),
    ],
    constants: &[],
    types: &[Type {
        name: "Duration",
        constructors: &[("Duration", &["nanoseconds"])],
        definition: "type Duration {\n  Duration(nanoseconds: Int)\n}\n",
        public_constructors: false,
    }],
    tests_only: false,
};

pub static ENTRY: Module = Module {
    name: "entry",
    functions: &[],
    constants: &[],
    types: &[Type {
        name: "Entry",
        constructors: &[("Entry", &["key", "value"])],
        definition: "type Entry(K, V) {\n  pub Entry(key: K, value: V)\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

/// The methods of `Env`, a capability (decision 0027).
pub static ENV: Module = Module {
    name: "env",
    functions: &[
        method("args", 1, "fn(Env) -> List(String)"),
        method("variable", 2, "fn(Env, String) -> Option(String)"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// The methods of `Files`, a capability (decision 0027).
pub static FILES: Module = Module {
    name: "files",
    functions: &[
        method("read", 2, "fn(Files, String) -> Result(String, String)"),
        method(
            "write",
            3,
            "fn(Files, String, String) -> Result(Unit, String)",
        ),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static FLOAT: Module = Module {
    name: "float",
    functions: &[
        method("toString", 1, "fn(Float) -> String"),
        method("truncate", 1, "fn(Float) -> Int"),
        method("round", 1, "fn(Float) -> Int"),
        method("floor", 1, "fn(Float) -> Int"),
        method("ceiling", 1, "fn(Float) -> Int"),
        method("absolute", 1, "fn(Float) -> Float"),
        method("min", 2, "fn(Float, Float) -> Float"),
        method("max", 2, "fn(Float, Float) -> Float"),
        method("squareRoot", 1, "fn(Float) -> Result(Float, String)"),
        method("compare", 2, "fn(Float, Float) -> Order"),
    ],
    constants: &[Constant {
        name: "pi",
        ty: "Float",
    }],
    types: &[],
    tests_only: false,
};

/// The method of an HTTP request (decision 0031). Every method is a valid value, so the
/// constructors are `pub`: `httpMethod::Get`.
pub static HTTP_METHOD: Module = Module {
    name: "httpMethod",
    functions: &[],
    constants: &[],
    types: &[Type {
        name: "HttpMethod",
        constructors: &[
            ("Get", &[]),
            ("Post", &[]),
            ("Put", &[]),
            ("Patch", &[]),
            ("Delete", &[]),
            ("Head", &[]),
        ],
        definition: "type HttpMethod {\n  pub Get\n  pub Post\n  pub Put\n  pub Patch\n  pub Delete\n  pub Head\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

/// What `net.send` sends (decision 0031). A request is checked when it is sent, not when it is
/// built, so the constructor is `pub`: any URL, headers and body make a value, and `net.send`
/// returns an `Err` for one that cannot be sent.
pub static HTTP_REQUEST: Module = Module {
    name: "httpRequest",
    functions: &[],
    constants: &[],
    types: &[Type {
        name: "HttpRequest",
        constructors: &[("HttpRequest", &["method", "url", "headers", "body"])],
        definition: "type HttpRequest {\n  pub HttpRequest(method: HttpMethod, url: String, headers: List(Entry(String, String)), body: String)\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

/// What `net.send` returns when a server answered (decision 0031). Any status, headers and body
/// make a valid value, so the constructor is `pub`: a test builds one to check the code that
/// reads it.
pub static HTTP_RESPONSE: Module = Module {
    name: "httpResponse",
    functions: &[],
    constants: &[],
    types: &[Type {
        name: "HttpResponse",
        constructors: &[("HttpResponse", &["status", "headers", "body"])],
        definition: "type HttpResponse {\n  pub HttpResponse(status: Int, headers: List(Entry(String, String)), body: String)\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

pub static INSTANT: Module = Module {
    name: "instant",
    functions: &[
        function("fromString", 1, "fn(String) -> Result(Instant, String)"),
        method("toString", 1, "fn(Instant) -> String"),
        method("add", 2, "fn(Instant, Duration) -> Instant"),
        method("until", 2, "fn(Instant, Instant) -> Duration"),
        method("toDate", 2, "fn(Instant, Zone) -> Date"),
        method("toTime", 2, "fn(Instant, Zone) -> Time"),
        method("compare", 2, "fn(Instant, Instant) -> Order"),
    ],
    constants: &[],
    types: &[Type {
        name: "Instant",
        constructors: &[("Instant", &["nanoseconds"])],
        definition: "type Instant {\n  Instant(nanoseconds: Int)\n}\n",
        public_constructors: false,
    }],
    tests_only: false,
};

pub static INT: Module = Module {
    name: "int",
    functions: &[
        method("toString", 1, "fn(Int) -> String"),
        method("toFloat", 1, "fn(Int) -> Float"),
        method("absolute", 1, "fn(Int) -> Int"),
        method("min", 2, "fn(Int, Int) -> Int"),
        method("max", 2, "fn(Int, Int) -> Int"),
        method("power", 2, "fn(Int, Int) -> Result(Int, String)"),
        method("compare", 2, "fn(Int, Int) -> Order"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// A document of a kind (`Json`, `Resource`): same cases and reading methods (decision 0024).
pub static JSON: Module = Module {
    name: "json",
    functions: &[
        function("parse", 1, "fn(String) -> Result(Json, String)"),
        function("serialize", 1, "fn(T) -> String").data(&["T"]),
        method("decode", 1, "fn(Json) -> Result(T, String)").data(&["T"]),
        method("field", 2, "fn(Json, String) -> Result(Json, String)"),
        method("at", 2, "fn(Json, Int) -> Result(Json, String)"),
        method("toInt", 1, "fn(Json) -> Result(Int, String)"),
        method("toFloat", 1, "fn(Json) -> Result(Float, String)"),
        method("toString", 1, "fn(Json) -> Result(String, String)"),
        method("toBool", 1, "fn(Json) -> Result(Bool, String)"),
        method("toList", 1, "fn(Json) -> Result(List(Json), String)"),
    ],
    constants: &[],
    types: &[Type {
        name: "Json",
        constructors: &[
            ("Null", &[]),
            ("Bool", &["value"]),
            ("Int", &["value"]),
            ("Float", &["value"]),
            ("String", &["value"]),
            ("List", &["items"]),
            ("Object", &["fields"]),
        ],
        definition: "type Json {\n  Null\n  Bool(value: Bool)\n  Int(value: Int)\n  Float(value: Float)\n  String(value: String)\n  List(items: List(Json))\n  Object(fields: List(Entry(String, Json)))\n}\n",
        public_constructors: false,
    }],
    tests_only: false,
};

pub static LIST: Module = Module {
    name: "list",
    functions: &[
        method("length", 1, "fn(List(T)) -> Int"),
        method("isEmpty", 1, "fn(List(T)) -> Bool"),
        method("has", 2, "fn(List(T), T) -> Bool").comparable(&["T"]),
        method("at", 2, "fn(List(T), Int) -> Option(T)"),
        method("update", 3, "fn(List(T), Int, T) -> Option(List(T))"),
        method("slice", 3, "fn(List(T), Int, Int) -> List(T)"),
        method("append", 2, "fn(List(T), List(T)) -> List(T)"),
        method("flatten", 1, "fn(List(List(T))) -> List(T)"),
        method("join", 2, "fn(List(String), String) -> String"),
        method("reverse", 1, "fn(List(T)) -> List(T)"),
        function("range", 2, "fn(Int, Int) -> List(Int)"),
        method("each", 2, "fn(List(T), fn(T) -> Unit) -> Unit"),
        method("map", 2, "fn(List(T), fn(T) -> U) -> List(U)"),
        method("filter", 2, "fn(List(T), fn(T) -> Bool) -> List(T)"),
        method("find", 2, "fn(List(T), fn(T) -> Bool) -> Option(T)"),
        method("fold", 3, "fn(List(T), A, fn(A, T) -> A) -> A"),
        method("sort", 2, "fn(List(T), fn(T, T) -> Order) -> List(T)"),
        method("zip", 2, "fn(List(T), List(U)) -> List(Pair(T, U))"),
        method("indexed", 1, "fn(List(T)) -> List(Pair(Int, T))"),
        method("takeWhile", 2, "fn(List(T), fn(T) -> Bool) -> List(T)"),
        method("dropWhile", 2, "fn(List(T), fn(T) -> Bool) -> List(T)"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// The methods of `Net`, a capability (decision 0031): HTTP requests, one function for every
/// method.
pub static NET: Module = Module {
    name: "net",
    functions: &[method(
        "send",
        2,
        "fn(Net, HttpRequest) -> Result(HttpResponse, String)",
    )],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static OPTION: Module = Module {
    name: "option",
    functions: &[
        method("map", 2, "fn(Option(T), fn(T) -> U) -> Option(U)"),
        method("withDefault", 2, "fn(Option(T), T) -> T"),
        method("toResult", 2, "fn(Option(T), E) -> Result(T, E)"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static ORDER: Module = Module {
    name: "order",
    functions: &[],
    constants: &[],
    types: &[Type {
        name: "Order",
        constructors: &[("Less", &[]), ("Equal", &[]), ("Greater", &[])],
        definition: "type Order {\n  pub Less\n  pub Equal\n  pub Greater\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

pub static PAIR: Module = Module {
    name: "pair",
    functions: &[],
    constants: &[],
    types: &[Type {
        name: "Pair",
        constructors: &[("Pair", &["first", "second"])],
        definition: "type Pair(A, B) {\n  pub Pair(first: A, second: B)\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

/// The methods of `Process`, a capability (decision 0030): the exit code and other programs.
pub static PROCESS: Module = Module {
    name: "process",
    functions: &[
        method("setExitCode", 2, "fn(Process, Int) -> Unit"),
        method(
            "run",
            3,
            "fn(Process, String, List(String)) -> Result(ProcessOutput, String)",
        ),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// What `process.run` returns (decision 0030). Any exit code and any text make a valid value, so
/// the constructor is `pub`: a test builds one to check the code that reads it.
pub static PROCESS_OUTPUT: Module = Module {
    name: "processOutput",
    functions: &[],
    constants: &[],
    types: &[Type {
        name: "ProcessOutput",
        constructors: &[(
            "ProcessOutput",
            &["exitCode", "standardOutput", "standardError"],
        )],
        definition: "type ProcessOutput {\n  pub ProcessOutput(exitCode: Int, standardOutput: String, standardError: String)\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

/// The methods of `Random`, a capability (decision 0030).
pub static RANDOM: Module = Module {
    name: "random",
    functions: &[
        method("int", 3, "fn(Random, Int, Int) -> Int"),
        method("float", 1, "fn(Random) -> Float"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// A regular expression (decision 0036). `pattern` is the one way to build a `Regex`: the
/// compiler checks its string literal and embeds the value, so the function is never run. The
/// constructor is private, so a `Regex` only exists if its text was checked.
pub static REGEX: Module = Module {
    name: "regex",
    functions: &[
        function("pattern", 1, "fn(String) -> Regex"),
        method("find", 2, "fn(Regex, String) -> Option(RegexMatch)"),
        method("findAll", 2, "fn(Regex, String) -> List(RegexMatch)"),
        method(
            "replace",
            3,
            "fn(Regex, String, fn(RegexMatch) -> String) -> String",
        ),
        method("split", 2, "fn(Regex, String) -> List(String)"),
    ],
    constants: &[],
    types: &[Type {
        name: "Regex",
        constructors: &[("Regex", &["source"])],
        definition: "type Regex {\n  Regex(source: String)\n}\n",
        public_constructors: false,
    }],
    tests_only: false,
};

/// What `find` and `findAll` return (decision 0036). Every combination of the fields is a valid
/// value, so the constructor is `pub`: a test builds one to check the code that reads it.
pub static REGEX_MATCH: Module = Module {
    name: "regexMatch",
    functions: &[],
    constants: &[],
    types: &[Type {
        name: "RegexMatch",
        constructors: &[("RegexMatch", &["text", "start", "end", "groups"])],
        definition: "type RegexMatch {\n  pub RegexMatch(text: String, start: Int, end: Int, groups: List(Option(String)))\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

/// A document of a kind (`Json`, `Resource`): same cases and reading methods (decision 0024).
pub static RESOURCE: Module = Module {
    name: "resource",
    functions: &[
        function("load", 1, "fn(String) -> Resource"),
        method("decode", 1, "fn(Resource) -> Result(T, String)").data(&["T"]),
        method(
            "field",
            2,
            "fn(Resource, String) -> Result(Resource, String)",
        ),
        method("at", 2, "fn(Resource, Int) -> Result(Resource, String)"),
        method("toInt", 1, "fn(Resource) -> Result(Int, String)"),
        method("toFloat", 1, "fn(Resource) -> Result(Float, String)"),
        method("toString", 1, "fn(Resource) -> Result(String, String)"),
        method("toBool", 1, "fn(Resource) -> Result(Bool, String)"),
        method(
            "toList",
            1,
            "fn(Resource) -> Result(List(Resource), String)",
        ),
    ],
    constants: &[],
    types: &[Type {
        name: "Resource",
        constructors: &[
            ("Null", &[]),
            ("Bool", &["value"]),
            ("Int", &["value"]),
            ("Float", &["value"]),
            ("String", &["value"]),
            ("List", &["items"]),
            ("Object", &["fields"]),
        ],
        definition: "type Resource {\n  Null\n  Bool(value: Bool)\n  Int(value: Int)\n  Float(value: Float)\n  String(value: String)\n  List(items: List(Resource))\n  Object(fields: List(Entry(String, Resource)))\n}\n",
        public_constructors: false,
    }],
    tests_only: false,
};

pub static RESULT: Module = Module {
    name: "result",
    functions: &[
        method("map", 2, "fn(Result(T, E), fn(T) -> U) -> Result(U, E)"),
        method(
            "mapError",
            2,
            "fn(Result(T, E), fn(E) -> F) -> Result(T, F)",
        ),
        method("toOption", 1, "fn(Result(T, E)) -> Option(T)"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static SET: Module = Module {
    name: "set",
    functions: &[
        function("empty", 0, "fn() -> Set(T)"),
        function("fromList", 1, "fn(List(T)) -> Set(T)").comparable(&["T"]),
        method("toList", 1, "fn(Set(T)) -> List(T)"),
        method("has", 2, "fn(Set(T), T) -> Bool").comparable(&["T"]),
        method("insert", 2, "fn(Set(T), T) -> Set(T)").comparable(&["T"]),
        method("remove", 2, "fn(Set(T), T) -> Set(T)").comparable(&["T"]),
        method("union", 2, "fn(Set(T), Set(T)) -> Set(T)").comparable(&["T"]),
        method("intersection", 2, "fn(Set(T), Set(T)) -> Set(T)").comparable(&["T"]),
        method("difference", 2, "fn(Set(T), Set(T)) -> Set(T)").comparable(&["T"]),
        method("length", 1, "fn(Set(T)) -> Int"),
        method("isEmpty", 1, "fn(Set(T)) -> Bool"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static STRING: Module = Module {
    name: "string",
    functions: &[
        method("length", 1, "fn(String) -> Int"),
        method("isEmpty", 1, "fn(String) -> Bool"),
        method("has", 2, "fn(String, String) -> Bool"),
        method("hasPrefix", 2, "fn(String, String) -> Bool"),
        method("hasSuffix", 2, "fn(String, String) -> Bool"),
        method("graphemes", 1, "fn(String) -> List(String)"),
        method("at", 2, "fn(String, Int) -> Option(String)"),
        method("slice", 3, "fn(String, Int, Int) -> String"),
        method("split", 2, "fn(String, String) -> List(String)"),
        method("trim", 1, "fn(String) -> String"),
        method("uppercase", 1, "fn(String) -> String"),
        method("lowercase", 1, "fn(String) -> String"),
        method("replace", 3, "fn(String, String, String) -> String"),
        method("padStart", 3, "fn(String, Int, String) -> String"),
        method("padEnd", 3, "fn(String, Int, String) -> String"),
        method("toInt", 1, "fn(String) -> Result(Int, String)"),
        method("toFloat", 1, "fn(String) -> Result(Float, String)"),
        method("compare", 2, "fn(String, String) -> Order"),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static TEST: Module = Module {
    name: "test",
    functions: &[
        function("equal", 2, "fn(T, T) -> Result(Unit, String)").comparable(&["T"]),
        function("console", 1, "fn(List(String)) -> Console"),
        function("files", 1, "fn(List(Entry(String, String))) -> Files"),
        function(
            "env",
            2,
            "fn(List(String), List(Entry(String, String))) -> Env",
        ),
        function("clock", 2, "fn(Instant, Zone) -> Clock"),
        function("random", 2, "fn(List(Int), List(Float)) -> Random"),
        function(
            "process",
            1,
            "fn(List(Entry(List(String), Result(ProcessOutput, String)))) -> Process",
        ),
        function(
            "net",
            1,
            "fn(List(Entry(HttpRequest, Result(HttpResponse, String)))) -> Net",
        ),
        function("output", 1, "fn(Console) -> List(String)"),
        function("errorOutput", 1, "fn(Console) -> List(String)"),
        function("exitCode", 1, "fn(Process) -> Option(Int)"),
    ],
    constants: &[],
    types: &[],
    tests_only: true,
};

pub static TIME: Module = Module {
    name: "time",
    functions: &[
        function("new", 3, "fn(Int, Int, Int) -> Result(Time, String)"),
        function("fromString", 1, "fn(String) -> Result(Time, String)"),
        method("toString", 1, "fn(Time) -> String"),
        method("compare", 2, "fn(Time, Time) -> Order"),
    ],
    constants: &[],
    types: &[Type {
        name: "Time",
        constructors: &[("Time", &["hour", "minute", "second", "nanosecond"])],
        definition: "type Time {\n  Time(hour: Int, minute: Int, second: Int, nanosecond: Int)\n}\n",
        public_constructors: false,
    }],
    tests_only: false,
};

pub static WEEKDAY: Module = Module {
    name: "weekday",
    functions: &[method("toString", 1, "fn(Weekday) -> String")],
    constants: &[],
    types: &[Type {
        name: "Weekday",
        constructors: &[
            ("Monday", &[]),
            ("Tuesday", &[]),
            ("Wednesday", &[]),
            ("Thursday", &[]),
            ("Friday", &[]),
            ("Saturday", &[]),
            ("Sunday", &[]),
        ],
        definition: "type Weekday {\n  pub Monday\n  pub Tuesday\n  pub Wednesday\n  pub Thursday\n  pub Friday\n  pub Saturday\n  pub Sunday\n}\n",
        public_constructors: true,
    }],
    tests_only: false,
};

pub static ZONE: Module = Module {
    name: "zone",
    functions: &[function(
        "fromString",
        1,
        "fn(String) -> Result(Zone, String)",
    )],
    constants: &[Constant {
        name: "utc",
        ty: "Zone",
    }],
    types: &[Type {
        name: "Zone",
        constructors: &[("Zone", &["name"])],
        definition: "type Zone {\n  Zone(name: String)\n}\n",
        public_constructors: false,
    }],
    tests_only: false,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_are_sorted_and_unique() {
        let names: Vec<&str> = MODULES.iter().map(|module| module.name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(names, sorted);
        assert!(module("list").is_some());
        assert!(module("resource").is_some());
        assert!(module("yaml").is_none());
    }
}
