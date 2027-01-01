//! `processOutput`: the `ProcessOutput` record that `process.run` returns (decision 0030,
//! SPEC 13.2).

use crate::host::ProcessOutput;
use crate::native::{NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "ProcessOutput";
const CONSTRUCTOR: &str = "ProcessOutput";
const FIELDS: &[&str] = &["exitCode", "standardOutput", "standardError"];

pub static MODULE: NativeModule = NativeModule {
    name: "processOutput",
    functions: &[],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(CONSTRUCTOR, FIELDS)],
    }],
    tests_only: false,
};

/// `ProcessOutput(exitCode: ..., standardOutput: ..., standardError: ...)`.
pub fn make(output: ProcessOutput) -> Value {
    Value::data(
        TYPE,
        CONSTRUCTOR,
        FIELDS,
        vec![
            Value::int(output.exit_code),
            Value::string(output.standard_output),
            Value::string(output.standard_error),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn make_builds_the_record() {
        let value = make(ProcessOutput {
            exit_code: 1,
            standard_output: "out".to_string(),
            standard_error: "err".to_string(),
        });
        assert_eq!(
            value.show(),
            "ProcessOutput(exitCode: 1, standardOutput: \"out\", standardError: \"err\")"
        );
    }
}
