//! Source positions.

use std::ops::Range;

/// A half-open byte range `start..end` into a source file.
///
/// Offsets are stored as `u32`: source files larger than 4 GiB are not supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    /// Creates a span from byte offsets.
    pub fn new(start: usize, end: usize) -> Self {
        debug_assert!(start <= end, "span start {start} is after end {end}");
        Self {
            start: start as u32,
            end: end as u32,
        }
    }

    /// An empty span at `offset`, used for synthetic tokens and end-of-file errors.
    pub fn empty(offset: usize) -> Self {
        Self::new(offset, offset)
    }

    /// The smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }

    /// The span as a `usize` range, for slicing the source text.
    pub fn range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_covers_both_spans() {
        assert_eq!(Span::new(4, 6).to(Span::new(1, 3)), Span::new(1, 6));
    }

    #[test]
    fn range_matches_offsets() {
        assert_eq!(Span::new(2, 5).range(), 2..5);
        assert_eq!(Span::empty(7).range(), 7..7);
    }
}
