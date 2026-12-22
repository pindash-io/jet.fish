// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A parsed font, for repeated per-glyph kind lookups.

#[cfg(not(feature = "std"))]
use core::cell::RefCell;

use jetfish_primitive::GlyphKind;
use jetfish_protocol::HashMap;
use skrifa::bitmap::BitmapData;
use skrifa::instance::Size;
use skrifa::raw::FontRef;
use skrifa::{GlyphId, MetadataProvider};
use vello_cpu::peniko::FontData;

/// A parsed font, for repeated per-glyph kind lookups without re-parsing.
pub struct FontInfo<'a> {
    font_ref: Option<FontRef<'a>>,
    font_size: f32,
    font_id: u64,
    font_index: u32,
    #[cfg(not(feature = "std"))]
    cache: RefCell<HashMap<u32, (GlyphKind, u32)>>,
}

impl core::fmt::Debug for FontInfo<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FontInfo")
            .field("parsed", &self.font_ref.is_some())
            .field("font_size", &self.font_size)
            .finish()
    }
}

impl<'a> FontInfo<'a> {
    /// Parses the font once. A later [`Self::glyph_info`] only queries the
    /// glyph tables. An unparsable font yields outline glyphs.
    #[must_use]
    pub fn new(font: &'a FontData, font_size: f32) -> Self {
        let font_ref = FontRef::from_index(font.data.as_ref(), font.index).ok();
        Self {
            font_ref,
            font_size,
            font_id: font.data.id(),
            font_index: font.index,
            #[cfg(not(feature = "std"))]
            cache: RefCell::new(HashMap::default()),
        }
    }

    /// Returns the glyph's `(kind, size_bits)` in the cascade order:
    /// COLR, then bitmap, then outline.
    #[must_use]
    pub fn glyph_info(&self, glyph_id: u32) -> (GlyphKind, u32) {
        #[cfg(feature = "std")]
        {
            use std::sync::{Mutex, OnceLock};
            // The process-wide memo, keyed by font, face, size, and glyph.
            type Cache = HashMap<(u64, u32, u32, u32), (GlyphKind, u32)>;
            static GLYPH_INFO: OnceLock<Mutex<Cache>> = OnceLock::new();
            let key = (self.font_id, self.font_index, self.font_size.to_bits(), glyph_id);
            let cache = GLYPH_INFO.get_or_init(|| Mutex::new(HashMap::default()));
            let mut guard = cache.lock().expect("glyph info cache poisoned");
            if let Some(&v) = guard.get(&key) {
                return v;
            }
            let v = self.compute_glyph_info(glyph_id);
            guard.insert(key, v);
            v
        }
        #[cfg(not(feature = "std"))]
        {
            if let Some(&v) = self.cache.borrow().get(&glyph_id) {
                return v;
            }
            let v = self.compute_glyph_info(glyph_id);
            self.cache.borrow_mut().insert(glyph_id, v);
            v
        }
    }

    /// The uncached lookup. `glyph_info` memoizes it.
    fn compute_glyph_info(&self, glyph_id: u32) -> (GlyphKind, u32) {
        let Some(font_ref) = &self.font_ref else {
            return (GlyphKind::Outline, self.font_size.to_bits());
        };
        let gid = GlyphId::new(glyph_id);
        // COLR wins the cascade, so a color glyph is never a bitmap.
        let is_color = font_ref.color_glyphs().get(gid).is_some();
        let bitmap = font_ref.bitmap_strikes().glyph_for_size(Size::new(self.font_size), gid);
        // Only PNG/sbix bitmaps rasterize; ebdt/cbdt fall back to outline, no
        // bitmap key.
        let is_bitmap =
            !is_color && bitmap.as_ref().is_some_and(|b| matches!(b.data, BitmapData::Png(_)));
        let size_bits = if is_bitmap {
            bitmap.as_ref().map_or(self.font_size.to_bits(), |bd| bd.ppem_x.to_bits())
        } else {
            self.font_size.to_bits()
        };
        let kind = match (is_color, is_bitmap) {
            (true, _) => GlyphKind::Colr,
            (false, true) => GlyphKind::Bitmap,
            (false, false) => GlyphKind::Outline,
        };
        (kind, size_bits)
    }
}
