// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A row's cells, materialized.
//!
//! The 8-byte grid plus the rare extras, and the glyph a write puts in one.

use std::sync::Arc;

use compact_str::CompactString;

use jetfish_protocol::Hyperlink;
use jetfish_style::Attrs;

use crate::cell::{Cell, NO_EXTRA};
use crate::cell_extra::CellExtra;
use crate::style_set::StyleSet;

use super::ops::LeadResolve;
use super::ops::{cont_lead, has_vs, is_mark_base, resolve_mark_lead};

/// What a mark attachment did; the append and mid-line paths map it
/// differently.
#[derive(Debug)]
pub(super) enum MarkAttach {
    /// The mark appended to the base without adding a cell.
    Appended,
    /// The `space + mark + mark` promotion added a standalone cell.
    Promoted,
}

/// A materialized cell grid.
///
/// The 8-byte cells plus the rare per-cell extras.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Materialized {
    /// The materialized grid cells.
    pub cells: Vec<Cell>,
    /// Dead arena bytes left by the `Clustered → Cells` coercion.
    pub dead_len: u32,
    /// Shared extras table (marks and hyperlinks), indexed by each cell's
    /// `extra_idx`; `None` until a cell needs one.
    pub extras: Option<Vec<CellExtra>>,
    /// linewrapped: this row's content continues onto the next row.
    pub wrapped: bool,
    /// This row's leading gap is blank (a dropped mark materialized it), so a
    /// later lone mark drops (§4).
    pub blank: bool,
}

/// A glyph written into a cell.
///
/// SGR attrs, char, width, protection and the optional hyperlink and marks.
#[derive(Debug)]
pub struct GlyphSpec {
    pub(super) attrs: Attrs,
    pub(super) ch: char,
    pub(super) width: u8,
    pub(super) protected: bool,
    pub(super) hyperlink: Option<Arc<Hyperlink>>,
    pub(super) combining: Option<Arc<CompactString>>,
}

impl Materialized {
    /// A materialized line of the given cells, with no extras.
    pub const fn new(cells: Vec<Cell>) -> Self {
        Self {
            cells,
            extras: None,
            wrapped: false,
            dead_len: 0,
            blank: false,
        }
    }

    /// Re-insert the blank continuation after each wide glyph, which the cell
    /// walk elides.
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

    /// Intern `attrs` and build the glyph cell carrying `extra_idx`.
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

    /// Intern the extras and push a glyph cell.
    pub fn push_glyph(&mut self, styles: &mut StyleSet, g: GlyphSpec) {
        let GlyphSpec {
            attrs,
            ch,
            width,
            protected,
            hyperlink,
            combining,
        } = g;
        let extra_idx = self.alloc_extra(hyperlink, combining);
        let c = Self::make_glyph_cell(styles, attrs, ch, width, protected, extra_idx);
        self.cells.push(c);
    }

    /// Intern the extras and set a glyph cell at `idx`.
    pub fn set_glyph(&mut self, styles: &mut StyleSet, idx: usize, g: GlyphSpec) {
        let GlyphSpec {
            attrs,
            ch,
            width,
            protected,
            hyperlink,
            combining,
        } = g;
        let extra_idx = self.alloc_extra(hyperlink, combining);
        let c = Self::make_glyph_cell(styles, attrs, ch, width, protected, extra_idx);
        self.cells[idx] = c;
    }

    /// Grow to `end` null cells without truncating a longer grid.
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

    /// Allocate (or dedup) an extras slot and return its 0-based id
    /// (`NO_EXTRA` means the cell carries no extras).
    pub fn alloc_extra(
        &mut self,
        hyperlink: Option<Arc<Hyperlink>>,
        combining: Option<Arc<CompactString>>,
    ) -> u16 {
        if hyperlink.is_none() && combining.is_none() {
            return NO_EXTRA;
        }
        let extra = CellExtra {
            hyperlink,
            combining,
            mark_style: None,
        };
        // Check the existing extras first: the common dedup case (one hyperlink
        // spanning many cells) returns without the Box/Vec round-trip.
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

    /// [`Self::alloc_extra`] plus the slot write: point the cell at the interned
    /// hyperlink and marks.
    fn set_extra(
        &mut self,
        idx: usize,
        hyperlink: Option<Arc<Hyperlink>>,
        combining: Option<Arc<CompactString>>,
    ) {
        let id = self.alloc_extra(hyperlink, combining);
        let Some(cell) = self.cells.get_mut(idx) else {
            return;
        };
        cell.set_extra_idx(id);
    }

    /// The combining marks of the cell at `idx`, if any.
    pub fn combining(&self, idx: usize) -> Option<&str> {
        self.cells
            .get(idx)
            .and_then(|c| c.combining(self.extras_slice()))
    }

    /// The first combining mark's recorded style id, if any.
    pub fn mark_style(&self, idx: usize) -> Option<u16> {
        self.cells.get(idx).and_then(|c| {
            self.extras_slice()
                .get(c.extra_idx() as usize)
                .and_then(|e| e.mark_style)
        })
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

    /// Whether the cell's marks end in an open ZWJ.
    #[inline]
    pub fn combining_ends_zwj(&self, idx: usize) -> bool {
        self.combining(idx)
            .is_some_and(|cm| cm.ends_with('\u{200D}'))
    }

    /// The first candidate (a wide continuation resolving to its lead) whose marks
    /// end in a ZWJ: the base a following ZWJ target continues.
    pub fn open_zwj_lead(&self, candidates: &[usize]) -> Option<usize> {
        for &idx in candidates {
            let lead = cont_lead(&self.cells, idx);
            if self.combining_ends_zwj(lead) {
                return Some(lead);
            }
        }
        None
    }

    /// The hyperlink of the cell at `idx`, if any.
    #[must_use]
    pub fn hyperlink_arc(&self, idx: usize) -> Option<Arc<Hyperlink>> {
        self.cells
            .get(idx)
            .and_then(|c| c.hyperlink_arc(self.extras_slice()))
    }

    /// The hyperlink URI of the cell at `idx`, if any (borrowed).
    pub fn hyperlink(&self, idx: usize) -> Option<&str> {
        self.cells
            .get(idx)
            .and_then(|c| c.hyperlink(self.extras_slice()))
    }

    /// Append another materialization, remapping its extras ids past ours.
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

    /// Merge a ZWJ continuation char into the base at `lead`, then move the
    /// family tail onto it.
    pub fn merge_zwj_cont(&mut self, lead: usize, c: char, combining: &mut CompactString) {
        combining.insert(0, c);
        self.append_combining(lead, combining);
    }

    /// Append combining-mark text to the cell at `idx`.
    pub fn append_combining(&mut self, idx: usize, marks: &str) {
        let Some(cell) = self.cells.get(idx) else {
            return;
        };
        let existing = cell.combining(self.extras_slice()).unwrap_or("");
        let mut merged = String::with_capacity(existing.len() + marks.len());
        merged.push_str(existing);
        merged.push_str(marks);
        let hyperlink = cell.hyperlink_arc(self.extras_slice());
        self.set_extra(idx, hyperlink, Some(Arc::new(CompactString::from(merged))));
    }

    /// Promote the first mark on a space base to a 1-cell glyph when a second
    /// plain mark attaches. Returns whether it happened.
    pub fn promote_combining_after_space(&mut self, idx: usize, marks: &str) -> bool {
        let Some(cell) = self.cells.get(idx) else {
            return false;
        };
        if cell.ch() != ' ' {
            return false;
        }
        let Some(existing) = cell.combining(self.extras_slice()) else {
            return false;
        };
        let mut chars = existing.chars();
        let Some(first) = chars.next() else {
            return false;
        };
        let mut combined = String::from(chars.as_str());
        combined.push_str(marks);
        // Clear the space's combining, keeping its hyperlink. The promoted mark
        // carries the first mark's style, not the second mark's pen (seed-14).
        let hyperlink = cell.hyperlink_arc(self.extras_slice());
        let style_id = self.mark_style(idx).unwrap_or_else(|| cell.style_id());
        let protected = cell.protected();
        self.set_extra(idx, hyperlink, None);
        // Insert the standalone first mark after the space, with the remaining
        // marks plus the new one; `String → CompactString` reuses the buffer.
        let new_id = self.alloc_extra(None, Some(Arc::new(CompactString::from(combined))));
        let new_cell = Cell::glyph_with_extra(first, style_id, 1, protected, new_id);
        self.cells.insert(idx + 1, new_cell);
        true
    }

    /// Applies a VS16 (widen to 2, blank continuation) or VS15 (narrow to 1) change
    /// at `lead`. Returns whether the width changed.
    pub fn apply_vs_width(
        &mut self,
        lead: usize,
        selector: vtty_width::Selector,
        marks: &str,
        protected: bool,
    ) -> bool {
        let Some(target) = selector.target_width(self.cells[lead].ch()) else {
            return false;
        };
        let target = target as u8;
        if self.cells[lead].width() == target {
            return false;
        }
        self.cells[lead].set_width(target);
        self.append_combining(lead, marks);
        if target == 2 {
            let cont = Cell::pad(0, protected);
            // Reuse an adjacent blank cell as the continuation, so a VS16 widening
            // in a full line cannot `insert` and shift the tail off the edge (the
            // 126 B seed-3 DCH case). At the line end this equals `push`.
            if lead + 1 < self.cells.len()
                && self.cells[lead + 1].ch() == ' '
                && self.cells[lead + 1].width() == 1
            {
                self.cells[lead + 1] = cont;
            } else {
                self.cells.insert(lead + 1, cont);
            }
        } else if self.cells.get(lead + 1).is_some_and(|c| c.ch() == ' ') {
            self.cells.remove(lead + 1);
        }
        true
    }

    /// Attach a zero-width mark at `lead`.
    ///
    /// VS lock, VS16/VS15 width change, space-then-two-marks promotion, else
    /// plain append.
    pub(super) fn attach_mark(
        &mut self,
        lead: usize,
        selector: vtty_width::Selector,
        marks: &str,
        protected: bool,
        attrs: Attrs,
        styles: &mut StyleSet,
    ) -> MarkAttach {
        if !selector.is_none() && self.combining(lead).is_some_and(has_vs) {
            self.append_combining(lead, marks);
            return MarkAttach::Appended;
        }
        if self.apply_vs_width(lead, selector, marks, protected) {
            return MarkAttach::Appended;
        }
        if selector.is_none() && self.promote_combining_after_space(lead, marks) {
            return MarkAttach::Promoted;
        }
        // Record the first mark's style only when it differs from the base's, and
        // after the append: `append_combining` re-allocs the extra.
        let style_id = styles.intern(attrs);
        let was_empty = self.combining(lead).is_none();
        self.append_combining(lead, marks);
        if was_empty
            && self
                .cells
                .get(lead)
                .is_some_and(|c| c.style_id() != style_id)
        {
            self.set_mark_style(lead, style_id);
        }
        MarkAttach::Appended
    }

    /// Attach or drop a zero-width mark at the base under the cursor, else the one
    /// before it; a space is never a base. Returns `(written, mark_before)`.
    pub(super) fn set_mark_cell(
        &mut self,
        x: usize,
        ch: char,
        combining: &Option<Arc<CompactString>>,
        attrs: Attrs,
        hyperlink: &Option<Arc<Hyperlink>>,
        protected: bool,
        prefer_before: bool,
        styles: &mut StyleSet,
    ) -> (u8, bool) {
        // A mark is one char + an optional pre-existing combining
        // tail: inline (no heap) in the common single-char case.
        let mut marks = CompactString::default();
        marks.push(ch);
        if let Some(cm) = combining.as_deref() {
            marks.push_str(cm);
        }
        let selector = vtty_width::Selector::from_char(ch);
        // A mark after a REP'd wide base attaches at the kept glyph; a selector
        // has no fallback, so it must attach before (seed-22).
        let at_is_wide = x < self.len() && self[x].width() > 1;
        let before_is_wide = {
            let p = cont_lead(self, x.wrapping_sub(1));
            p < self.len() && self[p].width() > 1
        };
        let candidates = if prefer_before && !(selector.is_none() && at_is_wide && before_is_wide) {
            [x.wrapping_sub(1), x]
        } else {
            [x, x.wrapping_sub(1)]
        };
        for (i, &idx) in candidates.iter().enumerate() {
            let lead = match resolve_mark_lead(self, idx, i, x, selector, prefer_before) {
                LeadResolve::Lead(l) => l,
                LeadResolve::Skip => continue,
                LeadResolve::Drop => return (0, false),
            };
            // A promoted standalone mark is a base for a later mark; a lone
            // standalone mark is not.
            let promoted_base = lead > 0 && self[lead - 1].ch() == ' ';
            let base_ok = self
                .get(lead)
                .is_some_and(|b| vtty_width::cell_width(b.ch()) != Some(0) || promoted_base);
            if base_ok
                && let Some(base) = self.get_mut(lead)
                && is_mark_base(base, selector)
            {
                // A ZWJ/VS after a non-emoji base is a stray (the DFA rejects it);
                // marks pass, and a stray selector may still attach at the next
                // candidate (a VS16 after a bulk run widens a later emoji).
                if vtty_width::mark_is_stray(ch, base.ch()) {
                    // A ZWJ at a non-target at the cursor still attaches to the
                    // target before it (the line screen's `zwj_base_at`
                    // fallback). A VS16/VS15 whose predecessor is a non-emoji
                    // stays a stray.
                    if selector == vtty_width::Selector::Zwj && !prefer_before {
                        continue;
                    }
                    return (0, false);
                }
                // The first selector locks the width, VS16/VS15 widen or narrow,
                // a second plain mark promotes, and a plain mark appends.
                self.attach_mark(lead, selector, &marks, protected, attrs, styles);
                return (1, lead < x);
            }
        }
        // No base cell: a lone plain mark at the row start of an empty line is a
        // standalone 1-cell glyph. A mark past content attaches to the blank
        // above.
        if selector.is_none() {
            let at_mark = self
                .get(x)
                .is_some_and(|c| vtty_width::cell_width(c.ch()) == Some(0));
            if (self.is_empty() && x == 0) || at_mark {
                if at_mark {
                    self.set_glyph(
                        styles,
                        x,
                        GlyphSpec {
                            attrs,
                            ch,
                            width: 1,
                            protected,
                            hyperlink: hyperlink.clone(),
                            combining: combining.clone(),
                        },
                    );
                } else {
                    self.push_glyph(
                        styles,
                        GlyphSpec {
                            attrs,
                            ch,
                            width: 1,
                            protected,
                            hyperlink: hyperlink.clone(),
                            combining: combining.clone(),
                        },
                    );
                }
                return (2, false);
            }
        }
        (0, false)
    }
}

impl core::ops::Deref for Materialized {
    type Target = Vec<Cell>;
    fn deref(&self) -> &Vec<Cell> {
        &self.cells
    }
}

impl core::ops::DerefMut for Materialized {
    fn deref_mut(&mut self) -> &mut Vec<Cell> {
        &mut self.cells
    }
}

impl IntoIterator for Materialized {
    type Item = Cell;
    type IntoIter = std::vec::IntoIter<Cell>;
    fn into_iter(self) -> Self::IntoIter {
        self.cells.into_iter()
    }
}

impl<'a> IntoIterator for &'a Materialized {
    type Item = &'a Cell;
    type IntoIter = std::slice::Iter<'a, Cell>;
    fn into_iter(self) -> Self::IntoIter {
        self.cells.iter()
    }
}
