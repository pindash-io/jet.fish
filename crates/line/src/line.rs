// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The terminal row, construction and re-clustering.

use super::*;

/// A terminal row, either clustered text or a materialized cell grid.
///
/// # Examples
///
/// ```
/// use jetfish_line::{Cell, Line};
///
/// let line = Line::cells(vec![Cell::space(0, false), Cell::space(0, false)]);
/// assert_eq!(line.len(), 2);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// Append-optimized contiguous text storage.
    Clustered(ClusteredLine),
    /// Random-access cell grid + its rare extras, combining marks/hyperlinks.
    Cells(Materialized),
}

impl Default for Line {
    /// Returns an empty line in the clustered shape, the same
    /// value as [`Line::new`].
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl Line {
    /// Returns an empty line in the clustered shape.
    #[must_use]
    pub const fn new() -> Self {
        Self::Clustered(ClusteredLine::new())
    }

    /// Returns a materialized line of already-written cells.
    #[must_use]
    pub const fn cells(cells: Vec<Cell>) -> Self {
        Self::Cells(Materialized::new(cells))
    }

    /// Returns a full-width blank line in the clustered shape.
    ///
    /// One gap run carrying the erase style.
    #[must_use]
    pub fn blank_with_style(style: u16, width: usize) -> Self {
        Self::Clustered(ClusteredLine::blank(style, width))
    }

    /// Returns `true` if this line is already the full-width blank for `style`.
    #[must_use]
    #[inline]
    pub fn is_blank(&self, style: u16, width: usize) -> bool {
        match self {
            Self::Clustered(line) => line.is_blank(style, width),
            Self::Cells(_) => false,
        }
    }

    /// Resets to a full-width blank in place.
    pub fn reset_to_blank(&mut self, style: u16, width: usize) {
        match self {
            Self::Clustered(line) => line.reset_to_blank(style, width),
            // Filling 80 cells in place costs more than the clustered blank's
            // fast exit on the next erase.
            Self::Cells(_) => *self = Self::blank_with_style(style, width),
        }
    }
}

impl Line {
    /// Rebuilds a cell-grid line from visible cells, re-adding the wide
    /// trailers and keeping the shared extras table.
    #[must_use]
    pub fn from_visible_cells(visible: Materialized) -> Self {
        Self::Cells(visible.with_wide_trailers())
    }

    /// Rebuilds a clustered line from visible cells, the reflow path.
    /// `DECSCA`-protected cells fall back to the grid; `extras` is the table
    /// the cells index into, shared across split rows.
    pub fn from_visible_cells_clustered(
        cells: &[Cell],
        extras: &[CellExtra],
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
    ) -> Self {
        if cells.iter().any(|c| c.protected()) {
            return Self::from_visible_cells(Materialized {
                cells: cells.to_vec(),
                extras: (!extras.is_empty()).then(|| extras.to_vec()),
                wrapped: false,
                dead_len: 0,
                blank: false,
            });
        }
        Self::cluster_visible(cells, extras, arena, offset, styles)
    }

    /// Clusters runs of equal attrs and hyperlink, dropping the
    /// per-cell `protected` bit.
    fn cluster_visible(
        cells: &[Cell],
        extras: &[CellExtra],
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
    ) -> Self {
        let mut line = Self::new();
        let mut start = 0;
        for (i, [a, b]) in cells.array_windows::<2>().enumerate() {
            if a.style_id() == b.style_id() && a.hyperlink_ref(extras) == b.hyperlink_ref(extras) {
                continue;
            }
            line.push_run(&cells[start..=i], extras, arena, offset, styles);
            start = i + 1;
        }
        line.push_run(&cells[start..], extras, arena, offset, styles);
        line
    }

    /// Appends one clustered run of equal-style cells.
    fn push_run(
        &mut self,
        run: &[Cell],
        extras: &[CellExtra],
        arena: &mut Vec<u8>,
        offset: usize,
        styles: &mut StyleSet,
    ) {
        let Some(first) = run.first() else { return };
        let mut text = String::new();
        let mut width = 0_u16;
        for c in run {
            text.push(c.ch());
            if let Some(cm) = c.combining(extras) {
                text.push_str(cm);
            }
            width += c.width() as u16;
        }
        self.append_run(
            arena,
            offset,
            styles,
            &text,
            width,
            styles.attrs(first.style_id()),
            first.hyperlink_ref(extras).cloned(),
            false,
            false,
            None,
            true,
        );
    }

    /// Compacts a materialized line into the clustered shape.
    pub fn recluster(&mut self, arena: &mut Vec<u8>, offset: usize, styles: &mut StyleSet) {
        if !matches!(self, Self::Cells(_)) {
            return;
        }
        let visible = self.visible_cells(arena, offset);
        let mut compact =
            Self::cluster_visible(&visible.cells, visible.extras_slice(), arena, offset, styles);
        compact.set_wrapped(self.wrapped());
        *self = compact;
    }

    /// Freezes the storage slack once the line leaves the cursor row.
    pub const fn freeze(&mut self) {
        if let Self::Clustered(line) = self {
            line.freeze();
        }
    }
}
