// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Mark, ZWJ and VS attachment on a materialized row.

use alloc::string::String;
use alloc::sync::Arc;

use compact_str::CompactString;
use jetfish_protocol::Hyperlink;
use jetfish_style::Attrs;

use super::super::ops::{LeadResolve, cont_lead, has_vs, is_mark_base, resolve_mark_lead};
use super::{GlyphSpec, Materialized};
use crate::cell::Cell;
use crate::style_set::StyleSet;

/// The effect of a mark attachment. The append and mid-line
/// paths map it differently.
#[derive(Debug)]
pub(crate) enum MarkAttach {
    /// Mark appended to the base without adding a cell.
    Appended,
    /// `space + mark + mark` promotion added a standalone cell.
    Promoted,
}

impl Materialized {
    /// Runs [`Self::alloc_extra`] plus the slot write: points the cell at
    /// the interned hyperlink and marks.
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

    /// Returns `true` if the cell's marks end in an open ZWJ.
    #[must_use]
    #[inline]
    pub fn combining_ends_zwj(&self, idx: usize) -> bool {
        self.combining(idx).is_some_and(|cm| cm.ends_with('\u{200D}'))
    }

    /// Returns the first candidate whose resolved wide lead ends its marks in
    /// an open ZWJ.
    #[must_use]
    pub fn open_zwj_lead(&self, candidates: &[usize]) -> Option<usize> {
        for &idx in candidates {
            let lead = cont_lead(&self.cells, idx);
            if self.combining_ends_zwj(lead) {
                return Some(lead);
            }
        }
        None
    }

    /// Merges a ZWJ continuation char into the base at `lead`, then moves
    /// the family tail onto it.
    pub fn merge_zwj_cont(&mut self, lead: usize, c: char, combining: &mut CompactString) {
        combining.insert(0, c);
        self.append_combining(lead, combining);
    }

    /// Appends combining-mark text to the cell at `idx`.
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

    /// Promotes the first mark on a space base to a 1-cell glyph when a second
    /// plain mark attaches. Returns `true` if it happened.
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
        // carries the first mark's style, not the second mark's pen, seed-14.
        let hyperlink = cell.hyperlink_arc(self.extras_slice());
        let style_id = match self.mark_style(idx) {
            Some(id) => id,
            None => cell.style_id(),
        };
        let protected = cell.protected();
        self.set_extra(idx, hyperlink, None);
        // Insert the standalone first mark after the space, with the remaining
        // marks plus the new one; `CompactString::from(String)` reuses the buffer.
        let new_id = self.alloc_extra(None, Some(Arc::new(CompactString::from(combined))));
        let new_cell = Cell::glyph_with_extra(first, style_id, 1, protected, new_id);
        self.cells.insert(idx + 1, new_cell);
        true
    }

    /// Applies a VS16 (widen to 2 with a blank continuation) or VS15 (narrow to
    /// 1) change at `lead`. Returns `true` if the width changed.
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
            // Reuse an adjacent blank cell as the continuation, so a VS16 widening in a
            // full line cannot `insert` and shift the tail off the edge, the 126 B seed-3
            // `DCH` case. At the line end this equals `push`.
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

    /// Attaches a zero-width mark at `lead`.
    ///
    /// Applies a VS lock, a VS16/VS15 width change, a space-then-two-marks
    /// promotion, or a plain append.
    pub(crate) fn attach_mark(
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
        if was_empty && self.cells.get(lead).is_some_and(|c| c.style_id() != style_id) {
            self.set_mark_style(lead, style_id);
        }
        MarkAttach::Appended
    }

    /// Attaches or drops a zero-width mark at the base under the cursor, else the
    /// one before it. A space is never a base. Returns `(written, mark_before)`.
    pub(crate) fn set_mark_cell(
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
        // tail: inline, no heap in the common single-char case.
        let mut marks = CompactString::default();
        marks.push(ch);
        if let Some(cm) = combining.as_deref() {
            marks.push_str(cm);
        }
        let selector = vtty_width::Selector::from_char(ch);
        // A mark after a `REP`'d wide base attaches at the kept glyph; a selector
        // has no fallback, so it must attach before, seed-22.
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
                && is_mark_base(*base, selector)
            {
                // A ZWJ/VS after a non-emoji base is a stray, the DFA rejects it;
                // marks pass, and a stray selector may still attach at the next
                // candidate, a VS16 after a bulk run widens a later emoji.
                if !vtty_width::Selector::from_char(ch).is_attachable_to(base.ch()) {
                    // A ZWJ at a non-target at the cursor still attaches to the target before it,
                    // the line screen's `zwj_base_at` fallback. A VS16/VS15 whose predecessor is a
                    // non-emoji stays a stray.
                    if selector == vtty_width::Selector::Zwj && !prefer_before {
                        continue;
                    }
                    return (0, false);
                }
                // The first selector locks the width; VS16/VS15 widen or narrow,
                // a second plain mark promotes, and a plain mark appends.
                self.attach_mark(lead, selector, &marks, protected, attrs, styles);
                return (1, lead < x);
            }
        }
        // No base cell: a lone plain mark at the row start of an empty line is a
        // standalone 1-cell glyph. A mark past content attaches to the blank
        // above.
        if selector.is_none() {
            let at_mark = self.get(x).is_some_and(|c| vtty_width::cell_width(c.ch()) == Some(0));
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
