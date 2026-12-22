// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-run metadata.

use alloc::sync::Arc;
use alloc::vec::Vec;

use glifo::atlas::GlyphCacheKey;
use glifo::atlas::key::quantize_subpixel;
use jetfish_primitive::GlyphKind;
use skrifa::instance::NormalizedCoord;
use smallvec::SmallVec;
use vello_cpu::peniko::FontData;

use super::positioned::PositionedGlyph;

/// A glyph run: the font, color, baseline, and its positioned glyphs.
#[derive(Debug, Clone)]
pub struct GlyphRunInfo {
    pub(crate) font_id: u64,
    pub(crate) font_index: u32,
    pub(crate) font_size: f32,
    pub(crate) size_bits: u32,
    pub(crate) kind: GlyphKind,
    pub(crate) coords: Vec<NormalizedCoord>,
    pub(crate) brush_color: u32,
    /// The run's baseline.
    pub(crate) baseline: f32,
    /// The run's positioned glyphs.
    pub(crate) glyphs: Arc<[PositionedGlyph]>,
    pub(crate) font_data: Arc<FontData>,
    /// The block `█` ascent.
    pub(crate) block_ascent: f32,
}

impl GlyphRunInfo {
    /// Builds a run's info from the font, the resolved kind, and the glyphs.
    #[must_use]
    pub fn new(
        font: &FontData,
        font_size: f32,
        size_bits: u32,
        kind: GlyphKind,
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
            kind,
            coords,
            brush_color,
            baseline,
            glyphs: Arc::from(glyphs),
            font_data: Arc::new(font.clone()),
            block_ascent,
        }
    }

    /// Returns the run's positioned glyphs.
    #[must_use]
    pub fn glyphs(&self) -> &[PositionedGlyph] {
        &self.glyphs
    }

    /// Returns the per-run cache-key constant; the glyph id and subpixel vary
    /// per glyph.
    #[must_use]
    pub fn cache_key(&self) -> GlyphCacheKey {
        let key = GlyphCacheKey {
            font_id: self.font_id,
            font_index: self.font_index,
            size_bits: self.size_bits,
            ..GlyphCacheKey::DEFAULT
        };
        match self.kind {
            // Colr: fixed subpixel discriminator, keeps variation coords.
            GlyphKind::Colr => {
                GlyphCacheKey { var_coords: SmallVec::from_slice(&self.coords), ..key }.to_colr()
            }
            // Bitmap: fixed subpixel discriminator, no variation coords.
            GlyphKind::Bitmap => key.to_bitmap(),
            // Outline: subpixel-positioned.
            GlyphKind::Outline => GlyphCacheKey {
                hinted: true,
                subpixel_x: 0,
                var_coords: SmallVec::from_slice(&self.coords),
                ..key
            },
        }
    }

    /// Returns the full cache key for one glyph, filling the glyph id and, for
    /// outline glyphs, the subpixel-x bucket.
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

    /// Returns `true` for outline glyphs, `false` for color and bitmap.
    #[must_use]
    #[inline]
    pub const fn is_outline(&self) -> bool {
        matches!(self.kind, GlyphKind::Outline)
    }

    /// Returns the glyph kind this run rasterizes as.
    #[must_use]
    pub const fn glyph_kind(&self) -> GlyphKind {
        self.kind
    }
}
