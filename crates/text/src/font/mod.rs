// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Font discovery, loading, and rasterization metrics.

use std::sync::{Mutex, OnceLock};

use glam::{UVec2, Vec3};
use parley::fontique::{
    Collection, CollectionOptions, QueryFamily, QueryFont, SourceCache,
};
use parley::{FontContext, FontFamilyName};
use skrifa::bitmap::BitmapData;
use skrifa::{MetadataProvider, instance::Size};
use snafu::OptionExt;
use vello_cpu::peniko::FontData;

use jetfish_protocol::{Error, HashMap};
use jetfish_protocol::{Font, Result};

mod stack;

/// Fallback monospace advance when the font cannot be measured: 0.6 em, the
/// historical terminal assumption.
pub(crate) const FALLBACK_ADVANCE_EM: f32 = 0.6;

/// Fallback full-block (`█`) ascent when the font cannot be measured: 0.8 em.
pub(crate) const FALLBACK_BLOCK_ASCENT_EM: f32 = 0.8;

/// The process-wide terminal font manager: owns the shared parley
/// [`FontContext`] (system fonts loaded once) and measures the mono font.
#[allow(missing_debug_implementations, reason = "FontContext is not Debug")]
pub struct FontManager {
    context: FontContext,
}

impl FontManager {
    /// The shared manager, loaded once on first use: parley asks for one
    /// `FontContext` per application, and every engine clones this one.
    #[must_use]
    pub fn shared() -> &'static Self {
        static MANAGER: OnceLock<FontManager> = OnceLock::new();
        MANAGER.get_or_init(|| Self {
            context: {
                // `system_fonts` is already the default; `shared` is what the
                // per-surface clones need. `Collection::new` installs the
                // platform source itself, so there is no explicit load here.
                let mut context = FontContext {
                    collection: Collection::new(CollectionOptions {
                        shared: true,
                        ..CollectionOptions::default()
                    }),
                    source_cache: SourceCache::new_shared(),
                };
                if let Ok(paths) = std::env::var("JETFISH_FONTS") {
                    context
                        .collection
                        .load_fonts_from_paths(paths.split_terminator(','));
                }
                context
            },
        })
    }

    /// A fresh context clone for an engine (the font store is shared).
    #[must_use]
    pub fn context(&self) -> FontContext {
        self.context.clone()
    }

    /// The font that renders the terminal: the first family in
    /// [`Self::font_families`] that has a font covering space, chosen by
    /// fontique's own query (so unicode-range filtering applies), with its
    /// blob loaded.
    #[must_use]
    pub fn mono_font(primary: Option<&str>) -> Option<QueryFont> {
        let families: Vec<FontFamilyName<'_>> =
            Self::mono_families(primary).collect();
        let queried: Vec<QueryFamily<'_>> = families
            .iter()
            .map(|family| match family {
                FontFamilyName::Named(name) => QueryFamily::Named(name),
                FontFamilyName::Generic(generic) => {
                    QueryFamily::Generic(*generic)
                }
            })
            .collect();
        let mut context = Self::shared().context();
        let FontContext { collection, source_cache, .. } = &mut context;
        let mut query = collection.query(source_cache);
        query.set_families(queried);
        query.first_available_font()
    }

    /// The `'0'` advance at the already-scaled size, so it matches parley.
    /// Falls back to 0.6 em.
    #[must_use]
    pub fn monospace_advance(data: &[u8], font_size: f32) -> f32 {
        let Ok(font_ref) = skrifa::raw::FontRef::from_index(data, 0) else {
            return font_size * FALLBACK_ADVANCE_EM;
        };
        let Some(gid) = font_ref.charmap().map('0') else {
            return font_size * FALLBACK_ADVANCE_EM;
        };
        let location = skrifa::instance::Location::default();
        let glyph_metrics =
            font_ref.glyph_metrics(Size::new(font_size), &location);
        glyph_metrics
            .advance_width(gid)
            .unwrap_or(font_size * FALLBACK_ADVANCE_EM)
    }

    /// The font's natural line height, the parley-normal value the cell grid
    /// is sized from.
    #[must_use]
    pub fn natural_line_height(font_data: &[u8], font_size: f32) -> f32 {
        let Ok(font_ref) = skrifa::raw::FontRef::from_index(font_data, 0)
        else {
            return font_size * 1.2;
        };
        let location = skrifa::instance::Location::default();
        let m = font_ref.metrics(Size::new(font_size), &location);
        (m.ascent.round() - m.descent.round() + m.leading.round()).max(1.0)
    }

    /// The full block `█` ink top, the cell-top reference for a quadrant or
    /// half block.
    #[must_use]
    pub(crate) fn block_ascent(font_data: &[u8], font_size: f32) -> f32 {
        let Ok(font_ref) = skrifa::raw::FontRef::from_index(font_data, 0)
        else {
            return font_size * FALLBACK_BLOCK_ASCENT_EM;
        };
        let Some(gid) = font_ref.charmap().map('\u{2588}') else {
            return font_size * FALLBACK_BLOCK_ASCENT_EM;
        };
        let location = skrifa::instance::Location::default();
        let metrics = font_ref.glyph_metrics(Size::new(font_size), &location);
        metrics
            .bounds(gid)
            .map_or(font_size * FALLBACK_BLOCK_ASCENT_EM, |b| b.y_max)
    }

    /// The whole-pixel cell size for the config's font section: loads the mono
    /// font, measures it, and keeps only the size the grid needs.
    pub fn cell_size(font: &Font) -> Result<UVec2> {
        let font_data = Self::mono_font(font.family.as_deref())
            .whatever_context::<_, Error>("no monospace font found")?;
        Self::cell_pixels(
            font_data.blob.as_ref(),
            font.size,
            font.scale_factor,
        )
    }

    /// The whole-pixel cell size: [`Self::block_metrics`] ceiled.
    fn cell_pixels(
        font_data: &[u8],
        font_size: f32,
        scale_factor: f32,
    ) -> Result<UVec2> {
        let m = Self::block_metrics(font_data, font_size * scale_factor)?;
        Ok(UVec2::new(m.x.max(1.0).ceil() as u32, m.y.max(1.0).ceil() as u32))
    }

    /// The per-font block metrics `(advance, line height, block ascent)`,
    /// cached by font-bytes pointer and size.
    pub(crate) fn block_metrics(
        font_data: &[u8],
        font_size: f32,
    ) -> Result<Vec3> {
        static BLOCK_METRICS: OnceLock<Mutex<HashMap<(usize, u32), Vec3>>> =
            OnceLock::new();

        // Keyed by the blob's address: parley's `SourceCache` owns font data
        // for the collection's life, so an address identifies one font, and the
        // size bits split the per-zoom entries.
        let key = (font_data.as_ptr() as usize, font_size.to_bits());
        let cache =
            BLOCK_METRICS.get_or_init(|| Mutex::new(HashMap::default()));
        let mut guard = cache.lock()?;
        if let Some(&m) = guard.get(&key) {
            return Ok(m);
        }
        let m = Vec3::new(
            Self::monospace_advance(font_data, font_size),
            Self::natural_line_height(font_data, font_size),
            Self::block_ascent(font_data, font_size),
        );
        guard.insert(key, m);
        Ok(m)
    }

    /// A glyph's `(is_color, is_bitmap, size_bits)` in glifo's cascade order:
    /// COLR, then bitmap, then outline.
    #[must_use]
    pub(crate) fn font_info(
        font: &FontData,
        font_size: f32,
        glyph_id: u32,
    ) -> (bool, bool, u32) {
        let Ok(font_ref) =
            skrifa::raw::FontRef::from_index(font.data.data(), font.index)
        else {
            return (false, false, font_size.to_bits());
        };
        let gid = skrifa::GlyphId::new(glyph_id);
        // COLR wins the cascade, so a color glyph is never a bitmap.
        let is_color = font_ref.color_glyphs().get(gid).is_some();
        let bitmap = font_ref
            .bitmap_strikes()
            .glyph_for_size(Size::new(font_size), gid);
        // Only PNG (sbix) bitmaps rasterize in glifo; ebdt/cbdt fall back to
        // the outline and must not build a bitmap cache key.
        let is_bitmap = !is_color
            && bitmap
                .as_ref()
                .is_some_and(|b| matches!(b.data, BitmapData::Png(_)));
        let size_bits = if is_bitmap {
            bitmap
                .as_ref()
                .map_or(font_size.to_bits(), |bd| bd.ppem_x.to_bits())
        } else {
            font_size.to_bits()
        };
        (is_color, is_bitmap, size_bits)
    }

    /// The glyph's ink bounds in px, or `None` for a color or bitmap glyph.
    #[must_use]
    pub(crate) fn glyph_ink_bounds(
        font: &FontData,
        font_size: f32,
        glyph_id: u32,
    ) -> Option<(f32, f32, f32, f32)> {
        let font_ref =
            skrifa::raw::FontRef::from_index(font.data.data(), font.index)
                .ok()?;
        let gid = skrifa::GlyphId::new(glyph_id);
        let location = skrifa::instance::Location::default();
        let metrics = font_ref.glyph_metrics(Size::new(font_size), &location);
        let b = metrics.bounds(gid)?;
        Some((b.x_min, b.y_min, b.x_max, b.y_max))
    }

    /// [`Self::natural_line_height`] on the resolved mono font, else 1.2 em.
    pub fn measure_natural_line_height(
        primary: Option<&str>,
        font_size: f32,
    ) -> f32 {
        Self::mono_font(primary).map_or(font_size * 1.2, |f| {
            Self::natural_line_height(f.blob.as_ref(), font_size)
        })
    }

    /// [`Self::monospace_advance`] on the resolved mono font, else 0.6 em.
    #[must_use]
    pub fn measure_monospace_advance(
        primary: Option<&str>,
        font_size: f32,
    ) -> f32 {
        Self::mono_font(primary).map_or(font_size * FALLBACK_ADVANCE_EM, |f| {
            Self::monospace_advance(f.blob.as_ref(), font_size)
        })
    }
}

#[cfg(test)]
#[path = "../../tests/font/mod.rs"]
mod tests;
