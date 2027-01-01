//! `process`: the methods of `Process`, the exit code of the program and running other
//! programs, through the [`Host`](crate::host::Host) (decision 0030, SPEC 13.2).

use num_traits::ToPrimitive;

use super::capability::expect;
use super::{method, process_output, take};
use crate::fake::fake_id;
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "process",
    functions: &[
        method("process", "setExitCode", 2, set_exit_code),
        method("process", "run", 3, run),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// Sets the code the process exits with when the program ends; the last one set wins. A code
/// outside 0 to 255, the codes every operating system can report, is a fatal error (SPEC 7.3).
fn set_exit_code(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [process, code] = take(args)?;
    expect(&process, "Process")?;
    let code = code.as_int()?;
    let Some(code) = code.to_u8() else {
        return Err(Fatal::new(format!(
            "exit code must be between 0 and 255, found {code}"
        )));
    };
    match fake_id(&process) {
        Some(id) => ctx.fakes().process_of(id)?.set_exit_code(code),
        None => ctx.host().set_exit_code(code),
    }
    Ok(Value::unit())
}

/// Runs `command` with `args` (no shell: each argument reaches the program as it is) and waits
/// for it. `Ok` with its exit code and output when it ran, whatever the code; `Err` when it
/// could not run at all.
fn run(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [process, command, arguments] = take(args)?;
    expect(&process, "Process")?;
    let command = command.as_str()?;
    let arguments = arguments
        .as_list()?
        .iter()
        .map(|argument| argument.as_str().map(str::to_string))
        .collect::<Result<Vec<String>, Fatal>>()?;
    if let Some(id) = fake_id(&process) {
        let mut line = vec![command.to_string()];
        line.extend(arguments);
        return ctx.fakes().process_of(id)?.run(&line);
    }
    Ok(match ctx.host().run_process(command, &arguments) {
        Ok(output) => Value::ok(process_output::make(output)),
        Err(message) => Value::err(Value::string(message)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::capability::capability;
    use crate::stdlib::testing::{TestContext, call_in, int, string, strings};

    #[test]
    fn the_last_exit_code_set_wins() {
        let mut ctx = TestContext::default();
        for code in [3, 0, 255] {
            assert_eq!(
                call_in(
                    &mut ctx,
                    &MODULE,
                    "setExitCode",
                    vec![capability("Process"), int(code)]
                ),
                Ok(Value::unit())
            );
        }
        assert_eq!(ctx.host.exit_code, 255);
    }

    #[test]
    fn exit_codes_outside_a_byte_are_fatal() {
        let mut ctx = TestContext::default();
        for (code, text) in [(256, "256"), (-1, "-1")] {
            let result = call_in(
                &mut ctx,
                &MODULE,
                "setExitCode",
                vec![capability("Process"), int(code)],
            );
            assert_eq!(
                result.map_err(|fatal| fatal.message),
                Err(format!("exit code must be between 0 and 255, found {text}"))
            );
        }
        assert_eq!(ctx.host.exit_code, 0);
    }

    #[test]
    fn tests_cannot_run_programs() {
        let mut ctx = TestContext::default();
        let result = call_in(
            &mut ctx,
            &MODULE,
            "run",
            vec![capability("Process"), string("git"), strings(&["status"])],
        );
        assert_eq!(
            result,
            Ok(Value::err(string(
                "cannot run git: tests cannot run other programs"
            )))
        );
    }
}
