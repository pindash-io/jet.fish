// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Line state queries.

use super::*;

impl Line {
    /// Returns `true` if the run vec spilled to the heap.
    #[must_use]
    #[inline]
    pub const fn runs_spilled(&self) -> bool {
        match self {
            Self::Clustered(line) => line.runs_spilled(),
            Self::Cells(_) => false,
        }
    }

    /// Returns `true` if this row's content continues onto the next row.
    #[must_use]
    pub const fn wrapped(&self) -> bool {
        match self {
            Self::Clustered(cl) => cl.wrapped,
            Self::Cells(cells) => cells.wrapped,
        }
    }

    /// Sets the wrapped, soft-wrap flag.
    pub const fn set_wrapped(&mut self, wrapped: bool) {
        match self {
            Self::Clustered(cl) => cl.wrapped = wrapped,
            Self::Cells(cells) => cells.wrapped = wrapped,
        }
    }

    /// Returns the length in cells.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Clustered(cl) => cl.len as usize,
            Self::Cells(cells) => cells.len(),
        }
    }

    /// Drops trailing gap runs so `len()` is the content end.
    pub fn truncate_trailing_blanks(&mut self) {
        if let Self::Clustered(cl) = self {
            cl.truncate_trailing_blanks();
        }
    }

    /// Returns `true` if an ASCII append can skip the trailing-blank and ZWJ prep;
    /// the grid shape always says no.
    #[must_use]
    #[inline]
    pub fn tail_clean_for_ascii(&self) -> bool {
        match self {
            Self::Clustered(cl) => cl.tail_clean_for_ascii(),
            Self::Cells(_) => false,
        }
    }

    /// Returns `true` if the line is the materialized grid.
    #[must_use]
    #[inline]
    pub const fn is_cells(&self) -> bool {
        matches!(self, Self::Cells(_))
    }

    /// Returns `true` if the line has zero cells.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns `true` if the last non-blank run ends in an open ZWJ.
    #[must_use]
    pub fn ends_with_zwj(&self, arena: &[u8], offset: usize) -> bool {
        match self {
            Self::Clustered(cl) => cl.trailing_zwj(arena, offset),
            // The last non-blank cell: blanks (pads and wide continuations)
            // carry no combining, so walk back to the glyph.
            Self::Cells(cells) => cells
                .iter()
                .rposition(|c| c.ch() != ' ')
                .is_some_and(|idx| cells.combining_ends_zwj(idx)),
        }
    }

    /// Returns `true` if the glyph before `x` ends in an open ZWJ.
    #[must_use]
    pub fn ends_with_zwj_at(&self, arena: &[u8], offset: usize, x: usize) -> bool {
        match self {
            Self::Clustered(cl) => {
                // Clustered lines only grow by append, so the cursor is at
                // the line end: same as trailing_zwj().
                cl.trailing_zwj(arena, offset)
            }
            Self::Cells(cells) => {
                let idx = x.saturating_sub(1).min(cells.len().saturating_sub(1));
                // Walk back over a wide glyph's blank continuation cell.
                let idx = cont_lead(cells, idx);
                cells.combining_ends_zwj(idx)
            }
        }
    }
}
