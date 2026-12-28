// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Layout, zoom and scale handling.

use super::*;

impl TerminalSurface {
    /// Forces a re-layout, rasterizing two screens past the current scroll.
    pub(crate) fn layout_extend_force(&mut self, size: Vec2) {
        // Clamp the scroll to the current content height.
        let screen_h = size.y;
        self.clamp_scroll(screen_h);
        let scroll_physical = self.scroll.y;
        let needed = (scroll_physical + screen_h * 2.0).max(screen_h);
        // Sync the selection so ligatures break at the selection edges.
        self.engine.set_selection(self.selection.engine_state());
        // Pass the actual viewport bottom, not the raster bound.
        let GlyphBatch { glyphs, pixmaps } =
            match self.engine.layout(size.x, scroll_physical, scroll_physical + screen_h) {
                Ok(batch) => batch,
                Err(err) => {
                    log::error!(target: "layout", "layout failed: {err}");
                    return;
                }
            };
        // Diagnostic: the glyph span versus the viewport size.
        let span = glyphs.iter().map(|g| g.pos() + g.size()).fold(Vec2::ZERO, Vec2::max);
        log::debug!(target:
            "layout",
            "size={}x{} cell={}x{} glyphs={} span={}x{} scale={}",
            size.x,
            size.y,
            self.engine.cell_size().x,
            self.engine.cell_size().y,
            glyphs.len(),
            span.x,
            span.y,
            self.scale_factor,
        );
        self.cache.last_layout_gen = self.engine.layout_generation();
        self.cache.cached_glyphs = glyphs;
        self.cache.cached_atlas = pixmaps;
        self.cache.cached_images = self.engine.images().unwrap_or_default();
        self.cache.glyph_count = self.cache.cached_glyphs.len();
        self.layout_bottom = needed;
    }

    /// Syncs the engine's selection, clearing it on a buffer switch.
    pub(crate) fn sync_selection(&mut self) {
        let is_fixed_now = self.engine.is_alt() || self.engine.is_main_tui();
        if is_fixed_now != self.was_alt {
            self.was_alt = is_fixed_now;
            self.overlay_dirty = true;
            // Reset the fade so the scrollbar re-appears cleanly on exit.
            self.scroll.alpha = 0.0;
            if !is_fixed_now {
                // Leaving the fixed grid snaps back to the bottom.
                self.scroll.y = 0.0;
                self.scroll.target = 0.0;
                self.scroll.dirty = true;
            }
            self.selection.reset();
        }
        self.engine.set_selection(self.selection.engine_state());
    }

    pub(crate) fn layout_extend(&mut self, size: Vec2) -> bool {
        // Sync the selection first; it bumps the layout generation.
        self.sync_selection();
        let generation = self.engine.layout_generation();
        if generation == self.cache.last_layout_gen {
            return false;
        }
        self.cache.last_layout_gen = generation;
        let screen_h = size.y;
        self.clamp_scroll(screen_h);
        let scroll_physical = self.scroll.y;
        let needed = (scroll_physical + screen_h * 2.0).max(screen_h);
        let GlyphBatch { glyphs, pixmaps } =
            match self.engine.layout(size.x, scroll_physical, scroll_physical + screen_h) {
                Ok(batch) => batch,
                Err(err) => {
                    log::error!(target: "layout", "layout failed: {err}");
                    return false;
                }
            };
        self.cache.cached_glyphs = glyphs;
        self.cache.cached_atlas = pixmaps;
        self.cache.cached_images = self.engine.images().unwrap_or_default();
        self.cache.glyph_count = self.cache.cached_glyphs.len();
        self.layout_bottom = needed;
        true
    }

    /// Returns the effective resize anchor, the engine's preference or the
    /// host's configured anchor.
    pub(crate) fn effective_anchor(&self) -> ScrollAnchor {
        match self.engine.resize_anchor() {
            ScrollAnchor::Auto => self.scroll_anchor,
            a => a,
        }
    }

    /// Re-lays out, updates GPU resources, and redraws.
    pub(crate) fn relayout_and_update(&mut self, gpu: &mut GpuState) {
        // Rebuild the scrollbar thumb; the content/viewport ratio may have
        // changed.
        self.overlay_dirty = true;
        let size = self.inner_size(Vec2::new(self.size.x, self.size.y));
        // Poll before the layout so the SIGWINCH repaint lands in the same
        // frame; stop coalescing when data arrived.
        match self.engine.poll() {
            Ok(true) => {
                self.resize.pending = None;
            }
            Ok(false) => {}
            Err(e) => log::error!("poll failed: {e}"),
        }
        // Refresh the hovered link; scroll/resize/zoom can move content under
        // a stationary cursor.
        self.update_hover_hyperlink();
        // Force layout on resize/scroll.
        self.layout_extend_force(size);
        // Rasterize now so `update_glyphs` gets the complete set this frame; a
        // cold atlas would render the prompt blank.
        if Raster::shared().pending() {
            self.cache.cached_atlas = Vec::new();
            let _ = Raster::shared().drain(1);
            self.layout_extend_force(size);
        }
        let atlas_gen = self.engine.atlas_generation();
        if !self.flush_glyphs(gpu, atlas_gen) {
            return;
        }
        self.state.update_view(gpu, self.size);
        self.request_redraw();
    }

    /// Zooms the font by `delta` logical px.
    pub(crate) fn zoom_font(&mut self, gpu: &mut GpuState, delta: f32) {
        let old = self.engine.font_size();
        let new =
            if delta == 0.0 { self.default_font_size } else { (old + delta).clamp(6.0, 40.0) };
        if (new - old).abs() < 0.01 {
            return;
        }
        self.engine.set_font_size(new);
        // Recompute the grid and SIGWINCH at the viewport's pixel size.
        {
            let size = self.inner_size(Vec2::new(self.size.x, self.size.y));
            self.resize_with_reanchored_selection(|s| {
                s.engine.resize(size);
            });
        }
        // Fade the scrollbar in so an overflowing buffer shows it immediately.
        self.scroll.activity = Timer::now();
        self.relayout_and_update(gpu);
    }

    /// Applies a new window scale factor, deferring the relayout to the
    /// `Resized` event.
    pub(crate) fn set_scale_factor(&mut self, scale_factor: f32) {
        if (self.scale_factor - scale_factor).abs() < f32::EPSILON {
            return;
        }
        self.scale_factor = scale_factor;
        self.engine.set_scale_factor(scale_factor);
    }
}
