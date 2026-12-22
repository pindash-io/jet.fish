// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! CPU-side layout cache, uploaded to the GPU each frame.

use std::sync::Arc;

use jetfish_engine::ImageQuad;
use jetfish_primitive::Primitive;
use vello_cpu::Pixmap;

pub(crate) struct RenderCache {
    pub(crate) cached_atlas: Vec<Arc<Pixmap>>,
    pub(crate) cached_glyphs: Arc<Vec<Primitive>>,
    pub(crate) cached_images: Vec<ImageQuad>,
    /// The last-uploaded UI overlay glyphs, scrollbar / split dividers.
    pub(crate) cached_ui: Vec<Primitive>,
    pub(crate) glyph_count: usize,
    /// The last layout generation seen.
    pub(crate) last_layout_gen: u64,
    /// The last shared-atlas generation seen.
    pub(crate) last_atlas_gen: u64,
}

impl RenderCache {
    pub(crate) fn new(last_atlas_gen: u64) -> Self {
        Self {
            cached_atlas: Vec::new(),
            cached_glyphs: Arc::new(Vec::new()),
            cached_images: Vec::new(),
            cached_ui: Vec::new(),
            glyph_count: 0,
            last_layout_gen: u64::MAX,
            last_atlas_gen,
        }
    }
}
