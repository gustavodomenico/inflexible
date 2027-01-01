//! `regexMatch`: the `RegexMatch` record that `regex` functions return (decision 0036, SPEC
//! 13.2). `find` and `findAll` build it.

use crate::native::{NativeModule, NativeType};

const TYPE: &str = "RegexMatch";
const FIELDS: &[&str] = &["text", "start", "end", "groups"];

pub static MODULE: NativeModule = NativeModule {
    name: "regexMatch",
    functions: &[],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(TYPE, FIELDS)],
    }],
    tests_only: false,
};
