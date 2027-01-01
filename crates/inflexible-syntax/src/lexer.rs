//! The lexer: source text to tokens.
//!
//! Hand-written rather than generated, because it needs fine control over three things:
//! - string interpolation, which switches between "inside a string" and "inside `{}`";
//! - line breaks, which only separate items at the top level and inside `{}` (SPEC 2.1);
//! - the canonical forms of numeric literals (SPEC 2.5), reported with the corrected spelling.
//!
//! The lexer never stops at the first error: it reports it, recovers and keeps going, so a
//! single run shows every lexical error in the file.

use crate::diagnostic::Diagnostic;
use crate::source::SourceFile;
use crate::span::Span;
use crate::token::{Token, TokenKind};

/// Splits a source file into tokens. The token list always ends with [`TokenKind::Eof`].
pub fn lex(source: &SourceFile) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lexer = Lexer::new(source.text());
    lexer.run();
    lexer.diagnostics.sort_by_key(|d| d.primary.span.start);
    (lexer.tokens, lexer.diagnostics)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delimiter {
    Paren,
    Bracket,
    Brace,
    /// `{` inside a string; remembers where the string started, for error messages.
    Interpolation {
        string_start: usize,
    },
}

impl Delimiter {
    fn open_text(self) -> &'static str {
        match self {
            Delimiter::Paren => "(",
            Delimiter::Bracket => "[",
            Delimiter::Brace | Delimiter::Interpolation { .. } => "{",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct OpenDelimiter {
    kind: Delimiter,
    span: Span,
}

struct Lexer<'a> {
    text: &'a str,
    pos: usize,
    tokens: Vec<Token>,
    diagnostics: Vec<Diagnostic>,
    delimiters: Vec<OpenDelimiter>,
    /// Whether a token other than a comment was emitted on the current line.
    line_has_code: bool,
}

impl<'a> Lexer<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            pos: 0,
            tokens: Vec::new(),
            diagnostics: Vec::new(),
            delimiters: Vec::new(),
            line_has_code: false,
        }
    }

    // ----- character helpers -------------------------------------------------------------

    fn peek(&self) -> Option<char> {
        self.text[self.pos..].chars().next()
    }

    fn peek_second(&self) -> Option<char> {
        self.text[self.pos..].chars().nth(1)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.pos += expected.len_utf8();
            true
        } else {
            false
        }
    }

    fn eat_while(&mut self, predicate: impl Fn(char) -> bool) {
        while let Some(c) = self.peek() {
            if !predicate(c) {
                break;
            }
            self.pos += c.len_utf8();
        }
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        self.push_span(kind, Span::new(start, self.pos));
    }

    fn push_span(&mut self, kind: TokenKind, span: Span) {
        if !matches!(kind, TokenKind::Comment(_) | TokenKind::Newline { .. }) {
            self.line_has_code = true;
        }
        self.tokens.push(Token { kind, span });
    }

    fn error(&mut self, diagnostic: Diagnostic) {
        self.diagnostics.push(diagnostic);
    }

    // ----- main loop ---------------------------------------------------------------------

    fn run(&mut self) {
        while let Some(c) = self.peek() {
            let start = self.pos;
            match c {
                // Tabs and carriage returns are formatting errors, reported by the formatter
                // check (SPEC 8), not by the lexer.
                ' ' | '\t' | '\r' => {
                    self.bump();
                }
                '\n' => {
                    self.bump();
                    self.newline(start);
                }
                '/' if self.peek_second() == Some('/') => self.comment(start),
                '"' => {
                    self.bump();
                    self.push(TokenKind::StringStart, start);
                    self.string_body(start);
                }
                '\'' => self.single_quoted(start),
                '0'..='9' => self.number(start),
                '.' if self.peek_second().is_some_and(|c| c.is_ascii_digit()) => {
                    self.float_without_integer_part(start);
                }
                'a'..='z' | 'A'..='Z' | '_' => self.identifier(start),
                _ => self.punctuation(start, c),
            }
        }
        self.finish();
    }

    fn finish(&mut self) {
        let end = self.text.len();
        while let Some(open) = self.delimiters.pop() {
            match open.kind {
                Delimiter::Interpolation { string_start } => {
                    self.unterminated_string(string_start, end);
                    self.push_span(TokenKind::InterpolationEnd, Span::empty(end));
                    self.push_span(TokenKind::StringEnd, Span::empty(end));
                }
                kind => self.error(
                    Diagnostic::new(format!("unclosed `{}`", kind.open_text()), open.span)
                        .with_label("this delimiter is never closed"),
                ),
            }
        }
        let needs_newline = self
            .tokens
            .last()
            .is_some_and(|token| !matches!(token.kind, TokenKind::Newline { .. }));
        if needs_newline {
            self.push_span(
                TokenKind::Newline {
                    blank_line_after: false,
                },
                Span::empty(end),
            );
        }
        self.push_span(TokenKind::Eof, Span::empty(end));
    }

    // ----- line breaks and comments ------------------------------------------------------

    fn newline(&mut self, start: usize) {
        self.line_has_code = false;
        if self
            .delimiters
            .iter()
            .any(|open| matches!(open.kind, Delimiter::Interpolation { .. }))
        {
            self.close_interpolations_at_line_end(start);
        }
        if matches!(
            self.delimiters.last().map(|open| open.kind),
            Some(Delimiter::Paren | Delimiter::Bracket)
        ) {
            return;
        }
        match self.tokens.last_mut() {
            None => {}
            Some(Token {
                kind: TokenKind::Newline { blank_line_after },
                ..
            }) => *blank_line_after = true,
            Some(_) => self.push_span(
                TokenKind::Newline {
                    blank_line_after: false,
                },
                Span::new(start, start + 1),
            ),
        }
    }

    /// A string cannot span lines: a line break inside an interpolation ends the string.
    fn close_interpolations_at_line_end(&mut self, at: usize) {
        let Some(outermost) = self
            .delimiters
            .iter()
            .position(|open| matches!(open.kind, Delimiter::Interpolation { .. }))
        else {
            return;
        };
        if let Delimiter::Interpolation { string_start } = self.delimiters[outermost].kind {
            self.unterminated_string(string_start, at);
        }
        for open in self.delimiters.split_off(outermost).into_iter().rev() {
            if matches!(open.kind, Delimiter::Interpolation { .. }) {
                self.push_span(TokenKind::InterpolationEnd, Span::empty(at));
                self.push_span(TokenKind::StringEnd, Span::empty(at));
            }
        }
    }

    fn comment(&mut self, start: usize) {
        let after_code = self.line_has_code;
        self.pos += 2;
        let text_start = self.pos;
        self.eat_while(|c| c != '\n');
        let raw = self.text[text_start..self.pos].trim_end();
        let text = raw.strip_prefix(' ').unwrap_or(raw).to_string();
        if after_code {
            self.error(
                Diagnostic::new(
                    "comments must be on their own line",
                    Span::new(start, self.pos),
                )
                .with_help("move the comment to its own line, above the code it describes"),
            );
        }
        self.push(TokenKind::Comment(text), start);
    }

    // ----- identifiers -------------------------------------------------------------------

    fn identifier(&mut self, start: usize) {
        self.eat_while(|c| c.is_ascii_alphanumeric() || c == '_');
        let word = &self.text[start..self.pos];
        if word == "_" {
            self.push(TokenKind::Underscore, start);
            return;
        }
        let span = Span::new(start, self.pos);
        let mut name = word.to_string();

        if word.contains('_') {
            let pascal = word.starts_with(|c: char| c.is_ascii_uppercase())
                && word.chars().any(|c| c.is_ascii_lowercase());
            name = join_words(word, pascal);
            let style = if pascal { "PascalCase" } else { "camelCase" };
            self.error(
                Diagnostic::new("`_` cannot appear in identifiers", span)
                    .with_help(format!("use {style}: `{name}`")),
            );
        }

        if has_consecutive_uppercase(&name) {
            name = words_from_acronyms(&name);
            self.error(
                Diagnostic::new(
                    "identifiers cannot have two uppercase letters in a row",
                    span,
                )
                .with_help(format!("write acronyms as words: `{name}`")),
            );
        }

        let kind = if name.starts_with(|c: char| c.is_ascii_uppercase()) {
            TokenKind::UpperIdent(name)
        } else {
            TokenKind::keyword(&name).unwrap_or(TokenKind::LowerIdent(name))
        };
        self.push(kind, start);
    }

    // ----- numbers -----------------------------------------------------------------------

    fn number(&mut self, start: usize) {
        self.eat_while(|c| c.is_ascii_digit() || c == '_');
        let integer_text = &self.text[start..self.pos];

        let mut fraction_text = None;
        let mut missing_fraction = false;
        if self.peek() == Some('.') {
            match self.peek_second() {
                Some(c) if c.is_ascii_digit() => {
                    self.bump();
                    let fraction_start = self.pos;
                    self.eat_while(|c| c.is_ascii_digit() || c == '_');
                    fraction_text = Some(&self.text[fraction_start..self.pos]);
                }
                // `..` or field access: not part of the number.
                Some(c) if c == '.' || c.is_ascii_alphabetic() || c == '_' => {}
                _ => {
                    self.bump();
                    missing_fraction = true;
                }
            }
        }

        let scientific = matches!(self.peek(), Some('e' | 'E'))
            && matches!(self.peek_second(), Some(c) if c.is_ascii_digit() || c == '+' || c == '-');
        if scientific {
            self.bump();
            if matches!(self.peek(), Some('+' | '-')) {
                self.bump();
            }
            self.eat_while(|c| c.is_ascii_digit() || c == '_');
        }

        let span = Span::new(start, self.pos);
        let integer_digits: String = integer_text.chars().filter(|&c| c != '_').collect();
        let canonical_integer = canonical_integer(&integer_digits);
        let mut problems = Vec::new();
        if let Some(problem) = integer_problem(integer_text, &integer_digits, &canonical_integer) {
            problems.push(problem);
        }

        let value_integer = canonical_integer.replace('_', "");
        let (kind, canonical) = if let Some(fraction_text) = fraction_text {
            let fraction_digits: String = fraction_text.chars().filter(|&c| c != '_').collect();
            if fraction_text.contains('_') {
                problems.push("the fractional part of a float has no `_` separators");
            }
            let canonical_fraction = canonical_fraction(&fraction_digits);
            if canonical_fraction != fraction_digits {
                problems.push("the fractional part of a float cannot end in zero");
            }
            (
                TokenKind::Float(format!("{value_integer}.{canonical_fraction}")),
                format!("{canonical_integer}.{canonical_fraction}"),
            )
        } else if missing_fraction {
            problems.push("a float needs digits after the point");
            (
                TokenKind::Float(format!("{value_integer}.0")),
                format!("{canonical_integer}.0"),
            )
        } else {
            (TokenKind::Int(value_integer), canonical_integer)
        };

        if scientific {
            self.error(
                Diagnostic::new("scientific notation is not supported", span)
                    .with_help("write the number in full, using `_` separators"),
            );
        } else if !problems.is_empty() {
            self.error(
                Diagnostic::new(problems.join("; "), span)
                    .with_help(format!("write `{canonical}`")),
            );
        }
        self.push(kind, start);
    }

    /// `.5`: always an error, but lexed as a float so parsing can continue.
    fn float_without_integer_part(&mut self, start: usize) {
        self.bump();
        let fraction_start = self.pos;
        self.eat_while(|c| c.is_ascii_digit() || c == '_');
        let fraction_digits: String = self.text[fraction_start..self.pos]
            .chars()
            .filter(|&c| c != '_')
            .collect();
        let canonical = format!("0.{}", canonical_fraction(&fraction_digits));
        self.error(
            Diagnostic::new(
                "a float needs a digit before the point",
                Span::new(start, self.pos),
            )
            .with_help(format!("write `{canonical}`")),
        );
        self.push(TokenKind::Float(canonical), start);
    }

    // ----- strings -----------------------------------------------------------------------

    /// Lexes string content until the closing `"` or an interpolation `{`.
    /// Called after the opening `"` and again after each interpolation ends.
    fn string_body(&mut self, string_start: usize) {
        let mut text = String::new();
        let mut text_start = self.pos;
        loop {
            match self.peek() {
                None | Some('\n') => {
                    self.flush_string_text(&mut text, text_start);
                    // Inside an interpolation, the enclosing string is unterminated too and is
                    // reported when the line (or file) ends; one error is enough.
                    let nested = self
                        .delimiters
                        .iter()
                        .any(|open| matches!(open.kind, Delimiter::Interpolation { .. }));
                    if !nested {
                        self.unterminated_string(string_start, self.pos);
                    }
                    self.push_span(TokenKind::StringEnd, Span::empty(self.pos));
                    return;
                }
                Some('"') => {
                    self.flush_string_text(&mut text, text_start);
                    let quote = self.pos;
                    self.bump();
                    self.push(TokenKind::StringEnd, quote);
                    return;
                }
                Some('{') => {
                    self.flush_string_text(&mut text, text_start);
                    let brace = self.pos;
                    self.bump();
                    self.push(TokenKind::InterpolationStart, brace);
                    self.delimiters.push(OpenDelimiter {
                        kind: Delimiter::Interpolation { string_start },
                        span: Span::new(brace, self.pos),
                    });
                    return;
                }
                Some('\\') => {
                    let escape_start = self.pos;
                    self.bump();
                    match self.peek() {
                        Some(c @ ('n' | 't' | '"' | '\\' | '{')) => {
                            self.bump();
                            text.push(match c {
                                'n' => '\n',
                                't' => '\t',
                                other => other,
                            });
                        }
                        Some(c) if c != '\n' => {
                            self.bump();
                            self.error(
                                Diagnostic::new(
                                    format!("invalid escape sequence `\\{c}`"),
                                    Span::new(escape_start, self.pos),
                                )
                                .with_help(
                                    r#"the valid escapes are \n, \t, \", \\ and \{; to write a backslash, write `\\`, so a regular expression such as `\d` is written `\\d`"#,
                                ),
                            );
                        }
                        // A backslash at the end of the line: the string is unterminated,
                        // which the next iteration reports.
                        _ => {}
                    }
                    if text.is_empty() {
                        text_start = escape_start;
                    }
                }
                Some(c) => {
                    if text.is_empty() {
                        text_start = self.pos;
                    }
                    self.bump();
                    text.push(c);
                }
            }
        }
    }

    fn flush_string_text(&mut self, text: &mut String, text_start: usize) {
        if !text.is_empty() {
            let kind = TokenKind::StringText(std::mem::take(text));
            self.push_span(kind, Span::new(text_start, self.pos));
        }
    }

    fn unterminated_string(&mut self, string_start: usize, at: usize) {
        self.error(
            Diagnostic::new(
                "unterminated string",
                Span::new(string_start, (string_start + 1).max(at)),
            )
            .with_label("the string is not closed before the end of the line")
            .with_help("strings cannot span lines; use `\\n` for a line break"),
        );
    }

    /// `'text'`: always an error, but lexed as a string so parsing can continue.
    fn single_quoted(&mut self, start: usize) {
        self.bump();
        let content_start = self.pos;
        self.eat_while(|c| c != '\'' && c != '\n');
        let content_end = self.pos;
        self.eat('\'');
        let content = self.text[content_start..content_end].to_string();
        self.error(
            Diagnostic::new("strings use double quotes", Span::new(start, self.pos))
                .with_help(format!("write \"{content}\"")),
        );
        self.push_span(TokenKind::StringStart, Span::new(start, content_start));
        if !content.is_empty() {
            self.push_span(
                TokenKind::StringText(content),
                Span::new(content_start, content_end),
            );
        }
        self.push_span(TokenKind::StringEnd, Span::new(content_end, self.pos));
    }

    // ----- punctuation and operators -----------------------------------------------------

    fn punctuation(&mut self, start: usize, c: char) {
        self.bump();
        let kind = match c {
            '(' => return self.open(start, Delimiter::Paren, TokenKind::LeftParen),
            '[' => return self.open(start, Delimiter::Bracket, TokenKind::LeftBracket),
            '{' => return self.open(start, Delimiter::Brace, TokenKind::LeftBrace),
            ')' => return self.close(start, Delimiter::Paren, TokenKind::RightParen),
            ']' => return self.close(start, Delimiter::Bracket, TokenKind::RightBracket),
            '}' => return self.close_brace(start),
            ',' => TokenKind::Comma,
            ':' if self.eat(':') => TokenKind::ColonColon,
            ':' => TokenKind::Colon,
            '.' if self.eat('.') => TokenKind::DotDot,
            '.' => TokenKind::Dot,
            '-' if self.eat('>') => TokenKind::Arrow,
            '-' => TokenKind::Minus,
            '?' => TokenKind::Question,
            '=' if self.eat('=') => TokenKind::EqualEqual,
            '=' => TokenKind::Equals,
            '!' if self.eat('=') => TokenKind::NotEqual,
            '<' if self.eat('=') => TokenKind::LessEqual,
            '<' => TokenKind::Less,
            '>' if self.eat('=') => TokenKind::GreaterEqual,
            '>' => TokenKind::Greater,
            '+' => TokenKind::Plus,
            '*' => TokenKind::Star,
            '/' => TokenKind::Slash,
            '%' => TokenKind::Percent,
            '!' => {
                self.forbidden_operator(start, "`!` is not an operator", "use `not`");
                TokenKind::Not
            }
            '&' if self.eat('&') => {
                self.forbidden_operator(start, "`&&` is not an operator", "use `and`");
                TokenKind::And
            }
            '|' if self.eat('|') => {
                self.forbidden_operator(start, "`||` is not an operator", "use `or`");
                TokenKind::Or
            }
            '|' if self.eat('>') => {
                return self.forbidden_operator(
                    start,
                    "there is no pipe operator",
                    "call the function directly: `module::f(x)`",
                );
            }
            other => {
                let span = Span::new(start, self.pos);
                let mut diagnostic =
                    Diagnostic::new(format!("unexpected character {}", show_char(other)), span);
                if other == '\u{feff}' {
                    diagnostic = diagnostic
                        .with_help("this is a byte order mark: save the file as UTF-8 without it");
                } else if other.is_whitespace() {
                    diagnostic = diagnostic.with_help("separate tokens with plain spaces");
                } else if other.is_alphabetic() {
                    diagnostic = diagnostic.with_help("identifiers use ASCII letters only");
                }
                return self.error(diagnostic);
            }
        };
        self.push(kind, start);
    }

    fn forbidden_operator(&mut self, start: usize, message: &str, help: &str) {
        self.error(Diagnostic::new(message, Span::new(start, self.pos)).with_help(help));
    }

    fn open(&mut self, start: usize, kind: Delimiter, token: TokenKind) {
        self.push(token, start);
        self.delimiters.push(OpenDelimiter {
            kind,
            span: Span::new(start, self.pos),
        });
    }

    fn close_brace(&mut self, start: usize) {
        match self.delimiters.last() {
            Some(OpenDelimiter {
                kind: Delimiter::Interpolation { string_start },
                ..
            }) => {
                let string_start = *string_start;
                self.delimiters.pop();
                self.push(TokenKind::InterpolationEnd, start);
                self.string_body(string_start);
            }
            _ => self.close(start, Delimiter::Brace, TokenKind::RightBrace),
        }
    }

    fn close(&mut self, start: usize, kind: Delimiter, token: TokenKind) {
        let span = Span::new(start, self.pos);
        // Look for the matching opener, without crossing into an enclosing string.
        let matching = self
            .delimiters
            .iter()
            .rposition(|open| {
                open.kind == kind || matches!(open.kind, Delimiter::Interpolation { .. })
            })
            .filter(|&index| self.delimiters[index].kind == kind);

        let Some(index) = matching else {
            let close_text = match kind {
                Delimiter::Paren => ")",
                Delimiter::Bracket => "]",
                Delimiter::Brace | Delimiter::Interpolation { .. } => "}",
            };
            self.error(
                Diagnostic::new(format!("unmatched `{close_text}`"), span)
                    .with_label("there is no matching opening delimiter"),
            );
            return;
        };

        for unclosed in self.delimiters.split_off(index + 1).into_iter().rev() {
            self.error(
                Diagnostic::new(
                    format!("unclosed `{}`", unclosed.kind.open_text()),
                    unclosed.span,
                )
                .with_label("this delimiter is never closed")
                .with_secondary(span, "the enclosing delimiter ends here"),
            );
        }
        self.delimiters.pop();
        self.push(token, start);
    }
}

// ----- spelling helpers ------------------------------------------------------------------

/// The canonical spelling of an integer: no leading zeros, and `_` every three digits from
/// the right once it has five digits or more (SPEC 2.5).
pub(crate) fn canonical_integer(digits: &str) -> String {
    let trimmed = digits.trim_start_matches('0');
    let digits = if trimmed.is_empty() { "0" } else { trimmed };
    if digits.len() < 5 {
        return digits.to_string();
    }
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push('_');
        }
        out.push(digit);
    }
    out
}

/// Explains why an integer literal is not canonical, or `None` if it is.
fn integer_problem(text: &str, digits: &str, canonical: &str) -> Option<&'static str> {
    if text == canonical {
        None
    } else if digits.len() > 1 && digits.starts_with('0') {
        Some("integer literals cannot have leading zeros")
    } else if digits.len() < 5 {
        Some("digit separators are only used in numbers with 5 or more digits")
    } else if !text.contains('_') {
        Some("numbers with 5 or more digits need a `_` separator every 3 digits")
    } else {
        Some("digit separators must group digits in threes from the right")
    }
}

/// The canonical fractional part: no trailing zeros, except a single `0`.
fn canonical_fraction(digits: &str) -> String {
    let trimmed = digits.trim_end_matches('0');
    if trimmed.is_empty() {
        "0".to_string()
    } else {
        trimmed.to_string()
    }
}

/// `user_name` -> `userName`; `MAX_AGE` -> `maxAge`; `Http_Client` -> `HttpClient`.
fn join_words(word: &str, pascal: bool) -> String {
    let mut out = String::new();
    for (index, part) in word.split('_').filter(|part| !part.is_empty()).enumerate() {
        let part = if part.chars().any(|c| c.is_ascii_lowercase()) {
            part.to_string()
        } else {
            part.to_ascii_lowercase()
        };
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            if index == 0 && !pascal {
                out.push(first.to_ascii_lowercase());
            } else {
                out.push(first.to_ascii_uppercase());
            }
            out.extend(chars);
        }
    }
    if out.is_empty() {
        out.push_str("name");
    }
    out
}

fn has_consecutive_uppercase(name: &str) -> bool {
    name.as_bytes()
        .windows(2)
        .any(|pair| pair[0].is_ascii_uppercase() && pair[1].is_ascii_uppercase())
}

/// Rewrites runs of uppercase letters as words: `userID` -> `userId`,
/// `parseHTTPUrl` -> `parseHttpUrl`.
fn words_from_acronyms(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::with_capacity(name.len());
    let mut index = 0;
    while index < chars.len() {
        if !chars[index].is_ascii_uppercase() {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        let run_start = index;
        while index < chars.len() && chars[index].is_ascii_uppercase() {
            index += 1;
        }
        let run = &chars[run_start..index];
        let followed_by_lowercase = chars.get(index).is_some_and(|c| c.is_ascii_lowercase());
        // In `HTTPUrl`, the `U` starts the next word; in `TValue`, there is no acronym to keep,
        // so the second letter is lowered.
        let (acronym, next_word) = if followed_by_lowercase && run.len() > 2 {
            (&run[..run.len() - 1], Some(run[run.len() - 1]))
        } else {
            (run, None)
        };
        out.push(acronym[0]);
        out.extend(acronym[1..].iter().map(char::to_ascii_lowercase));
        out.extend(next_word);
    }
    out
}

/// A character as an error message shows it: in backticks, or by its code point when it would
/// not be seen (a control character, a space other than U+0020, a byte order mark).
fn show_char(c: char) -> String {
    let invisible = c.is_control()
        || c.is_whitespace()
        || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}');
    if invisible {
        format!("U+{:04X}", u32::from(c))
    } else {
        format!("`{c}`")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::*;

    fn lex_text(text: &str) -> (Vec<TokenKind>, Vec<Diagnostic>) {
        let (tokens, diagnostics) = lex(&SourceFile::new("test.ifx", text));
        (tokens.into_iter().map(|t| t.kind).collect(), diagnostics)
    }

    /// Token kinds of valid code, without the trailing `Newline` and `Eof`.
    fn kinds(text: &str) -> Vec<TokenKind> {
        let (mut kinds, diagnostics) = lex_text(text);
        assert!(
            diagnostics.is_empty(),
            "unexpected errors for {text:?}: {diagnostics:#?}"
        );
        assert_eq!(kinds.pop(), Some(Eof));
        if matches!(kinds.last(), Some(Newline { .. })) {
            kinds.pop();
        }
        kinds
    }

    /// The single error produced by `text`, as `(message, help)`.
    fn error(text: &str) -> (String, Option<String>) {
        let (_, diagnostics) = lex_text(text);
        assert_eq!(
            diagnostics.len(),
            1,
            "expected one error for {text:?}: {diagnostics:#?}"
        );
        let diagnostic = diagnostics.into_iter().next().unwrap();
        (diagnostic.message, diagnostic.help)
    }

    fn lower(name: &str) -> TokenKind {
        LowerIdent(name.to_string())
    }

    fn text(value: &str) -> TokenKind {
        StringText(value.to_string())
    }

    const NL: TokenKind = Newline {
        blank_line_after: false,
    };

    #[test]
    fn keywords_and_identifiers() {
        assert_eq!(
            kinds("pub fn main and or not match import type let _ User x1"),
            vec![
                Pub,
                Fn,
                lower("main"),
                And,
                Or,
                Not,
                Match,
                Import,
                Type,
                Let,
                Underscore,
                UpperIdent("User".into()),
                lower("x1"),
            ]
        );
    }

    #[test]
    fn words_from_other_languages_are_plain_identifiers() {
        assert_eq!(kinds("if return"), vec![lower("if"), lower("return")]);
    }

    #[test]
    fn punctuation_and_operators() {
        assert_eq!(
            kinds("( ) [ ] { } , : :: . .. -> ? = + - * / % == != < <= > >="),
            vec![
                LeftParen,
                RightParen,
                LeftBracket,
                RightBracket,
                LeftBrace,
                RightBrace,
                Comma,
                Colon,
                ColonColon,
                Dot,
                DotDot,
                Arrow,
                Question,
                Equals,
                Plus,
                Minus,
                Star,
                Slash,
                Percent,
                EqualEqual,
                NotEqual,
                Less,
                LessEqual,
                Greater,
                GreaterEqual,
            ]
        );
    }

    #[test]
    fn canonical_integers() {
        for (source, value) in [
            ("0", "0"),
            ("7", "7"),
            ("1000", "1000"),
            ("10_000", "10000"),
            ("100_000", "100000"),
            ("1_000_000", "1000000"),
        ] {
            assert_eq!(kinds(source), vec![Int(value.into())], "{source}");
        }
    }

    #[test]
    fn non_canonical_integers() {
        for (source, message, help) in [
            (
                "10000",
                "need a `_` separator every 3 digits",
                "write `10_000`",
            ),
            (
                "1_000",
                "only used in numbers with 5 or more digits",
                "write `1000`",
            ),
            ("1_0000", "group digits in threes", "write `10_000`"),
            ("007", "cannot have leading zeros", "write `7`"),
            ("10_00_000", "group digits in threes", "write `1_000_000`"),
        ] {
            let (actual_message, actual_help) = error(source);
            assert!(
                actual_message.contains(message),
                "{source}: {actual_message}"
            );
            assert_eq!(actual_help.as_deref(), Some(help), "{source}");
        }
    }

    #[test]
    fn canonical_floats() {
        for (source, value) in [
            ("1.0", "1.0"),
            ("0.5", "0.5"),
            ("2.25", "2.25"),
            ("1000.5", "1000.5"),
            ("1_000_000.5", "1000000.5"),
            ("3.141592653589793", "3.141592653589793"),
        ] {
            assert_eq!(kinds(source), vec![Float(value.into())], "{source}");
        }
    }

    #[test]
    fn non_canonical_floats() {
        for (source, message, help) in [
            ("1.50", "cannot end in zero", Some("write `1.5`")),
            ("1.00", "cannot end in zero", Some("write `1.0`")),
            ("1. ", "needs digits after the point", Some("write `1.0`")),
            (".5", "needs a digit before the point", Some("write `0.5`")),
            ("1.0_5", "no `_` separators", Some("write `1.05`")),
            (
                "1_000.5",
                "only used in numbers with 5 or more digits",
                Some("write `1000.5`"),
            ),
            (
                "1e10",
                "scientific notation",
                Some("write the number in full, using `_` separators"),
            ),
        ] {
            let (actual_message, actual_help) = error(source);
            assert!(
                actual_message.contains(message),
                "{source}: {actual_message}"
            );
            assert_eq!(actual_help.as_deref(), help, "{source}");
        }
    }

    #[test]
    fn number_followed_by_dot_dot_or_field() {
        assert_eq!(
            kinds("[1, ..xs]"),
            vec![
                LeftBracket,
                Int("1".into()),
                Comma,
                DotDot,
                lower("xs"),
                RightBracket,
            ]
        );
        assert_eq!(
            kinds("1..2"),
            vec![Int("1".into()), DotDot, Int("2".into())]
        );
    }

    #[test]
    fn strings_and_escapes() {
        assert_eq!(
            kinds(r#""hello""#),
            vec![StringStart, text("hello"), StringEnd]
        );
        assert_eq!(kinds(r#""""#), vec![StringStart, StringEnd]);
        assert_eq!(
            kinds(r#""a\n\t\"\\\{b""#),
            vec![StringStart, text("a\n\t\"\\{b"), StringEnd]
        );
    }

    #[test]
    fn interpolation() {
        assert_eq!(
            kinds(r#""{name} is {int::toString(age)} years old""#),
            vec![
                StringStart,
                InterpolationStart,
                lower("name"),
                InterpolationEnd,
                text(" is "),
                InterpolationStart,
                lower("int"),
                ColonColon,
                lower("toString"),
                LeftParen,
                lower("age"),
                RightParen,
                InterpolationEnd,
                text(" years old"),
                StringEnd,
            ]
        );
    }

    #[test]
    fn string_inside_interpolation() {
        assert_eq!(
            kinds(r#""{string::join(xs, ", ")}""#),
            vec![
                StringStart,
                InterpolationStart,
                lower("string"),
                ColonColon,
                lower("join"),
                LeftParen,
                lower("xs"),
                Comma,
                StringStart,
                text(", "),
                StringEnd,
                RightParen,
                InterpolationEnd,
                StringEnd,
            ]
        );
    }

    #[test]
    fn string_errors() {
        assert_eq!(error("\"abc").0, "unterminated string");
        assert_eq!(error("\"abc\nx").0, "unterminated string");
        assert_eq!(error("\"{name\"").0, "unterminated string");
        let (message, help) = error(r#""a\rb""#);
        assert_eq!(message, "invalid escape sequence `\\r`");
        assert!(help.unwrap().contains(r"\n, \t"));
        assert_eq!(
            error("'hi'"),
            (
                "strings use double quotes".into(),
                Some("write \"hi\"".into())
            )
        );
    }

    #[test]
    fn line_breaks_separate_items_only_outside_parens_and_brackets() {
        assert_eq!(kinds("a\nb"), vec![lower("a"), NL, lower("b")]);
        assert_eq!(
            kinds("f(\n  a,\n  b,\n)"),
            vec![
                lower("f"),
                LeftParen,
                lower("a"),
                Comma,
                lower("b"),
                Comma,
                RightParen
            ]
        );
        assert_eq!(
            kinds("[\n  1,\n]"),
            vec![LeftBracket, Int("1".into()), Comma, RightBracket]
        );
        assert_eq!(
            kinds("{\n  a\n}"),
            vec![LeftBrace, NL, lower("a"), NL, RightBrace]
        );
    }

    #[test]
    fn braces_inside_parens_restore_line_breaks() {
        assert_eq!(
            kinds("f(fn(x) {\n  x\n})"),
            vec![
                lower("f"),
                LeftParen,
                Fn,
                LeftParen,
                lower("x"),
                RightParen,
                LeftBrace,
                NL,
                lower("x"),
                NL,
                RightBrace,
                RightParen,
            ]
        );
    }

    #[test]
    fn consecutive_line_breaks_collapse_and_record_blank_lines() {
        assert_eq!(
            kinds("\n\na\n\n\nb\nc"),
            vec![
                lower("a"),
                Newline {
                    blank_line_after: true
                },
                lower("b"),
                NL,
                lower("c"),
            ]
        );
    }

    #[test]
    fn file_always_ends_with_newline_and_eof() {
        let (kinds, _) = lex_text("a");
        assert_eq!(kinds, vec![lower("a"), NL, Eof]);
        let (kinds, _) = lex_text("");
        assert_eq!(kinds, vec![Eof]);
    }

    #[test]
    fn comments() {
        assert_eq!(
            kinds("// Computes things.\nfn"),
            vec![Comment("Computes things.".into()), NL, Fn]
        );
        let (message, help) = error("let x = 1 // one");
        assert_eq!(message, "comments must be on their own line");
        assert!(help.unwrap().contains("own line"));
    }

    #[test]
    fn identifier_errors_suggest_the_canonical_name() {
        for (source, help) in [
            ("user_name", "use camelCase: `userName`"),
            ("MAX_AGE", "use camelCase: `maxAge`"),
            ("Http_Client", "use PascalCase: `HttpClient`"),
            ("_value", "use camelCase: `value`"),
            ("userID", "write acronyms as words: `userId`"),
            ("parseHTTPUrl", "write acronyms as words: `parseHttpUrl`"),
            ("HTTPClient", "write acronyms as words: `HttpClient`"),
            ("TValue", "write acronyms as words: `Tvalue`"),
        ] {
            assert_eq!(error(source).1.as_deref(), Some(help), "{source}");
        }
    }

    #[test]
    fn forbidden_operators() {
        assert_eq!(error("a && b").1.as_deref(), Some("use `and`"));
        assert_eq!(error("a || b").1.as_deref(), Some("use `or`"));
        assert_eq!(error("!a").1.as_deref(), Some("use `not`"));
        assert_eq!(error("x |> f").0, "there is no pipe operator");
    }

    #[test]
    fn delimiter_errors() {
        assert_eq!(error("f(a))").0, "unmatched `)`");
        assert_eq!(error("f(a").0, "unclosed `(`");
        let (_, diagnostics) = lex_text("{ [ }");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].message, "unclosed `[`");
        assert_eq!(diagnostics[0].secondary.len(), 1);
    }

    #[test]
    fn unexpected_characters() {
        assert_eq!(error("@").0, "unexpected character `@`");
        // Characters that cannot be seen are shown by their code point.
        let (message, help) = error("\u{feff}x");
        assert_eq!(message, "unexpected character U+FEFF");
        assert!(help.is_some_and(|help| help.contains("byte order mark")));
        assert_eq!(error("\u{0}").0, "unexpected character U+0000");
        assert_eq!(error("x\u{a0}y").0, "unexpected character U+00A0");
        assert_eq!(error("x\u{200b}").0, "unexpected character U+200B");
        assert_eq!(
            error("é").1.as_deref(),
            Some("identifiers use ASCII letters only")
        );
    }

    #[test]
    fn errors_do_not_stop_the_lexer() {
        let (kinds, diagnostics) = lex_text("x_y = 007\nz = 1.50");
        assert_eq!(diagnostics.len(), 3);
        assert!(kinds.contains(&lower("z")));
    }
}
