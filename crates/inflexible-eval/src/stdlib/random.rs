//! `random`: the methods of `Random`, pseudo-random numbers from the generator of the
//! [`Host`](crate::host::Host) (decision 0030, SPEC 13.2). The CLI seeds it from the operating
//! system; the examples use a fixed seed, so their results never change; the
//! playground uses a seed from the browser; a test builds its own with `test::random`
//! (decision 0032).

use super::capability::expect;
use super::{method, take};
use crate::fake::fake_id;
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "random",
    functions: &[
        method("random", "int", 3, int),
        method("random", "float", 1, float),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

/// An `Int` from `start` up to `end`, the end excluded (as in `list::range`), each equally
/// likely; an empty range is a fatal error (SPEC 7.3).
fn int(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [random, start, end] = take(args)?;
    expect(&random, "Random")?;
    let (start, end) = (start.as_int()?, end.as_int()?);
    let empty = || {
        Fatal::new(format!(
            "empty range: random.int({start}, {end}) has no numbers; the end must be greater than the start"
        ))
    };
    if end <= start {
        return Err(empty());
    }
    match fake_id(&random) {
        Some(id) => Ok(Value::int(ctx.fakes().random_of(id)?.int(start, end)?)),
        None => ctx
            .host()
            .random()
            .int(start, end)
            .map(Value::int)
            .ok_or_else(empty),
    }
}

/// A `Float` from 0.0 up to 1.0, 1.0 excluded.
fn float(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [random] = take(args)?;
    expect(&random, "Random")?;
    match fake_id(&random) {
        Some(id) => Ok(Value::finite(ctx.fakes().random_of(id)?.float()?)),
        None => Ok(Value::finite(ctx.host().random().float())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::{FIXED_SEED, Generator};
    use crate::stdlib::capability::capability;
    use crate::stdlib::testing::{TestContext, call_in, int as int_value};

    #[test]
    fn ints_follow_the_seed_and_stay_in_the_range() {
        let mut ctx = TestContext::default();
        let mut reference = Generator::from_seed(FIXED_SEED);
        for _ in 0..50 {
            let rolled = call_in(
                &mut ctx,
                &MODULE,
                "int",
                vec![capability("Random"), int_value(1), int_value(7)],
            )
            .expect("a number");
            let expected = reference.int(&1.into(), &7.into()).expect("not empty");
            assert_eq!(rolled, Value::int(expected));
        }
    }

    #[test]
    fn an_empty_range_is_fatal() {
        let mut ctx = TestContext::default();
        let result = call_in(
            &mut ctx,
            &MODULE,
            "int",
            vec![capability("Random"), int_value(6), int_value(6)],
        );
        assert_eq!(
            result.map_err(|fatal| fatal.message),
            Err(
                "empty range: random.int(6, 6) has no numbers; the end must be greater than the start"
                    .to_string()
            )
        );
    }

    #[test]
    fn floats_are_below_one() {
        let mut ctx = TestContext::default();
        for _ in 0..100 {
            match call_in(&mut ctx, &MODULE, "float", vec![capability("Random")]) {
                Ok(Value::Float(x)) => assert!((0.0..1.0).contains(&x), "{x}"),
                other => panic!("expected a Float, got {other:?}"),
            }
        }
        assert!(call_in(&mut ctx, &MODULE, "float", vec![capability("Clock")]).is_err());
    }
}
