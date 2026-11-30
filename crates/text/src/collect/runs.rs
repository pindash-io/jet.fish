// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-run metadata: the facts the atlas probe and the quad build share.

use std::sync::Arc;

use glifo::atlas::GlyphCacheKey;
use glifo::atlas::key::quantize_subpixel;
use skrifa::instance::NormalizedCoord;
use smallvec::SmallVec;
use vello_cpu::peniko::FontData;

use super::positioned::PositionedGlyph;

/// Metadata for one glyph run (one contiguous style span).
#[derive(Debug, Clone)]
pub struct GlyphRunInfo {
    pub(crate) font_id: u64,
    pub(crate) font_index: u32,
    pub(crate) font_size: f32,
    pub(crate) size_bits: u32,
    pub(crate) is_color: bool,
    pub(crate) is_bitmap: bool,
    pub(crate) coords: Vec<NormalizedCoord>,
    pub(crate) brush_color: u32,
    /// The run's baseline (the ascent offset from the line top).
    pub(crate) baseline: f32,
    /// The run's positioned glyphs (Arc-shared so a miss enqueue clones the
    /// handle, not the ~100-glyph Vec).
    pub(crate) glyphs: Arc<[PositionedGlyph]>,
    pub(crate) font_data: Arc<FontData>,
    /// The block `█` ascent, the only per-font metric the probe needs beyond
    /// the cached cell size.
    pub(crate) block_ascent: f32,
}

impl GlyphRunInfo {
    /// Build a run's info from the font, the resolved kind, and the glyphs.
    pub fn new(
        font: &FontData,
        font_size: f32,
        size_bits: u32,
        is_color: bool,
        is_bitmap: bool,
        coords: Vec<NormalizedCoord>,
        brush_color: u32,
        baseline: f32,
        glyphs: Vec<PositionedGlyph>,
        block_ascent: f32,
    ) -> Self {
        Self {
            font_id: font.data.id(),
            font_index: font.index,
            font_size,
            size_bits,
            is_color,
            is_bitmap,
            coords,
            brush_color,
            baseline,
            glyphs: Arc::from(glyphs),
            font_data: Arc::new(font.clone()),
            block_ascent,
        }
    }

    /// The run's positioned glyphs (id, snapped origin, cell width).
    pub fn glyphs(&self) -> &[PositionedGlyph] {
        &self.glyphs
    }

    /// The per-run cache-key constant (glyph id + subpixel vary per glyph).
    #[must_use]
    pub fn cache_key(&self) -> GlyphCacheKey {
        let key = GlyphCacheKey {
            font_id: self.font_id,
            font_index: self.font_index,
            size_bits: self.size_bits,
            ..GlyphCacheKey::DEFAULT
        };
        match (self.is_color, self.is_bitmap) {
            // Color: fixed subpixel discriminator, keeps variation coords.
            (true, false) => GlyphCacheKey {
                var_coords: SmallVec::from_slice(&self.coords),
                ..key
            }
            .to_colr(),
            // Bitmap: fixed subpixel discriminator, no variation coords.
            (_, true) => key.to_bitmap(),
            // Outline: subpixel-positioned; the glyph x is frozen (rounded)
            // at enqueue time during a resize, so reflow doesn't re-raster
            // every frame.
            _ => GlyphCacheKey {
                hinted: true,
                subpixel_x: 0,
                var_coords: SmallVec::from_slice(&self.coords),
                ..key
            },
        }
    }

    /// The full cache key for one glyph: fills the glyph id and, for outline
    /// glyphs, the subpixel-x bucket.
    pub(crate) fn glyph_key(
        &self,
        template: &GlyphCacheKey,
        glyph: &PositionedGlyph,
    ) -> GlyphCacheKey {
        let mut key = template.clone();
        key.glyph_id = glyph.id;
        if self.is_outline() {
            key.subpixel_x = quantize_subpixel(glyph.pos.x.fract());
        }
        key
    }

    /// True for outline glyphs (subpixel-positioned), false for color/bitmap.
    #[inline]
    pub const fn is_outline(&self) -> bool {
        !self.is_color && !self.is_bitmap
    }

    /// The glyph kind this run rasterizes as.
    #[must_use]
    pub const fn glyph_kind(&self) -> crate::GlyphKind {
        if self.is_outline() {
            crate::GlyphKind::Outline
        } else if self.is_bitmap {
            crate::GlyphKind::Bitmap
        } else {
            crate::GlyphKind::Color
        }
    }
}
