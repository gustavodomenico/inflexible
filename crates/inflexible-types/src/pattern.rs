//! The check of a regular expression (decision 0036).
//!
//! The compiler checks the argument of `regex::pattern` with [`check`], and the interpreter
//! compiles the text of a `Regex` with the same function, so a pattern that passed the compiler
//! always compiles at run time. The notation is the one of the Rust `regex` crate; on top of what
//! the crate refuses, the language refuses named groups (a group is read by its number) and a
//! pattern that is only fixed text (the `string` functions do that).

use regex_syntax::ast::{self, Ast};
use regex_syntax::hir::{Hir, HirKind, Look};

pub use regex::{Captures, Regex as Compiled};

/// The largest compiled pattern, in bytes. The crate's default is 10 MiB.
pub const SIZE_LIMIT: usize = 1 << 20;

/// How deeply groups may be nested, the crate's default.
pub const NEST_LIMIT: u32 = 250;

/// Why a pattern cannot be used, and where: `start..end` counts characters of the pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError {
    pub message: String,
    pub label: String,
    pub help: String,
    pub start: usize,
    pub end: usize,
}

/// Parses, checks and compiles `text`: what the compiler does with the argument of
/// `regex::pattern`.
pub fn check(text: &str) -> Result<Compiled, PatternError> {
    build(text, true)
}

/// Compiles `text` with the rules of the engine only, without the two of the language (no named
/// group, not only fixed text): what the interpreter does with the text of a `Regex`, which the
/// compiler has checked already.
pub fn compile(text: &str) -> Result<Compiled, PatternError> {
    build(text, false)
}

fn build(text: &str, language_rules: bool) -> Result<Compiled, PatternError> {
    let at = Offsets { text };
    let ast = ast::parse::ParserBuilder::new()
        .nest_limit(NEST_LIMIT)
        .build()
        .parse(text)
        .map_err(|error| at.parse_error(text, &error))?;
    if let Some((start, end)) = named_group(&ast).filter(|_| language_rules) {
        return Err(PatternError {
            message: format!(
                "`{text}` has a named group `{}`",
                &text[start..end.min(text.len())]
            ),
            label: "groups are read by position".into(),
            help: "write `(...)` and name the parts in the `match`, as in `[Some(year), Some(month)] -> ...`".into(),
            start: at.chars(start),
            end: at.chars(end),
        });
    }
    let hir = regex_syntax::hir::translate::TranslatorBuilder::new()
        .build()
        .translate(text, &ast)
        .map_err(|error| at.translate_error(text, &error))?;
    if let Some(fixed) = fixed_text(&hir).filter(|_| language_rules) {
        return Err(PatternError {
            message: format!("`{text}` is not a pattern"),
            label: "this is only fixed text".into(),
            help: fixed.help(),
            start: 0,
            end: text.chars().count(),
        });
    }
    regex::RegexBuilder::new(text)
        .size_limit(SIZE_LIMIT)
        .nest_limit(NEST_LIMIT)
        .build()
        .map_err(|error| {
            let (label, help) = match error {
                regex::Error::CompiledTooBig(_) => (
                    "too large: the compiled pattern is over 1 MiB".to_string(),
                    "use a smaller repetition count or an ASCII class such as `[A-Za-z0-9_]` in place of `\\w`".to_string(),
                ),
                other => (other.to_string(), HELP.to_string()),
            };
            PatternError {
                message: format!("`{text}` is not a valid pattern"),
                label,
                help,
                start: 0,
                end: text.chars().count(),
            }
        })
}

const HELP: &str = "the notation is the one of the Rust `regex` crate (SPEC 13.2); a pattern in the source is checked when the program is compiled";

/// Converts the byte offsets of the parser's spans to character positions.
struct Offsets<'a> {
    text: &'a str,
}

impl Offsets<'_> {
    fn chars(&self, offset: usize) -> usize {
        self.text[..offset.min(self.text.len())].chars().count()
    }

    fn parse_error(&self, text: &str, error: &ast::Error) -> PatternError {
        use ast::ErrorKind::*;
        let (label, help): (String, &str) = match error.kind() {
            GroupUnclosed => ("this group is never closed".into(), "add the missing `)`"),
            GroupUnopened => (
                "this `)` closes no group".into(),
                "remove it, or add the `(` it closes; a literal parenthesis is `[)]`",
            ),
            ClassUnclosed => ("this class is never closed".into(), "add the missing `]`"),
            RepetitionMissing => (
                "there is nothing to repeat".into(),
                "put what is repeated before `*`, `+`, `?` or `{...}`",
            ),
            UnsupportedBackreference => (
                "a backreference".into(),
                "this engine has no backreferences or look-around, so that matching takes time proportional to the text; to compare two parts of a text, find them with groups and compare the strings",
            ),
            UnsupportedLookAround => (
                "look-around".into(),
                "this engine has no backreferences or look-around, so that matching takes time proportional to the text; to look at what comes before or after, use a group and read it from the match",
            ),
            NestLimitExceeded(_) => (
                "groups are nested too deeply".into(),
                "a pattern has at most 250 levels of groups",
            ),
            EscapeUnrecognized => (
                "unknown escape".into(),
                "in the string the backslash is doubled, `\"\\\\d\"`; in the pattern `\\d`, `\\w`, `\\s`, `\\b` and the escaped symbols are known",
            ),
            other => (other.to_string(), HELP),
        };
        // An error at the end of the text points at the last character.
        let mut start = self.chars(error.span().start.offset);
        let mut end = self.chars(error.span().end.offset);
        self.widen(&mut start, &mut end);
        PatternError {
            message: format!("`{text}` is not a valid pattern"),
            label,
            help: help.to_string(),
            start,
            end,
        }
    }

    fn translate_error(&self, text: &str, error: &regex_syntax::hir::Error) -> PatternError {
        use regex_syntax::hir::ErrorKind::*;
        let (label, help): (String, &str) = match error.kind() {
            UnicodePropertyNotFound | UnicodePropertyValueNotFound => (
                "unknown Unicode property".into(),
                "only general categories such as `\\p{L}`, `\\p{Lu}` and `\\p{Nd}` are available, not scripts such as `\\p{Greek}`",
            ),
            other => (other.to_string(), HELP),
        };
        let mut start = self.chars(error.span().start.offset);
        let mut end = self.chars(error.span().end.offset);
        self.widen(&mut start, &mut end);
        PatternError {
            message: format!("`{text}` is not a valid pattern"),
            label,
            help: help.to_string(),
            start,
            end,
        }
    }

    /// An empty range becomes the character at `start`, or the last one at the end of the text.
    fn widen(&self, start: &mut usize, end: &mut usize) {
        let count = self.text.chars().count();
        if *end <= *start {
            if *start >= count {
                *start = count.saturating_sub(1);
            }
            *end = (*start + 1).min(count);
        }
    }
}

/// The byte range of the first named group, in the order of the pattern.
fn named_group(ast: &Ast) -> Option<(usize, usize)> {
    match ast {
        Ast::Group(group) => {
            if matches!(group.kind, ast::GroupKind::CaptureName { .. }) {
                // Only the opening `(?<name>`, which is what names the group.
                let span = match &group.kind {
                    ast::GroupKind::CaptureName { name, .. } => {
                        (group.span.start.offset, name.span.end.offset + 1)
                    }
                    _ => unreachable!(),
                };
                return Some(span);
            }
            named_group(&group.ast)
        }
        Ast::Repetition(repetition) => named_group(&repetition.ast),
        Ast::Alternation(alternation) => alternation.asts.iter().find_map(named_group),
        Ast::Concat(concat) => concat.asts.iter().find_map(named_group),
        _ => None,
    }
}

/// A pattern that a function of `string` does: fixed text, with `^` before it or `$` after it.
struct FixedText {
    text: String,
    start: bool,
    end: bool,
}

impl FixedText {
    fn help(&self) -> String {
        let quoted = format!("\"{}\"", escape(&self.text));
        let what = match (self.start, self.end) {
            (false, false) | (true, true) if self.text.is_empty() => "`text.isEmpty()`".to_string(),
            (false, false) => format!(
                "`text.has({quoted})`, or `text.split({quoted})` and `text.replace({quoted}, ...)`"
            ),
            (true, false) => format!("`text.hasPrefix({quoted})`"),
            (false, true) => format!("`text.hasSuffix({quoted})`"),
            (true, true) => format!("`text == {quoted}`"),
        };
        format!(
            "a pattern that is only fixed text is {what}; the `string` functions do that, and a pattern is for what they cannot say"
        )
    }
}

/// `Some` when the whole pattern is one fixed text, between at most the anchors of the whole
/// text (`^`, `\A`, `$`, `\z`).
fn fixed_text(hir: &Hir) -> Option<FixedText> {
    let parts: Vec<&Hir> = match hir.kind() {
        HirKind::Concat(parts) => parts.iter().collect(),
        _ => vec![hir],
    };
    let mut parts = parts.as_slice();
    let mut start = false;
    let mut end = false;
    if let [first, rest @ ..] = parts
        && matches!(first.kind(), HirKind::Look(Look::Start))
    {
        start = true;
        parts = rest;
    }
    if let [rest @ .., last] = parts
        && matches!(last.kind(), HirKind::Look(Look::End))
    {
        end = true;
        parts = rest;
    }
    let text = match parts {
        [] => String::new(),
        [one] => match one.kind() {
            HirKind::Literal(literal) => String::from_utf8(literal.0.to_vec()).ok()?,
            HirKind::Empty => String::new(),
            _ => return None,
        },
        _ => return None,
    };
    Some(FixedText { text, start, end })
}

/// `text` written inside a string literal of the language.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '{' => out.push_str("\\{"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(text: &str) -> PatternError {
        check(text).expect_err(text)
    }

    #[test]
    fn valid_patterns() {
        for text in [
            r"^(\d{4})-(\d{2})-(\d{2})$",
            r"(\w+)@(\w+)",
            r"(?i)abc",
            r"\babc\b",
            r"(abc)",
            r"a{3}",
            "ab|c",
            r"[0-9]+",
            r"a*",
            r"(?:a|b)+?",
            r"\p{L}+",
            r"(?m)^a",
            r"^abc|def$",
            r"(?i)\w{20}",
            r"(?-u:\d)+",
            "^$|a",
            // `(?R)` is a flag of a real pattern (ADR 0036).
            "(?R)a+",
        ] {
            assert!(check(text).is_ok(), "{text}: {:?}", check(text).err());
        }
    }

    #[test]
    fn errors_point_inside_the_pattern() {
        let e = error(r"^(\d{4})-(\d{2}$");
        assert_eq!(e.message, r"`^(\d{4})-(\d{2}$` is not a valid pattern");
        assert_eq!(e.label, "this group is never closed");
        assert_eq!((e.start, e.end), (9, 10));
        assert_eq!(e.help, "add the missing `)`");

        let e = error("a)");
        assert_eq!(e.label, "this `)` closes no group");
        assert_eq!((e.start, e.end), (1, 2));

        let e = error("[ab");
        assert_eq!(e.label, "this class is never closed");
        assert_eq!(e.start, 0);

        let e = error("*a");
        assert_eq!(e.label, "there is nothing to repeat");
        assert_eq!((e.start, e.end), (0, 1));

        let e = error(r"a{2");
        assert_eq!(e.start, 1);
    }

    #[test]
    fn backreferences_and_look_around() {
        let e = error(r"(a)\1");
        assert_eq!(e.label, "a backreference");
        assert_eq!((e.start, e.end), (3, 5));
        assert!(e.help.contains("no backreferences or look-around"));
        for text in [r"a(?=b)", r"a(?!b)", r"(?<=a)b", r"(?<!a)b"] {
            assert_eq!(error(text).label, "look-around", "{text}");
        }
    }

    #[test]
    fn named_groups_are_refused() {
        let e = error(r"^(?P<year>\d+)$");
        assert_eq!(
            e.message,
            "`^(?P<year>\\d+)$` has a named group `(?P<year>`"
        );
        assert_eq!(e.label, "groups are read by position");
        assert_eq!((e.start, e.end), (1, 10));
        assert!(e.help.contains("write `(...)`"));
        let e = error(r"a(?<year>\d+)");
        assert_eq!((e.start, e.end), (1, 9));
        // Inside another group and a repetition.
        assert_eq!(error(r"(?:(?<n>a))+").label, "groups are read by position");
    }

    #[test]
    fn unknown_unicode_properties() {
        let e = error(r"\p{Greek}+");
        assert_eq!(e.label, "unknown Unicode property");
        assert_eq!((e.start, e.end), (0, 9));
    }

    #[test]
    fn a_pattern_that_can_match_invalid_utf8() {
        assert_eq!(error(r"(?-u).").label, "pattern can match invalid UTF-8");
    }

    #[test]
    fn fixed_text_is_refused() {
        let e = error("abc");
        assert_eq!(e.message, "`abc` is not a pattern");
        assert_eq!(e.label, "this is only fixed text");
        assert_eq!((e.start, e.end), (0, 3));
        assert!(e.help.contains(r#"`text.has("abc")`"#), "{}", e.help);
        assert!(error(r"\.").help.contains(r#"`text.has(".")`"#));
        assert!(error("^abc").help.contains(r#"`text.hasPrefix("abc")`"#));
        assert!(error(r"abc\z").help.contains(r#"`text.hasSuffix("abc")`"#));
        assert!(error(r"\Aabc$").help.contains(r#"`text == "abc"`"#));
        assert!(error("").help.contains("text.isEmpty()"));
        assert!(error("^$").help.contains("text.isEmpty()"));
        assert!(error("^").help.contains("hasPrefix(\"\")"));
        assert!(error("(?:abc)").help.contains("text.has"));
        // `(?R)` does not make fixed text a pattern (ADR 0036).
        assert!(error("(?R)abc").help.contains("text.has"));
        // Digits have no case, so the flag changes nothing.
        assert!(error("(?i)123").help.contains("text.has"));
        assert!(error(r"\{").help.contains(r#"`text.has("\{")`"#));
    }

    #[test]
    fn too_large() {
        let e = error(r"\w{100}");
        assert_eq!(e.label, "too large: the compiled pattern is over 1 MiB");
        assert!(e.help.contains("[A-Za-z0-9_]"));
        assert_eq!(error("(a{1000}){1000}").label, e.label);
        assert!(check(r"^(\w+)@(\w+)$").is_ok());
    }

    #[test]
    fn nested_too_deeply() {
        let deep = format!("{}a{}", "(".repeat(251), ")".repeat(251));
        assert_eq!(error(&deep).label, "groups are nested too deeply");
        let fine = format!("{}a+{}", "(?:".repeat(249), ")".repeat(249));
        assert!(check(&fine).is_ok());
    }

    #[test]
    fn the_engine_alone_accepts_what_the_language_refuses() {
        assert!(compile("abc").is_ok());
        assert!(compile("(?P<year>a)").is_ok());
        assert!(compile("(a").is_err());
    }

    #[test]
    fn positions_count_characters() {
        // `é` takes two bytes, the error is at the third character.
        let e = error("éé(");
        assert_eq!((e.start, e.end), (2, 3));
    }
}
