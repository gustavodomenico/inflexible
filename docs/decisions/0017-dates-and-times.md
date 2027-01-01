# 0017. Dates and times: one type per concept, explicit time zones

- Status: accepted; the clock as a free function was replaced by [0027](0027-effects-and-resources.md)
  (`clock.now()` and `clock.zone()` on a `Clock`, which `main` asks for since
  [0029](0029-leaner-syntax.md)); `zone::fromName` was
  later renamed `zone::fromString`, since after `from` the rest of a name is a type (SPEC 3.4),
  and it accepts only the exact name of the database, not other capitalizations
- Date: 2026-12-30

## Context

Programs need the current time, calendar dates, times of day and durations. Most date bugs come
from one type standing for several things: a moment on the timeline ("the order was placed at
13:05 UTC"), a calendar date with no time zone ("birthday on December 30") and a wall-clock time
with no date ("the shop opens at 09:00"). Turning one into another always needs a time zone, and
libraries that hide it (a "local" default, a `DateTime` that may or may not carry a zone) make
the same code give different answers on different machines.

## Decision

- **One type per concept, one module per type** (SPEC 4.1):

  | Module | Type | Meaning | Fields |
  |---|---|---|---|
  | `instant` | `Instant` | a point on the timeline | `nanoseconds` since 1970-01-01T00:00:00Z |
  | `date` | `Date` | a calendar date, no zone | `year`, `month` (1 to 12), `day` |
  | `time` | `Time` | a time of day, no date | `hour`, `minute`, `second`, `nanosecond` |
  | `duration` | `Duration` | an exact amount of time | `nanoseconds` |
  | `zone` | `Zone` | an IANA time zone (`America/Sao_Paulo`) | `name` |
  | `weekday` | `Weekday` | `Monday` ... `Sunday` | |
  | `clock` | none | reading the clock (an effect) | |

  Fields can be read and matched anywhere. Values are only built by the module's functions, which
  validate them, as for project types (SPEC 4.6).
- **No `DateTime`.** Something that happens at a moment is an `Instant`; its local date and time
  come from it with a zone: `now.toDate(zone)`, `now.toTime(zone)`. Going back is
  `date.at(time, zone)`.
- **Every conversion between the timeline and the calendar takes a `Zone`.** There is no
  implicit local zone; the machine's zone is a value you ask for: `clock::zone()`.
- **Months are `Int` (1 to 12)**, so month arithmetic stays plain arithmetic. Days of the week
  are a type, `Weekday`, since they have no arithmetic and are matched by name.
- **Functions** (methods per decision 0015):
  - construction, validated: `date::new(year, month, day)`, `time::new(hour, minute, second)`,
    `zone::fromName(name)`, all returning `Result(_, String)`; `zone::utc` is a constant;
  - durations: `duration::milliseconds(n)`, `duration::seconds(n)`, `duration::minutes(n)`,
    `duration::hours(n)`. There is no `duration::days`: a calendar day is not always 24 hours,
    so days belong to `Date`;
  - `instant`: `add(duration)`, `until(other) -> Duration`, `toDate(zone)`, `toTime(zone)`;
  - `date`: `addDays(n)`, `addMonths(n)`, `daysUntil(other) -> Int`, `weekday()`,
    `at(time, zone) -> Instant`;
  - `duration`: `add(other)`;
  - `compare` on `Instant`, `Date`, `Time` and `Duration`, returning `Order` (SPEC 3.5);
  - `clock::now() -> Instant`, `clock::zone() -> Zone`. There is no `today()`: it is
    `clock::now().toDate(zone)` (SPEC 13.1, rule 7).
- **Text is ISO 8601 only.** `toString` gives `2026-12-30`, `09:30:00`,
  `2026-12-30T12:05:00Z` (UTC, with a fraction only when there is one) and `PT1H30M`.
  `date::fromString`, `time::fromString` and `instant::fromString` read the same forms (an
  instant may carry an offset, `-03:00`) and return `Result(_, String)`; they live in the target
  module, as rule 3.4 says for a source module that is not yours. Other formats, month names and
  localized text wait for the open question on localization (ROADMAP).
- **Calendar rules.** The proleptic Gregorian calendar, years 1 to 9999. `addMonths` clamps to the
  last valid day: January 31 plus one month is February 28 (29 in a leap year). Leap seconds do
  not exist, as in Unix time. When `date.at(time, zone)` names a local time that a daylight
  saving change skips, the result moves forward by the length of the gap; when the local time
  happens twice, it is the earlier one. An `Instant` goes from 0001-01-01T00:00:00Z to
  9999-12-30T22:00:00.999999999Z, where `jiff` timestamps end (still a date of year 9999 in every
  zone), a little short of the end of year 9999. Arithmetic whose result leaves years 1 to 9999
  (`addDays`, `addMonths`, `add`) is a fatal error, like division by zero (SPEC 7.3): no
  real program reaches it, and a `Result` on every addition would make the common case noisy.
- **The clock is part of the host** (decision 0014). The CLI reads the system clock and zone;
  the playground reads the browser's (`Date.now()`, millisecond precision, and the browser's
  zone). `inflexible test` gives every test the same clock, 2000-01-01T00:00:00Z in UTC, so no
  test depends on when it runs.
- **Implementation** on the Rust crate `jiff`, with the IANA time zone database embedded in the
  WebAssembly build, where no system database exists.

## Alternatives considered

- **A single `DateTime` type with an optional zone**: one type for three concepts, and the
  question "which zone?" answered by a default instead of by the code.
- **UTC and fixed offsets only** (`-03:00`): smaller, but wrong across daylight saving changes,
  which is exactly where date code breaks.
- **A `Month` type** (`January` ... `December`): explicit, but every month calculation would
  convert back and forth to `Int`.
- **Date literals** (`@2026-12-30`): new syntax for something `date::new` already does.
- **Custom formats** (`format(d, "dd/MM/yyyy")`): a format mini-language is a second language;
  interpolation with the fields covers it until localization is designed.
- **`subtract`, `isBefore`, `addYears`, `duration::days`**: combinations of other functions or
  sources of ambiguity (rule 13.1.7).

## Consequences

- `Instant`, `Date`, `Time`, `Duration`, `Zone` and `Weekday` become stdlib type names, so a
  project cannot declare types with those names (decision 0015).
- Code that shows a date to a person always names the zone, which makes the zone a visible
  decision in reviews.
- The playground's WebAssembly module grows by the time zone database.
- The type checker (M5) will check that zones are passed where the signatures ask for them; until
  then a wrong argument is a fatal runtime error, like for the rest of the stdlib.
