// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal cell atom.
//!
//! 8-byte packed `u64` glyph cell.

use alloc::sync::Arc;
use core::hash::{Hash, Hasher};

use jetfish_protocol::Hyperlink;
use jetfish_style::Attrs;

use super::{CellExtra, StyleSet};

const CP_MASK: u64 = (1 << 21) - 1;
/// The extras-table sentinel, the cell carries no
/// hyperlink or combining marks.
pub(super) const NO_EXTRA: u16 = u16::MAX;
const WIDE_BIT: u64 = 1 << 21;
const PROTECTED_BIT: u64 = 1 << 22;
const PAD_BIT: u64 = 1 << 23;
const STYLE_SHIFT: u64 = 32;
const STYLE_MASK: u64 = 0xffff << STYLE_SHIFT;
const EXTRA_SHIFT: u64 = 48;

// An implicit blank: a space that is not a printed space.
const PAD: u64 = ' ' as u32 as u64;

/// A materialized terminal cell, 8 bytes.
///
/// Bit layout, half-open ranges:
///
/// | bits   | field       | meaning                                      |
/// | ------ | ----------- | -------------------------------------------- |
/// | 0..21  | `codepoint` | 21 bits                                      |
/// | 21     | `wide`      | the cell is 2 columns wide                   |
/// | 22     | `protected` | `DECSCA`-protected, survives a selective erase |
/// | 23     | `pad`       | implicit blank: a space that was not printed |
/// | 24..32 |            | reserved                                     |
/// | 32..48 | `style_id`  | interned attrs, 16 bits                      |
/// | 48..64 | `extra_idx` | marks/hyperlink, 16 bits                     |
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell(u64);

impl Cell {
    /// Returns a blank/null cell, a PAD for blank padding and wide-char
    /// continuations, not a base for a combining mark.
    #[must_use]
    #[inline]
    pub const fn null() -> Self {
        Self(PAD_BIT | (PAD & CP_MASK) | ((NO_EXTRA as u64) << EXTRA_SHIFT))
    }

    /// Returns a pad cell with an interned style.
    #[must_use]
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

    /// Returns a real printed space, a base for a combining mark, unlike a pad.
    #[must_use]
    #[inline]
    pub const fn space(style_id: u16, protected: bool) -> Self {
        let mut b = (PAD & CP_MASK) | ((NO_EXTRA as u64) << EXTRA_SHIFT);
        if protected {
            b |= PROTECTED_BIT;
        }
        b |= (style_id as u64) << STYLE_SHIFT;
        Self(b)
    }

    /// Returns a blank cell with the interned `attrs` style: a pad when `pad`,
    /// else a printed space.
    #[inline]
    pub fn blank(styles: &mut StyleSet, attrs: Attrs, pad: bool) -> Self {
        let sid = styles.intern(attrs);
        if pad { Self::pad(sid, false) } else { Self::space(sid, false) }
    }

    /// Returns a glyph cell with `extra_idx`; `NO_EXTRA` means no extras.
    ///
    /// A space should use [`Self::space`].
    #[must_use]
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

    /// Returns `true` if this is a PAD cell, an implicit blank, not a printed
    /// space.
    #[must_use]
    #[inline]
    pub const fn is_pad(self) -> bool {
        self.0 & PAD_BIT != 0
    }

    /// Returns the rendered character, `' '` for a null cell.
    #[must_use]
    #[inline]
    pub const fn ch(self) -> char {
        let cp = (self.0 & CP_MASK) as u32;
        match char::from_u32(cp) {
            Some(c) => c,
            None => '\0',
        }
    }

    /// Returns the packed attributes, resolved from the style table.
    #[must_use]
    #[inline]
    pub fn attrs(self, styles: &[Attrs]) -> Attrs {
        styles.get(self.style_id() as usize).copied().unwrap_or(Attrs::DEFAULT)
    }

    /// Returns the interned style id, where 0 is blank.
    #[must_use]
    #[inline]
    pub const fn style_id(self) -> u16 {
        ((self.0 >> STYLE_SHIFT) & 0xffff) as u16
    }

    /// Returns the display width, 1 or 2 for a glyph, 1 for a null/continuation.
    #[must_use]
    #[inline]
    pub const fn width(self) -> u8 {
        if self.0 & WIDE_BIT != 0 { 2 } else { 1 }
    }

    /// Returns `true` if the cell is `DECSCA`-protected.
    #[must_use]
    #[inline]
    pub const fn protected(self) -> bool {
        self.0 & PROTECTED_BIT != 0
    }

    /// Returns the 0-based index into the line's extras table, `NO_EXTRA` = none.
    #[must_use]
    #[inline]
    pub const fn extra_idx(self) -> u16 {
        (self.0 >> EXTRA_SHIFT) as u16
    }

    /// Sets the extras index, `NO_EXTRA` = none.
    pub const fn set_extra_idx(&mut self, idx: u16) {
        self.0 = (self.0 & !(0xffff << EXTRA_SHIFT)) | ((idx as u64) << EXTRA_SHIFT);
    }

    /// Sets the style id; the caller has interned the attrs.
    pub const fn set_style_id(&mut self, id: u16) {
        self.0 = (self.0 & !STYLE_MASK) | ((id as u64) << STYLE_SHIFT);
    }

    /// Sets the width, 1 or 2.
    pub const fn set_width(&mut self, width: u8) {
        if width == 2 {
            self.0 |= WIDE_BIT;
        } else {
            self.0 &= !WIDE_BIT;
        }
    }

    /// Returns the raw `CellExtra` reference, if any.
    #[must_use]
    pub fn extra_ref(self, extras: &[CellExtra]) -> Option<&CellExtra> {
        let idx = self.extra_idx();
        if idx == NO_EXTRA {
            return None;
        }
        extras.get(idx as usize)
    }

    /// Returns the cell's hyperlink URL, `OSC 8`, if any.
    #[must_use]
    pub fn hyperlink(self, extras: &[CellExtra]) -> Option<&str> {
        self.extra_ref(extras).and_then(|e| e.hyperlink())
    }

    /// Returns the cell's full `OSC 8` hyperlink, URI + id, if any.
    #[must_use]
    pub fn hyperlink_arc(self, extras: &[CellExtra]) -> Option<Arc<Hyperlink>> {
        self.extra_ref(extras).and_then(|e| e.hyperlink.clone())
    }

    /// Returns the cell's full `OSC 8` hyperlink, URI + id, borrowed.
    #[must_use]
    #[inline]
    pub fn hyperlink_ref(self, extras: &[CellExtra]) -> Option<&Arc<Hyperlink>> {
        self.extra_ref(extras).and_then(|e| e.hyperlink.as_ref())
    }

    /// Returns the cell's combining marks, e.g. "\u{301}", if any.
    #[must_use]
    pub fn combining(self, extras: &[CellExtra]) -> Option<&str> {
        self.extra_ref(extras).and_then(|e| e.combining())
    }

    /// Hashes the cell's rendering inputs into `h`: the char, the resolved
    /// attrs, the width, protection and the marks/hyperlink. The interned ids
    /// (`style_id`, `extra_idx`) are not content.
    pub(crate) fn hash_into(self, h: &mut impl Hasher, styles: &[Attrs], extras: &[CellExtra]) {
        self.ch().hash(h);
        self.attrs(styles).hash(h);
        self.width().hash(h);
        self.protected().hash(h);
        if let Some(extra) = self.extra_ref(extras) {
            extra.combining().hash(h);
            extra.hyperlink().hash(h);
        }
    }
}
