// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Positioned glyph.

use glam::Vec2;

use crate::glyph::GlyphClass;

/// A glyph positioned onto the cell grid, with its classification and fill.
#[derive(Clone, Copy, Debug)]
pub struct PositionedGlyph {
    /// The glyph id.
    pub id: u32,
    /// The cell-snapped origin in logical px.
    pub pos: Vec2,
    /// The shaper's natural proportional x.
    pub render_x: f32,
    /// The resolved cell column.
    pub cell_col: u32,
    /// Whether the advance is a full monospace cell.
    pub mono: bool,
    /// Whether the glyph came from the proportional fallback.
    pub proportional: bool,
    /// The packed end, `render_x + advance`.
    pub packed_end: f32,
    /// The cell width, 0 for a combining mark.
    pub cells: u8,
    /// The cell classification, a [`GlyphClass`].
    pub kind: GlyphClass,
    /// The fill codepoint, non-zero only for a fill glyph.
    pub block_char: u32,
}
