// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The atlas-sampled glyph primitive.

use glam::{U16Vec2, Vec2};

/// How the glyph shader draws an atlas slot.
///
/// `u32`, the vertex field's type: the primitive then has no padding, and the
/// discriminant has a fixed layout.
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
    /// The shader's `kind` discriminant. Bitmap shares [`Self::Color`]'s
    /// path: both are straight-alpha RGBA, so only the layout pass tells them
    /// apart. The enum keeps its own discriminant, hence the mapping.
    #[must_use]
    pub const fn kind(self) -> u32 {
        match self {
            Self::Outline => 0,
            Self::Color | Self::Bitmap => 1,
        }
    }
}

/// A glyph quad: an atlas slot placed on screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GlyphPrimitive {
    /// Quad origin (top-left) in logical px.
    pub pos: Vec2,
    /// Quad dimensions (width, height) in logical px.
    pub size: Vec2,
    /// The glyph's left-side bearing (pen to ink origin). The color pass
    /// recovers the pen as `pos.x - bearing_x`: a right-column braille dot has
    /// a ~9px bearing, so rounding `pos.x / cell_w` would spill it into the
    /// next cell.
    pub bearing_x: f32,
    /// Atlas slot origin (x, y) in texels.
    pub atlas_pos: U16Vec2,
    /// Atlas slot size (natural, unscaled): uv sampling when the on-screen quad
    /// is scaled to the cell grid (wide CJK/emoji glyphs).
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
