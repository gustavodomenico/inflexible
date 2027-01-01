//! The fake capabilities of tests (decision 0032).
//!
//! A test builds each capability it uses with a function of the `test` module
//! (`test::console`, `test::net`...). The value it gets is a capability of the usual type that
//! refers to state kept here, in [`Fakes`]: the lines printed, the files written, the entries
//! used, the numbers handed out and the exit code. Every call of a builder makes a new fake with
//! its own state, and the state lives in the interpreter of one test, so it is dropped when the
//! test ends and no test can reach another's.
//!
//! Nothing in a fake touches the real terminal, files, environment, clock, network or other
//! programs: its answers come only from the lists the test wrote and from the order of the
//! calls. A call that the test did not configure is a fatal error of the test; an entry of
//! `Net` or `Process` and a number of `Random` that were never used fail a test that otherwise
//! passed ([`Fakes::unused`]).

use std::collections::{BTreeMap, VecDeque};

use num_bigint::BigInt;

use crate::fatal::Fatal;
use crate::http::HttpRequest;
use crate::value::Value;

/// The field that tells a fake capability from a real one: the position of its state in
/// [`Fakes`]. A real capability has no fields.
const FIELD: &str = "fake";

/// The state of every fake that one test made.
#[derive(Debug, Default)]
pub struct Fakes {
    items: Vec<Fake>,
}

#[derive(Debug)]
enum Fake {
    Console(ConsoleFake),
    Files(BTreeMap<String, String>),
    Env(EnvFake),
    Clock { now: Value, zone: Value },
    Random(RandomFake),
    Process(ProcessFake),
    Net(NetFake),
}

#[derive(Debug)]
pub(crate) struct ConsoleFake {
    input: VecDeque<String>,
    output: Vec<String>,
    errors: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct EnvFake {
    args: Vec<String>,
    variables: BTreeMap<String, String>,
}

#[derive(Debug)]
pub(crate) struct RandomFake {
    ints: Vec<BigInt>,
    floats: Vec<f64>,
    ints_given: usize,
    floats_given: usize,
}

/// A configured answer and whether it was used.
#[derive(Debug)]
struct Entry<K> {
    key: K,
    answer: Value,
    used: bool,
}

#[derive(Debug)]
pub(crate) struct ProcessFake {
    runs: Vec<Entry<Vec<String>>>,
    exit_code: Option<u8>,
}

#[derive(Debug)]
pub(crate) struct NetFake {
    exchanges: Vec<Entry<HttpRequest>>,
}

impl Fakes {
    fn add(&mut self, type_name: &str, fake: Fake) -> Value {
        let id = self.items.len();
        self.items.push(fake);
        Value::data(type_name, type_name, &[FIELD], vec![Value::int(id as i64)])
    }

    // ----- Builders ---------------------------------------------------------------------

    pub(crate) fn console(&mut self, input: Vec<String>) -> Value {
        self.add(
            "Console",
            Fake::Console(ConsoleFake {
                input: input.into(),
                output: Vec::new(),
                errors: Vec::new(),
            }),
        )
    }

    pub(crate) fn files(&mut self, files: Vec<(String, String)>) -> Result<Value, Fatal> {
        let map = unique("test::files", "path", files)?;
        Ok(self.add("Files", Fake::Files(map)))
    }

    pub(crate) fn env(
        &mut self,
        args: Vec<String>,
        variables: Vec<(String, String)>,
    ) -> Result<Value, Fatal> {
        let variables = unique("test::env", "variable", variables)?;
        Ok(self.add("Env", Fake::Env(EnvFake { args, variables })))
    }

    pub(crate) fn clock(&mut self, now: Value, zone: Value) -> Value {
        self.add("Clock", Fake::Clock { now, zone })
    }

    pub(crate) fn random(&mut self, ints: Vec<BigInt>, floats: Vec<f64>) -> Value {
        self.add(
            "Random",
            Fake::Random(RandomFake {
                ints,
                floats,
                ints_given: 0,
                floats_given: 0,
            }),
        )
    }

    pub(crate) fn process(&mut self, runs: Vec<(Vec<String>, Value)>) -> Value {
        self.add(
            "Process",
            Fake::Process(ProcessFake {
                runs: entries(runs),
                exit_code: None,
            }),
        )
    }

    pub(crate) fn net(&mut self, exchanges: Vec<(HttpRequest, Value)>) -> Value {
        self.add(
            "Net",
            Fake::Net(NetFake {
                exchanges: entries(exchanges),
            }),
        )
    }

    // ----- Access -----------------------------------------------------------------------

    fn get(&mut self, id: usize) -> Result<&mut Fake, Fatal> {
        self.items
            .get_mut(id)
            .ok_or_else(|| Fatal::new("this capability was made by another test"))
    }

    pub(crate) fn console_of(&mut self, id: usize) -> Result<&mut ConsoleFake, Fatal> {
        match self.get(id)? {
            Fake::Console(fake) => Ok(fake),
            _ => Err(wrong_fake("Console")),
        }
    }

    pub(crate) fn files_of(&mut self, id: usize) -> Result<&mut BTreeMap<String, String>, Fatal> {
        match self.get(id)? {
            Fake::Files(files) => Ok(files),
            _ => Err(wrong_fake("Files")),
        }
    }

    pub(crate) fn env_of(&mut self, id: usize) -> Result<&EnvFake, Fatal> {
        match self.get(id)? {
            Fake::Env(fake) => Ok(fake),
            _ => Err(wrong_fake("Env")),
        }
    }

    /// The instant and the zone of a fake clock.
    pub(crate) fn clock_of(&mut self, id: usize) -> Result<(Value, Value), Fatal> {
        match self.get(id)? {
            Fake::Clock { now, zone } => Ok((now.clone(), zone.clone())),
            _ => Err(wrong_fake("Clock")),
        }
    }

    pub(crate) fn random_of(&mut self, id: usize) -> Result<&mut RandomFake, Fatal> {
        match self.get(id)? {
            Fake::Random(fake) => Ok(fake),
            _ => Err(wrong_fake("Random")),
        }
    }

    pub(crate) fn process_of(&mut self, id: usize) -> Result<&mut ProcessFake, Fatal> {
        match self.get(id)? {
            Fake::Process(fake) => Ok(fake),
            _ => Err(wrong_fake("Process")),
        }
    }

    pub(crate) fn net_of(&mut self, id: usize) -> Result<&mut NetFake, Fatal> {
        match self.get(id)? {
            Fake::Net(fake) => Ok(fake),
            _ => Err(wrong_fake("Net")),
        }
    }

    // ----- The end of the test ----------------------------------------------------------

    /// What the test configured and never used, as the message of the failure, or `None` when
    /// everything was used. Lines of console input, files, variables and clocks are facts about
    /// the world and may go unused; exchanges, commands and numbers of `Random` may not.
    pub fn unused(&self) -> Option<String> {
        let mut problems = Vec::new();
        for fake in &self.items {
            match fake {
                Fake::Net(net) => {
                    let left: Vec<String> = net
                        .exchanges
                        .iter()
                        .filter(|entry| !entry.used)
                        .map(|entry| request_text(&entry.key))
                        .collect();
                    problems.extend(unused_entries(
                        "test::net",
                        "exchanges",
                        net.exchanges.len(),
                        &left,
                    ));
                }
                Fake::Process(process) => {
                    let left: Vec<String> = process
                        .runs
                        .iter()
                        .filter(|entry| !entry.used)
                        .map(|entry| entry.key.join(" "))
                        .collect();
                    problems.extend(unused_entries(
                        "test::process",
                        "commands",
                        process.runs.len(),
                        &left,
                    ));
                }
                Fake::Random(random) => {
                    let ints: Vec<String> = random.ints[random.ints_given..]
                        .iter()
                        .map(ToString::to_string)
                        .collect();
                    problems.extend(unused_numbers("integers", random.ints.len(), &ints));
                    let floats: Vec<String> = random.floats[random.floats_given..]
                        .iter()
                        .map(|x| Value::Float(*x).show())
                        .collect();
                    problems.extend(unused_numbers("floats", random.floats.len(), &floats));
                }
                _ => {}
            }
        }
        (!problems.is_empty()).then(|| problems.join("\n"))
    }
}

/// The position of the fake that `value` refers to, or `None` for a real capability.
pub(crate) fn fake_id(value: &Value) -> Option<usize> {
    let Value::Data(data) = value else {
        return None;
    };
    match data.field(FIELD)? {
        Value::Int(id) => usize::try_from(&**id).ok(),
        _ => None,
    }
}

fn wrong_fake(expected: &str) -> Fatal {
    Fatal::type_error(format!("expected the fake {expected} of a test"))
}

fn entries<K>(pairs: Vec<(K, Value)>) -> Vec<Entry<K>> {
    pairs
        .into_iter()
        .map(|(key, answer)| Entry {
            key,
            answer,
            used: false,
        })
        .collect()
}

/// The pairs as a map, or the fatal error of a key written twice.
fn unique(
    builder: &str,
    what: &str,
    pairs: Vec<(String, String)>,
) -> Result<BTreeMap<String, String>, Fatal> {
    let mut map = BTreeMap::new();
    for (key, value) in pairs {
        if map.insert(key.clone(), value).is_some() {
            return Err(Fatal::new(format!(
                "{builder}: the {what} {} is configured twice",
                Value::string(key).show()
            )));
        }
    }
    Ok(map)
}

/// `GET https://example.com/a`; a request with headers or a body says so, so that two requests
/// that differ only there do not look the same.
pub(crate) fn request_text(request: &HttpRequest) -> String {
    let mut text = format!("{} {}", request.method.as_str(), request.url);
    if !request.headers.is_empty() {
        let headers: Vec<String> = request
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}"))
            .collect();
        text.push_str(&format!(" with headers {}", headers.join(", ")));
    }
    if !request.body.is_empty() {
        let joiner = if request.headers.is_empty() {
            " with"
        } else {
            " and"
        };
        text.push_str(&format!(
            "{joiner} body {}",
            Value::string(request.body.as_str()).show()
        ));
    }
    text
}

/// "1st", "2nd", "3rd", "4th"...
fn ordinal(n: usize) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn unused_entries(builder: &str, many: &str, total: usize, left: &[String]) -> Option<String> {
    match left {
        [] => None,
        [only] => Some(format!(
            "{builder}: 1 of {total} {many} was never used: {only}"
        )),
        _ => {
            let mut text = format!(
                "{builder}: {} of {total} {many} were never used:",
                left.len()
            );
            for line in left {
                text.push_str(&format!("\n  {line}"));
            }
            Some(text)
        }
    }
}

fn unused_numbers(many: &str, total: usize, left: &[String]) -> Option<String> {
    match left {
        [] => None,
        [only] => Some(format!(
            "test::random: 1 of {total} {many} was never handed out: {only}"
        )),
        _ => Some(format!(
            "test::random: {} of {total} {many} were never handed out: {}",
            left.len(),
            left.join(", ")
        )),
    }
}

/// The lines of an expectation list: what is configured and not used yet.
fn expected_list<K>(entries: &[Entry<K>], show: impl Fn(&K) -> String, plural: &str) -> String {
    let used = entries.iter().filter(|entry| entry.used).count();
    let left: Vec<String> = entries
        .iter()
        .filter(|entry| !entry.used)
        .map(|entry| format!("\n  {}", show(&entry.key)))
        .collect();
    if entries.is_empty() {
        format!("\nnothing was configured: the list of {plural} is empty")
    } else if left.is_empty() {
        format!("\nall {} {plural} were already used", entries.len())
    } else if used == 0 {
        format!("\nexpected one of these (none used yet):{}", left.concat())
    } else {
        format!(
            "\nexpected one of these ({used} of {} used already):{}",
            entries.len(),
            left.concat()
        )
    }
}

impl ConsoleFake {
    pub(crate) fn print(&mut self, text: &str) {
        self.output.push(text.to_string());
    }

    pub(crate) fn print_error(&mut self, text: &str) {
        self.errors.push(text.to_string());
    }

    pub(crate) fn read_line(&mut self) -> Option<String> {
        self.input.pop_front()
    }

    pub(crate) fn output(&self) -> &[String] {
        &self.output
    }

    pub(crate) fn errors(&self) -> &[String] {
        &self.errors
    }
}

impl EnvFake {
    pub(crate) fn args(&self) -> &[String] {
        &self.args
    }

    pub(crate) fn variable(&self, name: &str) -> Option<&String> {
        self.variables.get(name)
    }
}

impl RandomFake {
    /// The next configured integer for `random.int(start, end)`, which is not empty.
    pub(crate) fn int(&mut self, start: &BigInt, end: &BigInt) -> Result<BigInt, Fatal> {
        let call = self.ints_given + 1;
        let Some(n) = self.ints.get(self.ints_given).cloned() else {
            return Err(Fatal::new(format!(
                "test::random: random.int was called a {} time, but {}",
                ordinal(call),
                configured(self.ints.len(), "integer")
            )));
        };
        self.ints_given += 1;
        if n < *start || n >= *end {
            return Err(Fatal::new(format!(
                "test::random: random.int({start}, {end}) was given {n}, the {} integer configured, which it could never return (it gives {start} up to {})",
                ordinal(call),
                end - 1
            )));
        }
        Ok(n)
    }

    pub(crate) fn float(&mut self) -> Result<f64, Fatal> {
        let call = self.floats_given + 1;
        let Some(x) = self.floats.get(self.floats_given).copied() else {
            return Err(Fatal::new(format!(
                "test::random: random.float was called a {} time, but {}",
                ordinal(call),
                configured(self.floats.len(), "float")
            )));
        };
        self.floats_given += 1;
        if !(0.0..1.0).contains(&x) {
            return Err(Fatal::new(format!(
                "test::random: random.float was given {}, the {} float configured, which it could never return (it gives 0.0 up to, but not including, 1.0)",
                Value::Float(x).show(),
                ordinal(call)
            )));
        }
        Ok(x)
    }
}

/// "only 2 integers were configured", "only 1 integer was configured" or "no integers were
/// configured", for the end of "random.int was called a 3rd time, but ...".
fn configured(n: usize, noun: &str) -> String {
    match n {
        0 => format!("no {noun}s were configured"),
        1 => format!("only 1 {noun} was configured"),
        _ => format!("only {n} {noun}s were configured"),
    }
}

impl ProcessFake {
    pub(crate) fn set_exit_code(&mut self, code: u8) {
        self.exit_code = Some(code);
    }

    pub(crate) fn exit_code(&self) -> Option<u8> {
        self.exit_code
    }

    /// The answer of the first unused entry for `command`, or the fatal error of a command
    /// nobody configured.
    pub(crate) fn run(&mut self, command: &[String]) -> Result<Value, Fatal> {
        if let Some(entry) = self
            .runs
            .iter_mut()
            .find(|entry| !entry.used && entry.key == command)
        {
            entry.used = true;
            return Ok(entry.answer.clone());
        }
        Err(Fatal::new(format!(
            "test::process: unexpected command\n  {}{}",
            command.join(" "),
            expected_list(&self.runs, |key| key.join(" "), "commands")
        )))
    }
}

impl NetFake {
    /// The answer of the first unused exchange for `request`, or the fatal error of a request
    /// nobody configured.
    pub(crate) fn send(&mut self, request: &HttpRequest) -> Result<Value, Fatal> {
        if let Some(entry) = self
            .exchanges
            .iter_mut()
            .find(|entry| !entry.used && entry.key == *request)
        {
            entry.used = true;
            return Ok(entry.answer.clone());
        }
        Err(Fatal::new(format!(
            "test::net: unexpected request\n  {}{}",
            request_text(request),
            expected_list(&self.exchanges, request_text, "exchanges")
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Method;

    fn get(url: &str) -> HttpRequest {
        HttpRequest {
            method: Method::Get,
            url: url.to_string(),
            headers: Vec::new(),
            body: String::new(),
        }
    }

    #[test]
    fn a_fake_is_told_from_a_real_capability_by_its_field() {
        let mut fakes = Fakes::default();
        let first = fakes.console(Vec::new());
        let second = fakes.console(Vec::new());
        assert_eq!(fake_id(&first), Some(0));
        assert_eq!(fake_id(&second), Some(1));
        assert_eq!(
            fake_id(&crate::stdlib::capability::capability("Console")),
            None
        );
        assert_ne!(first, second);
    }

    #[test]
    fn ordinals() {
        let text: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 101, 112]
            .iter()
            .map(|&n| ordinal(n))
            .collect();
        assert_eq!(
            text,
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "101st",
                "112th"
            ]
        );
    }

    #[test]
    fn requests_are_listed_with_what_tells_them_apart() {
        let mut request = get("https://example.com/a");
        assert_eq!(request_text(&request), "GET https://example.com/a");
        request.method = Method::Post;
        request.headers = vec![("A".to_string(), "b".to_string())];
        request.body = "x".to_string();
        assert_eq!(
            request_text(&request),
            "POST https://example.com/a with headers A: b and body \"x\""
        );
    }

    #[test]
    fn exchanges_are_used_in_the_order_listed() {
        let mut fakes = Fakes::default();
        let net = fakes.net(vec![
            (get("https://a"), Value::int(1)),
            (get("https://a"), Value::int(2)),
        ]);
        let id = fake_id(&net).expect("a fake");
        let net = fakes.net_of(id).expect("a Net");
        assert_eq!(net.send(&get("https://a")), Ok(Value::int(1)));
        assert_eq!(net.send(&get("https://a")), Ok(Value::int(2)));
        let error = net.send(&get("https://a")).expect_err("no more entries");
        assert_eq!(
            error.message,
            "test::net: unexpected request\n  GET https://a\nall 2 exchanges were already used"
        );
    }

    #[test]
    fn an_unexpected_request_lists_what_is_left() {
        let mut fakes = Fakes::default();
        let net = fakes.net(vec![(get("https://a"), Value::int(1))]);
        let id = fake_id(&net).expect("a fake");
        let error = fakes
            .net_of(id)
            .expect("a Net")
            .send(&get("https://b"))
            .expect_err("not configured");
        assert_eq!(
            error.message,
            "test::net: unexpected request\n  GET https://b\nexpected one of these (none used yet):\n  GET https://a"
        );
    }

    #[test]
    fn unused_entries_and_numbers_are_reported() {
        let mut fakes = Fakes::default();
        assert_eq!(fakes.unused(), None);
        fakes.net(vec![
            (get("https://a"), Value::int(1)),
            (get("https://b"), Value::int(1)),
        ]);
        fakes.process(vec![(
            vec!["git".to_string(), "status".to_string()],
            Value::int(1),
        )]);
        fakes.random(vec![BigInt::from(1), BigInt::from(2)], vec![0.5]);
        fakes.console(vec!["unread".to_string()]);
        assert_eq!(
            fakes.unused().as_deref(),
            Some(
                "test::net: 2 of 2 exchanges were never used:\n  GET https://a\n  GET https://b\n\
                 test::process: 1 of 1 commands was never used: git status\n\
                 test::random: 2 of 2 integers were never handed out: 1, 2\n\
                 test::random: 1 of 1 floats was never handed out: 0.5"
            )
        );
    }

    #[test]
    fn random_numbers_are_checked() {
        let mut fakes = Fakes::default();
        let random = fakes.random(vec![BigInt::from(3), BigInt::from(9)], vec![0.25]);
        let id = fake_id(&random).expect("a fake");
        let random = fakes.random_of(id).expect("a Random");
        let (one, seven) = (BigInt::from(1), BigInt::from(7));
        assert_eq!(random.int(&one, &seven), Ok(BigInt::from(3)));
        assert_eq!(
            random.int(&one, &seven).expect_err("out of range").message,
            "test::random: random.int(1, 7) was given 9, the 2nd integer configured, which it could never return (it gives 1 up to 6)"
        );
        assert_eq!(
            random.int(&one, &seven).expect_err("ran out").message,
            "test::random: random.int was called a 3rd time, but only 2 integers were configured"
        );
        assert_eq!(random.float(), Ok(0.25));
        assert_eq!(
            random.float().expect_err("ran out").message,
            "test::random: random.float was called a 2nd time, but only 1 float was configured"
        );
    }

    #[test]
    fn random_floats_are_checked_against_zero_up_to_one() {
        let mut fakes = Fakes::default();
        let random = fakes.random(Vec::new(), vec![0.0, 0.999, 1.0, -0.5, 2.5]);
        let id = fake_id(&random).expect("a fake");
        let random = fakes.random_of(id).expect("a Random");
        assert_eq!(random.float(), Ok(0.0));
        assert_eq!(random.float(), Ok(0.999));
        assert_eq!(
            random.float().expect_err("one is out").message,
            "test::random: random.float was given 1.0, the 3rd float configured, which it could never return (it gives 0.0 up to, but not including, 1.0)"
        );
        assert_eq!(
            random.float().expect_err("negative").message,
            "test::random: random.float was given -0.5, the 4th float configured, which it could never return (it gives 0.0 up to, but not including, 1.0)"
        );
        assert!(random.float().is_err());
    }

    #[test]
    fn duplicates_are_errors_of_the_test() {
        let mut fakes = Fakes::default();
        let twice = vec![
            ("notes.txt".to_string(), "a".to_string()),
            ("notes.txt".to_string(), "b".to_string()),
        ];
        assert_eq!(
            fakes.files(twice.clone()).expect_err("duplicate").message,
            "test::files: the path \"notes.txt\" is configured twice"
        );
        assert_eq!(
            fakes.env(Vec::new(), twice).expect_err("duplicate").message,
            "test::env: the variable \"notes.txt\" is configured twice"
        );
    }
}
