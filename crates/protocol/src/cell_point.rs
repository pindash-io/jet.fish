// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A cell's coordinates, in the cell space that selection and hit-testing share.

/// A cell coordinate, `(col, line)`, counted in cells rather than bytes.
///
/// A [`Span`](crate::Span) is measured in bytes.
///
/// `line` is absolute, indexing the scrollback, so it may exceed the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CellPoint {
    /// The 0-based cell column.
    pub col: u16,
    /// The 0-based absolute line.
    pub line: usize,
}

impl PartialOrd for CellPoint {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Orders cells by line, then column, row-major.
///
/// A cell is "before" another when it is on an earlier line, or the same
/// line at an earlier column.
impl Ord for CellPoint {
    #[inline]
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        (self.line, self.col).cmp(&(other.line, other.col))
    }
}

/// How a selection highlight is aligned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SelectionKind {
    /// Align the highlight to the cell grid.
    #[default]
    Row,
    /// Hug the glyph ink, proportional text.
    Text,
}
