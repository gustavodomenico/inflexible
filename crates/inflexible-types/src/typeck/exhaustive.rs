//! Exhaustiveness and reachability of `match` (SPEC 5.3; decision 0020).
//!
//! Maranget's usefulness algorithm ("Warnings for pattern matching", 2007) over pattern
//! matrices. A row holds the patterns of one arm, one column per subject. A row `q` is *useful*
//! after the rows `P` when some value matches `q` and no row of `P`:
//!
//! - an arm is unreachable when its row is not useful after the arms above it;
//! - a `match` is exhaustive when a row of wildcards is not useful after every arm; otherwise
//!   the values that make it useful (the *witnesses*) are the missing cases, written as
//!   patterns.
//!
//! The constructor of a pattern names its type, so the constructors of a column come from its
//! patterns, and a column whose patterns are all wildcards is covered whatever its type:
//!
//! - a sum type or a record: its constructors, a finite set;
//! - `Int` and `String`: their literals, a set that is never complete, so only a wildcard or a
//!   name covers every value;
//! - `List(T)`: lists by length. With `E` the length of the longest exact pattern (`[a, b]`)
//!   and `R` the length of the longest prefix of a rest pattern (`[a, ..rest]`) in a column,
//!   each length below `L = max(E + 1, R)` is a constructor of its own, and every longer list
//!   behaves like one of length `L`, so "at least `L` elements" is the last constructor.
//!
//! When the patterns of a column do not mention every constructor, the rows that start with a
//! wildcard (the *default matrix*) decide, so a type with many constructors is not expanded when
//! few of them appear. Every call spends fuel; a `match` that runs out (it would take a
//! pathological one) is not reported.

use num_bigint::BigInt;

use super::ty::{Methods, TypeId, TypeInfo, builtin};
use crate::loader::ParsedModule;
use crate::stdlib::MODULES;

/// A pattern, as the algorithm sees it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Pat {
    /// `_` or a name.
    Wild,
    /// A constructor of a type, with a pattern per field in declaration order.
    Variant(TypeId, u32, Vec<Pat>),
    Int(BigInt),
    String(String),
    /// `[a, b]`: exactly these elements.
    List(Vec<Pat>),
    /// `[a, b, ..rest]`: at least these elements.
    Rest(Vec<Pat>),
}

static WILD: Pat = Pat::Wild;

/// A value no arm matches, written as a pattern.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Witness {
    Wild,
    Variant(TypeId, u32, Vec<Witness>),
    /// A list of exactly these elements, or of at least these (`true`).
    List(Vec<Witness>, bool),
}

impl Witness {
    /// The number of constructors in it: fewer is more general.
    fn size(&self) -> usize {
        match self {
            Witness::Wild => 0,
            Witness::Variant(_, _, args) | Witness::List(args, _) => {
                1 + args.iter().map(Witness::size).sum::<usize>()
            }
        }
    }
}

/// A constructor of a column's type.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Con<'p> {
    Variant(TypeId, u32),
    Int(&'p BigInt),
    String(&'p str),
    /// Lists of exactly this length.
    Exact(usize),
    /// Lists of at least this length.
    AtLeast(usize),
}

/// What the patterns at the head of the rows say about a column.
struct Column<'p> {
    /// Every constructor of the column's type, when it is finite (sum types and lists).
    all: Vec<Con<'p>>,
    /// The constructors of `all` that no head mentions.
    missing: Vec<Con<'p>>,
}

impl Column<'_> {
    fn complete(&self) -> bool {
        !self.all.is_empty() && self.missing.is_empty()
    }
}

type Row<'p> = Vec<&'p Pat>;

/// The most missing cases computed; a `match` with more says "and more".
const LIMIT: usize = 50;
/// Calls of the algorithm per `match`.
const FUEL: usize = 100_000;

/// What is wrong with a `match`.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Report {
    /// The arms (by index) that can never match, with an earlier arm that alone covers each one,
    /// when there is one.
    pub unreachable: Vec<(usize, Option<usize>)>,
    /// The cases no arm matches, most general first, one pattern per subject.
    pub missing: Vec<Vec<Witness>>,
    /// Whether there are more missing cases than `missing` holds.
    pub more: bool,
}

/// Checks the arms of a `match` (one row of patterns per arm, all of the same width). Returns
/// `None` when the check gives up.
pub(crate) fn check(types: &[TypeInfo], arms: &[Vec<Pat>]) -> Option<Report> {
    check_with(types, arms, FUEL)
}

fn check_with(types: &[TypeInfo], arms: &[Vec<Pat>], fuel: usize) -> Option<Report> {
    let mut matrix = Matrix { types, fuel };
    let rows: Vec<Row> = arms.iter().map(|arm| arm.iter().collect()).collect();
    let mut report = Report::default();
    for (index, row) in rows.iter().enumerate() {
        if matrix.useful(&rows[..index], row) {
            continue;
        }
        let cover = (0..index).find(|&j| !matrix.useful(std::slice::from_ref(&rows[j]), row));
        report.unreachable.push((index, cover));
    }
    let width = arms.first().map_or(0, Vec::len);
    let mut missing = matrix.witnesses(&rows, width, LIMIT + 1);
    if matrix.fuel == 0 {
        return None;
    }
    missing.sort_by_key(|w| w.iter().map(Witness::size).sum::<usize>());
    report.more = missing.len() > LIMIT;
    missing.truncate(LIMIT);
    report.missing = missing;
    Some(report)
}

struct Matrix<'t> {
    types: &'t [TypeInfo],
    fuel: usize,
}

impl<'p> Matrix<'_> {
    /// Spends one unit of fuel; `false` when there is none left.
    fn burn(&mut self) -> bool {
        if self.fuel == 0 {
            return false;
        }
        self.fuel -= 1;
        true
    }

    /// Whether some value matches `q` and no row of `rows`. Out of fuel, the answer is `true`,
    /// so nothing is reported unreachable.
    fn useful(&mut self, rows: &[Row<'p>], q: &[&'p Pat]) -> bool {
        if !self.burn() {
            return true;
        }
        let Some((&head, tail)) = q.split_first() else {
            return rows.is_empty();
        };
        if rows.is_empty() {
            return true;
        }
        if rows.iter().any(|row| all_wild(row)) {
            return false;
        }
        let cons: Vec<Con> = match head {
            Pat::Wild => {
                let heads: Vec<&Pat> = rows.iter().map(|row| row[0]).collect();
                let column = self.column(&heads);
                if !column.complete() {
                    return self.useful(&default(rows), tail);
                }
                column.all
            }
            Pat::Rest(items) => {
                let mut heads: Vec<&Pat> = rows.iter().map(|row| row[0]).collect();
                heads.push(head);
                let length = list_length(&heads);
                (items.len()..length)
                    .map(Con::Exact)
                    .chain([Con::AtLeast(length)])
                    .collect()
            }
            other => vec![con_of(other)],
        };
        for con in cons {
            let specialized = self.specialize(rows, con);
            let Some(q) = self.specialize_row(q, con) else {
                continue;
            };
            if self.useful(&specialized, &q) {
                return true;
            }
        }
        false
    }

    /// The values that no row of `rows` matches, as rows of `width` patterns, at most `limit`.
    fn witnesses(&mut self, rows: &[Row<'p>], width: usize, limit: usize) -> Vec<Vec<Witness>> {
        if !self.burn() || limit == 0 {
            return Vec::new();
        }
        if rows.is_empty() {
            return vec![vec![Witness::Wild; width]];
        }
        if rows.iter().any(|row| all_wild(row)) {
            return Vec::new();
        }
        let heads: Vec<&Pat> = rows.iter().map(|row| row[0]).collect();
        let column = self.column(&heads);
        let mut out = Vec::new();
        if column.all.is_empty() {
            // Only wildcards, or literals: the values no literal names are missing exactly when
            // the rows that start with a wildcard miss something, and they are written `_`. A
            // literal adds its own rows to those, so it cannot miss anything they cover.
            return self
                .witnesses(&default(rows), width - 1, limit)
                .into_iter()
                .map(|others| prepend(Witness::Wild, others))
                .collect();
        }
        // The constructors no head mentions all behave like the default matrix, computed once;
        // they come first, as they give the most general cases (`[_, _, .._]` before `[None]`),
        // which matters when the cases are cut at the limit. The others are specialized.
        if !column.missing.is_empty() {
            let others = self.witnesses(&default(rows), width - 1, limit);
            'missing: for &con in &column.missing {
                let first = build(con, vec![Witness::Wild; self.arity(con)]);
                for row in &others {
                    if out.len() >= limit {
                        break 'missing;
                    }
                    out.push(prepend(first.clone(), row.clone()));
                }
            }
        }
        for &con in &column.all {
            if out.len() >= limit {
                break;
            }
            if !column.missing.contains(&con) {
                self.specialized_witnesses(rows, con, width, limit, &mut out);
            }
        }
        out
    }

    /// Adds to `out` the missing cases that start with `con`.
    fn specialized_witnesses(
        &mut self,
        rows: &[Row<'p>],
        con: Con<'p>,
        width: usize,
        limit: usize,
        out: &mut Vec<Vec<Witness>>,
    ) {
        let arity = self.arity(con);
        let specialized = self.specialize(rows, con);
        for mut found in self.witnesses(&specialized, arity + width - 1, limit - out.len()) {
            let rest = found.split_off(arity);
            out.push(prepend(build(con, found), rest));
        }
    }

    fn column(&self, heads: &[&'p Pat]) -> Column<'p> {
        let first = heads.iter().find(|p| !matches!(p, Pat::Wild));
        match first {
            Some(Pat::Variant(ty, ..)) => {
                let count = self.types[*ty as usize].constructors.len() as u32;
                let mut seen = vec![false; count as usize];
                for head in heads {
                    if let Pat::Variant(t, index, _) = head
                        && t == ty
                        && let Some(slot) = seen.get_mut(*index as usize)
                    {
                        *slot = true;
                    }
                }
                Column {
                    all: (0..count).map(|i| Con::Variant(*ty, i)).collect(),
                    missing: (0..count)
                        .filter(|&i| !seen[i as usize])
                        .map(|i| Con::Variant(*ty, i))
                        .collect(),
                }
            }
            Some(Pat::List(_) | Pat::Rest(_)) => {
                let length = list_length(heads);
                // Index `n < length`: exactly `n` elements; index `length`: at least `length`.
                let mut covered = vec![false; length + 1];
                for head in heads {
                    match head {
                        Pat::List(items) if items.len() < length => covered[items.len()] = true,
                        Pat::Rest(items) => {
                            for slot in &mut covered[items.len().min(length)..] {
                                *slot = true;
                            }
                        }
                        _ => {}
                    }
                }
                let con = |n: usize| {
                    if n < length {
                        Con::Exact(n)
                    } else {
                        Con::AtLeast(length)
                    }
                };
                Column {
                    all: (0..=length).map(con).collect(),
                    missing: (0..=length).filter(|&n| !covered[n]).map(con).collect(),
                }
            }
            // Literals never cover their type; wildcards alone say nothing about it.
            _ => Column {
                all: Vec::new(),
                missing: Vec::new(),
            },
        }
    }

    /// The number of patterns a constructor holds.
    fn arity(&self, con: Con) -> usize {
        match con {
            Con::Variant(ty, index) => self.types[ty as usize]
                .constructors
                .get(index as usize)
                .map_or(0, |c| c.fields.len()),
            Con::Int(_) | Con::String(_) => 0,
            Con::Exact(n) | Con::AtLeast(n) => n,
        }
    }

    /// The rows that match `con`, with its fields in place of their first pattern.
    fn specialize(&self, rows: &[Row<'p>], con: Con) -> Vec<Row<'p>> {
        rows.iter()
            .filter_map(|row| self.specialize_row(row, con))
            .collect()
    }

    fn specialize_row(&self, row: &[&'p Pat], con: Con) -> Option<Row<'p>> {
        let (&head, tail) = row.split_first()?;
        let arity = self.arity(con);
        let mut out: Row<'p> = Vec::with_capacity(arity + tail.len());
        match (head, con) {
            (Pat::Wild, _) => out.extend(std::iter::repeat_n(&WILD, arity)),
            (Pat::Variant(t, i, args), Con::Variant(ty, index)) if *t == ty && *i == index => {
                out.extend(args.iter());
            }
            (Pat::Int(a), Con::Int(b)) if a == b => {}
            (Pat::String(a), Con::String(b)) if a == b => {}
            (Pat::List(items), Con::Exact(n)) if items.len() == n => out.extend(items.iter()),
            (Pat::Rest(items), Con::Exact(n) | Con::AtLeast(n)) if items.len() <= n => {
                out.extend(items.iter());
                out.extend(std::iter::repeat_n(&WILD, n - items.len()));
            }
            _ => return None,
        }
        out.extend_from_slice(tail);
        Some(out)
    }
}

fn all_wild(row: &[&Pat]) -> bool {
    row.iter().all(|p| matches!(p, Pat::Wild))
}

/// The rows that start with a wildcard, without it.
fn default<'p>(rows: &[Row<'p>]) -> Vec<Row<'p>> {
    rows.iter()
        .filter(|row| matches!(row[0], Pat::Wild))
        .map(|row| row[1..].to_vec())
        .collect()
}

/// `L` for the list patterns among `heads` (see the module documentation).
fn list_length(heads: &[&Pat]) -> usize {
    let mut length = 1;
    for head in heads {
        match head {
            Pat::List(items) => length = length.max(items.len() + 1),
            Pat::Rest(items) => length = length.max(items.len()),
            _ => {}
        }
    }
    length
}

/// The constructor a pattern that is not a wildcard or a rest pattern stands for.
fn con_of(pattern: &Pat) -> Con<'_> {
    match pattern {
        Pat::Variant(ty, index, _) => Con::Variant(*ty, *index),
        Pat::Int(n) => Con::Int(n),
        Pat::String(s) => Con::String(s),
        Pat::List(items) => Con::Exact(items.len()),
        Pat::Wild | Pat::Rest(_) => unreachable!("wildcards and rest patterns are split"),
    }
}

fn prepend(first: Witness, rest: Vec<Witness>) -> Vec<Witness> {
    let mut row = Vec::with_capacity(rest.len() + 1);
    row.push(first);
    row.extend(rest);
    row
}

fn build(con: Con, args: Vec<Witness>) -> Witness {
    match con {
        Con::Variant(ty, index) => Witness::Variant(ty, index, args),
        Con::Exact(_) => Witness::List(args, false),
        Con::AtLeast(_) => Witness::List(args, true),
        Con::Int(_) | Con::String(_) => Witness::Wild,
    }
}

/// Writes missing cases as the user would write them in module `current`.
pub(crate) struct Printer<'a> {
    pub types: &'a [TypeInfo],
    pub modules: &'a [ParsedModule],
    pub current: usize,
}

impl Printer<'_> {
    /// One pattern per subject: `None, _`.
    pub fn row(&self, row: &[Witness]) -> String {
        let mut out = String::new();
        for (index, witness) in row.iter().enumerate() {
            if index > 0 {
                out.push_str(", ");
            }
            self.write(witness, &mut out);
        }
        out
    }

    fn write(&self, witness: &Witness, out: &mut String) {
        match witness {
            Witness::Wild => out.push('_'),
            Witness::List(items, rest) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    self.write(item, out);
                }
                if *rest {
                    out.push_str(if items.is_empty() { ".._" } else { ", .._" });
                }
                out.push(']');
            }
            Witness::Variant(ty, index, args) => {
                let info = &self.types[*ty as usize];
                let ctor = &info.constructors[*index as usize];
                let prelude = matches!(
                    *ty,
                    builtin::BOOL | builtin::UNIT | builtin::OPTION | builtin::RESULT
                );
                if !prelude {
                    match (info.module, info.methods) {
                        (Some(m), _) if m != self.current => {
                            out.push_str(self.modules[m].name());
                            out.push_str("::");
                        }
                        (None, Methods::Native(m)) => {
                            out.push_str(MODULES[m].name);
                            out.push_str("::");
                        }
                        _ => {}
                    }
                }
                out.push_str(&ctor.name);
                if args.is_empty() {
                    return;
                }
                out.push('(');
                for (position, (arg, field)) in args.iter().zip(&ctor.fields).enumerate() {
                    if position > 0 {
                        out.push_str(", ");
                    }
                    if !prelude {
                        out.push_str(&field.name);
                        out.push_str(": ");
                    }
                    self.write(arg, out);
                }
                out.push(')');
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typeck::natives::natives;

    fn types() -> &'static [TypeInfo] {
        &natives().types
    }

    fn by_name(name: &str) -> TypeId {
        natives().by_name[name]
    }

    fn ctor(ty: &str, name: &str, args: Vec<Pat>) -> Pat {
        let id = by_name(ty);
        let index = types()[id as usize]
            .constructors
            .iter()
            .position(|c| c.name == name)
            .expect("constructor exists");
        Pat::Variant(id, index as u32, args)
    }

    fn some(p: Pat) -> Pat {
        ctor("Option", "Some", vec![p])
    }

    fn none() -> Pat {
        ctor("Option", "None", vec![])
    }

    fn ok(p: Pat) -> Pat {
        ctor("Result", "Ok", vec![p])
    }

    fn err(p: Pat) -> Pat {
        ctor("Result", "Err", vec![p])
    }

    fn bool(value: bool) -> Pat {
        ctor("Bool", if value { "True" } else { "False" }, vec![])
    }

    fn int(n: i64) -> Pat {
        Pat::Int(BigInt::from(n))
    }

    fn wild() -> Pat {
        Pat::Wild
    }

    fn list(items: Vec<Pat>) -> Pat {
        Pat::List(items)
    }

    fn rest(items: Vec<Pat>) -> Pat {
        Pat::Rest(items)
    }

    fn run(arms: Vec<Vec<Pat>>) -> Report {
        check(types(), &arms).expect("enough fuel")
    }

    /// The missing cases, written as in a module of its own.
    fn missing(arms: Vec<Vec<Pat>>) -> Vec<String> {
        let printer = Printer {
            types: types(),
            modules: &[],
            current: 0,
        };
        run(arms)
            .missing
            .iter()
            .map(|row| printer.row(row))
            .collect()
    }

    fn unreachable(arms: Vec<Vec<Pat>>) -> Vec<(usize, Option<usize>)> {
        run(arms).unreachable
    }

    #[test]
    fn covered_matches_report_nothing() {
        assert_eq!(
            run(vec![vec![bool(true)], vec![bool(false)]]),
            Report::default()
        );
        assert_eq!(
            run(vec![vec![some(wild())], vec![none()]]),
            Report::default()
        );
        assert_eq!(run(vec![vec![int(0)], vec![wild()]]), Report::default());
        assert_eq!(
            run(vec![vec![list(vec![])], vec![rest(vec![wild()])]]),
            Report::default()
        );
    }

    #[test]
    fn missing_constructors() {
        assert_eq!(missing(vec![vec![some(wild())]]), ["None"]);
        assert_eq!(missing(vec![vec![bool(true)]]), ["False"]);
        assert_eq!(
            missing(vec![vec![ctor("Weekday", "Monday", vec![])]]),
            [
                "weekday::Tuesday",
                "weekday::Wednesday",
                "weekday::Thursday",
                "weekday::Friday",
                "weekday::Saturday",
                "weekday::Sunday"
            ]
        );
    }

    #[test]
    fn missing_nested_constructors() {
        let arms = vec![vec![some(ok(wild()))], vec![none()]];
        assert_eq!(missing(arms), ["Some(Err(_))"]);
        let arms = vec![vec![some(bool(true))]];
        assert_eq!(missing(arms), ["None", "Some(False)"]);
    }

    #[test]
    fn records_need_their_fields_covered() {
        let entry = |key, value| ctor("Entry", "Entry", vec![key, value]);
        let arms = vec![vec![entry(bool(true), wild())]];
        assert_eq!(missing(arms), ["entry::Entry(key: False, value: _)"]);
        assert!(missing(vec![vec![entry(wild(), wild())]]).is_empty());
    }

    #[test]
    fn infinite_types_need_a_wildcard() {
        assert_eq!(missing(vec![vec![int(0)], vec![int(1)]]), ["_"]);
        let arms = vec![vec![Pat::String("a".into())]];
        assert_eq!(missing(arms), ["_"]);
        assert_eq!(missing(vec![vec![some(int(0))], vec![none()]]), ["Some(_)"]);
    }

    #[test]
    fn several_subjects() {
        let arms = vec![vec![bool(true), bool(true)], vec![bool(false), wild()]];
        assert_eq!(missing(arms), ["True, False"]);
        let arms = vec![vec![some(wild()), wild()], vec![none(), bool(true)]];
        assert_eq!(missing(arms), ["None, False"]);
        let arms = vec![
            vec![int(0), int(0)],
            vec![int(0), wild()],
            vec![wild(), int(0)],
        ];
        assert_eq!(missing(arms), ["_, _"]);
    }

    #[test]
    fn lists_by_length() {
        assert_eq!(missing(vec![vec![list(vec![])]]), ["[_, .._]"]);
        assert_eq!(missing(vec![vec![rest(vec![wild()])]]), ["[]"]);
        let arms = vec![vec![list(vec![])], vec![list(vec![wild()])]];
        assert_eq!(missing(arms), ["[_, _, .._]"]);
        let arms = vec![vec![list(vec![])], vec![list(vec![wild(), wild()])]];
        assert_eq!(missing(arms), ["[_]", "[_, _, _, .._]"]);
        let arms = vec![
            vec![list(vec![])],
            vec![list(vec![wild()])],
            vec![rest(vec![wild(), wild()])],
        ];
        assert!(missing(arms).is_empty());
        let arms = vec![vec![list(vec![])], vec![rest(vec![bool(true)])]];
        assert_eq!(missing(arms), ["[False, .._]"]);
    }

    #[test]
    fn list_elements_and_lengths_together() {
        // `[True, ..]` and `[False]` leave lists that start with `False` and go on.
        let arms = vec![
            vec![list(vec![])],
            vec![rest(vec![bool(true)])],
            vec![list(vec![bool(false)])],
        ];
        assert_eq!(missing(arms), ["[False, _, .._]"]);
        // Lists inside a constructor, next to another subject.
        let arms = vec![
            vec![some(list(vec![])), wild()],
            vec![some(rest(vec![wild()])), bool(true)],
            vec![none(), wild()],
        ];
        assert_eq!(missing(arms), ["Some([_, .._]), False"]);
        // A rest pattern after exact patterns of every shorter length still matches longer lists.
        let arms = vec![
            vec![list(vec![])],
            vec![list(vec![wild()])],
            vec![list(vec![wild(), wild()])],
            vec![rest(vec![wild()])],
            vec![wild()],
        ];
        assert_eq!(unreachable(arms), [(4, None)]);
    }

    #[test]
    fn repeated_literals_are_unreachable() {
        let text = |s: &str| Pat::String(s.into());
        let arms = vec![
            vec![text("a")],
            vec![text("b")],
            vec![text("a")],
            vec![wild()],
        ];
        assert_eq!(unreachable(arms), [(2, Some(0))]);
        let arms = vec![
            vec![int(-1), wild()],
            vec![int(-1), bool(true)],
            vec![wild(), wild()],
        ];
        assert_eq!(unreachable(arms), [(1, Some(0))]);
    }

    #[test]
    fn most_general_cases_come_first() {
        let arms = vec![vec![some(some(bool(true)))]];
        assert_eq!(missing(arms), ["None", "Some(None)", "Some(Some(False))"]);
    }

    #[test]
    fn cut_cases_keep_the_most_general() {
        // Lists of `Some(True)` of every length up to 11: past the limit there are many cases with
        // a `None` somewhere, but the most general one, the longer lists, comes first.
        let arms: Vec<Vec<Pat>> = (0..12)
            .map(|n| vec![list((0..n).map(|_| some(bool(true))).collect())])
            .collect();
        let report = run(arms);
        assert!(report.more);
        assert_eq!(
            report.missing[0],
            [Witness::List(vec![Witness::Wild; 12], true)]
        );
    }

    #[test]
    fn many_missing_cases_are_cut() {
        // Ten `Weekday` subjects, all Monday: six missing cases per subject, cut to the limit.
        let monday = || ctor("Weekday", "Monday", vec![]);
        let report = run(vec![(0..10).map(|_| monday()).collect()]);
        assert!(report.more);
        assert_eq!(report.missing.len(), LIMIT);
    }

    #[test]
    fn unreachable_arms() {
        assert_eq!(
            unreachable(vec![vec![wild()], vec![int(0)]]),
            [(1, Some(0))]
        );
        assert_eq!(
            unreachable(vec![vec![int(1)], vec![int(1)], vec![wild()]]),
            [(1, Some(0))]
        );
        assert_eq!(
            unreachable(vec![vec![bool(true)], vec![bool(false)], vec![wild()]]),
            [(2, None)]
        );
        assert_eq!(
            unreachable(vec![
                vec![rest(vec![wild()])],
                vec![list(vec![wild(), wild()])],
                vec![wild()]
            ]),
            [(1, Some(0))]
        );
        assert_eq!(
            unreachable(vec![
                vec![list(vec![])],
                vec![rest(vec![wild()])],
                vec![wild()]
            ]),
            [(2, None)]
        );
        // `[_, _, ..]` still matches lists of two elements or more.
        assert!(
            unreachable(vec![
                vec![list(vec![wild()])],
                vec![rest(vec![wild(), wild()])],
                vec![wild()],
            ])
            .is_empty()
        );
    }

    #[test]
    fn unreachable_with_several_subjects() {
        let arms = vec![
            vec![wild(), bool(true)],
            vec![bool(true), wild()],
            vec![bool(false), bool(true)],
            vec![bool(false), bool(false)],
        ];
        assert_eq!(unreachable(arms), [(2, Some(0))]);
        let arms = vec![
            vec![some(wild()), err(wild())],
            vec![none(), wild()],
            vec![some(wild()), ok(wild())],
        ];
        assert!(unreachable(arms).is_empty());
    }

    #[test]
    fn wide_matches_stay_cheap() {
        // Each row tests one of 24 `Bool` subjects: the default matrix keeps this linear.
        let width = 24;
        let one_true = |i: usize| -> Vec<Pat> {
            (0..width)
                .map(|j| if i == j { bool(true) } else { wild() })
                .collect()
        };
        let report = run((0..width).map(one_true).collect());
        assert!(report.unreachable.is_empty());
        assert_eq!(
            report.missing,
            [vec![Witness::Variant(builtin::BOOL, 1, vec![]); width]]
        );
        // The first two rows cover every value, so the others are unreachable; a row of
        // wildcards after specializing ends each search.
        let mut arms: Vec<Vec<Pat>> = Vec::new();
        for i in 0..width {
            for value in [true, false] {
                arms.push(
                    (0..width)
                        .map(|j| if i == j { bool(value) } else { wild() })
                        .collect(),
                );
            }
        }
        let report = run(arms);
        assert!(report.missing.is_empty());
        assert_eq!(report.unreachable.len(), 2 * width - 2);
    }

    #[test]
    fn running_out_of_fuel_reports_nothing() {
        let arms = vec![vec![some(bool(true))], vec![none()]];
        assert_eq!(check_with(types(), &arms, 3), None);
    }
}
