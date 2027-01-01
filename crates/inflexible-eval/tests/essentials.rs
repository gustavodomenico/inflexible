//! The command line essentials of decision 0030 through `run_main`: standard error, the exit
//! code, running programs and random numbers, on the in-memory host of tests.

use std::collections::BTreeMap;

use inflexible_eval::{BufferedHost, FIXED_SEED, Generator, RunOptions, load, run_main};

fn run(main: &str, host: &mut BufferedHost) {
    let sources = BTreeMap::from([("main.ifx".to_string(), main.to_string())]);
    let program = load("main.ifx", &sources).unwrap_or_else(|errors| {
        let messages: Vec<String> = errors
            .iter()
            .flat_map(|file| file.diagnostics.iter().map(|d| d.message.clone()))
            .collect();
        panic!("unexpected errors: {messages:#?}")
    });
    run_main(&program, host, &RunOptions::default()).expect("the program runs");
}

#[test]
fn main_gets_every_capability_in_order() {
    let main = "\
pub fn main(
  console: Console,
  files: Files,
  env: Env,
  clock: Clock,
  random: Random,
  process: Process,
) -> Unit {
  console.print(\"{env.args().length()} {clock.now()} {random.int(10, 11)}\")
  match files.write(\"out.txt\", \"text\") {
    Ok(_) -> process.setExitCode(7)
    Err(reason) -> console.printError(reason)
  }
}
";
    let mut host = BufferedHost::default();
    run(main, &mut host);
    assert_eq!(host.output, "0 2000-01-01T00:00:00Z 10\n");
    assert_eq!(host.errors, "");
    assert_eq!(host.exit_code, 7);
}

#[test]
fn print_error_goes_to_standard_error_only() {
    let main = "\
pub fn main(console: Console) -> Unit {
  console.print(\"fine\")
  console.printError(\"not fine\")
}
";
    let mut host = BufferedHost::default();
    run(main, &mut host);
    assert_eq!(host.output, "fine\n");
    assert_eq!(host.errors, "not fine\n");
}

#[test]
fn the_exit_code_is_zero_unless_set() {
    let mut host = BufferedHost::default();
    run("pub fn main() -> Unit {\n  Unit\n}\n", &mut host);
    assert_eq!(host.exit_code, 0);
}

#[test]
fn random_numbers_follow_the_seed_of_the_host() {
    let main = "\
pub fn main(console: Console, random: Random) -> Unit {
  console.print(\"{random.int(0, 1_000_000)} {random.float()}\")
}
";
    let mut first = BufferedHost::default();
    run(main, &mut first);
    let mut second = BufferedHost::default();
    run(main, &mut second);
    assert_eq!(first.output, second.output);
    let mut seeded = BufferedHost {
        random: Generator::from_seed(FIXED_SEED + 1),
        ..BufferedHost::default()
    };
    run(main, &mut seeded);
    assert_ne!(first.output, seeded.output);
}

#[test]
fn the_host_of_tests_runs_no_programs() {
    let main = "\
pub fn main(console: Console, process: Process) -> Unit {
  match process.run(\"git\", [\"status\"]) {
    Ok(result) -> console.print(result.standardOutput)
    Err(reason) -> console.printError(reason)
  }
}
";
    let mut host = BufferedHost::default();
    run(main, &mut host);
    assert_eq!(host.output, "");
    assert_eq!(
        host.errors,
        "cannot run git: tests cannot run other programs\n"
    );
}

#[test]
fn stdlib_orders_and_splits_as_the_spec_says() {
    // SPEC 13.2: `"".split(",")` has one empty piece; `string::compare` goes by code point (an
    // emoji is after U+FFFF, and "B" before "a"); dicts and sets list their keys and elements
    // in order.
    let main = "\
pub fn main(console: Console) -> Unit {
  let parts = \"\".split(\",\")
  console.print(\"{parts.length()} [{parts.join(\"|\")}]\")
  console.print(name(\"B\".compare(\"a\")))
  console.print(name(\"\u{1F600}\".compare(\"\u{FFFF}\")))
  let d = dict::fromList([
    entry::Entry(key: \"b\", value: 1),
    entry::Entry(key: \"a\", value: 2),
    entry::Entry(key: \"B\", value: 3),
  ])
  console.print(d.keys().join(\",\"))
  console.print(d.values().map(int::toString).join(\",\"))
  console.print(d.toList().map(fn(e) { e.key }).join(\",\"))
  console.print(set::fromList([3, 1, 2, 1]).toList().map(int::toString).join(\",\"))
}

fn name(o: Order) -> String {
  match o {
    Less -> \"less\"
    Equal -> \"equal\"
    Greater -> \"greater\"
  }
}
";
    let mut host = BufferedHost::default();
    run(main, &mut host);
    assert_eq!(
        host.output,
        "1 []\nless\ngreater\nB,a,b\n3,2,1\nB,a,b\n1,2,3\n"
    );
}
