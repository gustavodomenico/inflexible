//! `regex`: regular expressions (decision 0036, SPEC 13.2).
//!
//! `pattern` is not run: the compiler checks the string literal, and replaces the call with the
//! `Regex` value that holds its text (`inflexible_types::pattern`), so a pattern cannot be wrong
//! at run time. What the interpreter runs are the methods, on the compiled program that a cache
//! keeps by text.
//!
//! The engine works on UTF-8, and positions and matches are in graphemes: a match is only
//! accepted when it starts and ends on a grapheme boundary, and `start` and `end` count
//! graphemes, like `string::length` (decision 0023).

use std::cell::RefCell;
use std::collections::HashMap;

use inflexible_types::pattern::{self, Compiled};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use super::{fields, method, native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::Value;

const TYPE: &str = "Regex";
const FIELDS: &[&str] = &["source"];

pub static MODULE: NativeModule = NativeModule {
    name: "regex",
    functions: &[
        native("regex", "pattern", 1, super::decode::unreachable),
        method("regex", "find", 2, find),
        method("regex", "findAll", 2, find_all),
        method("regex", "replace", 3, replace),
        method("regex", "split", 2, split),
    ],
    constants: &[],
    types: &[NativeType {
        name: TYPE,
        constructors: &[(TYPE, FIELDS)],
    }],
    tests_only: false,
};

// ----- Compiled patterns ----------------------------------------------------------------------

/// How many compiled patterns the interpreter keeps. A program has as many distinct patterns as
/// it has literals, so this is only reached by a very large program (or a long playground
/// session that keeps changing its patterns).
const CACHE_LIMIT: usize = 32;

thread_local! {
    static CACHE: RefCell<HashMap<String, Compiled>> = RefCell::new(HashMap::new());
}

/// The compiled program of the pattern `source`, compiled once while it stays in the cache. The
/// cache changes time, never a result.
fn compiled(source: &str) -> Result<Compiled, Fatal> {
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some(program) = cache.get(source) {
            return Ok(program.clone());
        }
        // The compiler checked every pattern it embedded, so this only fails for a program that
        // was not compiled by it.
        let program = pattern::compile(source).map_err(|problem| {
            Fatal::type_error(format!(
                "`{source}` is not a valid pattern: {}",
                problem.label
            ))
        })?;
        if cache.len() >= CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(source.to_string(), program.clone());
        Ok(program)
    })
}

#[cfg(test)]
fn cached() -> usize {
    CACHE.with(|cache| cache.borrow().len())
}

/// The program of a `Regex` value.
fn program(value: &Value) -> Result<Compiled, Fatal> {
    let [source] = fields(value, TYPE)? else {
        return Err(Fatal::type_error("a Regex has one field"));
    };
    compiled(source.as_str()?)
}

// ----- Graphemes ------------------------------------------------------------------------------

/// The text and what is needed to tell whether a byte offset is a grapheme boundary and to count
/// graphemes between two boundaries.
struct Text<'t> {
    text: &'t str,
    /// Each byte is a grapheme: ASCII with no `\r\n`. Offsets are then indices, and nothing is
    /// looked up.
    simple: bool,
}

impl<'t> Text<'t> {
    fn new(text: &'t str) -> Self {
        Text {
            text,
            simple: text.is_ascii() && !text.contains("\r\n"),
        }
    }

    /// The general path, even for a text that has the fast one (for the tests to compare them).
    #[cfg(test)]
    fn general(text: &'t str) -> Self {
        Text {
            text,
            simple: false,
        }
    }

    /// Whether the character boundary `at` is also a grapheme boundary. The rules only look at
    /// the neighbours, so the cost does not depend on the length of the text.
    fn is_boundary(&self, at: usize) -> bool {
        if at == 0 || at >= self.text.len() || self.simple {
            return true;
        }
        GraphemeCursor::new(at, self.text.len(), true)
            .is_boundary(self.text, 0)
            .unwrap_or(false)
    }

    /// The first grapheme boundary after `at`, which is the length of the text or less.
    fn next_boundary(&self, at: usize) -> usize {
        if self.simple {
            return at + 1;
        }
        let mut next = at;
        loop {
            next += 1;
            while !self.text.is_char_boundary(next) {
                next += 1;
            }
            if self.is_boundary(next) {
                return next;
            }
        }
    }

    /// The number of graphemes between the boundaries `from` and `to`.
    fn count(&self, from: usize, to: usize) -> usize {
        if self.simple {
            to - from
        } else {
            self.text[from..to].graphemes(true).count()
        }
    }
}

/// Turns byte offsets that only grow into grapheme indices, counting from the last one asked.
struct Indices<'a, 't> {
    text: &'a Text<'t>,
    byte: usize,
    index: usize,
}

impl<'a, 't> Indices<'a, 't> {
    fn new(text: &'a Text<'t>) -> Self {
        Indices {
            text,
            byte: 0,
            index: 0,
        }
    }

    fn at(&mut self, byte: usize) -> usize {
        self.index += self.text.count(self.byte, byte);
        self.byte = byte;
        self.index
    }
}

// ----- Searching ------------------------------------------------------------------------------

/// The leftmost match that starts at or after `from` (a boundary) and starts and ends on a
/// grapheme boundary, as byte offsets. A match that starts or ends inside a grapheme is dropped
/// and the search goes on from the next boundary after its start.
fn next_match(re: &Compiled, text: &Text, mut from: usize) -> Option<(usize, usize)> {
    while from <= text.text.len() {
        let found = re.find_at(text.text, from)?;
        if text.is_boundary(found.start()) && text.is_boundary(found.end()) {
            return Some((found.start(), found.end()));
        }
        from = text.next_boundary(found.start());
    }
    None
}

/// Every match, left to right, not overlapping. After an empty match the search advances one
/// grapheme, and an empty match right after a non-empty one is not reported (as the crate does).
fn all_matches(re: &Compiled, text: &Text) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut from = 0;
    let mut last_end = None;
    while from <= text.text.len() {
        let Some((start, end)) = next_match(re, text, from) else {
            break;
        };
        if start == end && last_end == Some(end) {
            from = text.next_boundary(end);
            continue;
        }
        found.push((start, end));
        last_end = Some(end);
        from = if start == end {
            if end == text.text.len() {
                break;
            }
            text.next_boundary(end)
        } else {
            end
        };
    }
    found
}

/// `RegexMatch(text: ..., start: ..., end: ..., groups: [...])` for the match at the byte range
/// `start..end`, whose groups are read by searching again from its start.
fn match_value(
    re: &Compiled,
    text: &Text,
    indices: &mut Indices,
    (start, end): (usize, usize),
) -> Value {
    let groups = re
        .captures_at(text.text, start)
        .map(|captures| {
            captures
                .iter()
                .skip(1)
                .map(|group| Value::option(group.map(|group| Value::string(group.as_str()))))
                .collect()
        })
        .unwrap_or_default();
    Value::data(
        "RegexMatch",
        "RegexMatch",
        &["text", "start", "end", "groups"],
        vec![
            Value::string(&text.text[start..end]),
            Value::int(indices.at(start)),
            Value::int(indices.at(end)),
            Value::List(groups),
        ],
    )
}

// ----- Functions ------------------------------------------------------------------------------

fn find(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [re, text] = take(args)?;
    let re = program(&re)?;
    let text = Text::new(text.as_str()?);
    let found = next_match(&re, &text, 0)
        .map(|range| match_value(&re, &text, &mut Indices::new(&text), range));
    Ok(Value::option(found))
}

fn find_all(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [re, text] = take(args)?;
    let re = program(&re)?;
    let text = Text::new(text.as_str()?);
    let mut indices = Indices::new(&text);
    let matches = all_matches(&re, &text)
        .into_iter()
        .map(|range| match_value(&re, &text, &mut indices, range))
        .collect();
    Ok(Value::List(matches))
}

/// Every match replaced by what `f` returns for it, built in one pass.
fn replace(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [re, text, f] = take(args)?;
    let re = program(&re)?;
    let text = Text::new(text.as_str()?);
    let mut indices = Indices::new(&text);
    let mut out = String::new();
    let mut kept = 0;
    for (start, end) in all_matches(&re, &text) {
        out.push_str(&text.text[kept..start]);
        let found = match_value(&re, &text, &mut indices, (start, end));
        let replacement = ctx.call(&f, vec![found])?;
        out.push_str(replacement.as_str()?);
        kept = end;
    }
    out.push_str(&text.text[kept..]);
    Ok(Value::string(out))
}

/// The pieces between matches: one before the first and one after the last.
fn split(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [re, text] = take(args)?;
    let re = program(&re)?;
    let text = Text::new(text.as_str()?);
    let mut pieces = Vec::new();
    let mut kept = 0;
    for (start, end) in all_matches(&re, &text) {
        pieces.push(Value::string(&text.text[kept..start]));
        kept = end;
    }
    pieces.push(Value::string(&text.text[kept..]));
    Ok(Value::List(pieces.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::testing::{call, native as native_value, strings};

    fn regex(source: &str) -> Value {
        Value::data(TYPE, TYPE, FIELDS, vec![Value::string(source)])
    }

    /// The matches as `(start, end, text)` in graphemes, found by the fast path and by the
    /// general one, which must agree.
    fn matches(source: &str, text: &str) -> Vec<(usize, usize, String)> {
        let re = compiled(source).expect("pattern");
        let run = |text: &Text| {
            let mut indices = Indices::new(text);
            all_matches(&re, text)
                .into_iter()
                .map(|(start, end)| {
                    (
                        indices.at(start),
                        indices.at(end),
                        text.text[start..end].to_string(),
                    )
                })
                .collect::<Vec<_>>()
        };
        let fast = run(&Text::new(text));
        assert_eq!(fast, run(&Text::general(text)), "{source} on {text:?}");
        fast
    }

    fn texts(matches: &[(usize, usize, String)]) -> Vec<&str> {
        matches.iter().map(|m| m.2.as_str()).collect()
    }

    fn field(value: &Value, index: usize) -> Value {
        match value {
            Value::Data(data) => data.fields[index].clone(),
            other => panic!("not data: {other:?}"),
        }
    }

    #[test]
    fn find_reads_the_first_match_and_its_groups() {
        let found = call(
            &MODULE,
            "find",
            vec![
                regex(r"^(\d{4})-(\d{2})-(\d{2})$"),
                Value::string("2026-12-30"),
            ],
        )
        .unwrap();
        assert_eq!(
            found.show(),
            "Some(RegexMatch(text: \"2026-12-30\", start: 0, end: 10, groups: [Some(\"2026\"), Some(\"12\"), Some(\"30\")]))"
        );
        let none = call(
            &MODULE,
            "find",
            vec![regex(r"^(\d+)$"), Value::string("12\n")],
        )
        .unwrap();
        // `$` does not match before a final newline.
        assert_eq!(none, Value::none());
    }

    #[test]
    fn groups_that_did_not_take_part_are_none() {
        let groups = |source: &str, text: &str| {
            let found = call(&MODULE, "find", vec![regex(source), Value::string(text)]).unwrap();
            let Value::Data(some) = found else {
                panic!("no match")
            };
            field(&some.fields[0], 3).show()
        };
        assert_eq!(groups("(a)|(b)", "b"), "[None, Some(\"b\")]".to_string());
        assert_eq!(groups(r"(\d+)?x", "x"), "[None]");
        assert_eq!(groups("ab", "ab"), "[]");
        // A repeated group keeps its last iteration.
        assert_eq!(groups("(a|b)+", "abab"), "[Some(\"b\")]");
        // A group that matched the empty text took part.
        assert_eq!(groups("(a*)b", "b"), "[Some(\"\")]");
    }

    #[test]
    fn find_all_is_left_to_right_and_not_overlapping() {
        assert_eq!(texts(&matches(r"\d+", "a1 b22 c333")), ["1", "22", "333"]);
        assert_eq!(texts(&matches("aa", "aaaaa")), ["aa", "aa"]);
        assert!(matches(r"\d", "no digits").is_empty());
        assert!(matches(r"\d", "").is_empty());
    }

    #[test]
    fn empty_matches() {
        // `a*` on "baaac": empty at 0, `aaa` at 1..4, empty at 5 (not at 4).
        assert_eq!(
            matches("a*", "baaac"),
            [
                (0, 0, String::new()),
                (1, 4, "aaa".to_string()),
                (5, 5, String::new())
            ]
        );
        assert_eq!(
            matches("x*", "abc").iter().map(|m| m.0).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        assert_eq!(
            matches("x*", "").iter().map(|m| m.0).collect::<Vec<_>>(),
            [0]
        );
        assert_eq!(
            matches(r"(?m)^", "a\nb\n")
                .iter()
                .map(|m| m.0)
                .collect::<Vec<_>>(),
            [0, 2, 4]
        );
        assert_eq!(
            matches(r"\b", "ab cd")
                .iter()
                .map(|m| m.0)
                .collect::<Vec<_>>(),
            [0, 2, 3, 5]
        );
    }

    #[test]
    fn split_and_replace_with_empty_matches() {
        let split = |source: &str, text: &str| {
            call(&MODULE, "split", vec![regex(source), Value::string(text)]).unwrap()
        };
        assert_eq!(split("a*", "baaac"), strings(&["", "b", "c", ""]));
        assert_eq!(split(r"\b", "ab cd"), strings(&["", "ab", " ", "cd", ""]));
        assert_eq!(split(r"\s*,\s*", "a , b,c"), strings(&["a", "b", "c"]));
        assert_eq!(split(",", ""), strings(&[""]));
        assert_eq!(split(",", "a,,b,"), strings(&["a", "", "b", ""]));
        assert_eq!(split(",", "abc"), strings(&["abc"]));
    }

    fn dash(_: &mut dyn Context, _: Vec<Value>) -> Result<Value, Fatal> {
        Ok(Value::string("-"))
    }

    fn brackets(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
        let [found] = take(args)?;
        Ok(Value::string(format!(
            "[{}@{}]",
            field(&found, 0).as_str()?,
            field(&found, 1).as_int()?
        )))
    }

    fn fails(_: &mut dyn Context, _: Vec<Value>) -> Result<Value, Fatal> {
        Err(Fatal::new("unlucky"))
    }

    static DASH: crate::native::NativeFunction = native("test", "dash", 1, dash);
    static BRACKETS: crate::native::NativeFunction = native("test", "brackets", 1, brackets);
    static FAILS: crate::native::NativeFunction = native("test", "fails", 1, fails);

    #[test]
    fn replace_runs_the_function_on_every_match() {
        let run = |source: &str, text: &str, f: &'static crate::native::NativeFunction| {
            call(
                &MODULE,
                "replace",
                vec![regex(source), Value::string(text), native_value(f)],
            )
        };
        assert_eq!(run("a*", "baaac", &DASH), Ok(Value::string("-b-c-")));
        assert_eq!(
            run(r"\d+", "a1b22", &BRACKETS),
            Ok(Value::string("a[1@1]b[22@3]"))
        );
        assert_eq!(run(r"\d", "none", &DASH), Ok(Value::string("none")));
        assert_eq!(run(r"\d", "", &DASH), Ok(Value::string("")));
        assert_eq!(run("é", "éé", &DASH), Ok(Value::string("--")));
        assert_eq!(run(r"\d", "a1", &FAILS).unwrap_err().message, "unlucky");
    }

    #[test]
    fn classes_are_unicode_and_case_folds() {
        assert_eq!(texts(&matches(r"\d+", "٣٤ 12")), ["٣٤", "12"]);
        assert_eq!(texts(&matches(r"[0-9]+", "٣٤ 12")), ["12"]);
        assert_eq!(texts(&matches(r"(?i)straße", "STRASSE Straße")), ["Straße"]);
        assert_eq!(texts(&matches(r"(?i)k", "K")), ["K"]);
        assert_eq!(texts(&matches(r"\p{Lu}", "aBcÉ")), ["B", "É"]);
        assert_eq!(texts(&matches(r"(?-u:\d)+", "٣٤ 12")), ["12"]);
        assert_eq!(texts(&matches(r"a.c", "abc a\nc")), ["abc"]);
        assert_eq!(texts(&matches(r"(?s)a.c", "a\nc")), ["a\nc"]);
    }

    #[test]
    fn positions_are_graphemes() {
        // `é` as `e` and a combining accent is one grapheme of two code points.
        let text = "x e\u{301}y 12";
        let found = matches(r"\d+", text);
        assert_eq!(found, [(5, 7, "12".to_string())]);
        let found = matches("y", text);
        assert_eq!(found, [(3, 4, "y".to_string())]);
        // A family emoji is one grapheme of seven code points.
        let family = "a\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}b";
        assert_eq!(matches("b", family), [(2, 3, "b".to_string())]);
        // `\r\n` is one grapheme.
        assert_eq!(matches("b", "a\r\nb"), [(2, 3, "b".to_string())]);
        // Flags are two regional indicators, one grapheme.
        let flags = "\u{1F1E7}\u{1F1F7}\u{1F1FA}\u{1F1F8}z";
        assert_eq!(matches("z", flags), [(2, 3, "z".to_string())]);
    }

    #[test]
    fn a_match_inside_a_grapheme_is_not_a_match() {
        let accent = "e\u{301}";
        assert!(matches("e", accent).is_empty());
        assert!(matches("e", &format!("{accent}e")).len() == 1);
        assert_eq!(matches("e", &format!("{accent}e"))[0].0, 1);
        // The end is inside the cluster.
        assert!(matches("^.$", accent).is_empty());
        assert!(matches("^..$", accent).len() == 1);
        // The combining mark alone, at the start of the text, is a grapheme of its own.
        assert_eq!(matches("\u{301}", "\u{301}").len(), 1);
        // Empty matches only on boundaries: "e" + accent has two, at 0 and 1.
        assert_eq!(
            matches("x*", accent)
                .iter()
                .map(|m| m.0)
                .collect::<Vec<_>>(),
            [0, 1]
        );
        // Split and replace respect it too.
        let pieces = call(
            &MODULE,
            "split",
            vec![regex("e"), Value::string(format!("{accent}e{accent}"))],
        )
        .unwrap();
        assert_eq!(
            pieces,
            Value::List(
                [Value::string(accent), Value::string(accent)]
                    .into_iter()
                    .collect()
            )
        );
    }

    #[test]
    fn a_long_text_is_not_quadratic() {
        let text = "ab1 ".repeat(250_000);
        let started = std::time::Instant::now();
        let found = matches(r"\d", &text);
        assert_eq!(found.len(), 250_000);
        assert_eq!(found.last().unwrap().0, 999_998);
        // The same with a text that takes the general path.
        let accented = "e\u{301}1 ".repeat(100_000);
        let found = matches(r"\d", &accented);
        assert_eq!(found.len(), 100_000);
        assert_eq!(found.last().unwrap().0, 299_998);
        assert!(started.elapsed().as_secs() < 30);
    }

    #[test]
    fn the_cache_is_bounded() {
        for n in 0..40 {
            compiled(&format!("a{n}+")).unwrap();
            assert!(cached() <= CACHE_LIMIT);
        }
        let again = compiled("a5+").unwrap();
        assert!(again.is_match("aa5"));
        assert!(cached() <= CACHE_LIMIT);
    }

    #[test]
    fn a_pattern_the_compiler_did_not_check_is_a_fatal_error() {
        let error = call(&MODULE, "find", vec![regex("(a"), Value::string("a")]).unwrap_err();
        assert!(error.internal);
    }

    #[test]
    fn equal_patterns_are_equal_values() {
        assert_eq!(regex(r"\d"), regex(r"\d"));
        assert_ne!(regex(r"\d"), regex("[0-9]"));
    }

    #[test]
    fn the_pattern_function_is_not_run() {
        assert!(call(&MODULE, "pattern", vec![Value::string(r"\d")]).is_err());
    }
}
