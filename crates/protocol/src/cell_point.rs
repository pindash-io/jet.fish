// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A cell's coordinates, in the cell space that selection and hit-testing share.

/// A cell coordinate, `(col, line)`, counted in cells rather than bytes,
/// which is what a [`Span`](crate::Span) is measured in.
///
/// `line` is absolute, indexing the scrollback, so it may exceed the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CellPoint {
    /// The 0-based cell column.
    pub col: u16,
    /// The 0-based absolute line.
    pub line: usize,
}

/// How a highlight is aligned: to the cell grid or to the glyph ink.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SelectionKind {
    /// Align the highlight to the cell grid.
    #[default]
    Row,
    /// Hug the glyph ink (proportional text).
    Text,
}
