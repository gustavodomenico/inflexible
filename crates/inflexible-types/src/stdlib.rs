//! The interface of the standard library (SPEC 13): every module with the names of its
//! functions, constants and types, and the prelude types (SPEC 3.1).
//!
//! Resolution only needs to know what exists, not how it runs, so the declarations live here
//! and the implementations live in the interpreter (`inflexible-eval`). The interpreter's tables
//! list the same modules, functions and constants in the same order, so the IR can refer to a
//! native by its indices ([`NativeId`](crate::ir::NativeId)); a test in `inflexible-eval` checks
//! that the two stay identical.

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
}

/// A type defined by the prelude or by a stdlib module, such as `order::Order`.
#[derive(Debug)]
pub struct Type {
    pub name: &'static str,
    /// Constructors with their field names, such as `("Entry", &["key", "value"])`.
    pub constructors: &'static [(&'static str, &'static [&'static str])],
}

#[derive(Debug)]
pub struct Module {
    /// The import name, such as `list`.
    pub name: &'static str,
    pub functions: &'static [Function],
    /// Constant names, such as `pi`.
    pub constants: &'static [&'static str],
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
        self.constants.iter().position(|constant| *constant == name)
    }
}

/// Every stdlib module, in alphabetical order.
pub static MODULES: &[&Module] = &[
    &CLOCK, &DATE, &DICT, &DURATION, &ENTRY, &ENV, &FILE, &FLOAT, &INSTANT, &INT, &IO, &LIST,
    &OPTION, &ORDER, &RESULT, &SET, &STRING, &TEST, &TIME, &WEEKDAY, &ZONE,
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

/// Types available everywhere without import (SPEC 3.1). The interpreter builds `Some`, `Ok`
/// and `Err` values with these field names.
pub const PRELUDE_TYPES: &[Type] = &[
    Type {
        name: "Bool",
        constructors: &[("True", &[]), ("False", &[])],
    },
    Type {
        name: "Unit",
        constructors: &[("Unit", &[])],
    },
    Type {
        name: "Option",
        constructors: &[("Some", &["value"]), ("None", &[])],
    },
    Type {
        name: "Result",
        constructors: &[("Ok", &["value"]), ("Err", &["error"])],
    },
];

/// A function called as `module::name(...)`.
const fn function(name: &'static str, arity: usize) -> Function {
    Function {
        name,
        arity,
        method: false,
    }
}

/// A function whose first parameter is the module's type, called as `receiver.name(...)`
/// (decision 0015). `arity` counts the receiver.
const fn method(name: &'static str, arity: usize) -> Function {
    Function {
        name,
        arity,
        method: true,
    }
}

pub static CLOCK: Module = Module {
    name: "clock",
    functions: &[function("now", 0), function("zone", 0)],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static DATE: Module = Module {
    name: "date",
    functions: &[
        function("new", 3),
        function("fromString", 1),
        method("toString", 1),
        method("addDays", 2),
        method("addMonths", 2),
        method("daysUntil", 2),
        method("weekday", 1),
        method("at", 3),
        method("compare", 2),
    ],
    constants: &[],
    types: &[Type {
        name: "Date",
        constructors: &[("Date", &["year", "month", "day"])],
    }],
    tests_only: false,
};

pub static DICT: Module = Module {
    name: "dict",
    functions: &[
        function("empty", 0),
        function("fromList", 1),
        method("toList", 1),
        method("get", 2),
        method("has", 2),
        method("insert", 3),
        method("remove", 2),
        method("keys", 1),
        method("values", 1),
        method("length", 1),
        method("isEmpty", 1),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static DURATION: Module = Module {
    name: "duration",
    functions: &[
        function("milliseconds", 1),
        function("seconds", 1),
        function("minutes", 1),
        function("hours", 1),
        method("toString", 1),
        method("add", 2),
        method("compare", 2),
    ],
    constants: &[],
    types: &[Type {
        name: "Duration",
        constructors: &[("Duration", &["nanoseconds"])],
    }],
    tests_only: false,
};

pub static ENTRY: Module = Module {
    name: "entry",
    functions: &[function("new", 2)],
    constants: &[],
    types: &[Type {
        name: "Entry",
        constructors: &[("Entry", &["key", "value"])],
    }],
    tests_only: false,
};

pub static ENV: Module = Module {
    name: "env",
    functions: &[function("args", 0), function("variable", 1)],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static FILE: Module = Module {
    name: "file",
    functions: &[function("read", 1), function("write", 2)],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static FLOAT: Module = Module {
    name: "float",
    functions: &[
        method("toString", 1),
        method("truncate", 1),
        method("round", 1),
        method("floor", 1),
        method("ceiling", 1),
        method("absolute", 1),
        method("min", 2),
        method("max", 2),
        method("squareRoot", 1),
        method("compare", 2),
    ],
    constants: &["pi"],
    types: &[],
    tests_only: false,
};

pub static INSTANT: Module = Module {
    name: "instant",
    functions: &[
        function("fromString", 1),
        method("toString", 1),
        method("add", 2),
        method("until", 2),
        method("toDate", 2),
        method("toTime", 2),
        method("compare", 2),
    ],
    constants: &[],
    types: &[Type {
        name: "Instant",
        constructors: &[("Instant", &["nanoseconds"])],
    }],
    tests_only: false,
};

pub static INT: Module = Module {
    name: "int",
    functions: &[
        method("toString", 1),
        method("toFloat", 1),
        method("absolute", 1),
        method("min", 2),
        method("max", 2),
        method("power", 2),
        method("compare", 2),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static IO: Module = Module {
    name: "io",
    functions: &[function("print", 1), function("readLine", 0)],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static LIST: Module = Module {
    name: "list",
    functions: &[
        method("length", 1),
        method("isEmpty", 1),
        method("has", 2),
        method("at", 2),
        method("update", 3),
        method("slice", 3),
        method("append", 2),
        method("flatten", 1),
        method("join", 2),
        method("reverse", 1),
        function("range", 2),
        method("each", 2),
        method("map", 2),
        method("filter", 2),
        method("find", 2),
        method("fold", 3),
        method("sort", 2),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static OPTION: Module = Module {
    name: "option",
    functions: &[
        method("isSome", 1),
        method("map", 2),
        method("withDefault", 2),
        method("toResult", 2),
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
    }],
    tests_only: false,
};

pub static RESULT: Module = Module {
    name: "result",
    functions: &[
        method("isOk", 1),
        method("map", 2),
        method("mapError", 2),
        method("withDefault", 2),
        method("toOption", 1),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static SET: Module = Module {
    name: "set",
    functions: &[
        function("empty", 0),
        function("fromList", 1),
        method("toList", 1),
        method("has", 2),
        method("insert", 2),
        method("remove", 2),
        method("union", 2),
        method("intersection", 2),
        method("difference", 2),
        method("length", 1),
        method("isEmpty", 1),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static STRING: Module = Module {
    name: "string",
    functions: &[
        method("length", 1),
        method("isEmpty", 1),
        method("has", 2),
        method("hasPrefix", 2),
        method("hasSuffix", 2),
        method("graphemes", 1),
        method("at", 2),
        method("slice", 3),
        method("split", 2),
        method("trim", 1),
        method("uppercase", 1),
        method("lowercase", 1),
        method("replace", 3),
        method("toInt", 1),
        method("toFloat", 1),
        method("compare", 2),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

pub static TEST: Module = Module {
    name: "test",
    functions: &[function("equal", 2)],
    constants: &[],
    types: &[],
    tests_only: true,
};

pub static TIME: Module = Module {
    name: "time",
    functions: &[
        function("new", 3),
        function("fromString", 1),
        method("toString", 1),
        method("compare", 2),
    ],
    constants: &[],
    types: &[Type {
        name: "Time",
        constructors: &[("Time", &["hour", "minute", "second", "nanosecond"])],
    }],
    tests_only: false,
};

pub static WEEKDAY: Module = Module {
    name: "weekday",
    functions: &[],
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
    }],
    tests_only: false,
};

pub static ZONE: Module = Module {
    name: "zone",
    functions: &[function("fromName", 1)],
    constants: &["utc"],
    types: &[Type {
        name: "Zone",
        constructors: &[("Zone", &["name"])],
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
        assert!(module("resource").is_none());
    }
}
