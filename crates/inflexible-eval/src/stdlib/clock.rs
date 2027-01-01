//! `clock`: the methods of `Clock`, the current instant and time zone, read from the
//! [`Host`](crate::host::Host) (decisions 0017 and 0027, SPEC 13.2). The CLI reads the system's
//! clock, the playground the browser's, and tests a fixed one.

use super::capability::expect;
use super::{instant, method, take, zone};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "clock",
    functions: &[
        method("clock", "now", 1, now),
        method("clock", "zone", 1, zone),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn now(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [clock] = take(args)?;
    expect(&clock, "Clock")?;
    instant::make(ctx.host().now())
}

fn zone(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [clock] = take(args)?;
    expect(&clock, "Clock")?;
    Ok(zone::named_or_utc(&ctx.host().zone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::capability::capability;
    use crate::stdlib::testing::{TestContext, call_in};

    #[test]
    fn the_buffered_host_has_a_fixed_clock_in_utc() {
        let mut ctx = TestContext::default();
        assert_eq!(
            call_in(&mut ctx, &MODULE, "now", vec![capability("Clock")]).map(|now| now.show()),
            Ok("Instant(nanoseconds: 946_684_800_000_000_000)".to_string())
        );
        assert_eq!(
            call_in(&mut ctx, &MODULE, "zone", vec![capability("Clock")]).map(|zone| zone.show()),
            Ok("Zone(name: \"UTC\")".to_string())
        );
    }
}
