// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-level helpers.
//!
//! Wide pairs, selectors, combining marks, and prefix fitting.

use std::sync::Arc;

use compact_str::CompactString;

use jetfish_style::Attrs;

use super::Materialized;
use super::cell::Cell;

/// How a mid-line mark candidate resolved its base.
#[derive(Debug)]
pub(super) enum LeadResolve {
    /// The base cell index.
    Lead(usize),
    /// Skip to the next candidate.
    Skip,
    /// No base: drop the mark.
    Drop,
}
use super::style_set::StyleSet;

/// A materialized line of the visible cells in `text` (combining marks
/// folded into the base char).
pub fn visible_cells_from_text(text: &str) -> Materialized {
    let mut m = Materialized::new(Vec::with_capacity(text.len()));
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let w = vtty_width::cell_width(c).unwrap_or(0).max(1) as u8;
        let mut combining = CompactString::default();
        while let Some(&next) = chars.peek() {
            if vtty_width::cell_width(next) == Some(0) {
                combining.push(next);
                chars.next();
            } else {
                break;
            }
        }
        let combining = if combining.is_empty() {
            None
        } else {
            Some(Arc::new(combining))
        };
        let extra_idx = m.alloc_extra(None, combining);
        m.cells
            .push(Cell::glyph_with_extra(c, 0, w, false, extra_idx));
    }
    m
}

/// Erase `[start, end)` of a grid row; a wide glyph in range goes through the
/// per-cell walk.
pub(crate) fn erase_cells(
    cells: &mut [Cell],
    start: usize,
    end: usize,
    selective: bool,
    blank: &Cell,
) {
    let no_wide = (start == 0 || cells[start - 1].width() <= 1)
        && cells[start..end].iter().all(|c| c.width() <= 1);
    if !selective && no_wide {
        cells[start..end].fill(*blank);
    } else {
        for i in start..end {
            if selective && cells[i].protected() {
                continue;
            }
            clear_wide_cells(cells, i, blank);
            cells[i] = *blank;
        }
    }
}

/// Erase `[start, end)` over the full grid width: extend to `end`, then
/// `erase_cells`.
pub fn erase_full(
    cells: &mut Materialized,
    start: usize,
    end: usize,
    selective: bool,
    blank: &Cell,
) {
    cells.extend_nulls(end);
    erase_cells(cells, start, end, selective, blank);
}

/// Intern `attrs` and build a blank cell.
///
/// A pad when `pad`, else a printed space.
#[inline]
pub fn blank_cell(styles: &mut StyleSet, attrs: Attrs, pad: bool) -> Cell {
    let sid = styles.intern(attrs);
    if pad {
        Cell::pad(sid, false)
    } else {
        Cell::space(sid, false)
    }
}

/// Whether the cell at `idx` is a wide glyph's lead (width 2).
#[inline]
pub const fn is_wide_lead(cells: &[Cell], idx: usize) -> bool {
    idx < cells.len() && cells[idx].width() > 1
}

/// Whether `idx` holds a wide glyph's trailer (the cell before it is a wide
/// lead).
#[inline]
pub const fn is_wide_trailer(cells: &[Cell], idx: usize) -> bool {
    idx > 0 && is_wide_lead(cells, idx - 1)
}

/// The lead cell if `idx` is a wide trailer, else `idx`.
#[inline]
pub(super) fn cont_lead(cells: &[Cell], idx: usize) -> usize {
    if is_wide_trailer(cells, idx) && cells.get(idx).is_some_and(|c| c.ch() == ' ') {
        idx - 1
    } else {
        idx
    }
}

/// Whether the marks already carry a VS16/VS15.
///
/// The first selector locks the width.
#[inline]
pub(super) fn has_vs(cm: &str) -> bool {
    cm.contains('\u{FE0F}') || cm.contains('\u{FE0E}')
}

/// Whether `c` is a selector (VS16/VS15/ZWJ) rather than a plain mark.
#[inline]
pub const fn is_selector(c: char) -> bool {
    !vtty_width::Selector::from_char(c).is_none()
}

/// Whether `c` is a VS16/VS15 selector (excludes ZWJ).
#[inline]
pub const fn is_vs_selector(c: char) -> bool {
    vtty_width::Selector::from_char(c).is_vs()
}

/// Collect the following zero-width marks into `combining`.
pub fn collect_combining<'a, I>(chars: &mut std::iter::Peekable<I>, combining: &mut CompactString)
where
    I: Iterator<Item = (char, &'a usize)>,
{
    while let Some(&(next, &nw)) = chars.peek() {
        if nw == 0 {
            combining.push(next);
            chars.next();
        } else {
            break;
        }
    }
}

/// Clear the wide partner of the cell at `x`.
pub const fn clear_wide_cells(cells: &mut [Cell], x: usize, blank: &Cell) {
    if is_wide_lead(cells, x) {
        if x + 1 < cells.len() {
            cells[x + 1] = *blank;
        }
        return;
    }
    if is_wide_trailer(cells, x) {
        cells[x - 1] = *blank;
    }
}

/// Largest prefix of `text` fitting in `avail` cells, as (bytes, cells).
pub fn prefix_fitting(text: &str, avail: usize) -> (usize, usize) {
    let widths = vtty_width::cell_widths(text);
    let mut cells = 0;
    let mut bytes = 0;
    for ((i, c), &w) in text.char_indices().zip(widths.iter()) {
        if cells + w > avail {
            break;
        }
        cells += w;
        bytes = i + c.len_utf8();
    }
    (bytes, cells)
}

/// [`prefix_fitting`] from per-char widths; returns `(bytes, cells, chars)` so
/// the caller can advance its widths slice.
pub fn prefix_fitting_from_widths(
    text: &str,
    widths: &[u8],
    avail: usize,
) -> (usize, usize, usize) {
    let mut cells = 0;
    let mut bytes = 0;
    let mut n = 0;
    for (c, &w) in text.chars().zip(widths.iter()) {
        let w = w as usize;
        if cells + w > avail {
            break;
        }
        cells += w;
        bytes += c.len_utf8();
        n += 1;
    }
    (bytes, cells, n)
}

/// Whether `base` can take a mark.
///
/// A non-space cell, or a space for a plain mark.
#[inline]
pub(super) const fn is_mark_base(base: &Cell, selector: vtty_width::Selector) -> bool {
    base.ch() != ' ' || selector.is_none()
}

/// The base cell for a mark at candidate `idx` in the mid-line write.
pub(super) fn resolve_mark_lead(
    cells: &Materialized,
    idx: usize,
    i: usize,
    x: usize,
    selector: vtty_width::Selector,
    prefer_before: bool,
) -> LeadResolve {
    let Some(cell) = cells.get(idx) else {
        return LeadResolve::Skip;
    };
    if cell.ch() != ' ' {
        return LeadResolve::Lead(idx);
    }
    // A wide glyph's continuation resolves to the leading glyph.
    if cont_lead(cells, idx) != idx {
        return LeadResolve::Lead(idx - 1);
    }
    // A VS16/VS15 whose preferred before-base is a real blank is a stray.
    if i == 0 && prefer_before && selector.is_vs() {
        return LeadResolve::Drop;
    }
    // The first candidate is a blank gap: fall back to the other cell.
    if i == 0 && (!prefer_before || !selector.is_none()) {
        return LeadResolve::Skip;
    }
    // The fallback cell is a blank gap: no base for a selector.
    if !selector.is_none() {
        return LeadResolve::Drop;
    }
    // The preferred before-base is a space: a PAD is not a base (fall back
    // to the char at the cursor), a real space is.
    if i == 0
        && prefer_before
        && cells.get(idx).is_some_and(|c| c.is_pad())
        && cells.get(x).is_some_and(|c| c.ch() != ' ')
    {
        return LeadResolve::Skip;
    }
    LeadResolve::Lead(idx)
}
