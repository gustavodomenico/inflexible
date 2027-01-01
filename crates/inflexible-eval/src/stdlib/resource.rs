//! `resource`: YAML files embedded in the program (decision 0024, SPEC 13.2).
//!
//! `load` is not run: the compiler reads the file, checks it and replaces the call with the
//! `Resource` value it holds (`inflexible_types`, the resolver), so loading cannot fail at run
//! time. What the interpreter runs are the reading methods, shared with `json`, and `decode`,
//! which it runs itself because it needs the type at the call (see `decode`).

use super::document;
use super::{method, native};
use crate::native::{NativeModule, NativeType};

pub static MODULE: NativeModule = NativeModule {
    name: "resource",
    functions: &[
        native("resource", "load", 1, super::decode::unreachable),
        method("resource", "decode", 1, super::decode::unreachable),
        method("resource", "field", 2, document::field),
        method("resource", "at", 2, document::at),
        method("resource", "toInt", 1, document::to_int),
        method("resource", "toFloat", 1, document::to_float),
        method("resource", "toString", 1, document::to_string),
        method("resource", "toBool", 1, document::to_bool),
        method("resource", "toList", 1, document::to_list),
    ],
    constants: &[],
    types: &[NativeType {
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
    }],
    tests_only: false,
};
