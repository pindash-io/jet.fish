// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Row's cells, materialized.
//!
//! 8-byte grid plus the rare extras, and the glyph a write puts in one.
//! Mark, ZWJ and VS attachment lives in [`mark`].

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;

use compact_str::CompactString;
use jetfish_protocol::Hyperlink;
use jetfish_style::Attrs;

use crate::cell::{Cell, NO_EXTRA};
use crate::cell_extra::CellExtra;
use crate::style_set::StyleSet;

mod mark;

pub(crate) use mark::MarkAttach;

/// A glyph written into a cell.
#[derive(Debug)]
pub struct GlyphSpec {
    pub(super) attrs: Attrs,
    pub(super) ch: char,
    pub(super) width: u8,
    pub(super) protected: bool,
    pub(super) hyperlink: Option<Arc<Hyperlink>>,
    pub(super) combining: Option<Arc<CompactString>>,
}

/// The materialized cell grid.
///
/// 8-byte cells plus the rare per-cell extras.
#[derive(Clone, PartialEq, Default)]
pub struct Materialized {
    /// The materialized grid cells.
    pub cells: Vec<Cell>,
    /// The dead arena bytes left by the `Clustered`-to-`Cells` coercion.
    pub dead_len: u32,
    /// The shared extras table, indexed by each cell's `extra_idx`.
    pub extras: Option<Vec<CellExtra>>,
    /// Whether the row is linewrapped.
    pub wrapped: bool,
    /// This row's leading gap is blank, a dropped mark materialized it.
    pub blank: bool,
}

impl fmt::Debug for Materialized {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            f.debug_struct("Materialized")
                .field("cells", &self.cells)
                .field("dead_len", &self.dead_len)
                .field("extras", &self.extras)
                .field("wrapped", &self.wrapped)
                .field("blank", &self.blank)
                .finish()
        } else {
            f.debug_struct("Materialized")
                .field("cells", &self.cells.len())
                .field("extras", &self.extras.as_ref().map_or(0, Vec::len))
                .field("dead_len", &self.dead_len)
                .field("wrapped", &self.wrapped)
                .field("blank", &self.blank)
                .finish_non_exhaustive()
        }
    }
}

impl Materialized {
    /// Returns a materialized line of the given cells, with no extras.
    #[must_use]
    pub const fn new(cells: Vec<Cell>) -> Self {
        Self { cells, extras: None, wrapped: false, dead_len: 0, blank: false }
    }

    /// Returns a materialized line of the visible cells in `text`, combining
    /// marks folded into the base char.
    #[must_use]
    pub fn from_text(text: &str) -> Self {
        let mut m = Self::new(Vec::with_capacity(text.len()));
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            let w = vtty_width::cell_width(c).unwrap_or(0).max(1) as u8;
            let mut combining = CompactString::default();
            // `next_if` consumes only the marks, not the next base.
            while let Some(next) = chars.next_if(|&c| vtty_width::cell_width(c) == Some(0)) {
                combining.push(next);
            }
            let combining = if combining.is_empty() { None } else { Some(Arc::new(combining)) };
            let extra_idx = m.alloc_extra(None, combining);
            m.cells.push(Cell::glyph_with_extra(c, 0, w, false, extra_idx));
        }
        m
    }

    /// Re-inserts the blank continuation after each wide glyph.
    #[must_use]
    pub fn with_wide_trailers(mut self) -> Self {
        let mut cells = Vec::with_capacity(self.cells.len());
        for cell in self.cells {
            let width = cell.width();
            let protected = cell.protected();
            cells.push(cell);
            if width > 1 {
                cells.push(Cell::pad(0, protected));
            }
        }
        self.cells = cells;
        self
    }

    /// Interns `attrs` and builds the glyph cell carrying `extra_idx`.
    #[inline]
    fn make_glyph_cell(
        styles: &mut StyleSet,
        attrs: Attrs,
        ch: char,
        width: u8,
        protected: bool,
        extra_idx: u16,
    ) -> Cell {
        let sid = styles.intern(attrs);
        Cell::glyph_with_extra(ch, sid, width, protected, extra_idx)
    }

    /// Interns the extras and pushes a glyph cell.
    pub fn push_glyph(&mut self, styles: &mut StyleSet, g: GlyphSpec) {
        let GlyphSpec { attrs, ch, width, protected, hyperlink, combining } = g;
        let extra_idx = self.alloc_extra(hyperlink, combining);
        let c = Self::make_glyph_cell(styles, attrs, ch, width, protected, extra_idx);
        self.cells.push(c);
    }

    /// Interns the extras and sets a glyph cell at `idx`.
    pub fn set_glyph(&mut self, styles: &mut StyleSet, idx: usize, g: GlyphSpec) {
        let GlyphSpec { attrs, ch, width, protected, hyperlink, combining } = g;
        let extra_idx = self.alloc_extra(hyperlink, combining);
        let c = Self::make_glyph_cell(styles, attrs, ch, width, protected, extra_idx);
        self.cells[idx] = c;
    }

    /// Grows to `end` null cells without truncating a longer grid.
    #[inline]
    pub fn extend_nulls(&mut self, end: usize) {
        if self.cells.len() >= end {
            return;
        }
        self.cells.resize(end, Cell::null());
    }

    #[inline]
    pub(super) fn extras_slice(&self) -> &[CellExtra] {
        self.extras.as_deref().unwrap_or(&[])
    }

    /// Allocates, or dedups, an extras slot and returns its 0-based id.
    /// `NO_EXTRA` means the cell carries no extras.
    pub fn alloc_extra(
        &mut self,
        hyperlink: Option<Arc<Hyperlink>>,
        combining: Option<Arc<CompactString>>,
    ) -> u16 {
        if hyperlink.is_none() && combining.is_none() {
            return NO_EXTRA;
        }
        let extra = CellExtra { hyperlink, combining, mark_style: None };
        // Check the existing extras first: the common dedup case, one hyperlink
        // spanning many cells, returns without the Box/Vec round-trip.
        if let Some((i, _)) = self
            .extras
            .as_ref()
            .and_then(|extras| extras.iter().enumerate().find(|(_, e)| **e == extra))
        {
            return i as u16;
        }
        let extras = self.extras.get_or_insert_with(Vec::new);
        extras.push(extra);
        (extras.len() - 1) as u16
    }

    /// Returns the combining marks of the cell at `idx`, if any.
    #[must_use]
    pub fn combining(&self, idx: usize) -> Option<&str> {
        self.cells.get(idx).and_then(|c| c.combining(self.extras_slice()))
    }

    /// Appends the text of the cell range `c0..c1` to `out`.
    pub fn push_range(&self, c0: usize, c1: usize, out: &mut String) {
        for (col, i, cell) in self.columns() {
            let end = col + cell.width() as usize;
            if col < c1 && end > c0 {
                out.push(cell.ch());
                if let Some(cm) = self.combining(i) {
                    out.push_str(cm);
                }
            }
            if col >= c1 {
                break;
            }
        }
    }

    /// Returns the total display width, the sum of each cell's columns.
    #[must_use]
    pub fn width(&self) -> usize {
        self.cells.iter().map(|c| c.width() as usize).sum()
    }

    /// Iterates the cells with their start column and index, in display order.
    pub fn columns(&self) -> impl Iterator<Item = (usize, usize, &Cell)> + '_ {
        self.cells.iter().enumerate().scan(0, |col, (i, cell)| {
            let start = *col;
            *col += cell.width() as usize;
            Some((start, i, cell))
        })
    }

    /// Returns the first combining mark's recorded style id, if any.
    #[must_use]
    pub fn mark_style(&self, idx: usize) -> Option<u16> {
        let extras = self.extras_slice();
        self.cells.get(idx).and_then(|c| c.extra_ref(extras)).and_then(|e| e.mark_style)
    }

    /// Records the first combining mark's style at `idx`.
    pub fn set_mark_style(&mut self, idx: usize, style: u16) {
        let Some(cell) = self.cells.get(idx) else {
            return;
        };
        let eid = cell.extra_idx() as usize;
        let Some(e) = self.extras.as_mut().and_then(|v| v.get_mut(eid)) else {
            return;
        };
        e.mark_style = Some(style);
    }

    /// Returns the hyperlink of the cell at `idx`, if any.
    #[must_use]
    pub fn hyperlink_arc(&self, idx: usize) -> Option<Arc<Hyperlink>> {
        self.cells.get(idx).and_then(|c| c.hyperlink_arc(self.extras_slice()))
    }

    /// Returns the hyperlink URI of the cell at `idx`, if any, borrowed.
    #[must_use]
    pub fn hyperlink(&self, idx: usize) -> Option<&str> {
        self.cells.get(idx).and_then(|c| c.hyperlink(self.extras_slice()))
    }

    /// Appends another materialization, remapping its extras ids.
    pub fn merge(&mut self, other: Self) {
        let offset = self.extras_slice().len() as u16;
        if let Some(b) = other.extras {
            self.extras.get_or_insert_with(Vec::new).extend(b);
        }
        for mut cell in other.cells {
            if cell.extra_idx() != NO_EXTRA {
                cell.set_extra_idx(cell.extra_idx() + offset);
            }
            self.cells.push(cell);
        }
    }
}

impl core::ops::Deref for Materialized {
    type Target = Vec<Cell>;
    #[inline]
    fn deref(&self) -> &Vec<Cell> {
        &self.cells
    }
}

impl core::ops::DerefMut for Materialized {
    #[inline]
    fn deref_mut(&mut self) -> &mut Vec<Cell> {
        &mut self.cells
    }
}

impl IntoIterator for Materialized {
    type Item = Cell;
    type IntoIter = alloc::vec::IntoIter<Cell>;
    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.cells.into_iter()
    }
}

impl<'a> IntoIterator for &'a Materialized {
    type Item = &'a Cell;
    type IntoIter = core::slice::Iter<'a, Cell>;
    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.cells.iter()
    }
}
