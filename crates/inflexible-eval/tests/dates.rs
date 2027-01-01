//! Dates and times (decision 0017) through the interpreter: method calls on the new stdlib
//! types, matching `Weekday`, reading fields, the fixed clock of the buffered host and the fatal
//! error of arithmetic out of range.

use std::collections::BTreeMap;

use inflexible_eval::{BufferedHost, Fatal, RunOptions, load, run_main};

fn run(source: &str) -> (String, Result<(), Fatal>) {
    let files: BTreeMap<String, String> =
        BTreeMap::from([("main.ifx".to_string(), source.to_string())]);
    let program = match load("main.ifx", &files) {
        Ok(program) => program,
        Err(errors) => {
            let messages: Vec<&str> = errors
                .iter()
                .flat_map(|file| file.diagnostics.iter().map(|d| d.message.as_str()))
                .collect();
            panic!("unexpected errors: {messages:?}");
        }
    };
    let mut host = BufferedHost::default();
    let result = run_main(&program, &mut host, &RunOptions::default());
    (host.output, result)
}

fn output(source: &str) -> String {
    let (output, result) = run(source);
    assert_eq!(result, Ok(()), "output so far:\n{output}");
    output
}

fn errors(source: &str) -> Vec<String> {
    let files: BTreeMap<String, String> =
        BTreeMap::from([("main.ifx".to_string(), source.to_string())]);
    match load("main.ifx", &files) {
        Ok(_) => panic!("expected errors"),
        Err(errors) => errors
            .iter()
            .flat_map(|file| file.diagnostics.iter().map(|d| d.message.clone()))
            .collect(),
    }
}

#[test]
fn dates_use_the_method_form() {
    let source = "\
import date

pub fn main(system: System) -> Unit {
  let console = system.console()
  match date::new(2026, 1, 31) {
    Ok(d) -> show(console, d)
    Err(reason) -> console.print(reason)
  }
  match date::new(2026, 13, 1) {
    Ok(d) -> show(console, d)
    Err(reason) -> console.print(reason)
  }
}

fn show(console: Console, d: Date) -> Unit {
  let next = d.addMonths(1)
  console.print(next.toString())
  console.print(d.daysUntil(next).toString())
  console.print(\"{next.year.toString()}/{next.month.toString()}/{next.day.toString()}\")
  console.print(d.addDays(-31).toString())
}
";
    assert_eq!(
        output(source),
        "2026-02-28\n28\n2026/2/28\n2025-12-31\nmonth must be between 1 and 12, found 13\n"
    );
}

#[test]
fn weekdays_are_matched_by_name() {
    let source = "\
import date
import weekday

pub fn main(system: System) -> Unit {
  let console = system.console()
  match date::fromString(\"2026-12-30\") {
    Ok(d) -> console.print(name(d.weekday()))
    Err(reason) -> console.print(reason)
  }
}

fn name(day: Weekday) -> String {
  match day {
    weekday::Saturday -> \"weekend\"
    weekday::Sunday -> \"weekend\"
    weekday::Wednesday -> \"midweek\"
    _ -> \"weekday\"
  }
}
";
    assert_eq!(output(source), "midweek\n");
}

#[test]
fn instants_convert_to_local_dates_and_times_with_a_zone() {
    let source = "\
import duration
import instant
import order
import time
import zone

pub fn main(system: System) -> Unit {
  let console = system.console()
  match parts() {
    Ok(text) -> console.print(text)
    Err(reason) -> console.print(reason)
  }
}

fn parts() -> Result(String, String) {
  let saoPaulo = zone::fromString(\"America/Sao_Paulo\")?
  let placed = instant::fromString(\"2026-12-30T10:05:00-03:00\")?
  let day = placed.toDate(saoPaulo)
  let wall = placed.toTime(zone::utc)
  let back = day.at(time::new(10, 5, 0)?, saoPaulo)
  let later = placed.add(duration::minutes(90))
  let relation = match placed.compare(later) {
    order::Less -> \"before\"
    order::Equal -> \"same\"
    order::Greater -> \"after\"
  }
  let elapsed = placed.until(later).toString()
  let moments = \"{placed.toString()} {day.toString()} {wall.toString()} {back.toString()}\"
  Ok(\"{moments} {relation} {elapsed}\")
}
";
    assert_eq!(
        output(source),
        "2026-12-30T13:05:00Z 2026-12-30 13:05:00 2026-12-30T13:05:00Z before PT1H30M\n"
    );
}

#[test]
fn validation_errors_quote_the_input() {
    let source = "\
import date
import instant
import time
import zone

pub fn main(system: System) -> Unit {
  let console = system.console()
  report(console, date::fromString(\"2026-02-30\"))
  report(console, time::fromString(\"9:30\"))
  report(console, instant::fromString(\"2026-12-30T10:05:00\"))
  report(console, zone::fromString(\"Mars/Olympus\"))
}

fn report(console: Console, r: Result(T, String)) -> Unit {
  match r {
    Ok(_) -> console.print(\"ok\")
    Err(reason) -> console.print(reason)
  }
}
";
    assert_eq!(
        output(source),
        "\"2026-02-30\" is not a valid date: day must be between 1 and 28 in 2026-02, found 30\n\
         \"9:30\" is not a valid time: expected HH:MM:SS\n\
         \"2026-12-30T10:05:00\" is not a valid instant: expected YYYY-MM-DDTHH:MM:SS followed by \
         Z or an offset such as -03:00\n\
         \"Mars/Olympus\" is not a time zone\n"
    );
}

#[test]
fn the_buffered_host_has_a_fixed_clock() {
    let source = "\
pub fn main(system: System) -> Unit {
  let console = system.console()
  let clock = system.clock()
  let now = clock.now()
  let here = clock.zone()
  console.print(now.toString())
  console.print(here.name)
  console.print(now.toDate(here).toString())
}
";
    assert_eq!(output(source), "2000-01-01T00:00:00Z\nUTC\n2000-01-01\n");
}

#[test]
fn arithmetic_out_of_range_is_fatal_at_the_call() {
    let source = "\
import date

pub fn main(system: System) -> Unit {
  let console = system.console()
  match date::new(9999, 12, 31) {
    Ok(d) -> console.print(d.addDays(1).toString())
    Err(reason) -> console.print(reason)
  }
}
";
    let (output, result) = run(source);
    assert_eq!(output, "");
    let fatal = result.unwrap_err();
    assert_eq!(fatal.message, "date out of range: years go from 1 to 9999");
    assert!(!fatal.internal);
    let (module, span) = fatal.location.expect("a location");
    assert_eq!(module, "main");
    assert_eq!(&source[span.range()], "d.addDays(1)");
}

#[test]
fn methods_cannot_be_called_with_the_prefix_and_values_cannot_be_built() {
    let source = "\
import date

pub fn main(system: System) -> Unit {
  let console = system.console()
  let d = date::Date(year: 2026, month: 2, day: 30)
  console.print(date::toString(d))
}
";
    let messages = errors(source);
    assert!(
        messages
            .iter()
            .any(|m| m
                .contains("values of type `Date` can only be constructed inside module `date`")),
        "{messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("`date::toString` is a method")),
        "{messages:?}"
    );
}
