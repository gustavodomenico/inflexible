//! Explaining how a file differs from its canonical text.
//!
//! The two texts are compared line by line (a patience diff anchored on the lines that occur
//! once on each side, with Myers' algorithm between anchors). Each run of differing lines,
//! split where the code realigns, is one difference, described by what changed:
//! indentation, spaces, a trailing comma, blank lines, line breaks or line length. The first
//! [`MAX_DIFFERENCES`] are reported; the last one says how many more there are. Lines that are
//! still too long in canonical form are reported too: the formatter cannot shorten them.

use super::doc::{INDENT, WIDTH};
use crate::diagnostic::Diagnostic;
use crate::source::SourceFile;
use crate::span::Span;

/// How many differences are reported per file.
pub(super) const MAX_DIFFERENCES: usize = 3;

/// The end of the help of every error that `inflexible fmt` fixes.
pub(super) const FMT_HELP: &str = "run `inflexible fmt` to format the file";

/// Beyond this many edits, the differing region is reported as a whole.
const MAX_EDITS: usize = 400;

/// A line of the file: where it starts and its text, without the line break.
#[derive(Debug, Clone, Copy)]
struct SourceLine<'a> {
    start: usize,
    text: &'a str,
}

/// Lines `a.0..a.1` of the file are replaced by lines `b.0..b.1` of the canonical text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Hunk {
    a: (usize, usize),
    b: (usize, usize),
}

pub(super) fn differences(source: &SourceFile, canonical: &str) -> Vec<Diagnostic> {
    let text = source.text();
    let mut diagnostics = Vec::new();
    if text == canonical {
        diagnostics.extend(too_long(&lines(canonical), &[]));
        return diagnostics;
    }

    let original = lines(text);
    let expected = lines(canonical);
    if let Some(offset) = text.find('\r') {
        let crlf = text[offset..].starts_with("\r\n");
        let message = if crlf {
            "lines end with `\\r\\n`"
        } else {
            "carriage returns are not allowed"
        };
        diagnostics.push(
            Diagnostic::new(message, Span::new(offset, offset + 1))
                .with_label("carriage return")
                .with_help(format!(
                    "inflexible files use LF (`\\n`) line endings; {FMT_HELP}"
                )),
        );
    }

    let hunks = diff(&original, &expected)
        .into_iter()
        .flat_map(|hunk| align(hunk, &original, &expected))
        .collect();
    let hunks = split_changed_lines(hunks, &original, &expected);
    let shown = hunks.len().min(MAX_DIFFERENCES);
    for (index, hunk) in hunks.iter().take(shown).enumerate() {
        let mut diagnostic = describe(text, &original, &expected, *hunk);
        if index + 1 == shown && hunks.len() > shown {
            let more = hunks.len() - shown;
            let help = diagnostic.help.take().unwrap_or_default();
            let others = if more == 1 {
                "1 more difference".to_string()
            } else {
                format!("{more} more differences")
            };
            let prefix = help.strip_suffix(FMT_HELP).unwrap_or(&help);
            diagnostic.help = Some(format!("{prefix}this file has {others} below; {FMT_HELP}"));
        }
        diagnostics.push(diagnostic);
    }

    if !text.is_empty() && !text.ends_with('\n') && hunks.is_empty() {
        let end = text.len();
        let start = end - text.chars().next_back().map_or(0, char::len_utf8);
        diagnostics.push(
            Diagnostic::new("the file must end with a line break", Span::new(start, end))
                .with_label("no line break after this")
                .with_help(FMT_HELP),
        );
    }

    // Lines that are the same in both texts but too long: the formatter cannot fix them.
    let mut same = Vec::new();
    let (mut a, mut b) = (0, 0);
    for hunk in hunks.iter().chain(std::iter::once(&Hunk {
        a: (original.len(), original.len()),
        b: (expected.len(), expected.len()),
    })) {
        while a < hunk.a.0 && b < hunk.b.0 {
            same.push(a);
            a += 1;
            b += 1;
        }
        a = hunk.a.1;
        b = hunk.b.1;
    }
    diagnostics.extend(too_long(&original, &same));
    diagnostics.sort_by_key(|d| d.primary.span.start);
    diagnostics
}

/// The lines of `text`, without line breaks or a carriage return before them. A final line
/// break does not start another line.
fn lines(text: &str) -> Vec<SourceLine<'_>> {
    let mut result = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
        let line = &text[start..end];
        result.push(SourceLine {
            start,
            text: line.strip_suffix('\r').unwrap_or(line),
        });
        start = end + 1;
    }
    result
}

/// Errors for the lines (all of them when `only` is empty) longer than [`WIDTH`] columns.
fn too_long(lines: &[SourceLine<'_>], only: &[usize]) -> Vec<Diagnostic> {
    let all: Vec<usize>;
    let indices = if only.is_empty() {
        all = (0..lines.len()).collect();
        &all
    } else {
        only
    };
    indices
        .iter()
        .filter_map(|&index| {
            let line = lines[index];
            let columns = line.text.chars().count();
            (columns > WIDTH).then(|| {
                Diagnostic::new(
                    format!("this line is {columns} columns long; the limit is {WIDTH}"),
                    beyond_limit(line),
                )
                .with_label(format!("column {} and after", WIDTH + 1))
                .with_help(
                    "the formatter cannot make it short enough: give part of it a name with \
                     `let` (long texts belong in resource files)",
                )
            })
        })
        .collect()
}

/// The part of a line after the column limit.
fn beyond_limit(line: SourceLine<'_>) -> Span {
    let offset = line
        .text
        .char_indices()
        .nth(WIDTH)
        .map_or(line.text.len(), |(i, _)| i);
    Span::new(line.start + offset, line.start + line.text.len())
}

/// The runs of lines that differ.
fn diff(a: &[SourceLine<'_>], b: &[SourceLine<'_>]) -> Vec<Hunk> {
    let prefix = a
        .iter()
        .zip(b)
        .take_while(|(x, y)| x.text == y.text)
        .count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x.text == y.text)
        .count();
    let a_mid: Vec<&str> = a[prefix..a.len() - suffix].iter().map(|l| l.text).collect();
    let b_mid: Vec<&str> = b[prefix..b.len() - suffix].iter().map(|l| l.text).collect();
    if a_mid.is_empty() && b_mid.is_empty() {
        return Vec::new();
    }
    let mut script = Vec::new();
    edits(&a_mid, &b_mid, &mut script);
    hunks(&script, prefix)
}

/// The edits from `a` to `b` (patience diff): the lines that occur exactly once on each side
/// anchor the comparison, so that a declaration matches itself rather than a blank line
/// elsewhere; the lines between anchors are compared with Myers' algorithm.
fn edits(a: &[&str], b: &[&str], out: &mut Vec<Edit>) {
    let anchors = unique_common_lines(a, b);
    if anchors.is_empty() {
        match myers(a, b) {
            Some(script) => out.extend(script),
            None => {
                out.extend(std::iter::repeat_n(Edit::Delete, a.len()));
                out.extend(std::iter::repeat_n(Edit::Insert, b.len()));
            }
        }
        return;
    }
    let (mut i, mut j) = (0, 0);
    for (x, y) in anchors {
        edits(&a[i..x], &b[j..y], out);
        out.push(Edit::Same);
        (i, j) = (x + 1, y + 1);
    }
    edits(&a[i..], &b[j..], out);
}

/// The pairs `(i, j)` with `a[i] == b[j]`, a non-blank line that occurs once in `a` and once
/// in `b`, keeping the longest run in which both indices increase.
fn unique_common_lines(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    use std::collections::HashMap;
    let mut counts: HashMap<&str, (usize, usize, usize, usize)> = HashMap::new();
    for (i, line) in a.iter().enumerate() {
        if !line.trim().is_empty() {
            let entry = counts.entry(line).or_insert((0, 0, 0, 0));
            entry.0 += 1;
            entry.1 = i;
        }
    }
    for (j, line) in b.iter().enumerate() {
        if let Some(entry) = counts.get_mut(line) {
            entry.2 += 1;
            entry.3 = j;
        }
    }
    let mut pairs: Vec<(usize, usize)> = counts
        .values()
        .filter(|&&(in_a, _, in_b, _)| in_a == 1 && in_b == 1)
        .map(|&(_, i, _, j)| (i, j))
        .collect();
    pairs.sort_unstable();

    // Longest increasing subsequence of the `j`s (patience sorting).
    let mut piles: Vec<usize> = Vec::new(); // index into `pairs` of the top of each pile
    let mut previous: Vec<Option<usize>> = vec![None; pairs.len()];
    for (index, &(_, j)) in pairs.iter().enumerate() {
        let pile = piles.partition_point(|&top| pairs[top].1 < j);
        previous[index] = pile.checked_sub(1).map(|p| piles[p]);
        if pile == piles.len() {
            piles.push(index);
        } else {
            piles[pile] = index;
        }
    }
    let mut result = Vec::new();
    let mut cursor = piles.last().copied();
    while let Some(index) = cursor {
        result.push(pairs[index]);
        cursor = previous[index];
    }
    result.reverse();
    result
}

/// Splits a run of differing lines where the code on both sides is the same apart from spaces
/// and commas, so that each part covers only the lines of one change. Blank lines missing or
/// extra on one side are parts of their own. Parts whose lines are equal are dropped.
fn align(hunk: Hunk, original: &[SourceLine<'_>], expected: &[SourceLine<'_>]) -> Vec<Hunk> {
    let code = |line: &SourceLine<'_>| -> String {
        line.text
            .chars()
            .filter(|c| !c.is_whitespace() && *c != ',')
            .collect()
    };
    let a: Vec<String> = original[hunk.a.0..hunk.a.1].iter().map(code).collect();
    let b: Vec<String> = expected[hunk.b.0..hunk.b.1].iter().map(code).collect();
    let mut parts = Vec::new();
    let (mut i, mut j) = (0, 0);
    let (mut a_length, mut b_length) = (0, 0);
    let mut start = (0, 0);
    while i < a.len() || j < b.len() {
        // Where both sides are level, blank lines on both sides pair up, and a blank line only
        // on the canonical side goes first, so that it does not join the change after it.
        let level = a_length == b_length;
        let blank_a = i < a.len() && a[i].is_empty();
        let blank_b = j < b.len() && b[j].is_empty();
        if level && blank_a && blank_b {
            i += 1;
            j += 1;
        } else if j >= b.len() || (i < a.len() && a_length <= b_length && !(level && blank_b)) {
            a_length += a[i].len();
            i += 1;
        } else {
            b_length += b[j].len();
            j += 1;
        }
        let boundary = a_length == b_length && (i, j) != start;
        if boundary || (i == a.len() && j == b.len()) {
            parts.push(Hunk {
                a: (hunk.a.0 + start.0, hunk.a.0 + i),
                b: (hunk.b.0 + start.1, hunk.b.0 + j),
            });
            start = (i, j);
        }
    }
    parts.retain(|part| {
        let a = &original[part.a.0..part.a.1];
        let b = &expected[part.b.0..part.b.1];
        a.len() != b.len() || a.iter().zip(b).any(|(x, y)| x.text != y.text)
    });
    // Consecutive lines that are only removed (or only added) are one difference.
    let mut merged: Vec<Hunk> = Vec::new();
    for part in parts {
        let only_removed = |h: &Hunk| h.b.0 == h.b.1;
        let only_added = |h: &Hunk| h.a.0 == h.a.1;
        match merged.last_mut() {
            Some(last)
                if last.a.1 == part.a.0
                    && last.b.1 == part.b.0
                    && ((only_removed(last) && only_removed(&part))
                        || (only_added(last) && only_added(&part))) =>
            {
                last.a.1 = part.a.1;
                last.b.1 = part.b.1;
            }
            _ => merged.push(part),
        }
    }
    merged
}

/// A run of lines replaced by as many lines is reported line by line: each changed line is
/// its own difference.
fn split_changed_lines(
    hunks: Vec<Hunk>,
    original: &[SourceLine<'_>],
    expected: &[SourceLine<'_>],
) -> Vec<Hunk> {
    let mut result = Vec::new();
    for hunk in hunks {
        let length = hunk.a.1 - hunk.a.0;
        if length < 2 || length != hunk.b.1 - hunk.b.0 {
            result.push(hunk);
            continue;
        }
        for offset in 0..length {
            let (a, b) = (hunk.a.0 + offset, hunk.b.0 + offset);
            if original[a].text != expected[b].text {
                result.push(Hunk {
                    a: (a, a + 1),
                    b: (b, b + 1),
                });
            }
        }
    }
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edit {
    Same,
    Delete,
    Insert,
}

/// The shortest edit script from `a` to `b`, or `None` when it has more than [`MAX_EDITS`]
/// edits.
fn myers(a: &[&str], b: &[&str]) -> Option<Vec<Edit>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m).min(MAX_EDITS as isize);
    let offset = max + 1;
    let mut v = vec![0isize; 2 * max as usize + 3];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'outer: for d in 0..=max {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let index = (k + offset) as usize;
            let mut x = if k == -d || (k != d && v[index - 1] < v[index + 1]) {
                v[index + 1]
            } else {
                v[index - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[index] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'outer;
            }
            k += 2;
        }
    }
    let d_final = found?;
    // Walk back through the saved frontiers.
    let mut edits = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (1..=d_final).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let index = (k + offset) as usize;
        let previous_k = if k == -d || (k != d && v[index - 1] < v[index + 1]) {
            k + 1
        } else {
            k - 1
        };
        let previous_x = v[(previous_k + offset) as usize];
        let previous_y = previous_x - previous_k;
        while x > previous_x && y > previous_y {
            edits.push(Edit::Same);
            x -= 1;
            y -= 1;
        }
        if x == previous_x {
            edits.push(Edit::Insert);
        } else {
            edits.push(Edit::Delete);
        }
        x = previous_x;
        y = previous_y;
    }
    while x > 0 && y > 0 {
        edits.push(Edit::Same);
        x -= 1;
        y -= 1;
    }
    edits.reverse();
    Some(edits)
}

fn hunks(edits: &[Edit], start: usize) -> Vec<Hunk> {
    let mut result = Vec::new();
    let (mut a, mut b) = (start, start);
    let mut open: Option<Hunk> = None;
    for edit in edits {
        match edit {
            Edit::Same => {
                if let Some(hunk) = open.take() {
                    result.push(hunk);
                }
                a += 1;
                b += 1;
            }
            Edit::Delete | Edit::Insert => {
                let hunk = open.get_or_insert(Hunk {
                    a: (a, a),
                    b: (b, b),
                });
                if *edit == Edit::Delete {
                    a += 1;
                    hunk.a.1 = a;
                } else {
                    b += 1;
                    hunk.b.1 = b;
                }
            }
        }
    }
    result.extend(open);
    result
}

// ----- describing a difference -------------------------------------------------------------

fn describe(
    text: &str,
    original: &[SourceLine<'_>],
    expected: &[SourceLine<'_>],
    hunk: Hunk,
) -> Diagnostic {
    let a = &original[hunk.a.0..hunk.a.1];
    let b = &expected[hunk.b.0..hunk.b.1];

    if let Some(&line) = a.iter().find(|line| line.text.chars().count() > WIDTH) {
        let columns = line.text.chars().count();
        let still_long = b.iter().any(|l| l.text.chars().count() > WIDTH);
        let help = if still_long {
            "the formatter cannot make it short enough: give part of it a name with `let` \
             (long texts belong in resource files)"
                .to_string()
        } else {
            format!("{}{FMT_HELP}", expected_lines(b))
        };
        return Diagnostic::new(
            format!("this line is {columns} columns long; the limit is {WIDTH}"),
            beyond_limit(line),
        )
        .with_label(format!("column {} and after", WIDTH + 1))
        .with_help(help);
    }

    if a.is_empty() {
        return insertion(text, original, b, hunk.a.0);
    }
    if b.is_empty() {
        return deletion(original, a, hunk.a.0);
    }
    if a.len() == b.len() {
        let (x, y) = a
            .iter()
            .zip(b)
            .find(|(x, y)| x.text != y.text)
            .map(|(x, y)| (*x, *y))
            .expect("a hunk has a differing line");
        return changed_line(x, y);
    }

    let span = lines_span(a);
    let (message, label) = if b.len() == 1 {
        (
            "this fits on one line".to_string(),
            format!("expected `{}`", shorten(b[0].text.trim())),
        )
    } else if a.len() == 1 {
        (
            format!("this spans {} lines in canonical form", b.len()),
            format!("expected over {} lines", b.len()),
        )
    } else {
        (
            "the line breaks here are not canonical".to_string(),
            format!("expected over {} lines", b.len()),
        )
    };
    Diagnostic::new(message, span)
        .with_label(label)
        .with_help(format!("{}{FMT_HELP}", expected_lines(b)))
}

/// Canonical lines are missing before line `at` of the file.
fn insertion(
    text: &str,
    original: &[SourceLine<'_>],
    b: &[SourceLine<'_>],
    at: usize,
) -> Diagnostic {
    let span = match original.get(at) {
        Some(line) => line_span(*line),
        None => {
            let end = text.len();
            Span::new(end, end)
        }
    };
    if b.iter().all(|line| line.text.is_empty()) {
        let top_level = original
            .get(at)
            .is_some_and(|line| !line.text.starts_with(' ') && !line.text.starts_with('}'));
        let message = if top_level {
            "a blank line is expected between declarations"
        } else {
            "a blank line is expected here"
        };
        return Diagnostic::new(message, span)
            .with_label("a blank line is expected before this line")
            .with_help(FMT_HELP);
    }
    Diagnostic::new("a line is missing here", span)
        .with_label(format!(
            "expected `{}` before this",
            shorten(b[0].text.trim())
        ))
        .with_help(format!("{}{FMT_HELP}", expected_lines(b)))
}

/// Lines of the file that the canonical text does not have.
fn deletion(original: &[SourceLine<'_>], a: &[SourceLine<'_>], at: usize) -> Diagnostic {
    let span = lines_span(a);
    if a.iter().all(|line| line.text.trim().is_empty()) {
        let next = original[at + a.len()..]
            .iter()
            .find(|line| !line.text.trim().is_empty());
        let message = if at == 0 {
            "a file cannot start with a blank line"
        } else if next.is_none() {
            "a file cannot end with blank lines"
        } else if next.is_some_and(|line| {
            !line.text.starts_with(char::is_whitespace) && !line.text.starts_with('}')
        }) {
            "declarations are separated by exactly one blank line"
        } else {
            "blank lines are not allowed inside a declaration"
        };
        let label = if a.len() > 1 {
            "remove these lines"
        } else {
            "remove this line"
        };
        return Diagnostic::new(message, span)
            .with_label(label)
            .with_help(FMT_HELP);
    }
    Diagnostic::new("this line is not expected here", span)
        .with_label("the canonical text has no line here")
        .with_help(FMT_HELP)
}

/// A line that is replaced by a single canonical line.
fn changed_line(a: SourceLine<'_>, b: SourceLine<'_>) -> Diagnostic {
    let (a_indent, a_rest) = split_indent(a.text);
    let (b_indent, b_rest) = split_indent(b.text);

    if a_indent != b_indent {
        let span = if a_indent.is_empty() {
            Span::new(
                a.start,
                a.start + a_rest.chars().next().map_or(0, char::len_utf8),
            )
        } else {
            Span::new(a.start, a.start + a_indent.len())
        };
        // When more than the indentation differs, the help shows the whole line.
        let expected = if a_rest == b_rest {
            String::new()
        } else {
            expected_lines(&[b])
        };
        let help = format!("indentation is {INDENT} spaces per level; {expected}{FMT_HELP}");
        if a_indent.contains('\t') {
            return Diagnostic::new("tabs are not allowed", span)
                .with_label(format!("expected {}", spaces(b_indent.len())))
                .with_help(help);
        }
        let message = format!("expected {} of indentation", spaces(b_indent.len()));
        return Diagnostic::new(message, span)
            .with_label(format!("found {}", spaces(a_indent.len())))
            .with_help(help);
    }

    if a.text.trim_end() == b.text {
        let trimmed = a.text.trim_end().len();
        return Diagnostic::new(
            "lines cannot end with spaces",
            Span::new(a.start + trimmed, a.start + a.text.len()),
        )
        .with_label("trailing spaces")
        .with_help(FMT_HELP);
    }

    let squeeze = |s: &str| -> String { s.chars().filter(|c| !c.is_whitespace()).collect() };
    if squeeze(a.text) == squeeze(b.text) {
        return spacing(a, b);
    }

    let without_commas = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != ',')
            .collect()
    };
    if without_commas(a.text) == without_commas(b.text) {
        let a_commas = a.text.matches(',').count();
        let b_commas = b.text.matches(',').count();
        if a_commas > b_commas {
            return Diagnostic::new("a list on one line has no trailing comma", line_span(a))
                .with_label(format!("expected `{}`", shorten(b_rest)))
                .with_help(FMT_HELP);
        }
        return Diagnostic::new(
            "a list that spans several lines ends with a comma",
            line_span(a),
        )
        .with_label(format!("expected `{}`", shorten(b_rest)))
        .with_help(FMT_HELP);
    }

    Diagnostic::new("this line is not in canonical form", line_span(a))
        .with_label(format!("expected `{}`", shorten(b_rest)))
        .with_help(FMT_HELP)
}

/// Two lines that differ only in spaces: points at the first place they differ.
fn spacing(a: SourceLine<'_>, b: SourceLine<'_>) -> Diagnostic {
    let a_chars: Vec<(usize, char)> = a.text.char_indices().collect();
    let b_chars: Vec<char> = b.text.chars().collect();
    let (mut i, mut j) = (0, 0);
    while i < a_chars.len() && j < b_chars.len() && a_chars[i].1 == b_chars[j] {
        i += 1;
        j += 1;
    }
    let at = |index: usize| a.start + a_chars.get(index).map_or(a.text.len(), |(o, _)| *o);
    let found_space = a_chars.get(i).is_some_and(|(_, c)| c.is_whitespace());
    let label = format!("expected `{}`", shorten(b.text.trim()));
    if found_space {
        let mut end = i;
        while end < a_chars.len() && a_chars[end].1.is_whitespace() {
            end += 1;
        }
        let span = Span::new(at(i), at(end));
        let tab = a_chars[i..end].iter().any(|(_, c)| *c == '\t');
        let message = if tab {
            "tabs are not allowed"
        } else if b_chars.get(j.wrapping_sub(1)) == Some(&' ') && j > 0 {
            "only one space is expected here"
        } else {
            "no space is expected here"
        };
        return Diagnostic::new(message, span)
            .with_label(label)
            .with_help(FMT_HELP);
    }
    // The canonical line has a space where the file has none.
    let offset = at(i);
    let end = a_chars
        .get(i)
        .map_or(offset, |(o, c)| a.start + o + c.len_utf8());
    Diagnostic::new("a space is expected here", Span::new(offset, end))
        .with_label(label)
        .with_help(FMT_HELP)
}

fn split_indent(line: &str) -> (&str, &str) {
    let rest = line.trim_start_matches([' ', '\t']);
    (&line[..line.len() - rest.len()], rest)
}

fn spaces(count: usize) -> String {
    match count {
        0 => "no spaces".to_string(),
        1 => "1 space".to_string(),
        n => format!("{n} spaces"),
    }
}

fn line_span(line: SourceLine<'_>) -> Span {
    let (indent, _) = split_indent(line.text);
    let start = line.start + indent.len();
    let end = (line.start + line.text.len()).max(start);
    Span::new(start, end)
}

fn lines_span(lines: &[SourceLine<'_>]) -> Span {
    let first = lines[0];
    let last = lines[lines.len() - 1];
    let start = line_span(first).start as usize;
    Span::new(start, (last.start + last.text.len()).max(start))
}

/// The canonical lines, for the help, when there are few enough to show.
fn expected_lines(lines: &[SourceLine<'_>]) -> String {
    const MAX_LINES: usize = 8;
    if lines.is_empty() || lines.len() > MAX_LINES {
        return String::new();
    }
    let mut out = String::from("expected:\n");
    for line in lines {
        out.push_str("    ");
        out.push_str(line.text);
        out.push('\n');
    }
    out
}

/// A line for a label, cut to a readable length.
fn shorten(text: &str) -> String {
    const MAX: usize = 60;
    if text.chars().count() <= MAX {
        text.to_string()
    } else {
        let cut: String = text.chars().take(MAX - 1).collect();
        format!("{cut}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts<'a>(lines: &[SourceLine<'a>]) -> Vec<&'a str> {
        lines.iter().map(|line| line.text).collect()
    }

    #[test]
    fn lines_drop_line_breaks_and_carriage_returns() {
        assert_eq!(texts(&lines("a\r\nb\n\nc")), vec!["a", "b", "", "c"]);
        assert_eq!(texts(&lines("a\n")), vec!["a"]);
        assert!(lines("").is_empty());
    }

    #[test]
    fn hunks_cover_the_differing_runs() {
        let a = lines("1\n2\n3\n4\n5\n");
        let b = lines("1\nx\n3\n4\n5\n6\n");
        assert_eq!(
            diff(&a, &b),
            vec![
                Hunk {
                    a: (1, 2),
                    b: (1, 2)
                },
                Hunk {
                    a: (5, 5),
                    b: (5, 6)
                }
            ]
        );
    }

    #[test]
    fn unique_lines_anchor_the_comparison() {
        // Without anchors, the blank line of the file could match the missing blank line and
        // turn the declaration into a deleted and an inserted line.
        let a = lines("import io\nfn f() {\n  x\n\n  y\n}\n");
        let b = lines("import io\n\nfn f() {\n  x\n  y\n}\n");
        assert_eq!(
            diff(&a, &b),
            vec![
                Hunk {
                    a: (1, 1),
                    b: (1, 2)
                },
                Hunk {
                    a: (3, 4),
                    b: (4, 4)
                }
            ]
        );
    }

    #[test]
    fn equal_texts_have_no_hunks() {
        let a = lines("x\ny\n");
        assert!(diff(&a, &a).is_empty());
    }
}
