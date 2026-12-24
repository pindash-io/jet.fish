// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Font discovery and metrics.

use alloc::vec;
use alloc::vec::Vec;
use std::sync::{Mutex, OnceLock};

use glam::{UVec2, Vec3};
use jetfish_geometry::Font;
use jetfish_protocol::{Error, HashMap, Result};
use parley::fontique::{Collection, CollectionOptions, QueryFamily, QueryFont, SourceCache};
use parley::{FontContext, FontFamilyName};
use skrifa::instance::{Location, Size};
use skrifa::raw::FontRef;
use skrifa::{GlyphId, MetadataProvider};
use snafu::OptionExt;
use vello_cpu::peniko::{Blob, FontData};

mod stack;

/// The fallback monospace advance, 0.6 em.
pub(crate) const FALLBACK_ADVANCE_EM: f32 = 0.6;

/// The fallback `█` ascent when the font cannot be measured: 0.8 em.
pub(crate) const FALLBACK_BLOCK_ASCENT_EM: f32 = 0.8;

/// The process-wide terminal font manager: the shared parley
/// [`FontContext`] plus the mono-font metrics.
#[expect(missing_debug_implementations, reason = "FontContext is not Debug")]
pub struct FontManager {
    context: FontContext,
}

impl FontManager {
    /// Returns the shared manager.
    #[must_use]
    pub fn shared() -> &'static Self {
        static MANAGER: OnceLock<FontManager> = OnceLock::new();
        MANAGER.get_or_init(|| Self {
            context: {
                // `Collection::new` installs the platform source; don't reload it.
                let mut context = FontContext {
                    collection: Collection::new(CollectionOptions {
                        shared: true,
                        ..CollectionOptions::default()
                    }),
                    source_cache: SourceCache::new_shared(),
                };
                if let Ok(paths) = std::env::var("JETFISH_FONTS") {
                    context.collection.load_fonts_from_paths(paths.split_terminator(','));
                }
                context
            },
        })
    }

    /// Returns a fresh context clone for an engine, the font store is shared.
    #[must_use]
    pub fn context(&self) -> FontContext {
        self.context.clone()
    }

    /// Returns the terminal font, the first family covering U+0020.
    #[must_use]
    pub fn mono_font(primary: Option<&str>) -> Option<QueryFont> {
        let families: Vec<FontFamilyName<'_>> = Self::mono_families(primary).collect();
        let queried: Vec<QueryFamily<'_>> = families
            .iter()
            .map(|family| match family {
                FontFamilyName::Named(name) => QueryFamily::Named(name),
                FontFamilyName::Generic(generic) => QueryFamily::Generic(*generic),
            })
            .collect();
        let mut context = Self::shared().context();
        let FontContext { collection, source_cache, .. } = &mut context;
        let mut query = collection.query(source_cache);
        query.set_families(queried);
        query.first_available_font()
    }

    /// Resolves a font by family name, or `None` if not installed.
    #[must_use]
    pub fn font_data(family: &str) -> Option<Blob<u8>> {
        let mut context = Self::shared().context();
        let FontContext { collection, source_cache, .. } = &mut context;
        let mut query = collection.query(source_cache);
        query.set_families(vec![QueryFamily::Named(family)]);
        query.first_available_font().map(|f| f.blob)
    }

    /// Returns the `'0'` advance at the scaled size, or 0.6 em if unmeasurable.
    #[must_use]
    pub fn monospace_advance(data: &[u8], font_size: f32) -> f32 {
        let Ok(font_ref) = FontRef::from_index(data, 0) else {
            return font_size * FALLBACK_ADVANCE_EM;
        };
        let Some(gid) = font_ref.charmap().map('0') else {
            return font_size * FALLBACK_ADVANCE_EM;
        };
        let location = Location::default();
        let glyph_metrics = font_ref.glyph_metrics(Size::new(font_size), &location);
        glyph_metrics.advance_width(gid).unwrap_or(font_size * FALLBACK_ADVANCE_EM)
    }

    /// Returns the font's natural line height.
    #[must_use]
    pub fn natural_line_height(font_data: &[u8], font_size: f32) -> f32 {
        let Ok(font_ref) = FontRef::from_index(font_data, 0) else {
            return font_size * 1.2;
        };
        let location = Location::default();
        let m = font_ref.metrics(Size::new(font_size), &location);
        (m.ascent.round() - m.descent.round() + m.leading.round()).max(1.0)
    }

    /// Returns the full block `█` ink top.
    #[must_use]
    pub(crate) fn block_ascent(font_data: &[u8], font_size: f32) -> f32 {
        let Ok(font_ref) = FontRef::from_index(font_data, 0) else {
            return font_size * FALLBACK_BLOCK_ASCENT_EM;
        };
        let Some(gid) = font_ref.charmap().map('\u{2588}') else {
            return font_size * FALLBACK_BLOCK_ASCENT_EM;
        };
        let location = Location::default();
        let metrics = font_ref.glyph_metrics(Size::new(font_size), &location);
        metrics.bounds(gid).map_or(font_size * FALLBACK_BLOCK_ASCENT_EM, |b| b.y_max)
    }

    /// Returns the whole-pixel cell size for `font`.
    ///
    /// # Errors
    ///
    /// Returns an error if no monospace font is found or its block
    /// metrics cannot be read.
    pub fn cell_size(font: &Font) -> Result<UVec2> {
        let font_data = Self::mono_font(font.family.as_deref())
            .whatever_context::<_, Error>("no monospace font found")?;
        Self::cell_pixels(font_data.blob.as_ref(), font.size, font.scale_factor)
    }

    /// Returns the whole-pixel cell size, [`Self::block_metrics`] ceiled.
    fn cell_pixels(font_data: &[u8], font_size: f32, scale_factor: f32) -> Result<UVec2> {
        let m = Self::block_metrics(font_data, font_size * scale_factor)?;
        Ok(UVec2::new(m.x.max(1.0).ceil() as u32, m.y.max(1.0).ceil() as u32))
    }

    /// Returns the per-font block metrics `(advance, line height, block
    /// ascent)`, cached by font-bytes pointer and size.
    ///
    /// # Errors
    ///
    /// Returns an error if the metrics cache is poisoned.
    pub fn block_metrics(font_data: &[u8], font_size: f32) -> Result<Vec3> {
        static BLOCK_METRICS: OnceLock<Mutex<HashMap<(usize, u32), Vec3>>> = OnceLock::new();

        // Keyed by the blob address and size; `SourceCache` owns the data, so
        // the address identifies one font.
        let key = (font_data.as_ptr() as usize, font_size.to_bits());
        let cache = BLOCK_METRICS.get_or_init(|| Mutex::new(HashMap::default()));
        let mut guard = jetfish_globals::lock(cache);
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

    /// Returns the glyph's ink bounds in px, or `None` for a color or bitmap
    /// glyph.
    #[must_use]
    pub(crate) fn glyph_ink_bounds(
        font: &FontData,
        font_size: f32,
        glyph_id: u32,
    ) -> Option<(f32, f32, f32, f32)> {
        let font_ref = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
        let gid = GlyphId::new(glyph_id);
        let location = Location::default();
        let metrics = font_ref.glyph_metrics(Size::new(font_size), &location);
        let b = metrics.bounds(gid)?;
        Some((b.x_min, b.y_min, b.x_max, b.y_max))
    }

    /// Returns [`Self::natural_line_height`] on the resolved mono font, else
    /// 1.2 em.
    #[must_use]
    pub fn measure_natural_line_height(primary: Option<&str>, font_size: f32) -> f32 {
        Self::mono_font(primary)
            .map_or(font_size * 1.2, |f| Self::natural_line_height(f.blob.as_ref(), font_size))
    }

    /// Returns [`Self::monospace_advance`] on the resolved mono font, else
    /// 0.6 em.
    #[must_use]
    pub fn measure_monospace_advance(primary: Option<&str>, font_size: f32) -> f32 {
        Self::mono_font(primary).map_or(font_size * FALLBACK_ADVANCE_EM, |f| {
            Self::monospace_advance(f.blob.as_ref(), font_size)
        })
    }
}
