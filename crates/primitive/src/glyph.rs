// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The atlas-sampled glyph.

use glam::{U16Vec2, Vec2};

/// How the glyph shader draws an atlas slot. `u32` like the vertex field, so
/// the primitive has no padding.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphKind {
    /// Outline glyph: samples the atlas alpha channel.
    Outline = 0,
    /// COLR glyph: RGBA passthrough.
    Color = 1,
    /// Embedded bitmap glyph (PNG / CBDT): RGBA passthrough, like [`Self::Color`].
    Bitmap = 2,
}

impl GlyphKind {
    /// The shader's `kind`. `Bitmap` is drawn like [`Self::Color`] (both
    /// straight-alpha RGBA), so it maps onto it.
    #[must_use]
    pub const fn kind(self) -> u32 {
        match self {
            Self::Outline => 0,
            Self::Color | Self::Bitmap => 1,
        }
    }
}

/// A glyph quad.
///
/// An atlas slot placed on screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GlyphPrimitive {
    /// Quad origin (top-left) in logical px.
    pub pos: Vec2,
    /// Quad dimensions (width, height) in logical px.
    pub size: Vec2,
    /// Left-side bearing (pen to ink origin). The color pass recovers the
    /// pen as `pos.x - bearing_x`, not by rounding the cell.
    pub bearing_x: f32,
    /// Atlas slot origin (x, y) in texels.
    pub atlas_pos: U16Vec2,
    /// Atlas slot size (natural, unscaled).
    ///
    /// Uv sampling when the on-screen quad is scaled to the cell grid (wide
    /// CJK/emoji glyphs).
    pub atlas_size: U16Vec2,
    /// The glyph ink, packed `0xRRGGBBAA`.
    pub color: u32,
    /// Background behind the glyph, packed; zero is the cell background.
    pub bg_color: u32,
    /// How the glyph shader draws the slot.
    pub kind: GlyphKind,
    /// Atlas page the glyph rasterized into.
    pub page_index: u32,
}

impl GlyphPrimitive {
    /// An atlas-sampled glyph at `pos` with the given atlas slot, color, and
    /// page.
    #[allow(
        clippy::too_many_arguments,
        reason = "a glyph quad is exactly these eight facts"
    )]
    #[must_use]
    pub const fn new(
        pos: Vec2,
        size: Vec2,
        bearing_x: f32,
        atlas_pos: U16Vec2,
        atlas_size: U16Vec2,
        color: u32,
        kind: GlyphKind,
        page_index: u32,
    ) -> Self {
        Self {
            pos,
            size,
            bearing_x,
            atlas_pos,
            atlas_size,
            color,
            bg_color: 0,
            kind,
            page_index,
        }
    }

    /// Whether this is an outline glyph (alpha mask) rather than RGBA.
    #[must_use]
    pub const fn is_outline(&self) -> bool {
        matches!(self.kind, GlyphKind::Outline)
    }
}
