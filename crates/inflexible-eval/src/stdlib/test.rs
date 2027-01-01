//! `test`: assertions and fake capabilities for test files; only usable inside `tests/`
//! (SPEC 12.2, 13.2, decision 0032).

use num_bigint::BigInt;

use super::capability::expect;
use super::{entry, http_request, native, take};
use crate::fake::fake_id;
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "test",
    functions: &[
        native("test", "equal", 2, equal),
        native("test", "console", 1, console),
        native("test", "files", 1, files),
        native("test", "env", 2, env),
        native("test", "clock", 2, clock),
        native("test", "random", 2, random),
        native("test", "process", 1, process),
        native("test", "net", 1, net),
        native("test", "output", 1, output),
        native("test", "errorOutput", 1, error_output),
        native("test", "exitCode", 1, exit_code),
    ],
    constants: &[],
    types: &[],
    tests_only: true,
};

/// `Ok(Unit)` when the values are equal, otherwise `Err` describing both.
fn equal(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [actual, expected] = take(args)?;
    if actual == expected {
        Ok(Value::ok(Value::unit()))
    } else {
        let message = format!("expected {}, found {}", expected.show(), actual.show());
        Ok(Value::err(Value::string(message)))
    }
}

fn strings(list: &Value) -> Result<Vec<String>, Fatal> {
    list.as_list()?
        .iter()
        .map(|item| item.as_str().map(str::to_string))
        .collect()
}

/// The keys and values of a list of `Entry`, in order.
fn pairs(list: &Value) -> Result<Vec<(&Value, &Value)>, Fatal> {
    list.as_list()?.iter().map(entry::parts).collect()
}

fn string_pairs(list: &Value) -> Result<Vec<(String, String)>, Fatal> {
    pairs(list)?
        .into_iter()
        .map(|(key, value)| Ok((key.as_str()?.to_string(), value.as_str()?.to_string())))
        .collect()
}

/// A console whose `readLine` gives the lines of `input`, then `None`.
fn console(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [input] = take(args)?;
    Ok(ctx.fakes().console(strings(&input)?))
}

/// Files with those paths and contents, and no others.
fn files(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [files] = take(args)?;
    ctx.fakes().files(string_pairs(&files)?)
}

/// Exactly those arguments and variables.
fn env(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [arguments, variables] = take(args)?;
    ctx.fakes()
        .env(strings(&arguments)?, string_pairs(&variables)?)
}

/// A clock that always says `now` and `zone`.
fn clock(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [now, zone] = take(args)?;
    Ok(ctx.fakes().clock(now, zone))
}

/// The numbers to hand out, one per call.
fn random(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [ints, floats] = take(args)?;
    let ints = ints
        .as_list()?
        .iter()
        .map(|n| n.as_int().cloned())
        .collect::<Result<Vec<BigInt>, Fatal>>()?;
    let floats = floats
        .as_list()?
        .iter()
        .map(Value::as_float)
        .collect::<Result<Vec<f64>, Fatal>>()?;
    Ok(ctx.fakes().random(ints, floats))
}

/// The programs it may run and what each gives.
fn process(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [runs] = take(args)?;
    let runs = pairs(&runs)?
        .into_iter()
        .map(|(command, answer)| Ok((strings(command)?, answer.clone())))
        .collect::<Result<Vec<_>, Fatal>>()?;
    Ok(ctx.fakes().process(runs))
}

/// The requests it expects and what each gives.
fn net(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [exchanges] = take(args)?;
    let exchanges = pairs(&exchanges)?
        .into_iter()
        .map(|(request, answer)| Ok((http_request::read(request)?, answer.clone())))
        .collect::<Result<Vec<_>, Fatal>>()?;
    Ok(ctx.fakes().net(exchanges))
}

fn fake_of(value: &Value, type_name: &str) -> Result<usize, Fatal> {
    expect(value, type_name)?;
    fake_id(value).ok_or_else(|| Fatal::type_error(format!("expected a fake {type_name}")))
}

fn text_list(lines: &[String]) -> Value {
    Value::List(
        lines
            .iter()
            .map(|line| Value::string(line.as_str()))
            .collect(),
    )
}

/// What was passed to `console.print`, one item per call.
fn output(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [console] = take(args)?;
    let id = fake_of(&console, "Console")?;
    Ok(text_list(ctx.fakes().console_of(id)?.output()))
}

/// What was passed to `console.printError`, one item per call.
fn error_output(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [console] = take(args)?;
    let id = fake_of(&console, "Console")?;
    Ok(text_list(ctx.fakes().console_of(id)?.errors()))
}

/// The last code given to `process.setExitCode`, or `None`.
fn exit_code(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [process] = take(args)?;
    let id = fake_of(&process, "Process")?;
    let code = ctx.fakes().process_of(id)?.exit_code();
    Ok(Value::option(code.map(|code| Value::int(i64::from(code)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, int, ints, string};

    #[test]
    fn equal_values_pass() {
        assert_eq!(
            call(&MODULE, "equal", vec![ints(&[1, 2]), ints(&[1, 2])]),
            Ok(Value::ok(Value::unit()))
        );
        assert!(MODULE.tests_only);
    }

    #[test]
    fn different_values_explain_the_failure() {
        assert_eq!(
            call(&MODULE, "equal", vec![int(12_345), int(3)]),
            Ok(Value::err(string("expected 3, found 12_345")))
        );
        assert_eq!(
            call(
                &MODULE,
                "equal",
                vec![string("a"), Value::some(string("b"))]
            ),
            Ok(Value::err(string("expected Some(\"b\"), found \"a\"")))
        );
    }
}
