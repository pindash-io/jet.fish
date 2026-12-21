// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Atlas-sampled glyph.

use glam::{U16Vec2, Vec2};

/// How the glyph shader samples the atlas slot.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphKind {
    /// Outline glyph, samples the atlas alpha channel.
    Outline = 0,
    /// `COLR` glyph, `RGBA` passthrough.
    Colr = 1,
    /// Embedded bitmap glyph, `PNG` / `CBDT`, `RGBA` passthrough, like [`Self::Colr`].
    Bitmap = 2,
}

impl GlyphKind {
    /// Returns the shader's `kind`. `Bitmap` maps to [`Self::Colr`].
    #[must_use]
    pub const fn kind(self) -> u32 {
        match self {
            Self::Outline => 0,
            Self::Colr | Self::Bitmap => 1,
        }
    }
}

/// A glyph quad, an atlas slot placed on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphPrimitive {
    /// The quad origin, top-left in physical px.
    pub pos: Vec2,
    /// The quad dimensions, width and height, in physical px.
    pub size: Vec2,
    /// The resolved 0-based cell column.
    ///
    /// Cached so the color/cursor pass need not re-derive it from the quad
    /// position.
    pub cell_col: u32,
    /// Whether the glyph advance is a full monospace cell.
    ///
    /// A proportional glyph is `false`.
    pub mono: bool,
    /// Whether the glyph came from a proportional fallback font.
    ///
    /// Its ink bounds its selection/background right edge.
    pub proportional: bool,
    /// The packed end, `render_x + advance`.
    ///
    /// Where the next packed glyph starts. The cursor sits here after the last
    /// glyph.
    pub packed_end: f32,
    /// The display advance, `packed_end - render_x`.
    ///
    /// The selection and cursor both use `[packed_end - advance, packed_end)`.
    pub advance: f32,
    /// The glyph's cell span.
    ///
    /// 0 for a mark. A 0-cell spacing sign like a Khmer `ោ` still has a positive
    /// `advance`.
    pub cells: u8,
    /// The atlas slot origin, x and y, in texels.
    pub atlas_pos: U16Vec2,
    /// The atlas slot size, natural and unscaled.
    ///
    /// UV sampling uses it when scaling to the cell grid.
    pub atlas_size: U16Vec2,
    /// The glyph ink, packed `0xRRGGBBAA`.
    pub color: u32,
    /// The background behind the glyph, packed `0xRRGGBBAA`.
    ///
    /// Zero is the cell background.
    pub bg_color: u32,
    /// The glyph kind.
    pub kind: GlyphKind,
    /// The atlas page the glyph rasterized into.
    pub page_index: u32,
}

impl GlyphPrimitive {
    /// Creates an atlas-sampled glyph quad.
    #[must_use]
    pub const fn new(
        pos: Vec2,
        size: Vec2,
        cell_col: u32,
        mono: bool,
        proportional: bool,
        packed_end: f32,
        advance: f32,
        atlas_pos: U16Vec2,
        atlas_size: U16Vec2,
        color: u32,
        kind: GlyphKind,
        page_index: u32,
    ) -> Self {
        Self {
            pos,
            size,
            cell_col,
            mono,
            proportional,
            packed_end,
            advance,
            cells: 0,
            atlas_pos,
            atlas_size,
            color,
            bg_color: 0,
            kind,
            page_index,
        }
    }

    /// Returns `true` if this is an outline glyph.
    ///
    /// An alpha mask, rather than `RGBA`.
    #[must_use]
    pub const fn is_outline(&self) -> bool {
        matches!(self.kind, GlyphKind::Outline)
    }
}
