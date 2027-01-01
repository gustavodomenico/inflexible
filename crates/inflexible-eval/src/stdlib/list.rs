//! `list`: immutable sequences backed by a persistent vector (SPEC 13.2).

use std::cmp::Ordering;

use imbl::Vector;
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive};

use super::{method, native, pair, position, slice_bounds, take};
use crate::fatal::Fatal;
use crate::native::{Context, NativeModule};
use crate::value::Value;

pub static MODULE: NativeModule = NativeModule {
    name: "list",
    functions: &[
        method("list", "length", 1, length),
        method("list", "isEmpty", 1, is_empty),
        method("list", "has", 2, has),
        method("list", "at", 2, at),
        method("list", "update", 3, update),
        method("list", "slice", 3, slice),
        method("list", "append", 2, append),
        method("list", "flatten", 1, flatten),
        method("list", "join", 2, join),
        method("list", "reverse", 1, reverse),
        native("list", "range", 2, range),
        method("list", "each", 2, each),
        method("list", "map", 2, map),
        method("list", "filter", 2, filter),
        method("list", "find", 2, find),
        method("list", "fold", 3, fold),
        method("list", "sort", 2, sort),
        method("list", "zip", 2, zip),
        method("list", "indexed", 1, indexed),
        method("list", "takeWhile", 2, take_while),
        method("list", "dropWhile", 2, drop_while),
    ],
    constants: &[],
    types: &[],
    tests_only: false,
};

fn length(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs] = take(args)?;
    Ok(Value::int(xs.as_list()?.len()))
}

fn is_empty(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs] = take(args)?;
    Ok(Value::bool(xs.as_list()?.is_empty()))
}

fn has(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, x] = take(args)?;
    Ok(Value::bool(xs.as_list()?.contains(&x)))
}

/// The element at `index`, or `None` when the index is negative or out of range.
fn at(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, index] = take(args)?;
    let xs = xs.as_list()?;
    let item = position(index.as_int()?, xs.len()).and_then(|index| xs.get(index));
    Ok(Value::option(item.cloned()))
}

/// The list with the element at `index` replaced, or `None` when the index is out of range.
fn update(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, index, x] = take(args)?;
    let xs = xs.as_list()?;
    let updated = position(index.as_int()?, xs.len()).map(|index| Value::List(xs.update(index, x)));
    Ok(Value::option(updated))
}

/// The elements in `[start, end)`: bounds are clamped to the list, negative counts as 0, and
/// `start >= end` gives `[]`.
fn slice(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, start, end] = take(args)?;
    let items = xs.as_list()?;
    let (start, end) = slice_bounds(start.as_int()?, end.as_int()?, items.len());
    if start == 0 && end == items.len() {
        return Ok(xs);
    }
    Ok(Value::List(items.skip(start).take(end - start)))
}

fn append(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, ys] = take(args)?;
    let mut items = xs.as_list()?.clone();
    items.append(ys.as_list()?.clone());
    Ok(Value::List(items))
}

fn flatten(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xss] = take(args)?;
    let mut items = Vector::new();
    for xs in xss.as_list()? {
        items.append(xs.as_list()?.clone());
    }
    Ok(Value::List(items))
}

fn join(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [parts, separator] = take(args)?;
    let separator = separator.as_str()?;
    let mut out = String::new();
    for (index, part) in parts.as_list()?.iter().enumerate() {
        if index > 0 {
            out.push_str(separator);
        }
        out.push_str(part.as_str()?);
    }
    Ok(Value::string(out))
}

fn reverse(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs] = take(args)?;
    Ok(Value::List(xs.as_list()?.iter().rev().cloned().collect()))
}

/// The most elements `list::range` builds (SPEC 7.3, 13.2): a longer range is the fatal error
/// `out of memory`, reported before building anything.
const MAX_RANGE_LENGTH: usize = 10_000_000;

/// The integers in `[start, end)`; empty when `end <= start`.
fn range(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [start, end] = take(args)?;
    let (start, end) = (start.as_int()?, end.as_int()?);
    let count = end - start;
    if !count.is_positive() {
        return Ok(Value::List(Vector::new()));
    }
    // A range over the limit is the "out of memory" fatal error (SPEC 7.3), decided from the
    // arguments before any element is built.
    let count = count
        .to_usize()
        .filter(|&count| count <= MAX_RANGE_LENGTH)
        .ok_or_else(|| Fatal::new("out of memory"))?;
    let mut items = Vector::new();
    let mut n: BigInt = start.clone();
    for _ in 0..count {
        items.push_back(Value::int(n.clone()));
        n += 1u32;
    }
    Ok(Value::List(items))
}

/// Calls `f` on each element, in order, and returns `Unit`.
fn each(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, f] = take(args)?;
    for x in xs.as_list()? {
        ctx.call(&f, vec![x.clone()])?;
    }
    Ok(Value::unit())
}

fn map(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, f] = take(args)?;
    let mut items = Vector::new();
    for x in xs.as_list()? {
        items.push_back(ctx.call(&f, vec![x.clone()])?);
    }
    Ok(Value::List(items))
}

fn filter(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, f] = take(args)?;
    let mut items = Vector::new();
    for x in xs.as_list()? {
        if ctx.call(&f, vec![x.clone()])?.as_bool()? {
            items.push_back(x.clone());
        }
    }
    Ok(Value::List(items))
}

/// The first element for which `f` returns `True`.
fn find(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, f] = take(args)?;
    for x in xs.as_list()? {
        if ctx.call(&f, vec![x.clone()])?.as_bool()? {
            return Ok(Value::some(x.clone()));
        }
    }
    Ok(Value::none())
}

/// `f(f(f(initial, x0), x1), x2)...`
fn fold(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, initial, f] = take(args)?;
    let mut acc = initial;
    for x in xs.as_list()? {
        acc = ctx.call(&f, vec![acc, x.clone()])?;
    }
    Ok(acc)
}

/// A stable sort using the program's `compare` function. `compare` runs program code, which
/// can fail with a fatal error, so this is a merge sort that stops at the first error instead
/// of `sort_by` (whose comparator cannot fail).
fn sort(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, compare] = take(args)?;
    let items: Vec<Value> = xs.as_list()?.iter().cloned().collect();
    let sorted = merge_sort(ctx, &compare, &items)?;
    Ok(Value::List(Vector::from(sorted)))
}

fn merge_sort(
    ctx: &mut dyn Context,
    compare: &Value,
    items: &[Value],
) -> Result<Vec<Value>, Fatal> {
    if items.len() <= 1 {
        return Ok(items.to_vec());
    }
    let (left, right) = items.split_at(items.len() / 2);
    let left = merge_sort(ctx, compare, left)?;
    let right = merge_sort(ctx, compare, right)?;
    let mut merged = Vec::with_capacity(items.len());
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        let order = ctx
            .call(compare, vec![left[i].clone(), right[j].clone()])?
            .as_order()?;
        // Taking from the left unless it is strictly greater keeps equal elements in order.
        if order == Ordering::Greater {
            merged.push(right[j].clone());
            j += 1;
        } else {
            merged.push(left[i].clone());
            i += 1;
        }
    }
    merged.extend_from_slice(&left[i..]);
    merged.extend_from_slice(&right[j..]);
    Ok(merged)
}

/// `Pair(first: x, second: y)` for the elements at the same position; it stops at the end of
/// the shorter list.
fn zip(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, ys] = take(args)?;
    let pairs = xs
        .as_list()?
        .iter()
        .zip(ys.as_list()?)
        .map(|(x, y)| pair::make(x.clone(), y.clone()))
        .collect();
    Ok(Value::List(pairs))
}

/// `Pair(first: index, second: x)` for each element, with indexes from 0.
fn indexed(_: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs] = take(args)?;
    let pairs = xs
        .as_list()?
        .iter()
        .enumerate()
        .map(|(index, x)| pair::make(Value::int(index), x.clone()))
        .collect();
    Ok(Value::List(pairs))
}

/// The number of leading elements for which `f` returns `True`. `f` is not called past the
/// first `False`.
fn leading(ctx: &mut dyn Context, items: &Vector<Value>, f: &Value) -> Result<usize, Fatal> {
    for (index, x) in items.iter().enumerate() {
        if !ctx.call(f, vec![x.clone()])?.as_bool()? {
            return Ok(index);
        }
    }
    Ok(items.len())
}

/// The elements before the first one for which `f` returns `False`.
fn take_while(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, f] = take(args)?;
    let items = xs.as_list()?;
    let count = leading(ctx, items, &f)?;
    if count == items.len() {
        return Ok(xs);
    }
    Ok(Value::List(items.take(count)))
}

/// The elements from the first one for which `f` returns `False` on.
fn drop_while(ctx: &mut dyn Context, args: Vec<Value>) -> Result<Value, Fatal> {
    let [xs, f] = take(args)?;
    let items = xs.as_list()?;
    let count = leading(ctx, items, &f)?;
    if count == 0 {
        return Ok(xs);
    }
    Ok(Value::List(items.skip(count)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stdlib::int;
    use crate::stdlib::testing::{
        BY_LENGTH, DIGITS, DOUBLE, FAILS_ON_13, IS_EVEN, NOT_AN_ORDER, PRINT, TestContext, call,
        call_in, int, ints, list, native, string, strings,
    };

    #[test]
    fn join() {
        let joined = call(
            &MODULE,
            "join",
            vec![strings(&["a", "b", "c"]), string(", ")],
        );
        assert_eq!(joined, Ok(string("a, b, c")));
        let empty = call(&MODULE, "join", vec![strings(&[]), string(", ")]);
        assert_eq!(empty, Ok(string("")));
        let mixed = list(vec![string("a"), int(1)]);
        assert!(call(&MODULE, "join", vec![mixed, string(",")]).is_err());
    }

    fn int_compare() -> Value {
        native(int::MODULE.function("compare").expect("int::compare"))
    }

    #[test]
    fn length_is_empty_has() {
        assert_eq!(call(&MODULE, "length", vec![ints(&[1, 2, 3])]), Ok(int(3)));
        assert_eq!(
            call(&MODULE, "isEmpty", vec![ints(&[])]),
            Ok(Value::bool(true))
        );
        assert_eq!(
            call(&MODULE, "isEmpty", vec![ints(&[1])]),
            Ok(Value::bool(false))
        );
        assert_eq!(
            call(&MODULE, "has", vec![ints(&[1, 2]), int(2)]),
            Ok(Value::bool(true))
        );
        assert_eq!(
            call(&MODULE, "has", vec![ints(&[1, 2]), int(3)]),
            Ok(Value::bool(false))
        );
    }

    #[test]
    fn at_and_update_check_bounds() {
        let xs = ints(&[10, 20, 30]);
        let at = |index: i64| call(&MODULE, "at", vec![xs.clone(), int(index)]);
        assert_eq!(at(0), Ok(Value::some(int(10))));
        assert_eq!(at(2), Ok(Value::some(int(30))));
        assert_eq!(at(3), Ok(Value::none()));
        assert_eq!(at(-1), Ok(Value::none()));
        let update = |index: i64| call(&MODULE, "update", vec![xs.clone(), int(index), int(0)]);
        assert_eq!(update(1), Ok(Value::some(ints(&[10, 0, 30]))));
        assert_eq!(update(3), Ok(Value::none()));
        assert_eq!(update(-1), Ok(Value::none()));
    }

    #[test]
    fn slice_clamps() {
        let xs = ints(&[0, 1, 2, 3, 4]);
        let slice =
            |start: i64, end: i64| call(&MODULE, "slice", vec![xs.clone(), int(start), int(end)]);
        assert_eq!(slice(1, 3), Ok(ints(&[1, 2])));
        assert_eq!(slice(-2, 2), Ok(ints(&[0, 1])));
        assert_eq!(slice(3, 99), Ok(ints(&[3, 4])));
        assert_eq!(slice(3, 1), Ok(ints(&[])));
        assert_eq!(slice(2, 2), Ok(ints(&[])));
        assert_eq!(slice(9, 12), Ok(ints(&[])));
        assert_eq!(slice(-9, -1), Ok(ints(&[])));
        let huge = Value::int(BigInt::from(10).pow(30));
        assert_eq!(
            call(&MODULE, "slice", vec![xs.clone(), int(4), huge]),
            Ok(ints(&[4]))
        );
    }

    #[test]
    fn append_flatten_reverse() {
        assert_eq!(
            call(&MODULE, "append", vec![ints(&[1, 2]), ints(&[3])]),
            Ok(ints(&[1, 2, 3]))
        );
        let nested = list(vec![ints(&[1]), ints(&[]), ints(&[2, 3])]);
        assert_eq!(call(&MODULE, "flatten", vec![nested]), Ok(ints(&[1, 2, 3])));
        assert_eq!(
            call(&MODULE, "reverse", vec![ints(&[1, 2, 3])]),
            Ok(ints(&[3, 2, 1]))
        );
        let not_nested = ints(&[1]);
        assert!(call(&MODULE, "flatten", vec![not_nested]).is_err());
    }

    #[test]
    fn range_is_exclusive() {
        assert_eq!(
            call(&MODULE, "range", vec![int(2), int(5)]),
            Ok(ints(&[2, 3, 4]))
        );
        assert_eq!(
            call(&MODULE, "range", vec![int(-1), int(1)]),
            Ok(ints(&[-1, 0]))
        );
        assert_eq!(call(&MODULE, "range", vec![int(5), int(5)]), Ok(ints(&[])));
        assert_eq!(call(&MODULE, "range", vec![int(5), int(2)]), Ok(ints(&[])));
        let huge = Value::int(BigInt::from(10).pow(30));
        let error = call(&MODULE, "range", vec![int(0), huge]).expect_err("too large");
        assert_eq!(error.message, "out of memory");
        // Too long for the limit, yet short enough to fit in a `usize`: refused at once.
        let error = call(&MODULE, "range", vec![int(0), int(100_000_000_000_000)])
            .expect_err("over the limit");
        assert_eq!(error.message, "out of memory");
        let error = call(&MODULE, "range", vec![int(0), int(10_000_001)]).expect_err("one over");
        assert_eq!(error.message, "out of memory");
        let at_limit = call(&MODULE, "range", vec![int(5), int(10_000_005)]).expect("at the limit");
        assert_eq!(at_limit.as_list().expect("a list").len(), 10_000_000);
    }

    #[test]
    fn higher_order_functions() {
        let xs = ints(&[1, 2, 3, 4]);
        assert_eq!(
            call(&MODULE, "map", vec![xs.clone(), native(&DOUBLE)]),
            Ok(ints(&[2, 4, 6, 8]))
        );
        assert_eq!(
            call(&MODULE, "filter", vec![xs.clone(), native(&IS_EVEN)]),
            Ok(ints(&[2, 4]))
        );
        assert_eq!(
            call(&MODULE, "find", vec![xs.clone(), native(&IS_EVEN)]),
            Ok(Value::some(int(2)))
        );
        assert_eq!(
            call(&MODULE, "find", vec![ints(&[1, 3]), native(&IS_EVEN)]),
            Ok(Value::none())
        );
        assert_eq!(
            call(&MODULE, "fold", vec![xs.clone(), int(0), native(&DIGITS)]),
            Ok(int(1234))
        );
        // A predicate that does not return a Bool is a type error, not a crash.
        assert!(call(&MODULE, "filter", vec![xs, native(&DOUBLE)]).is_err());
    }

    #[test]
    fn each_calls_in_order_and_returns_unit() {
        let mut ctx = TestContext::default();
        let result = call_in(
            &mut ctx,
            &MODULE,
            "each",
            vec![strings(&["a", "b"]), native(&PRINT)],
        );
        assert_eq!(result, Ok(Value::unit()));
        assert_eq!(ctx.host.output, "a\nb\n");
        // Fatal errors in the callback propagate.
        let result = call_in(&mut ctx, &MODULE, "each", vec![ints(&[1]), native(&PRINT)]);
        assert!(result.is_err());
        ctx.host().print("done");
        assert_eq!(ctx.host.output, "a\nb\ndone\n");
    }

    #[test]
    fn sort_is_stable() {
        let words = strings(&["ccc", "a", "bb", "b", "aa", "c", "dddd", "e"]);
        assert_eq!(
            call(&MODULE, "sort", vec![words, native(&BY_LENGTH)]),
            Ok(strings(&["a", "b", "c", "e", "bb", "aa", "ccc", "dddd"]))
        );
        assert_eq!(
            call(
                &MODULE,
                "sort",
                vec![ints(&[5, -1, 3, 3, 0, 9, 2]), int_compare()]
            ),
            Ok(ints(&[-1, 0, 2, 3, 3, 5, 9]))
        );
        assert_eq!(
            call(&MODULE, "sort", vec![ints(&[]), int_compare()]),
            Ok(ints(&[]))
        );
    }

    #[test]
    fn sort_propagates_errors() {
        let error = call(
            &MODULE,
            "sort",
            vec![ints(&[5, 13, 1, 2]), native(&FAILS_ON_13)],
        )
        .expect_err("fatal error");
        assert_eq!(error.message, "unlucky");
        assert_eq!(
            call(
                &MODULE,
                "sort",
                vec![ints(&[5, 12, 1]), native(&FAILS_ON_13)]
            ),
            Ok(ints(&[1, 5, 12]))
        );
        let error = call(&MODULE, "sort", vec![ints(&[2, 1]), native(&NOT_AN_ORDER)])
            .expect_err("type error");
        assert!(error.internal);
        // A non-function comparator is a type error too.
        assert!(call(&MODULE, "sort", vec![ints(&[2, 1]), string("f")]).is_err());
    }

    fn pairs(items: Vec<(Value, Value)>) -> Value {
        list(
            items
                .into_iter()
                .map(|(first, second)| pair::make(first, second))
                .collect(),
        )
    }

    #[test]
    fn zip_stops_at_the_shorter_list() {
        let zip = |xs: Value, ys: Value| call(&MODULE, "zip", vec![xs, ys]);
        let expected = pairs(vec![(int(1), string("a")), (int(2), string("b"))]);
        assert_eq!(
            zip(ints(&[1, 2]), strings(&["a", "b"])),
            Ok(expected.clone())
        );
        assert_eq!(
            zip(ints(&[1, 2, 3]), strings(&["a", "b"])),
            Ok(expected.clone())
        );
        assert_eq!(zip(ints(&[1, 2]), strings(&["a", "b", "c"])), Ok(expected));
        assert_eq!(zip(ints(&[]), strings(&["a"])), Ok(list(vec![])));
        assert_eq!(zip(ints(&[1]), strings(&[])), Ok(list(vec![])));
        assert!(zip(ints(&[1]), int(1)).is_err());
    }

    #[test]
    fn indexed_counts_from_zero() {
        assert_eq!(
            call(&MODULE, "indexed", vec![strings(&["a", "b", "c"])]),
            Ok(pairs(vec![
                (int(0), string("a")),
                (int(1), string("b")),
                (int(2), string("c")),
            ]))
        );
        assert_eq!(call(&MODULE, "indexed", vec![ints(&[])]), Ok(list(vec![])));
    }

    #[test]
    fn take_while_and_drop_while_split_at_the_first_false() {
        let take = |xs: &[i64]| call(&MODULE, "takeWhile", vec![ints(xs), native(&IS_EVEN)]);
        let drop = |xs: &[i64]| call(&MODULE, "dropWhile", vec![ints(xs), native(&IS_EVEN)]);
        // Elements after the first odd one are not taken, even when they are even.
        assert_eq!(take(&[2, 4, 5, 6]), Ok(ints(&[2, 4])));
        assert_eq!(drop(&[2, 4, 5, 6]), Ok(ints(&[5, 6])));
        // Always true.
        assert_eq!(take(&[2, 4]), Ok(ints(&[2, 4])));
        assert_eq!(drop(&[2, 4]), Ok(ints(&[])));
        // Never true.
        assert_eq!(take(&[1, 2]), Ok(ints(&[])));
        assert_eq!(drop(&[1, 2]), Ok(ints(&[1, 2])));
        assert_eq!(take(&[]), Ok(ints(&[])));
        assert_eq!(drop(&[]), Ok(ints(&[])));
    }

    #[test]
    fn take_while_stops_calling_at_the_first_false() {
        // IS_EVEN fails on a string, which comes after the first False and is never tested.
        let xs = list(vec![int(2), int(1), string("x")]);
        assert_eq!(
            call(&MODULE, "takeWhile", vec![xs.clone(), native(&IS_EVEN)]),
            Ok(ints(&[2]))
        );
        assert_eq!(
            call(&MODULE, "dropWhile", vec![xs, native(&IS_EVEN)]),
            Ok(list(vec![int(1), string("x")]))
        );
        // A predicate that does not return a Bool is a type error.
        let error = call(&MODULE, "dropWhile", vec![ints(&[2, 1]), native(&DOUBLE)])
            .expect_err("type error");
        assert!(error.internal);
    }
}
