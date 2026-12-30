//! `clock`: the current instant and time zone, read from the [`Host`](crate::host::Host)
//! (decision 0017, SPEC 13.2). The CLI reads the system's clock, the playground the browser's,
//! and tests a fixed one.

use super::{instant, native, take, zone};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "clock",
    functions: &[
        native("clock", "now", 0, now),
        native("clock", "zone", 0, zone),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn now(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [] = take(args)?;
    instant::make(ctx.host().now())
}

fn zone(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [] = take(args)?;
    Ok(zone::named_or_utc(&ctx.host().zone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{TestContext, call_in};

    #[test]
    fn the_buffered_host_has_a_fixed_clock_in_utc() {
        let mut ctx = TestContext::default();
        assert_eq!(
            call_in(&mut ctx, &MODULE, "now", vec![]).map(|now| now.show()),
            Ok("Instant(nanoseconds: 946_684_800_000_000_000)".to_string())
        );
        assert_eq!(
            call_in(&mut ctx, &MODULE, "zone", vec![]).map(|zone| zone.show()),
            Ok("Zone(name: \"UTC\")".to_string())
        );
    }
}
