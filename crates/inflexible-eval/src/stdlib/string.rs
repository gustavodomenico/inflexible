//! `string`: immutable UTF-8 text whose unit is the grapheme (SPEC 2.6, 13.2).
//!
//! Lengths and positions count extended grapheme clusters. Searching functions (`has`, `split`,
//! `replace`, `hasPrefix`, `hasSuffix`) only match whole graphemes: `"e"` is not found inside an
//! `"é"` written as `e` followed by a combining accent.

use std::str::FromStr;

use num_bigint::BigInt;
use num_traits::ToPrimitive;
use unicode_segmentation::UnicodeSegmentation;

use super::{method, position, slice_bounds, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "string",
    functions: &[
        method("string", "length", 1, length),
        method("string", "isEmpty", 1, is_empty),
        method("string", "has", 2, has),
        method("string", "hasPrefix", 2, has_prefix),
        method("string", "hasSuffix", 2, has_suffix),
        method("string", "graphemes", 1, graphemes),
        method("string", "at", 2, at),
        method("string", "slice", 3, slice),
        method("string", "split", 2, split),
        method("string", "trim", 1, trim),
        method("string", "uppercase", 1, uppercase),
        method("string", "lowercase", 1, lowercase),
        method("string", "replace", 3, replace),
        method("string", "padStart", 3, pad_start),
        method("string", "padEnd", 3, pad_end),
        method("string", "toInt", 1, to_int),
        method("string", "toFloat", 1, to_float),
        method("string", "compare", 2, compare),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

// ----- Grapheme helpers -----------------------------------------------------------------------

/// Byte offsets where graphemes start, followed by `text.len()`: every grapheme boundary.
fn boundaries(text: &str) -> Vec<usize> {
    let mut offsets: Vec<usize> = text.grapheme_indices(true).map(|(at, _)| at).collect();
    offsets.push(text.len());
    offsets
}

fn is_boundary(boundaries: &[usize], offset: usize) -> bool {
    boundaries.binary_search(&offset).is_ok()
}

/// The first occurrence of the non-empty `part` in `text` that starts at or after the byte
/// offset `from` and both starts and ends on a grapheme boundary.
fn find_whole(text: &str, part: &str, boundaries: &[usize], from: usize) -> Option<usize> {
    let first = boundaries.partition_point(|&offset| offset < from);
    boundaries[first..].iter().copied().find(|&start| {
        text[start..].starts_with(part) && is_boundary(boundaries, start + part.len())
    })
}

/// The pieces of `text` between whole-grapheme occurrences of the non-empty `separator`.
fn split_whole<'a>(text: &'a str, separator: &str) -> Vec<&'a str> {
    let boundaries = boundaries(text);
    let mut pieces = Vec::new();
    let mut start = 0;
    while let Some(found) = find_whole(text, separator, &boundaries, start) {
        pieces.push(&text[start..found]);
        start = found + separator.len();
    }
    pieces.push(&text[start..]);
    pieces
}

// ----- Functions ------------------------------------------------------------------------------

fn length(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::int(s.as_str()?.graphemes(true).count()))
}

fn is_empty(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::bool(s.as_str()?.is_empty()))
}

fn has(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, part] = take(args)?;
    let (s, part) = (s.as_str()?, part.as_str()?);
    let found = part.is_empty() || find_whole(s, part, &boundaries(s), 0).is_some();
    Ok(Value::bool(found))
}

fn has_prefix(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, part] = take(args)?;
    let (s, part) = (s.as_str()?, part.as_str()?);
    let found = s.starts_with(part) && is_boundary(&boundaries(s), part.len());
    Ok(Value::bool(found))
}

fn has_suffix(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, part] = take(args)?;
    let (s, part) = (s.as_str()?, part.as_str()?);
    let found = s.ends_with(part) && is_boundary(&boundaries(s), s.len() - part.len());
    Ok(Value::bool(found))
}

fn graphemes(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::List(
        s.as_str()?.graphemes(true).map(Value::string).collect(),
    ))
}

fn at(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, index] = take(args)?;
    let (s, index) = (s.as_str()?, index.as_int()?);
    let grapheme = position(index, usize::MAX).and_then(|index| s.graphemes(true).nth(index));
    Ok(Value::option(grapheme.map(Value::string)))
}

/// The graphemes in `[start, end)`, with the same clamping rules as `list::slice`.
fn slice(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, start, end] = take(args)?;
    let text = s.as_str()?;
    let boundaries = boundaries(text);
    let count = boundaries.len() - 1;
    let (start, end) = slice_bounds(start.as_int()?, end.as_int()?, count);
    if start == 0 && end == count {
        return Ok(s);
    }
    Ok(Value::string(&text[boundaries[start]..boundaries[end]]))
}

/// An empty separator splits the text into its graphemes.
fn split(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, separator] = take(args)?;
    let (s, separator) = (s.as_str()?, separator.as_str()?);
    if separator.is_empty() {
        return Ok(Value::List(s.graphemes(true).map(Value::string).collect()));
    }
    let pieces = split_whole(s, separator);
    Ok(Value::List(pieces.into_iter().map(Value::string).collect()))
}

fn trim(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::string(s.as_str()?.trim()))
}

fn uppercase(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::string(s.as_str()?.to_uppercase()))
}

fn lowercase(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    Ok(Value::string(s.as_str()?.to_lowercase()))
}

/// Replaces every whole-grapheme occurrence of `old`. An empty `old` changes nothing.
fn replace(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, old, new] = take(args)?;
    let (text, old, new) = (s.as_str()?, old.as_str()?, new.as_str()?);
    if old.is_empty() {
        return Ok(s);
    }
    Ok(Value::string(split_whole(text, old).join(new)))
}

/// The most bytes of padding `padStart` and `padEnd` add (SPEC 7.3, 13.2): more is the fatal
/// error `out of memory`, reported before building anything.
const MAX_PADDING_BYTES: usize = 256 * 1024 * 1024;

/// The graphemes that `padStart` and `padEnd` add so that `s` has `length` graphemes: `fill`
/// repeated and cut to the graphemes that are missing. `None` when nothing is added: `s` already
/// has `length` graphemes or more, or `fill` is empty.
fn padding(s: &str, length: &BigInt, fill: &str) -> Result<Option<String>, Fatal> {
    let fill: Vec<&str> = fill.graphemes(true).collect();
    let missing = length - s.graphemes(true).count();
    if fill.is_empty() || missing <= BigInt::ZERO {
        return Ok(None);
    }
    // Padding over the limit is the "out of memory" fatal error (SPEC 7.3), decided from the
    // arguments before any text is built.
    let out_of_memory = || Fatal::new("out of memory");
    let missing = missing.to_usize().ok_or_else(out_of_memory)?;
    let whole = fill.concat();
    let rest = fill[..missing % fill.len()].concat();
    (missing / fill.len())
        .checked_mul(whole.len())
        .and_then(|bytes| bytes.checked_add(rest.len()))
        .filter(|&bytes| bytes <= MAX_PADDING_BYTES)
        .ok_or_else(out_of_memory)?;
    Ok(Some(whole.repeat(missing / fill.len()) + &rest))
}

/// `s` with `fill` added at the start until it has `length` graphemes (see [`padding`]).
fn pad_start(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, length, fill] = take(args)?;
    let added = padding(s.as_str()?, length.as_int()?, fill.as_str()?)?;
    Ok(match added {
        Some(added) => Value::string(added + s.as_str()?),
        None => s,
    })
}

/// `s` with `fill` added at the end until it has `length` graphemes (see [`padding`]).
fn pad_end(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s, length, fill] = take(args)?;
    let added = padding(s.as_str()?, length.as_int()?, fill.as_str()?)?;
    Ok(match added {
        Some(added) => Value::string(format!("{}{added}", s.as_str()?)),
        None => s,
    })
}

/// An optional `-` followed by one or more ASCII digits.
fn is_integer_text(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// An optional `-`, one or more ASCII digits, and optionally `.` and one or more digits.
fn is_float_text(text: &str) -> bool {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    all_digits(whole) && fraction.is_none_or(all_digits)
}

fn to_int(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    let text = s.as_str()?;
    let parsed = if is_integer_text(text) {
        BigInt::from_str(text).ok()
    } else {
        None
    };
    Ok(match parsed {
        Some(n) => Value::ok(Value::int(n)),
        None => Value::err(Value::string(format!("\"{text}\" is not an integer"))),
    })
}

fn to_float(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [s] = take(args)?;
    let text = s.as_str()?;
    let parsed = if is_float_text(text) {
        f64::from_str(text).ok()
    } else {
        None
    };
    Ok(match parsed {
        Some(x) if x.is_finite() => Value::ok(Value::finite(x)),
        Some(_) => Value::err(Value::string(format!(
            "\"{text}\" is too large for a float"
        ))),
        None => Value::err(Value::string(format!("\"{text}\" is not a float"))),
    })
}

fn compare(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [a, b] = take(args)?;
    Ok(Value::order(a.as_str()?.cmp(b.as_str()?)))
}

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use super::*;
    use crate::stdlib::testing::{call, int, order, string, strings};

    /// "é" written as `e` followed by U+0301 COMBINING ACUTE ACCENT: one grapheme, two chars.
    const E_ACUTE: &str = "e\u{301}";
    /// A family emoji: one grapheme made of several code points joined by ZWJ.
    const FAMILY: &str = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";

    fn call1(name: &str, s: &str) -> Value {
        call(&MODULE, name, vec![string(s)]).expect("no fatal error")
    }

    fn call2(name: &str, a: &str, b: &str) -> Value {
        call(&MODULE, name, vec![string(a), string(b)]).expect("no fatal error")
    }

    #[test]
    fn length_counts_graphemes() {
        assert_eq!(call1("length", "hello"), int(5));
        assert_eq!(call1("length", &format!("caf{E_ACUTE}")), int(4));
        assert_eq!(call1("length", FAMILY), int(1));
        assert_eq!(call1("length", ""), int(0));
        assert_eq!(call1("isEmpty", ""), Value::bool(true));
        assert_eq!(call1("isEmpty", " "), Value::bool(false));
    }

    #[test]
    fn graphemes_and_at() {
        let text = format!("a{E_ACUTE}{FAMILY}");
        assert_eq!(call1("graphemes", &text), strings(&["a", E_ACUTE, FAMILY]));
        let at = |index: i64| call(&MODULE, "at", vec![string(&text), int(index)]);
        assert_eq!(at(1), Ok(Value::some(string(E_ACUTE))));
        assert_eq!(at(2), Ok(Value::some(string(FAMILY))));
        assert_eq!(at(3), Ok(Value::none()));
        assert_eq!(at(-1), Ok(Value::none()));
    }

    #[test]
    fn slice_counts_graphemes_and_clamps() {
        let text = format!("x{E_ACUTE}{FAMILY}yz");
        let slice = |start: i64, end: i64| {
            call(&MODULE, "slice", vec![string(&text), int(start), int(end)])
        };
        assert_eq!(slice(1, 3), Ok(string(&format!("{E_ACUTE}{FAMILY}"))));
        assert_eq!(slice(-5, 2), Ok(string(&format!("x{E_ACUTE}"))));
        assert_eq!(slice(3, 100), Ok(string("yz")));
        assert_eq!(slice(4, 2), Ok(string("")));
        assert_eq!(slice(0, 100), Ok(string(&text)));
    }

    #[test]
    fn searching_matches_whole_graphemes() {
        let cafe = format!("caf{E_ACUTE}");
        assert_eq!(call2("has", &cafe, "e"), Value::bool(false));
        assert_eq!(call2("has", &cafe, E_ACUTE), Value::bool(true));
        assert_eq!(call2("has", &cafe, "af"), Value::bool(true));
        assert_eq!(call2("has", &cafe, ""), Value::bool(true));
        assert_eq!(call2("hasSuffix", &cafe, "e"), Value::bool(false));
        assert_eq!(call2("hasSuffix", &cafe, E_ACUTE), Value::bool(true));
        assert_eq!(call2("hasPrefix", &cafe, "ca"), Value::bool(true));
        assert_eq!(call2("hasPrefix", E_ACUTE, "e"), Value::bool(false));
        assert_eq!(call2("hasPrefix", "abc", ""), Value::bool(true));
        assert_eq!(call2("hasSuffix", "abc", "bc"), Value::bool(true));
        assert_eq!(call2("hasSuffix", "abc", "abcd"), Value::bool(false));
    }

    #[test]
    fn split() {
        assert_eq!(call2("split", "a,b,,c", ","), strings(&["a", "b", "", "c"]));
        assert_eq!(call2("split", "abc", ","), strings(&["abc"]));
        assert_eq!(call2("split", "", ","), strings(&[""]));
        assert_eq!(call2("split", "a::b", "::"), strings(&["a", "b"]));
        let text = format!("a{E_ACUTE}b");
        assert_eq!(call2("split", &text, ""), strings(&["a", E_ACUTE, "b"]));
        assert_eq!(call2("split", &text, "e"), strings(&[&text]));
    }

    #[test]
    fn replace_trim_and_case() {
        let replace = |s: &str, old: &str, new: &str| {
            call(
                &MODULE,
                "replace",
                vec![string(s), string(old), string(new)],
            )
        };
        assert_eq!(replace("a-b-c", "-", "+"), Ok(string("a+b+c")));
        assert_eq!(replace("abc", "", "+"), Ok(string("abc")));
        let cafe = format!("caf{E_ACUTE}");
        assert_eq!(replace(&cafe, "e", "x"), Ok(string(&cafe)));
        assert_eq!(call1("trim", "  hi \n"), string("hi"));
        assert_eq!(call1("uppercase", "straße"), string("STRASSE"));
        assert_eq!(call1("lowercase", "ÀB"), string("àb"));
    }

    #[test]
    fn to_int_accepts_only_plain_integers() {
        assert_eq!(call1("toInt", "42"), Value::ok(int(42)));
        assert_eq!(call1("toInt", "-7"), Value::ok(int(-7)));
        let huge = "123456789012345678901234567890";
        let expected = Value::int(BigInt::from_str(huge).expect("valid"));
        assert_eq!(call1("toInt", huge), Value::ok(expected));
        for bad in ["abc", "", "-", "+1", "1_000", " 1", "1.0", "١٢"] {
            let message = format!("\"{bad}\" is not an integer");
            assert_eq!(call1("toInt", bad), Value::err(string(&message)), "{bad}");
        }
        assert_eq!(
            call1("toInt", "abc"),
            Value::err(string("\"abc\" is not an integer"))
        );
    }

    #[test]
    fn to_float_accepts_digits_with_optional_fraction() {
        assert_eq!(call1("toFloat", "2.5"), Value::ok(Value::Float(2.5)));
        assert_eq!(call1("toFloat", "-0.125"), Value::ok(Value::Float(-0.125)));
        assert_eq!(call1("toFloat", "3"), Value::ok(Value::Float(3.0)));
        for bad in ["", "1.", ".5", "1e5", "inf", "NaN", "-", "1.2.3", "+1.0"] {
            let message = format!("\"{bad}\" is not a float");
            assert_eq!(call1("toFloat", bad), Value::err(string(&message)), "{bad}");
        }
        let huge = "9".repeat(400);
        let result = call1("toFloat", &huge);
        assert!(result.as_result().expect("a result").is_err());
    }

    #[test]
    fn compare_returns_order() {
        assert_eq!(call2("compare", "a", "b"), order(Ordering::Less));
        assert_eq!(call2("compare", "b", "b"), order(Ordering::Equal));
        assert_eq!(call2("compare", "b", "a"), order(Ordering::Greater));
    }

    #[test]
    fn wrong_types_are_type_errors() {
        assert!(call(&MODULE, "length", vec![int(1)]).is_err());
    }

    fn pad(name: &str, s: &str, length: i64, fill: &str) -> Value {
        call(&MODULE, name, vec![string(s), int(length), string(fill)]).expect("no fatal error")
    }

    #[test]
    fn padding_adds_fill_up_to_the_length() {
        assert_eq!(pad("padStart", "7", 3, " "), string("  7"));
        assert_eq!(pad("padEnd", "7", 3, " "), string("7  "));
        assert_eq!(pad("padStart", "", 2, "0"), string("00"));
        assert_eq!(pad("padEnd", "ab", 3, "."), string("ab."));
    }

    #[test]
    fn padding_never_shortens() {
        for name in ["padStart", "padEnd"] {
            assert_eq!(pad(name, "hello", 3, " "), string("hello"), "{name}");
            assert_eq!(pad(name, "hello", 5, " "), string("hello"), "{name}");
            assert_eq!(pad(name, "hello", -1, " "), string("hello"), "{name}");
        }
    }

    #[test]
    fn an_empty_fill_changes_nothing() {
        assert_eq!(pad("padStart", "ab", 5, ""), string("ab"));
        assert_eq!(pad("padEnd", "ab", 5, ""), string("ab"));
    }

    #[test]
    fn a_long_fill_repeats_and_is_cut_to_the_missing_graphemes() {
        assert_eq!(pad("padStart", "abc", 8, "123"), string("12312abc"));
        assert_eq!(pad("padEnd", "abc", 8, "123"), string("abc12312"));
        assert_eq!(pad("padStart", "abc", 4, "123"), string("1abc"));
        assert_eq!(pad("padEnd", "abc", 4, "-="), string("abc-"));
    }

    #[test]
    fn padding_counts_graphemes() {
        // "café" written with a combining accent has 4 graphemes, so one more is missing.
        let cafe = format!("caf{E_ACUTE}");
        assert_eq!(pad("padStart", &cafe, 5, "*"), string(&format!("*{cafe}")));
        // A fill grapheme made of several code points counts as one.
        let fill = format!("{FAMILY}{E_ACUTE}");
        let padded = pad("padEnd", "x", 4, &fill);
        assert_eq!(padded, string(&format!("x{FAMILY}{E_ACUTE}{FAMILY}")));
        assert_eq!(call1("length", padded.as_str().expect("a string")), int(4));
    }

    #[test]
    fn padding_that_does_not_fit_in_memory_is_fatal() {
        let huge = Value::int(BigInt::from(10).pow(30));
        let error =
            call(&MODULE, "padStart", vec![string("a"), huge, string(" ")]).expect_err("too large");
        assert_eq!(error.message, "out of memory");
        assert!(!error.internal);
        // Short enough for a `usize`, but over the limit: refused before allocating.
        for name in ["padStart", "padEnd"] {
            let length = Value::int(BigInt::from(100_000_000_000_000_u64));
            let args = vec![string("a"), length, string("x")];
            let error = call(&MODULE, name, args).expect_err("over the limit");
            assert_eq!(error.message, "out of memory", "{name}");
        }
        // The limit counts bytes: one more than the limit is refused.
        let length = Value::int(BigInt::from(MAX_PADDING_BYTES + 1));
        let args = vec![string(""), length, string("x")];
        let error = call(&MODULE, "padEnd", args).expect_err("one over");
        assert_eq!(error.message, "out of memory");
    }
}
