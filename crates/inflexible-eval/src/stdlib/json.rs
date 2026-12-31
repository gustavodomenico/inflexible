//! `json`: text to a `Json` document and back (decision 0024, SPEC 13.2).
//!
//! `parse` reads RFC 8259 JSON, keeping the order of the fields of an object; a number without
//! a fraction or an exponent is an `Int` of any size. `serialize` writes any data type as
//! compact JSON. `decode` is run by the interpreter itself, which knows the type at the call
//! (see `decode`).

use std::collections::HashSet;

use num_bigint::BigInt;

use super::document::{self, View};
use super::{entry, method, native, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule, NativeType};
use crate::value::{Value, format_float};

const KIND: &str = "Json";

pub static MODULE: NativeModule = NativeModule {
    name: "json",
    functions: &[
        native("json", "parse", 1, parse),
        native("json", "serialize", 1, serialize),
        native("json", "decode", 1, super::decode::unreachable),
        method("json", "field", 2, document::field),
        method("json", "at", 2, document::at),
        method("json", "toInt", 1, document::to_int),
        method("json", "toFloat", 1, document::to_float),
        method("json", "toString", 1, document::to_string),
        method("json", "toBool", 1, document::to_bool),
        method("json", "toList", 1, document::to_list),
    ],
    constants: &[],
    types: &[NativeType {
        name: KIND,
        constructors: &[
            ("Null", &[]),
            ("Bool", &["value"]),
            ("Int", &["value"]),
            ("Float", &["value"]),
            ("String", &["value"]),
            ("List", &["items"]),
            ("Object", &["fields"]),
        ],
    }],
    tests_only: false,
};

// ----- parse ----------------------------------------------------------------------------------

/// Objects and arrays nested deeper than this are an error, so a hostile text cannot exhaust
/// the native stack.
const MAX_DEPTH: usize = 256;

fn parse(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [text] = take(args)?;
    Ok(match parse_text(text.as_str()?) {
        Ok(doc) => Value::ok(doc),
        Err(message) => Value::err(Value::string(message)),
    })
}

/// Parses `text` as one JSON value.
pub(crate) fn parse_text(text: &str) -> Result<Value, String> {
    let mut parser = Parser { text, pos: 0 };
    parser.skip_space();
    let value = parser.value(0)?;
    parser.skip_space();
    if parser.pos < text.len() {
        return Err(parser.error("unexpected text after the value"));
    }
    Ok(value)
}

struct Parser<'t> {
    text: &'t str,
    pos: usize,
}

impl Parser<'_> {
    /// An error at the current position, with its line and column.
    fn error(&self, message: &str) -> String {
        let before = &self.text[..self.pos.min(self.text.len())];
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        let found = match self.text[self.pos.min(self.text.len())..].chars().next() {
            Some(c) => format!(", found `{}`", c.escape_default()),
            None => ", found the end of the text".to_string(),
        };
        format!("invalid JSON at line {line}, column {column}: {message}{found}")
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8, what: &str) -> Result<(), String> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.error(&format!("expected {what}")))
        }
    }

    fn word(&mut self, word: &str, value: Value) -> Result<Value, String> {
        if self.text[self.pos..].starts_with(word) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.error("expected a value"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, String> {
        match self.peek() {
            Some(b'n') => self.word("null", document::null(KIND)),
            Some(b't') => self.word("true", document::boolean(KIND, true)),
            Some(b'f') => self.word("false", document::boolean(KIND, false)),
            Some(b'"') => Ok(document::string(KIND, self.string()?)),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(self.error("expected a value")),
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, String> {
        if depth >= MAX_DEPTH {
            return Err(self.error(&format!("nested more than {MAX_DEPTH} levels")));
        }
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_space();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(document::list(KIND, items));
        }
        loop {
            self.skip_space();
            items.push(self.value(depth + 1)?);
            self.skip_space();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(document::list(KIND, items));
                }
                _ => return Err(self.error("expected `,` or `]`")),
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, String> {
        if depth >= MAX_DEPTH {
            return Err(self.error(&format!("nested more than {MAX_DEPTH} levels")));
        }
        self.pos += 1;
        let mut fields = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        self.skip_space();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(document::object(KIND, fields));
        }
        loop {
            self.skip_space();
            if self.peek() != Some(b'"') {
                return Err(self.error("expected a field name in quotes"));
            }
            let at = self.pos;
            let key = self.string()?;
            if !seen.insert(key.clone()) {
                self.pos = at;
                return Err(self.error(&format!("duplicate field `{key}`")));
            }
            self.skip_space();
            self.expect(b':', "`:`")?;
            self.skip_space();
            let value = self.value(depth + 1)?;
            fields.push((key, value));
            self.skip_space();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(document::object(KIND, fields));
                }
                _ => return Err(self.error("expected `,` or `}`")),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.text[self.pos..].chars().next() else {
                return Err(self.error("the text ends inside a string"));
            };
            match c {
                '"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                '\\' => {
                    self.pos += 1;
                    out.push(self.escape()?);
                }
                c if (c as u32) < 0x20 => {
                    return Err(self.error("a line break or control character must be escaped"));
                }
                c => {
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }

    fn escape(&mut self) -> Result<char, String> {
        let Some(c) = self.peek() else {
            return Err(self.error("the text ends inside a string"));
        };
        self.pos += 1;
        Ok(match c {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let high = self.hex4()?;
                if (0xD800..0xDC00).contains(&high) {
                    if self.text[self.pos..].starts_with("\\u") {
                        self.pos += 2;
                        let low = self.hex4()?;
                        if (0xDC00..0xE000).contains(&low) {
                            let code = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                            return char::from_u32(code)
                                .ok_or_else(|| self.error("invalid `\\u` escape"));
                        }
                    }
                    return Err(self.error(
                        "a `\\u` escape for half of a surrogate pair needs its other half",
                    ));
                }
                char::from_u32(high).ok_or_else(|| {
                    self.error("a `\\u` escape cannot be half of a surrogate pair")
                })?
            }
            _ => {
                self.pos -= 1;
                return Err(self.error("unknown escape"));
            }
        })
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let digits = self.text.get(self.pos..self.pos + 4);
        match digits.and_then(|d| {
            u32::from_str_radix(d, 16)
                .ok()
                .filter(|_| d.bytes().all(|b| b.is_ascii_hexdigit()))
        }) {
            Some(code) => {
                self.pos += 4;
                Ok(code)
            }
            None => Err(self.error("expected four hexadecimal digits after `\\u`")),
        }
    }

    fn number(&mut self) -> Result<Value, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err(self.error("expected a digit")),
        }
        let mut is_float = false;
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("expected a digit after the `.`"));
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(self.error("expected a digit in the exponent"));
            }
            self.digits();
        }
        let text = &self.text[start..self.pos];
        if is_float {
            match text.parse::<f64>() {
                Ok(x) if x.is_finite() => Ok(document::float(KIND, x)),
                _ => {
                    self.pos = start;
                    Err(self.error("the number is too large for a Float"))
                }
            }
        } else {
            let n: BigInt = text.parse().map_err(|_| self.error("invalid number"))?;
            Ok(document::int(KIND, n))
        }
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
    }
}

// ----- serialize ------------------------------------------------------------------------------

fn serialize(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [value] = take(args)?;
    Ok(Value::string(to_json(ctx, value)?))
}

/// What is left to write.
enum Work {
    Value(Value),
    Raw(&'static str),
    /// Text already written as a JSON string, with its quotes.
    Text(String),
}

/// Writes `value` as compact JSON. The structure is walked with a list of pending work instead
/// of recursion, so a value nested a million levels deep (a linked list) cannot overflow the
/// native stack.
pub(crate) fn to_json(ctx: &mut dyn Context, value: Value) -> Result<String, Fatal> {
    let mut out = String::new();
    let mut stack = vec![Work::Value(value)];
    while let Some(work) = stack.pop() {
        match work {
            Work::Raw(text) => out.push_str(text),
            Work::Text(text) => out.push_str(&text),
            Work::Value(value) => write_value(ctx, value, &mut out, &mut stack)?,
        }
    }
    Ok(out)
}

fn write_value(
    ctx: &mut dyn Context,
    value: Value,
    out: &mut String,
    stack: &mut Vec<Work>,
) -> Result<(), Fatal> {
    match value {
        Value::Int(n) => out.push_str(&n.to_string()),
        Value::Float(x) => out.push_str(&format_float(x)),
        Value::String(text) => out.push_str(&quote(&text)),
        Value::List(items) => {
            out.push('[');
            stack.push(Work::Raw("]"));
            let mut work = Vec::new();
            for (index, item) in items.into_iter().enumerate() {
                if index > 0 {
                    work.push(Work::Raw(","));
                }
                work.push(Work::Value(item));
            }
            stack.extend(work.into_iter().rev());
        }
        Value::Dict(entries) => {
            let mut fields = Vec::new();
            for (key, value) in entries {
                fields.push((key.as_str()?.to_string(), value));
            }
            push_object(out, stack, fields);
        }
        Value::Data(data) => write_data(ctx, &Value::Data(data), out, stack)?,
        Value::Set(_) | Value::Function(_) => {
            return Err(Fatal::type_error(
                "a value that is not data cannot be written as JSON",
            ));
        }
    }
    Ok(())
}

/// Starts an object: `{`, the fields as `"key":value` separated by commas, `}`.
fn push_object(out: &mut String, stack: &mut Vec<Work>, fields: Vec<(String, Value)>) {
    out.push('{');
    stack.push(Work::Raw("}"));
    let mut work = Vec::new();
    for (index, (key, value)) in fields.into_iter().enumerate() {
        if index > 0 {
            work.push(Work::Raw(","));
        }
        work.push(Work::Text(format!("{}:", quote(&key))));
        work.push(Work::Value(value));
    }
    stack.extend(work.into_iter().rev());
}

fn write_data(
    ctx: &mut dyn Context,
    value: &Value,
    out: &mut String,
    stack: &mut Vec<Work>,
) -> Result<(), Fatal> {
    let data = value.as_data()?;
    let type_name: &str = &data.type_name;
    match type_name {
        "Bool" => out.push_str(if &*data.constructor == "True" {
            "true"
        } else {
            "false"
        }),
        "Option" => match data.fields.first() {
            Some(inner) => stack.push(Work::Value(inner.clone())),
            None => out.push_str("null"),
        },
        "Date" | "Time" | "Instant" => {
            let module = match type_name {
                "Date" => &super::date::MODULE,
                "Time" => &super::time::MODULE,
                _ => &super::instant::MODULE,
            };
            let to_string = module
                .function("toString")
                .ok_or_else(|| Fatal::type_error("a date type has `toString`"))?;
            let text = (to_string.function)(ctx, vec![value.clone()])?;
            out.push_str(&quote(text.as_str()?));
        }
        "Zone" => {
            let name = data
                .field("name")
                .ok_or_else(|| Fatal::type_error("a Zone has a name"))?;
            out.push_str(&quote(name.as_str()?));
        }
        "Json" | "Resource" => write_document(value, out, stack)?,
        _ => {
            let names = data.field_names.iter().map(|name| name.to_string());
            let fields: Vec<(String, Value)> = names.zip(data.fields.iter().cloned()).collect();
            if ctx.constructor_count(type_name) <= 1 {
                push_object(out, stack, fields);
            } else if fields.is_empty() {
                out.push_str(&quote(&data.constructor));
            } else {
                let mut tagged = vec![("type".to_string(), Value::string(&*data.constructor))];
                tagged.extend(fields);
                push_object(out, stack, tagged);
            }
        }
    }
    Ok(())
}

/// A document is written as the JSON it stands for.
fn write_document(doc: &Value, out: &mut String, stack: &mut Vec<Work>) -> Result<(), Fatal> {
    match document::view(doc)? {
        View::Null => out.push_str("null"),
        View::Bool(value) => out.push_str(if value { "true" } else { "false" }),
        View::Int(value) | View::String(value) => stack.push(Work::Value(value.clone())),
        View::Float(x) => out.push_str(&format_float(x)),
        View::List(items) => {
            stack.push(Work::Value(Value::List(items.clone())));
        }
        View::Object(entries) => {
            let mut fields = Vec::new();
            for item in entries {
                let (key, value) = entry::parts(item)?;
                fields.push((key.as_str()?.to_string(), value.clone()));
            }
            push_object(out, stack, fields);
        }
    }
    Ok(())
}

/// `text` as a JSON string, with its quotes.
pub(crate) fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
