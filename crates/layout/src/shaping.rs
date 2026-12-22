// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shaping engine state.
//!
//! The font, shaping and per-line layout caches a host carries.

use std::sync::{Arc, Mutex};

use jetfish_color::ColorPair;
use jetfish_geometry::Font;
use jetfish_line::Materialized;
use jetfish_protocol::HashMap;
use jetfish_text::{ColorBrush, Raster};
use parley::{FontContext, LayoutContext};
use vello_cpu::Resources;

use crate::cache::{LayoutCache, LineGlyphs, LineShape};
use crate::helpers::{CellSpansBuilder, ColorMap};

/// The per-line scratch buffers a relayout fills and clears.
#[derive(Debug, Default)]
pub struct RenderScratch {
    /// The per-line foreground color run map.
    pub fg_map: ColorMap,
    /// The per-line background color run map.
    pub bg_map: ColorMap,
    /// The per-line resolved color pairs.
    pub resolved: Vec<ColorPair>,
    /// The scratch cell buffer.
    pub cells: Materialized,
    /// The scratch span builder.
    pub spans_builder: CellSpansBuilder,
}

/// The font, shaping and per-line layout caches.
#[expect(missing_debug_implementations, reason = "holds the parley contexts, which are not Debug")]
pub struct ShapingState {
    /// The parley shaping context, shared across lines. Not `Send`.
    pub font_context: FontContext,
    /// The parley layout scratch, shared, mutex-guarded.
    pub layout_cx: Arc<Mutex<LayoutContext<ColorBrush>>>,
    /// The CPU rasterizer resources, glyph/pixmap atlas.
    pub resources: Arc<Mutex<Resources>>,
    /// The configured font, size/scale are mutated by the font-size path.
    pub font: Font,
    /// The layout generation counter, bumped on content/layout changes.
    pub layout_gen: u64,
    /// True on the first layout, drains the empty-glyph raster queue.
    pub first_call: bool,
    /// True when the last layout enqueued missing glyph runs for rasterization.
    pub pending_raster: bool,
    /// The last shared-atlas generation seen.
    pub last_atlas_gen: u64,
    /// The time of the last throttled relayout during continuous streaming.
    pub last_relayout: std::time::Instant,
    /// The layout cache, one slot per cursor/blink state.
    pub layout_cache: [LayoutCache; 8],
    /// The content-addressed per-line shaped layouts.
    pub line_layouts: HashMap<usize, LineShape>,
    /// The content-addressed per-line assembled glyphs, y-relative.
    pub line_glyphs: HashMap<u64, LineGlyphs>,
    /// The glyph count from the previous layout.
    pub prev_glyph_count: usize,
    /// The per-line scratch buffers.
    pub render_scratch: RenderScratch,
}

impl ShapingState {
    /// Constructs with the given contexts and font, empty caches.
    #[must_use]
    pub fn new(
        resources: Arc<Mutex<Resources>>,
        font_context: FontContext,
        layout_cx: Arc<Mutex<LayoutContext<ColorBrush>>>,
        font: Font,
    ) -> Self {
        Self {
            font_context,
            layout_cx,
            resources,
            font,
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: Raster::shared().generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: std::array::from_fn(|_| None),
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            prev_glyph_count: 0,
            render_scratch: RenderScratch::default(),
        }
    }
}
