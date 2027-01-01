//! The strict YAML subset of resources (decision 0024).
//!
//! `resource::load` reads a `.yaml` file at compile time with this parser, so a document that is
//! not valid is a compile error that points into the YAML. The subset is chosen so a document
//! reads the same everywhere:
//!
//! - block mappings and block sequences, indented with spaces (a sequence may sit at the indent
//!   of its key), and one scalar per line;
//! - plain, `"double quoted"` and `'single quoted'` scalars, and block literals (`|`, `>`, with
//!   the `-` and `+` chomping indicators);
//! - comments (`# ...`), and a single `---` before the document.
//!
//! There are no anchors, aliases, tags, flow collections (`[a, b]`, `{a: 1}`), multi-line plain
//! or quoted scalars, or multiple documents. Plain scalars have no implicit types beyond the
//! unambiguous ones: `true`, `false`, `null`, integers and floats in the forms of the language
//! (SPEC 2.5: an optional `-`, digits with `_` from 5 digits on and no leading zero, and for
//! floats a `.` with digits on both sides that do not end in zero, except `0`). Anything else is
//! a string, so `no`, `yes`, `0755`, `1e3`, `1.50`, `1_000` and `10000` stay strings; quote a value to keep a number or a keyword as text. Keys are strings and unique.

use std::collections::HashMap;

use inflexible_syntax::{Diagnostic, Span};
use num_bigint::BigInt;

/// A parsed document: the same cases as the `Resource` type.
#[derive(Debug, Clone, PartialEq)]
pub enum Doc {
    Null,
    Bool(bool),
    Int(BigInt),
    Float(f64),
    String(String),
    List(Vec<Doc>),
    /// Fields in the order of the file.
    Object(Vec<(String, Doc)>),
}

/// Parses `text` as a document of the subset, or reports the first error.
pub fn parse(text: &str) -> Result<Doc, Diagnostic> {
    let mut parser = Parser::new(text);
    parser.document()
}

type Parsed<T> = Result<T, Diagnostic>;

/// One line of the file. A `- ` that starts a sequence item is consumed by moving `cont` past
/// it, so what follows is parsed as a line of its own, indented by its column.
#[derive(Debug, Clone, Copy)]
struct Line {
    /// Offset of the first byte of the line.
    start: usize,
    /// Column of the content (the number of bytes before it on the line).
    indent: usize,
    /// Offset of the content.
    cont: usize,
    /// Offset of the end of the line, without the line break.
    end: usize,
    /// Offset of the end of the code: the line without its comment and trailing spaces. Moving
    /// `cont` past a `- ` does not change where the comment starts, so it is found once: finding
    /// it again at every nested `- - - x` would make such a line quadratic.
    code_end: usize,
}

struct Parser<'t> {
    text: &'t str,
    lines: Vec<Line>,
    pos: usize,
}

impl<'t> Parser<'t> {
    fn new(text: &'t str) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for raw in text.split_inclusive('\n') {
            let mut end = start + raw.len();
            if raw.ends_with('\n') {
                end -= 1;
            }
            if text[start..end].ends_with('\r') {
                end -= 1;
            }
            let indent = text[start..end]
                .bytes()
                .take_while(|byte| *byte == b' ')
                .count();
            let cont = start + indent;
            lines.push(Line {
                start,
                indent,
                cont,
                end,
                code_end: cont + strip_comment(&text[cont..end]).len(),
            });
            start += raw.len();
        }
        Parser {
            text,
            lines,
            pos: 0,
        }
    }

    fn error(&self, message: impl Into<String>, span: Span) -> Diagnostic {
        Diagnostic::new(message, span)
    }

    /// The text of the line from its content on, with the comment and trailing spaces removed.
    fn code(&self, line: Line) -> &'t str {
        &self.text[line.cont..line.code_end.max(line.cont)]
    }

    /// Whether the line has nothing but spaces (or a comment).
    fn is_blank(&self, line: Line) -> bool {
        self.code(line).is_empty()
    }

    /// The index of the next line that has content, from `pos`, checking its indentation and
    /// document markers. Does not consume it.
    fn peek(&mut self) -> Parsed<Option<usize>> {
        while self.pos < self.lines.len() {
            let line = self.lines[self.pos];
            if self.is_blank(line) {
                self.pos += 1;
                continue;
            }
            if self.text.as_bytes()[line.start..line.end].get(line.indent) == Some(&b'\t')
                && line.cont == line.start + line.indent
            {
                return Err(self
                    .error(
                        "tabs cannot indent YAML",
                        Span::new(line.start, line.cont + 1),
                    )
                    .with_label("tab")
                    .with_help("indent with spaces"));
            }
            let code = self.code(line);
            if line.indent == 0 && (is_marker(code, "---") || is_marker(code, "...")) {
                return Err(self
                    .error(
                        "a resource holds one YAML document",
                        Span::new(line.cont, line.cont + 3),
                    )
                    .with_label("document marker")
                    .with_help("remove the marker, or split the documents into separate files"));
            }
            return Ok(Some(self.pos));
        }
        Ok(None)
    }

    fn document(&mut self) -> Parsed<Doc> {
        // A single `---` may start the document.
        while self.pos < self.lines.len() {
            let line = self.lines[self.pos];
            if self.is_blank(line) {
                self.pos += 1;
                continue;
            }
            if line.indent == 0 && is_marker(self.code(line), "---") {
                self.pos += 1;
            }
            break;
        }
        let Some(first) = self.peek()? else {
            return Ok(Doc::Null);
        };
        let indent = self.lines[first].indent;
        let doc = self.node(indent, -1)?;
        if let Some(next) = self.peek()? {
            let line = self.lines[next];
            return Err(self
                .error(
                    "unexpected content after the document",
                    Span::new(line.cont, line.end),
                )
                .with_label("not part of the document")
                .with_help("the content must be indented like the rest of the document"));
        }
        Ok(doc)
    }

    /// A node that starts at the next line with content, which has an indent of at least
    /// `min_indent`. `parent` is the indent of the key or dash it belongs to (`-1` at the root).
    fn node(&mut self, min_indent: usize, parent: isize) -> Parsed<Doc> {
        let Some(index) = self.peek()? else {
            return Ok(Doc::Null);
        };
        let line = self.lines[index];
        if line.indent < min_indent {
            return Ok(Doc::Null);
        }
        let code = self.code(line);
        if is_item(code) {
            return self.sequence(line.indent);
        }
        if self.split_key(line, code)?.is_some() {
            return self.mapping(line.indent);
        }
        self.pos = index + 1;
        let value = self.value(code, line.cont, parent)?;
        self.no_continuation(parent)?;
        Ok(value)
    }

    /// A scalar value written on a line: a block scalar header, or a one-line scalar.
    fn value(&mut self, text: &'t str, offset: usize, parent: isize) -> Parsed<Doc> {
        if text.starts_with('|') || text.starts_with('>') {
            return self.block_scalar(text, offset, parent);
        }
        scalar(text, offset)
    }

    /// The line after a one-line value must not continue it: a line indented more than the key
    /// or dash the value belongs to would be a multi-line scalar.
    fn no_continuation(&mut self, parent: isize) -> Parsed<()> {
        if let Some(next) = self.peek()? {
            let next = self.lines[next];
            if next.indent as isize > parent {
                return Err(self
                    .error("a value takes one line", Span::new(next.cont, next.end))
                    .with_label("continues the value above")
                    .with_help(
                        "write a long text as a block: `key: |` keeps its line breaks, `key: >` joins its lines",
                    ));
            }
        }
        Ok(())
    }

    fn sequence(&mut self, indent: usize) -> Parsed<Doc> {
        let mut items = Vec::new();
        while let Some(index) = self.peek()? {
            let line = self.lines[index];
            if line.indent < indent {
                break;
            }
            let code = self.code(line);
            if line.indent > indent {
                return Err(self
                    .error("unexpected indentation", Span::new(line.cont, line.end))
                    .with_label("deeper than the list items")
                    .with_help("align it with the other items, or write it under a `key:`"));
            }
            if !is_item(code) {
                // A mapping key at the indent of a sequence ends it; the caller decides.
                break;
            }
            let after = &code[1..];
            let rest = after.trim_start();
            if rest.is_empty() {
                self.pos = index + 1;
                let nested = self.peek()?;
                let item = match nested {
                    Some(next) if self.lines[next].indent > indent => {
                        self.node(indent + 1, indent as isize)?
                    }
                    _ => Doc::Null,
                };
                items.push(item);
            } else {
                // What follows the dash is a line of its own, indented by its column.
                let skipped = 1 + (after.len() - rest.len());
                let line = &mut self.lines[index];
                line.cont += skipped;
                line.indent += skipped;
                items.push(self.node(indent + 1, indent as isize)?);
            }
        }
        Ok(Doc::List(items))
    }

    fn mapping(&mut self, indent: usize) -> Parsed<Doc> {
        let mut entries: Vec<(String, Doc)> = Vec::new();
        // Where each key was first used, to find duplicates without comparing every pair.
        let mut spans: HashMap<String, Span> = HashMap::new();
        while let Some(index) = self.peek()? {
            let line = self.lines[index];
            if line.indent < indent {
                break;
            }
            let code = self.code(line);
            if line.indent > indent {
                return Err(self
                    .error("unexpected indentation", Span::new(line.cont, line.end))
                    .with_label("deeper than the keys above")
                    .with_help("align it with the other keys, or write it under a `key:`"));
            }
            let Some(key) = self.split_key(line, code)? else {
                return Err(self
                    .error("expected `key: value`", Span::new(line.cont, line.end))
                    .with_label("not a key")
                    .with_help("every line of a mapping is `key: value`, or `key:` with the value indented below"));
            };
            if let Some(first) = spans.get(&key.name) {
                return Err(self
                    .error(format!("duplicate key `{}`", key.name), key.span)
                    .with_label("second use")
                    .with_secondary(*first, "first used here")
                    .with_help("keys are unique within a mapping"));
            }
            self.pos = index + 1;
            let value = if key.rest.is_empty() {
                let nested = self.peek()?;
                match nested {
                    Some(next) if self.lines[next].indent > indent => {
                        self.node(indent + 1, indent as isize)?
                    }
                    // A list may sit at the indent of its key.
                    Some(next)
                        if self.lines[next].indent == indent
                            && is_item(self.code(self.lines[next])) =>
                    {
                        self.sequence(indent)?
                    }
                    _ => Doc::Null,
                }
            } else {
                let value = self.value(key.rest, key.rest_offset, indent as isize)?;
                self.no_continuation(indent as isize)?;
                value
            };
            spans.insert(key.name.clone(), key.span);
            entries.push((key.name, value));
        }
        Ok(Doc::Object(entries))
    }

    /// Splits `key: rest` when the line is a mapping entry; `None` when it is not one.
    fn split_key(&self, line: Line, code: &'t str) -> Parsed<Option<Key<'t>>> {
        let base = line.cont;
        let (name, name_end, colon) = if code.starts_with('"') || code.starts_with('\'') {
            let Some(close) = closing_quote(code) else {
                // An unterminated quote: reported when the scalar is read.
                return Ok(None);
            };
            let after = &code[close + 1..];
            let trimmed = after.trim_start();
            if !trimmed.starts_with(':') || !(trimmed.len() == 1 || trimmed[1..].starts_with(' ')) {
                return Ok(None);
            }
            let colon = code.len() - trimmed.len();
            let Doc::String(name) = scalar(&code[..=close], base)? else {
                return Ok(None);
            };
            (name, close + 1, colon)
        } else {
            let mut colon = None;
            for (index, c) in code.char_indices() {
                if c == ':' {
                    let after = &code[index + 1..];
                    if after.is_empty() || after.starts_with([' ', '\t']) {
                        colon = Some(index);
                        break;
                    }
                }
            }
            let Some(colon) = colon else {
                return Ok(None);
            };
            let name = code[..colon].trim_end();
            if name.is_empty() {
                return Err(self
                    .error(
                        "a key cannot be empty",
                        Span::new(base + colon, base + colon + 1),
                    )
                    .with_label("no key before `:`")
                    .with_help("write a key, or quote it"));
            }
            check_plain_start(name, base)?;
            (name.to_string(), name.len(), colon)
        };
        let after = &code[colon + 1..];
        let rest = after.trim_start();
        Ok(Some(Key {
            name,
            span: Span::new(base, base + name_end),
            rest,
            rest_offset: base + colon + 1 + (after.len() - rest.len()),
        }))
    }

    /// A block scalar: `header` is `|` or `>` with an optional chomping indicator. The content
    /// is the following lines, indented more than `parent`.
    fn block_scalar(&mut self, header: &str, offset: usize, parent: isize) -> Parsed<Doc> {
        let span = Span::new(offset, offset + header.len());
        let folded = header.starts_with('>');
        let chomp = match &header[1..] {
            "" => Chomp::Clip,
            "-" => Chomp::Strip,
            "+" => Chomp::Keep,
            _ => {
                return Err(self
                    .error("unsupported block scalar header", span)
                    .with_label("expected `|`, `|-`, `|+`, `>`, `>-` or `>+`")
                    .with_help(
                        "indentation indicators are not supported: the first line sets the indentation",
                    ));
            }
        };
        let mut block_indent: Option<usize> = None;
        let mut content: Vec<&str> = Vec::new();
        let mut trailing = 0;
        while self.pos < self.lines.len() {
            let line = self.lines[self.pos];
            let raw = &self.text[line.start..line.end];
            if raw.trim().is_empty() {
                content.push("");
                trailing += 1;
                self.pos += 1;
                continue;
            }
            let wanted = block_indent.unwrap_or((parent + 1) as usize);
            if line.indent < wanted {
                break;
            }
            let indent = *block_indent.get_or_insert(line.indent);
            content.push(&raw[indent..]);
            trailing = 0;
            self.pos += 1;
        }
        // Blank lines after the last content line are not part of the text, except to keep.
        content.truncate(content.len() - trailing);
        let mut text = if folded {
            fold(&content)
        } else {
            content.join("\n")
        };
        if !content.is_empty() {
            match chomp {
                Chomp::Strip => {}
                Chomp::Clip => text.push('\n'),
                Chomp::Keep => {
                    text.push('\n');
                    text.push_str(&"\n".repeat(trailing));
                }
            }
        }
        Ok(Doc::String(text))
    }
}

enum Chomp {
    Clip,
    Strip,
    Keep,
}

struct Key<'t> {
    name: String,
    span: Span,
    /// What follows the colon, without leading spaces.
    rest: &'t str,
    rest_offset: usize,
}

/// Joins the lines of a folded block scalar: a line break between two text lines is a space, a
/// blank line is a line break, and lines that start with a space keep their breaks.
fn fold(lines: &[&str]) -> String {
    let mut out = String::new();
    let mut previous: Option<&str> = None;
    let mut blank = 0;
    for line in lines {
        if line.is_empty() {
            blank += 1;
            continue;
        }
        match previous {
            Some(before) => {
                let more = line.starts_with([' ', '\t']) || before.starts_with([' ', '\t']);
                if blank == 0 {
                    out.push(if more { '\n' } else { ' ' });
                } else {
                    out.push_str(&"\n".repeat(blank + usize::from(more)));
                }
            }
            None => out.push_str(&"\n".repeat(blank)),
        }
        out.push_str(line);
        previous = Some(line);
        blank = 0;
    }
    out
}

fn is_marker(code: &str, marker: &str) -> bool {
    code == marker
        || code
            .strip_prefix(marker)
            .is_some_and(|rest| rest.starts_with(' '))
}

/// Whether the line starts a sequence item: `- x` or a lone `-`.
fn is_item(code: &str) -> bool {
    code == "-" || code.starts_with("- ") || code.starts_with("-\t")
}

/// Removes a trailing comment (`#` at the start or after a space, outside quotes) and the
/// spaces before it.
fn strip_comment(text: &str) -> &str {
    #[derive(PartialEq)]
    enum State {
        Plain,
        Double,
        Single,
    }
    let mut state = State::Plain;
    let mut previous_space = true;
    let mut chars = text.char_indices().peekable();
    let mut end = text.len();
    while let Some((index, c)) = chars.next() {
        match state {
            State::Plain => {
                if c == '#' && previous_space {
                    end = index;
                    break;
                }
                if previous_space && c == '"' {
                    state = State::Double;
                } else if previous_space && c == '\'' {
                    state = State::Single;
                }
            }
            State::Double => {
                if c == '\\' {
                    chars.next();
                } else if c == '"' {
                    state = State::Plain;
                }
            }
            State::Single => {
                if c == '\'' {
                    if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                        chars.next();
                    } else {
                        state = State::Plain;
                    }
                }
            }
        }
        previous_space = c == ' ' || c == '\t';
    }
    text[..end].trim_end()
}

/// The index of the quote that closes the quoted scalar that starts `text`.
fn closing_quote(text: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    let (_, quote) = chars.next()?;
    let mut chars = chars.peekable();
    while let Some((index, c)) = chars.next() {
        if quote == '"' && c == '\\' {
            chars.next();
        } else if c == quote {
            if quote == '\'' && chars.peek().is_some_and(|(_, next)| *next == '\'') {
                chars.next();
            } else {
                return Some(index);
            }
        }
    }
    None
}

/// A one-line scalar. `offset` is where `text` starts in the file.
fn scalar(text: &str, offset: usize) -> Parsed<Doc> {
    let first = text.chars().next().unwrap_or(' ');
    match first {
        '"' => quoted(text, offset, '"'),
        '\'' => quoted(text, offset, '\''),
        _ => {
            check_plain_start(text, offset)?;
            if let Some(index) = text
                .find(": ")
                .or_else(|| text.ends_with(':').then(|| text.len() - 1))
            {
                return Err(Diagnostic::new(
                    "a mapping value is not allowed here",
                    Span::new(offset + index, offset + index + 1),
                )
                .with_label("`:` inside a value")
                .with_help("quote the value to use `: ` as text, or put the key on its own line"));
            }
            Ok(plain(text))
        }
    }
}

/// Rejects what a plain scalar cannot start with: the YAML features the subset leaves out.
fn check_plain_start(text: &str, offset: usize) -> Parsed<()> {
    let Some(first) = text.chars().next() else {
        return Ok(());
    };
    let (what, help) = match first {
        '[' | '{' | ']' | '}' | ',' => (
            "flow collections are not supported",
            "write a block list (`- item`) or a block mapping (`key: value`), or quote the text",
        ),
        '&' | '*' => (
            "anchors and aliases are not supported",
            "write the value again, or quote the text",
        ),
        '!' => (
            "tags are not supported",
            "plain values are typed by their form: quote the text to keep it a string",
        ),
        '|' | '>' => (
            "a block scalar must be the value of a key or an item",
            "write `key: |` and the text indented below it",
        ),
        '%' | '@' | '`' => (
            "a plain value cannot start with this character",
            "quote the text",
        ),
        '?' | ':' if text.len() == 1 || text[1..].starts_with(' ') => {
            ("complex keys are not supported", "write `key: value`")
        }
        _ => return Ok(()),
    };
    Err(
        Diagnostic::new(what, Span::new(offset, offset + first.len_utf8()))
            .with_label("not supported")
            .with_help(help),
    )
}

fn quoted(text: &str, offset: usize, quote: char) -> Parsed<Doc> {
    let Some(close) = closing_quote(text) else {
        return Err(Diagnostic::new(
            "unterminated quoted text",
            Span::new(offset, offset + text.len()),
        )
        .with_label("no closing quote")
        .with_help("a quoted value is written on one line; use `|` or `>` for a long text"));
    };
    if close + 1 != text.len() {
        let extra = &text[close + 1..];
        return Err(Diagnostic::new(
            "unexpected text after the quoted value",
            Span::new(offset + close + 1, offset + close + 1 + extra.len()),
        )
        .with_label("not allowed here")
        .with_help("a comment starts with `#` after a space"));
    }
    let inner = &text[1..close];
    if quote == '\'' {
        return Ok(Doc::String(inner.replace("''", "'")));
    }
    let mut out = String::new();
    let mut chars = inner.char_indices();
    while let Some((index, c)) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let at = offset + 1 + index;
        let Some((_, escape)) = chars.next() else {
            break;
        };
        match escape {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            '0' => out.push('\0'),
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'u' => {
                let digits: String = chars.by_ref().take(4).map(|(_, c)| c).collect();
                let c = u32::from_str_radix(&digits, 16)
                    .ok()
                    .filter(|_| digits.len() == 4)
                    .and_then(char::from_u32);
                match c {
                    Some(c) => out.push(c),
                    None => {
                        return Err(Diagnostic::new(
                            "invalid `\\u` escape",
                            Span::new(at, at + 2 + digits.len()),
                        )
                        .with_label("not a character")
                        .with_help("write four hexadecimal digits, such as `\\u00e9`"));
                    }
                }
            }
            other => {
                return Err(Diagnostic::new(
                    format!("unknown escape `\\{other}`"),
                    Span::new(at, at + 1 + other.len_utf8()),
                )
                .with_label("not an escape")
                .with_help(
                    "the escapes are `\\n`, `\\t`, `\\r`, `\\0`, `\\\"`, `\\\\`, `\\/` and `\\uXXXX`",
                ));
            }
        }
    }
    Ok(Doc::String(out))
}

/// A plain scalar: `true`, `false`, `null`, a number in the forms of the language, or text.
fn plain(text: &str) -> Doc {
    match text {
        "null" => Doc::Null,
        "true" => Doc::Bool(true),
        "false" => Doc::Bool(false),
        _ => {
            if let Some(n) = integer(text) {
                Doc::Int(n)
            } else if let Some(x) = float(text) {
                Doc::Float(x)
            } else {
                Doc::String(text.to_string())
            }
        }
    }
}

/// The canonical integer of SPEC 2.5: `0`, or digits without a leading zero, written plainly up
/// to 4 digits and with `_` in groups of 3 counted from the right from 5 digits on.
fn unsigned(text: &str) -> Option<String> {
    if text == "0" {
        return Some("0".to_string());
    }
    if text.is_empty() || text.starts_with('0') {
        return None;
    }
    if text.bytes().all(|b| b.is_ascii_digit()) {
        return (text.len() <= 4).then(|| text.to_string());
    }
    let mut groups = text.split('_');
    let head = groups.next()?;
    if head.is_empty() || head.len() > 3 || !head.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut digits = head.to_string();
    for group in groups {
        if group.len() != 3 || !group.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.push_str(group);
    }
    (digits.len() >= 5).then_some(digits)
}

fn integer(text: &str) -> Option<BigInt> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(body) => (true, body),
        None => (false, text),
    };
    let n: BigInt = unsigned(body)?.parse().ok()?;
    Some(if negative { -n } else { n })
}

fn float(text: &str) -> Option<f64> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(body) => (true, body),
        None => (false, text),
    };
    let (whole, fraction) = body.split_once('.')?;
    // The fraction has no separator and does not end in zero, unless it is exactly `0` (SPEC 2.5).
    if fraction.is_empty()
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || (fraction != "0" && fraction.ends_with('0'))
    {
        return None;
    }
    let x: f64 = format!("{}.{fraction}", unsigned(whole)?).parse().ok()?;
    x.is_finite().then_some(if negative { -x } else { x })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(text: &str) -> Doc {
        parse(text).unwrap_or_else(|e| panic!("{text:?}: {}", e.message))
    }

    fn fails(text: &str) -> String {
        match parse(text) {
            Ok(doc) => panic!("{text:?} should fail, got {doc:?}"),
            Err(e) => e.message,
        }
    }

    fn string(text: &str) -> Doc {
        Doc::String(text.to_string())
    }

    fn object(entries: Vec<(&str, Doc)>) -> Doc {
        Doc::Object(
            entries
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }

    fn int(n: i64) -> Doc {
        Doc::Int(BigInt::from(n))
    }

    #[test]
    fn reads_scalars_by_their_form() {
        let doc = ok(
            "a: true\nb: false\nc: null\nd: 42\ne: -7\nf: 1.5\ng: -0.25\nh: 10_000\ni: hello world\nj: 1.0\nk: 1000\nl: 1_000_000.5\n",
        );
        assert_eq!(
            doc,
            object(vec![
                ("a", Doc::Bool(true)),
                ("b", Doc::Bool(false)),
                ("c", Doc::Null),
                ("d", int(42)),
                ("e", int(-7)),
                ("f", Doc::Float(1.5)),
                ("g", Doc::Float(-0.25)),
                ("h", int(10_000)),
                ("i", string("hello world")),
                ("j", Doc::Float(1.0)),
                ("k", int(1000)),
                ("l", Doc::Float(1_000_000.5)),
            ])
        );
    }

    #[test]
    fn ambiguous_scalars_stay_strings() {
        let doc = ok(
            "a: no\nb: yes\nc: 0755\nd: 1e3\ne: 0x1F\nf: .5\ng: 1.\nh: +1\ni: ~\nj: True\nk: 1_00\nl: 007\nm: 1.50\nn: 1_000\no: 10000\np: 1.10\nq: 1.00\nr: 10_00\ns: 1_0000\n",
        );
        assert_eq!(
            doc,
            object(vec![
                ("a", string("no")),
                ("b", string("yes")),
                ("c", string("0755")),
                ("d", string("1e3")),
                ("e", string("0x1F")),
                ("f", string(".5")),
                ("g", string("1.")),
                ("h", string("+1")),
                ("i", string("~")),
                ("j", string("True")),
                ("k", string("1_00")),
                ("l", string("007")),
                ("m", string("1.50")),
                ("n", string("1_000")),
                ("o", string("10000")),
                ("p", string("1.10")),
                ("q", string("1.00")),
                ("r", string("10_00")),
                ("s", string("1_0000")),
            ])
        );
    }

    #[test]
    fn large_integers_keep_their_digits() {
        let doc = ok("id: 123_456_789_012_345_678_901_234_567_890\n");
        let Doc::Object(entries) = doc else {
            panic!("an object")
        };
        assert_eq!(
            entries[0].1,
            Doc::Int("123456789012345678901234567890".parse().unwrap())
        );
    }

    #[test]
    fn quoted_scalars_are_always_strings() {
        let doc = ok(
            "a: \"no\"\nb: '0755'\nc: \"line\\nbreak \\\"q\\\" \\u00e9\"\nd: 'it''s'\ne: \"a # b\"\n",
        );
        assert_eq!(
            doc,
            object(vec![
                ("a", string("no")),
                ("b", string("0755")),
                ("c", string("line\nbreak \"q\" \u{e9}")),
                ("d", string("it's")),
                ("e", string("a # b")),
            ])
        );
    }

    #[test]
    fn nests_mappings_and_sequences() {
        let doc = ok(
            "server:\n  host: localhost\n  ports:\n    - 80\n    - 443\ntags:\n- a\n- b\nusers:\n  - name: Ana\n    age: 30\n  - name: Bia\n    age: 25\n",
        );
        assert_eq!(
            doc,
            object(vec![
                (
                    "server",
                    object(vec![
                        ("host", string("localhost")),
                        ("ports", Doc::List(vec![int(80), int(443)])),
                    ])
                ),
                ("tags", Doc::List(vec![string("a"), string("b")])),
                (
                    "users",
                    Doc::List(vec![
                        object(vec![("name", string("Ana")), ("age", int(30))]),
                        object(vec![("name", string("Bia")), ("age", int(25))]),
                    ])
                ),
            ])
        );
    }

    #[test]
    fn nested_sequences_and_empty_values() {
        assert_eq!(
            ok("matrix:\n  - - 1\n    - 2\n  - - 3\nempty:\nlast: x\n"),
            object(vec![
                (
                    "matrix",
                    Doc::List(vec![
                        Doc::List(vec![int(1), int(2)]),
                        Doc::List(vec![int(3)])
                    ])
                ),
                ("empty", Doc::Null),
                ("last", string("x")),
            ])
        );
    }

    #[test]
    fn nested_dashes_on_one_line_keep_their_comment_out() {
        assert_eq!(
            ok("- - - \"a # b\" # comment\n"),
            Doc::List(vec![Doc::List(vec![Doc::List(vec![string("a # b")])])])
        );
        assert_eq!(
            ok("- - # comment\n"),
            Doc::List(vec![Doc::List(vec![Doc::Null])])
        );
    }

    #[test]
    fn large_documents_parse_in_linear_time() {
        // Finding the comment again at every nested dash, and comparing every key with every
        // other key, made these take seconds (`- - - ...` 20,000 deep took a minute).
        let deep = 5_000;
        let text = format!("{}x\n", "- ".repeat(deep));
        let parsed = std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || {
                let mut doc = ok(&text);
                let mut depth = 0;
                while let Doc::List(mut items) = doc {
                    depth += 1;
                    doc = items.pop().expect("one item");
                }
                (depth, doc)
            })
            .expect("thread")
            .join()
            .expect("parses");
        assert_eq!(parsed, (deep, string("x")));

        let keys = 50_000;
        let mut text: String = (0..keys).map(|i| format!("key{i}: {i}\n")).collect();
        match ok(&text) {
            Doc::Object(entries) => assert_eq!(entries.len(), keys),
            other => panic!("{other:?}"),
        }
        text.push_str("key7: again\n");
        assert_eq!(fails(&text), "duplicate key `key7`");
    }

    #[test]
    fn empty_values_are_null() {
        assert_eq!(
            ok("a:\nb: 1\n"),
            object(vec![("a", Doc::Null), ("b", int(1))])
        );
        assert_eq!(ok("- \n- x\n"), Doc::List(vec![Doc::Null, string("x")]));
        assert_eq!(ok(""), Doc::Null);
        assert_eq!(ok("# only a comment\n"), Doc::Null);
    }

    #[test]
    fn comments_are_ignored_outside_quotes() {
        let doc = ok(
            "# top\na: 1 # one\nb: \"x # y\" # two\nc: it's # three\nurl: http://x.org/#anchor\n",
        );
        assert_eq!(
            doc,
            object(vec![
                ("a", int(1)),
                ("b", string("x # y")),
                ("c", string("it's")),
                ("url", string("http://x.org/#anchor")),
            ])
        );
    }

    #[test]
    fn literal_blocks_keep_line_breaks() {
        let doc = ok("text: |\n  Hello,\n    indented\n\n  world\nafter: 1\n");
        assert_eq!(
            doc,
            object(vec![
                ("text", string("Hello,\n  indented\n\nworld\n")),
                ("after", int(1)),
            ])
        );
        assert_eq!(ok("t: |-\n  a\n  b\n"), object(vec![("t", string("a\nb"))]));
        assert_eq!(
            ok("t: |+\n  a\n\n\nu: 1\n"),
            object(vec![("t", string("a\n\n\n")), ("u", int(1))])
        );
    }

    #[test]
    fn folded_blocks_join_lines() {
        assert_eq!(
            ok("t: >\n  one\n  two\n\n  three\n"),
            object(vec![("t", string("one two\nthree\n"))])
        );
        assert_eq!(ok("t: >-\n  a\n  b\n"), object(vec![("t", string("a b"))]));
    }

    #[test]
    fn block_scalars_work_in_lists_and_keep_hashes_and_colons() {
        assert_eq!(
            ok("- |\n  a: b # not a comment\n- x\n"),
            Doc::List(vec![string("a: b # not a comment\n"), string("x")])
        );
    }

    #[test]
    fn keys_may_be_quoted() {
        assert_eq!(
            ok("\"a b\": 1\n'c': 2\n"),
            object(vec![("a b", int(1)), ("c", int(2))])
        );
    }

    #[test]
    fn a_leading_document_marker_is_allowed() {
        assert_eq!(ok("---\na: 1\n"), object(vec![("a", int(1))]));
    }

    #[test]
    fn windows_line_breaks_are_read() {
        assert_eq!(
            ok("a: 1\r\nb: |\r\n  x\r\n"),
            object(vec![("a", int(1)), ("b", string("x\n"))])
        );
    }

    #[test]
    fn unsupported_features_are_errors() {
        assert!(fails("a: [1, 2]\n").contains("flow collections"));
        assert!(fails("a: {b: 1}\n").contains("flow collections"));
        assert!(fails("a: &x 1\n").contains("anchors"));
        assert!(fails("a: *x\n").contains("anchors"));
        assert!(fails("a: !!str 1\n").contains("tags"));
        assert!(fails("a: 1\n---\nb: 2\n").contains("one YAML document"));
        assert!(fails("a: 1\n...\n").contains("one YAML document"));
        assert!(fails("? a\n: b\n").contains("complex keys"));
    }

    #[test]
    fn malformed_documents_are_errors() {
        assert!(fails("a: 1\na: 2\n").contains("duplicate key `a`"));
        assert!(fails("a: 1\n  b: 2\n").contains("one line"));
        assert!(fails("a: 1\nb\n").contains("expected `key: value`"));
        assert!(fails("a:\n\tb: 1\n").contains("tabs"));
        assert!(fails("a: \"open\n").contains("unterminated"));
        assert!(fails("a: \"x\" y\n").contains("after the quoted"));
        assert!(fails("a: \"\\q\"\n").contains("unknown escape"));
        assert!(fails("a: b: c\n").contains("mapping value"));
        assert!(fails("a:\n    b: 1\n  c: 2\n").contains("unexpected"));
        assert!(fails("a: |2\n  x\n").contains("block scalar"));
        assert!(fails("a: text\n  continued\n").contains("one line"));
        assert!(fails("- a\nb: 1\n").contains("unexpected content"));
    }

    #[test]
    fn errors_point_into_the_file() {
        let text = "a: 1\nb: [2]\n";
        let error = parse(text).unwrap_err();
        assert_eq!(&text[error.primary.span.range()], "[");
        let text = "a: 1\na: 2\n";
        let error = parse(text).unwrap_err();
        assert_eq!(&text[error.primary.span.range()], "a");
        assert_eq!(error.primary.span.start, 5);
    }
}
