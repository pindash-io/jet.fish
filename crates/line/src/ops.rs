// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-level helpers.
//!
//! Wide pairs, selectors, combining marks, and prefix fitting.

use compact_str::CompactString;

use super::Materialized;
use super::cell::Cell;

/// The base-resolution outcome for a mid-line mark candidate.
#[derive(Debug)]
pub(super) enum LeadResolve {
    /// Base cell index.
    Lead(usize),
    /// Skip to the next candidate.
    Skip,
    /// No base, drops the mark.
    Drop,
}

/// Returns the DFA cell width of `text`'s first char, in one lookup.
#[inline]
#[must_use]
pub fn first_cell_width(text: &str) -> Option<usize> {
    let mut chars = text.chars();
    let first = chars.next()?;
    let next = chars.next().map(|c| c as u32);
    vtty_width::width_and_standalone(first, next).0
}

/// Erases `[start, end)` of a grid row.
pub(crate) fn erase_cells(
    cells: &mut [Cell],
    start: usize,
    end: usize,
    selective: bool,
    blank: Cell,
) {
    // Only the two boundaries can leave a wide trailer dangling; interior
    // wide pairs are filled together.
    let no_wide = (start == 0 || cells[start - 1].width() <= 1)
        && (end <= start || cells[end - 1].width() <= 1);
    if !selective && no_wide {
        cells[start..end].fill(blank);
    } else {
        for i in start..end {
            if selective && cells[i].protected() {
                continue;
            }
            clear_wide_cells(cells, i, blank);
            cells[i] = blank;
        }
    }
}

/// Erases `[start, end)` over the full grid width: extend to
/// `end`, then `erase_cells`.
pub fn erase_full(
    cells: &mut Materialized,
    start: usize,
    end: usize,
    selective: bool,
    blank: Cell,
) {
    cells.extend_nulls(end);
    erase_cells(cells, start, end, selective, blank);
}

/// Returns `true` if the cell at `idx` is a wide glyph's lead, width 2.
#[must_use]
#[inline]
pub const fn is_wide_lead(cells: &[Cell], idx: usize) -> bool {
    idx < cells.len() && cells[idx].width() > 1
}

/// Returns `true` if `idx` holds a wide glyph's trailer: the cell before it is
/// a wide lead.
#[must_use]
#[inline]
pub const fn is_wide_trailer(cells: &[Cell], idx: usize) -> bool {
    idx > 0 && is_wide_lead(cells, idx - 1)
}

/// Returns the lead cell if `idx` is a wide trailer, else `idx`.
#[inline]
pub(super) fn cont_lead(cells: &[Cell], idx: usize) -> usize {
    if is_wide_trailer(cells, idx) && cells.get(idx).is_some_and(|c| c.ch() == ' ') {
        idx - 1
    } else {
        idx
    }
}

/// Returns `true` if the marks already carry a VS16/VS15.
#[inline]
pub(super) fn has_vs(cm: &str) -> bool {
    cm.contains('\u{FE0F}') || cm.contains('\u{FE0E}')
}

/// Returns `true` if `c` is a selector, VS16/VS15/ZWJ
/// rather than a plain mark.
#[must_use]
#[inline]
pub const fn is_selector(c: char) -> bool {
    !vtty_width::Selector::from_char(c).is_none()
}

/// Returns `true` if `c` is a VS16/VS15 selector, excludes ZWJ.
#[must_use]
#[inline]
pub const fn is_vs_selector(c: char) -> bool {
    vtty_width::Selector::from_char(c).is_vs()
}

/// Collects the following zero-width marks into `combining`, leaving the next
/// base char in place.
pub fn collect_combining<'a, I>(chars: &mut core::iter::Peekable<I>, combining: &mut CompactString)
where
    I: Iterator<Item = (char, &'a usize)>,
{
    // `next_if` consumes only the marks, not the next base.
    while let Some((next, _)) = chars.next_if(|&(_, &nw)| nw == 0) {
        combining.push(next);
    }
}

/// Clears the wide partner of the cell at `x`.
pub const fn clear_wide_cells(cells: &mut [Cell], x: usize, blank: Cell) {
    if is_wide_lead(cells, x) {
        if x + 1 < cells.len() {
            cells[x + 1] = blank;
        }
        return;
    }
    if is_wide_trailer(cells, x) {
        cells[x - 1] = blank;
    }
}

/// Returns the largest prefix fitting in `avail` cells, as
/// `(bytes, cells, chars)`.
#[must_use]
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

/// Returns `true` if `base` can take a mark.
///
/// A non-space cell qualifies, or a space for a plain mark.
#[inline]
pub(super) const fn is_mark_base(base: Cell, selector: vtty_width::Selector) -> bool {
    base.ch() != ' ' || selector.is_none()
}

/// Returns the base cell for a mark at candidate `idx` in the mid-line write.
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
    // A wide glyph's blank continuation resolves to the leading glyph.
    let lead = cont_lead(cells, idx);
    if lead != idx {
        return LeadResolve::Lead(lead);
    }
    // A blank gap: key off the candidate rank.
    match (i, prefer_before) {
        // A non-preferred first candidate falls back to the other cell.
        (0, false) => LeadResolve::Skip,
        (0, true) => match selector {
            // A VS16/VS15 whose preferred before-base is a blank is a stray.
            vtty_width::Selector::Vs16 | vtty_width::Selector::Vs15 => LeadResolve::Drop,
            // A ZWJ falls back to the char at the cursor.
            vtty_width::Selector::Zwj => LeadResolve::Skip,
            // A PAD is not a base; a real space is.
            vtty_width::Selector::None => {
                if cell.is_pad() && cells.get(x).is_some_and(|c| c.ch() != ' ') {
                    LeadResolve::Skip
                } else {
                    LeadResolve::Lead(idx)
                }
            }
        },
        // The fallback candidate hosts a plain mark only; a selector has no base.
        _ => {
            if selector.is_none() {
                LeadResolve::Lead(idx)
            } else {
                LeadResolve::Drop
            }
        }
    }
}
