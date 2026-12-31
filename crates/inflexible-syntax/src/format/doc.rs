//! The layout engine: a document of text, possible line breaks and groups, printed at a width of
//! 100 columns.
//!
//! This is the classic algorithm of Wadler's "prettier printer", in the variant popularized by
//! Prettier: a group is printed on one line when everything up to the next possible line break
//! after it fits; otherwise its own breaks become line breaks and the groups inside it decide
//! again. A [`Doc::Choice`] tries several layouts in order and keeps the first whose first line
//! fits, which is how a call keeps a trailing lambda or list on the line of its `(`.
//!
//! Documents share their parts through [`Rc`], so building alternative layouts of a node costs
//! one node, not a copy of the subtree.

use std::rc::Rc;

/// The maximum line length, in characters (SPEC 8).
pub(crate) const WIDTH: usize = 100;

/// Spaces per indentation level (SPEC 8).
pub(crate) const INDENT: usize = 2;

pub(crate) type D = Rc<Doc>;

#[derive(Debug)]
pub(crate) enum Doc {
    /// Text without line breaks.
    Text(String),
    /// A space on one line, a line break when its group is broken.
    Line,
    /// Nothing on one line, a line break when its group is broken.
    SoftLine,
    /// Always a line break. A group that contains one is always broken.
    HardLine,
    /// The line breaks inside start one indentation level further.
    Indent(D),
    Concat(Vec<D>, bool),
    /// Printed on one line when it fits. `forced` groups are always broken.
    Group {
        doc: D,
        forced: bool,
        hard: bool,
    },
    /// Text written only when the enclosing group is broken (a trailing comma).
    IfBroken(&'static str),
    /// Layouts tried in order: the first one whose first line fits is used, or else the last.
    Choice(Vec<D>, bool),
}

impl Doc {
    /// Whether the document contains a [`Doc::HardLine`], so its groups can never be flat.
    fn hard(&self) -> bool {
        match self {
            Doc::Text(_) | Doc::Line | Doc::SoftLine | Doc::IfBroken(_) => false,
            Doc::HardLine => true,
            Doc::Indent(doc) => doc.hard(),
            Doc::Concat(_, hard) | Doc::Choice(_, hard) => *hard,
            Doc::Group { hard, .. } => *hard,
        }
    }
}

/// Whether `doc` contains a line break that is always taken.
pub(crate) fn is_hard(doc: &D) -> bool {
    doc.hard()
}

pub(crate) fn text(text: impl Into<String>) -> D {
    Rc::new(Doc::Text(text.into()))
}

pub(crate) fn line() -> D {
    Rc::new(Doc::Line)
}

pub(crate) fn softline() -> D {
    Rc::new(Doc::SoftLine)
}

pub(crate) fn hardline() -> D {
    Rc::new(Doc::HardLine)
}

pub(crate) fn indent(doc: D) -> D {
    Rc::new(Doc::Indent(doc))
}

pub(crate) fn concat(docs: Vec<D>) -> D {
    let hard = docs.iter().any(|doc| doc.hard());
    Rc::new(Doc::Concat(docs, hard))
}

pub(crate) fn group(doc: D) -> D {
    let hard = doc.hard();
    Rc::new(Doc::Group {
        doc,
        forced: false,
        hard,
    })
}

/// A group that is always broken, without forcing the groups around it to break.
pub(crate) fn broken_group(doc: D) -> D {
    let hard = doc.hard();
    Rc::new(Doc::Group {
        doc,
        forced: true,
        hard,
    })
}

pub(crate) fn if_broken(text: &'static str) -> D {
    Rc::new(Doc::IfBroken(text))
}

pub(crate) fn choice(alternatives: Vec<D>) -> D {
    debug_assert!(!alternatives.is_empty());
    let hard = alternatives.iter().all(|doc| doc.hard());
    Rc::new(Doc::Choice(alternatives, hard))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Flat,
    Break,
}

/// Prints `doc` at [`WIDTH`] columns. Lines never end with spaces.
pub(crate) fn print(doc: &D) -> String {
    let mut printer = Printer {
        out: String::new(),
        column: 0,
    };
    printer.run(doc, WIDTH);
    printer.out
}

/// Prints `doc` on one line, whatever its length (used for string interpolations, which cannot
/// span lines).
pub(crate) fn print_flat(doc: &D) -> String {
    let mut printer = Printer {
        out: String::new(),
        column: 0,
    };
    let mut commands = vec![(0, Mode::Flat, doc.clone())];
    printer.process(&mut commands, usize::MAX);
    printer.out
}

struct Printer {
    out: String,
    /// Characters on the current line.
    column: usize,
}

type Command = (usize, Mode, D);

impl Printer {
    fn run(&mut self, doc: &D, width: usize) {
        let mut commands = vec![(0, Mode::Break, doc.clone())];
        self.process(&mut commands, width);
    }

    fn process(&mut self, commands: &mut Vec<Command>, width: usize) {
        while let Some((indentation, mode, doc)) = commands.pop() {
            match &*doc {
                Doc::Text(text) => {
                    self.out.push_str(text);
                    self.column += text.chars().count();
                }
                Doc::Line => match mode {
                    Mode::Flat => {
                        self.out.push(' ');
                        self.column += 1;
                    }
                    Mode::Break => self.newline(indentation),
                },
                Doc::SoftLine => {
                    if mode == Mode::Break {
                        self.newline(indentation);
                    }
                }
                Doc::HardLine => self.newline(indentation),
                Doc::Indent(inner) => commands.push((indentation + INDENT, mode, inner.clone())),
                Doc::Concat(parts, _) => {
                    commands.extend(
                        parts
                            .iter()
                            .rev()
                            .map(|part| (indentation, mode, part.clone())),
                    );
                }
                Doc::Group {
                    doc: inner,
                    forced,
                    hard,
                } => {
                    let group_mode = if *forced || *hard {
                        Mode::Break
                    } else if mode == Mode::Flat
                        || fits(
                            (Mode::Flat, inner),
                            commands,
                            width.saturating_sub(self.column),
                        )
                    {
                        Mode::Flat
                    } else {
                        Mode::Break
                    };
                    commands.push((indentation, group_mode, inner.clone()));
                }
                Doc::IfBroken(text) => {
                    if mode == Mode::Break {
                        self.out.push_str(text);
                        self.column += text.chars().count();
                    }
                }
                Doc::Choice(alternatives, _) => {
                    let last = alternatives.len() - 1;
                    let chosen = if mode == Mode::Flat {
                        (Mode::Flat, &alternatives[0])
                    } else {
                        let remaining = width.saturating_sub(self.column);
                        alternatives[..last]
                            .iter()
                            .find(|alternative| {
                                fits((Mode::Flat, alternative), commands, remaining)
                            })
                            .map_or((Mode::Break, &alternatives[last]), |alternative| {
                                (Mode::Flat, alternative)
                            })
                    };
                    commands.push((indentation, chosen.0, chosen.1.clone()));
                }
            }
        }
    }

    fn newline(&mut self, indentation: usize) {
        let trimmed = self.out.trim_end_matches(' ').len();
        self.out.truncate(trimmed);
        self.out.push('\n');
        self.out.extend(std::iter::repeat_n(' ', indentation));
        self.column = indentation;
    }
}

/// Whether `next`, followed by the `rest` of the document, fits in `width` columns up to the
/// first line break. Broken groups, and groups of the rest that have not been decided yet, break
/// at their first line.
fn fits(next: (Mode, &D), rest: &[Command], width: usize) -> bool {
    let mut remaining = width as isize;
    let mut stack: Vec<(Mode, &D)> = vec![next];
    let mut rest_index = rest.len();
    loop {
        let (mode, doc) = match stack.pop() {
            Some(item) => item,
            None => {
                if rest_index == 0 {
                    return true;
                }
                rest_index -= 1;
                let (_, mode, doc) = &rest[rest_index];
                (*mode, doc)
            }
        };
        match &**doc {
            Doc::Text(text) => {
                remaining -= text.chars().count() as isize;
                if remaining < 0 {
                    return false;
                }
            }
            Doc::Line => match mode {
                Mode::Break => return true,
                Mode::Flat => {
                    remaining -= 1;
                    if remaining < 0 {
                        return false;
                    }
                }
            },
            Doc::SoftLine => {
                if mode == Mode::Break {
                    return true;
                }
            }
            Doc::HardLine => return true,
            Doc::Indent(inner) => stack.push((mode, inner)),
            Doc::Concat(parts, _) => stack.extend(parts.iter().rev().map(|part| (mode, part))),
            Doc::Group {
                doc: inner,
                forced,
                hard,
            } => {
                let group_mode = if *forced || *hard { Mode::Break } else { mode };
                stack.push((group_mode, inner));
            }
            Doc::IfBroken(text) => {
                if mode == Mode::Break {
                    remaining -= text.chars().count() as isize;
                    if remaining < 0 {
                        return false;
                    }
                }
            }
            Doc::Choice(alternatives, _) => match mode {
                Mode::Flat => stack.push((Mode::Flat, &alternatives[0])),
                Mode::Break => stack.push((Mode::Break, &alternatives[alternatives.len() - 1])),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> D {
        let mut inner = vec![softline()];
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                inner.push(text(","));
                inner.push(line());
            }
            inner.push(text(*item));
        }
        inner.push(if_broken(","));
        group(concat(vec![
            text("["),
            indent(concat(inner)),
            softline(),
            text("]"),
        ]))
    }

    #[test]
    fn a_group_that_fits_stays_on_one_line() {
        assert_eq!(print(&list(&["1", "2", "3"])), "[1, 2, 3]");
    }

    #[test]
    fn a_group_that_does_not_fit_breaks_with_a_trailing_comma() {
        let long = "x".repeat(60);
        assert_eq!(
            print(&list(&[&long, &long])),
            format!("[\n  {long},\n  {long},\n]")
        );
    }

    #[test]
    fn a_hard_line_breaks_every_enclosing_group() {
        let doc = group(concat(vec![text("a"), line(), hardline(), text("b")]));
        assert_eq!(print(&doc), "a\n\nb");
    }

    #[test]
    fn a_choice_takes_the_first_layout_whose_first_line_fits() {
        let long = "x".repeat(120);
        let doc = choice(vec![
            concat(vec![text("f("), text(long.clone()), text(")")]),
            concat(vec![text("f("), hardline(), text("y")]),
        ]);
        assert_eq!(print(&doc), "f(\ny");
        let doc = choice(vec![text("short"), text(long)]);
        assert_eq!(print(&doc), "short");
    }
}
