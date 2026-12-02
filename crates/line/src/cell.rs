// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The terminal cell atom.
//!
//! The 8-byte packed `u64` glyph cell.

use std::sync::Arc;

use jetfish_protocol::Hyperlink;
use jetfish_style::Attrs;

use super::CellExtra;

const CP_MASK: u64 = (1 << 21) - 1;
/// Extras-table sentinel: the cell carries no hyperlink or combining marks.
pub(super) const NO_EXTRA: u16 = u16::MAX;
const WIDE_BIT: u64 = 1 << 21;
const PROTECTED_BIT: u64 = 1 << 22;
const PAD_BIT: u64 = 1 << 23;
const STYLE_SHIFT: u64 = 32;
const STYLE_MASK: u64 = 0xFFFF << STYLE_SHIFT;
const EXTRA_SHIFT: u64 = 48;

// An implicit blank: a space that is not a printed space.
const PAD: u64 = ' ' as u32 as u64;

/// A materialized terminal cell.
///
/// 8 bytes. A blank/null cell is `ch == ' '` with blank attrs; a real glyph
/// has `width` 1 or 2.
///
/// Bit layout (half-open ranges):
///
/// | bits   | field       | meaning                                      |
/// | ------ | ----------- | -------------------------------------------- |
/// | 0..21  | `codepoint` | 21 bits                                      |
/// | 21     | `wide`      | the cell is 2 columns wide                   |
/// | 22     | `protected` | DECSCA-protected, survives a selective erase |
/// | 23     | `pad`       | implicit blank: a space that was not printed |
/// | 24..32 | —           | reserved                                     |
/// | 32..48 | `style_id`  | interned attrs, 16 bits                      |
/// | 48..64 | `extra_idx` | marks/hyperlink, 16 bits                     |
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell(u64);

impl Cell {
    /// A blank/null cell (padding, wide-char continuation).
    ///
    /// A PAD, not a printed space. It reads as `' '` with blank attrs but is
    /// not a base for a combining mark.
    #[inline]
    pub const fn null() -> Self {
        Self(PAD_BIT | (PAD & CP_MASK) | ((NO_EXTRA as u64) << EXTRA_SHIFT))
    }

    /// A pad cell with an interned style (the SGR background of a blank gap).
    #[inline]
    pub const fn pad(style_id: u16, protected: bool) -> Self {
        let mut b = PAD_BIT
            | (PAD & CP_MASK)
            | ((style_id as u64) << STYLE_SHIFT)
            | ((NO_EXTRA as u64) << EXTRA_SHIFT);
        if protected {
            b |= PROTECTED_BIT;
        }
        Self(b)
    }

    /// A real printed space (a base for a combining mark, unlike a pad).
    #[inline]
    pub const fn space(style_id: u16, protected: bool) -> Self {
        let mut b = (PAD & CP_MASK) | ((NO_EXTRA as u64) << EXTRA_SHIFT);
        if protected {
            b |= PROTECTED_BIT;
        }
        b |= (style_id as u64) << STYLE_SHIFT;
        Self(b)
    }

    /// A glyph cell plus its extras index in one step. `attrs` must already
    /// be interned by the caller; the cell stores the resulting `style_id`.
    /// A space should use [`Self::space`]; the other constructors carry the
    /// PAD bit. `extra_idx` is the 0-based extras-table index (`NO_EXTRA` =
    /// none).
    #[inline]
    pub const fn glyph_with_extra(
        ch: char,
        style_id: u16,
        width: u8,
        protected: bool,
        extra_idx: u16,
    ) -> Self {
        let mut b = (ch as u32 as u64) & CP_MASK;
        if width == 2 {
            b |= WIDE_BIT;
        }
        if protected {
            b |= PROTECTED_BIT;
        }
        b |= (style_id as u64) << STYLE_SHIFT;
        b |= (extra_idx as u64) << EXTRA_SHIFT;
        Self(b)
    }

    /// Whether this is a PAD cell (an implicit blank, not a printed space).
    #[inline]
    pub const fn is_pad(&self) -> bool {
        self.0 & PAD_BIT != 0
    }

    /// The rendered character (`' '` for a null cell).
    #[inline]
    pub const fn ch(&self) -> char {
        let cp = (self.0 & CP_MASK) as u32;
        match char::from_u32(cp) {
            Some(c) => c,
            None => '\0',
        }
    }

    /// The packed attributes, resolved from the style table.
    #[inline]
    pub const fn attrs(&self, styles: &[Attrs]) -> Attrs {
        let idx = self.style_id() as usize;
        if idx < styles.len() {
            styles[idx]
        } else {
            Attrs::DEFAULT
        }
    }

    /// The interned style id (0 = blank).
    #[inline]
    pub const fn style_id(&self) -> u16 {
        ((self.0 >> STYLE_SHIFT) & 0xFFFF) as u16
    }

    /// The display width (1 or 2 for a glyph, 1 for a null/continuation).
    #[inline]
    pub const fn width(&self) -> u8 {
        if self.0 & WIDE_BIT != 0 { 2 } else { 1 }
    }

    /// Whether the cell is DECSCA-protected.
    #[inline]
    pub const fn protected(&self) -> bool {
        self.0 & PROTECTED_BIT != 0
    }

    /// The 0-based index into the line's extras table (`NO_EXTRA` = none).
    #[inline]
    pub const fn extra_idx(&self) -> u16 {
        (self.0 >> EXTRA_SHIFT) as u16
    }

    /// Sets the extras index (`NO_EXTRA` = none).
    pub const fn set_extra_idx(&mut self, idx: u16) {
        self.0 = (self.0 & !(0xFFFF << EXTRA_SHIFT)) | ((idx as u64) << EXTRA_SHIFT);
    }

    /// Sets the style id (the caller has interned the attrs).
    pub const fn set_style_id(&mut self, id: u16) {
        self.0 = (self.0 & !STYLE_MASK) | ((id as u64) << STYLE_SHIFT);
    }

    /// Sets the width (1 or 2).
    pub const fn set_width(&mut self, width: u8) {
        if width == 2 {
            self.0 |= WIDE_BIT;
        } else {
            self.0 &= !WIDE_BIT;
        }
    }

    /// The raw `CellExtra` reference, if any.
    pub fn extra_ref<'e>(&self, extras: &'e [CellExtra]) -> Option<&'e CellExtra> {
        let idx = self.extra_idx();
        if idx == NO_EXTRA {
            return None;
        }
        extras.get(idx as usize)
    }

    /// The cell's hyperlink URL (OSC 8), if any.
    pub fn hyperlink<'e>(&self, extras: &'e [CellExtra]) -> Option<&'e str> {
        self.extra_ref(extras).and_then(|e| e.hyperlink())
    }

    /// The cell's full OSC 8 hyperlink (URI + id), if any.
    pub fn hyperlink_arc(&self, extras: &[CellExtra]) -> Option<Arc<Hyperlink>> {
        self.extra_ref(extras).and_then(|e| e.hyperlink.clone())
    }

    /// The cell's combining marks (e.g. "\u{301}"), if any.
    pub fn combining<'e>(&self, extras: &'e [CellExtra]) -> Option<&'e str> {
        self.extra_ref(extras).and_then(|e| e.combining())
    }
}

#[cfg(test)]
#[path = "../tests/line/cell.rs"]
mod tests;
