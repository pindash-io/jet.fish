// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A positioned glyph.

use glam::Vec2;

use crate::glyph::GlyphClass;

/// A positioned glyph.
///
/// Id, snapped origin, cell width, rendering kind, and the fill codepoint
/// (non-zero only for a fill glyph).
#[derive(Clone, Copy, Debug)]
pub struct PositionedGlyph {
    /// The glyph id.
    pub id: u32,
    /// The snapped origin (logical px).
    pub pos: Vec2,
    /// The cell width (0 for a combining mark over its base).
    pub cells: u8,
    /// The cell classification (fill, emoji, icon, mark, wide, text).
    pub kind: GlyphClass,
    /// The fill codepoint (non-zero only for a fill glyph).
    pub block_char: u32,
}
