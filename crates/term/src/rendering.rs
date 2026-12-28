// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Rendering facet impl.
//!
//! Drives the layout pipeline in [`super::layout`] and reports the cell,
//! atlas and blink state.

use std::sync::Arc;

use jetfish_engine::{GlyphBatch, Rendering};
use jetfish_globals::Phase;
use jetfish_layout::RenderScratch;
use jetfish_text::Raster;

use super::layout::{RenderState, ViewGeom};
use super::*;

impl Rendering for CellTerm {
    fn set_selection(&mut self, selection: SelectionState) {
        if self.0.ext.pointer.selection != selection {
            self.0.ext.pointer.selection = selection;
            self.0.ext.shaping.layout_gen = self.0.ext.shaping.layout_gen.wrapping_add(1);
        }
    }

    /// Records the hovered hyperlink, `OSC 8` for the underline decoration;
    /// returns `true` when the link changed.
    fn set_hover_link(&mut self, uri: Option<&str>, abs_line: usize, col: usize) -> bool {
        // The underline is a decoration, not shaping, so only a link or line
        // change re-lays out.
        let changed = if let Some(uri) = uri {
            self.0.ext.pointer.hyperlink.as_deref() != Some(uri)
                || self.0.ext.pointer.abs_line != abs_line
        } else {
            self.0.ext.pointer.hyperlink.is_some()
        };
        // The column is always current; only a link or line change re-lays out.
        self.0.ext.pointer.col = col;
        if changed {
            self.0.ext.pointer.hyperlink = uri.map(str::to_string);
            self.0.ext.pointer.abs_line = abs_line;
            self.0.ext.shaping.layout_gen = self.0.ext.shaping.layout_gen.wrapping_add(1);
        }
        changed
    }

    /// Renders the cell grid into glyph quads and atlas pixmaps.
    #[fastrace::trace]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn layout(
        &mut self,
        width: f32,
        viewport_top: f32,
        viewport_bottom: f32,
    ) -> Result<GlyphBatch> {
        let geom = self.view_geom(viewport_top, viewport_bottom - viewport_top);
        self.0.ext.view.start = geom.first_abs;
        let ViewGeom { cell_h, rows, scroll_lines, first_abs, last_abs, .. } = geom;

        let key = self.layout_key(width, scroll_lines, first_abs, last_abs);
        // The cursor/blink state is the cache slot, not the key.
        let state_idx = self.0.ext.view.activated as usize
            | (Phase::blink_on() as usize) << 1
            | (Phase::cursor_blink_on() as usize) << 2;
        if let Some((cached, glyphs)) = &self.0.ext.shaping.layout_cache[state_idx]
            && *cached == key
        {
            let pm = self.atlas_pixmaps();
            return Ok(GlyphBatch::new(Arc::clone(glyphs), pm));
        }

        let mut glyphs = Vec::new();
        let mut bgs = Vec::new();
        let mut decorations = Vec::new();
        // Pre-reserve to the previous frame's glyph count so a full-viewport
        // relayout doesn't grow them from zero.
        let prev = self.0.ext.shaping.prev_glyph_count;
        glyphs.reserve(prev);
        bgs.reserve(prev / 4);
        decorations.reserve(prev / 8);
        let decor_t = (cell_h * 0.08).clamp(1.0, 2.0);
        let mut had_missing = false;

        // Reuse the per-line scratch buffers; each is cleared by its per-line
        // consumer.
        let scratch = core::mem::take(&mut self.0.ext.shaping.render_scratch);

        {
            let mut state = RenderState {
                glyphs: &mut glyphs,
                bgs: &mut bgs,
                decorations: &mut decorations,
                fg_map: scratch.fg_map,
                bg_map: scratch.bg_map,
                resolved: scratch.resolved,
                cells: scratch.cells,
                spans_builder: scratch.spans_builder,
                had_missing,
            };
            for abs in first_abs..last_abs {
                self.emit_line(&mut state, &geom, abs, decor_t)?;
            }
            had_missing = state.had_missing;
            // Give the scratch back for the next frame.
            let RenderState { fg_map, bg_map, resolved, cells, spans_builder, .. } = state;
            self.0.ext.shaping.render_scratch =
                RenderScratch { fg_map, bg_map, resolved, cells, spans_builder };
        }

        // Bound the shaping cache so unbounded scrollback can't grow it forever.
        self.bound_shaping_caches(rows, first_abs, last_abs);

        self.draw_cursor(&geom, &mut glyphs, &mut bgs, &mut decorations);

        // Backgrounds, glyphs, then decorations; the natural emission order
        // preserves the per-line cell order.
        let mut ordered = bgs;
        // One reserve covers both extends, avoiding two full memcpys per relayout.
        ordered.reserve(glyphs.len() + decorations.len());
        ordered.extend(glyphs);
        ordered.extend(decorations);

        if ordered.len() > 100_000 {
            log::debug!(target: "mem",
                "eng={} layout_glyphs={} lines={} alt={}",
                self.0.id,
                ordered.len(),
                self.0.state.line_count(),
                self.0.state.is_alt(),
            );
        }
        // Don't cache an incomplete layout; the next layout re-probes the warmed
        // atlas.
        self.0.ext.shaping.prev_glyph_count = ordered.len();
        let ordered = Arc::new(ordered);
        if !had_missing {
            self.0.ext.shaping.layout_cache[state_idx] = Some((key, Arc::clone(&ordered)));
        }
        self.0.ext.shaping.first_call = false;
        self.0.ext.shaping.pending_raster = had_missing;
        let pm = self.atlas_pixmaps();
        Ok(GlyphBatch::new(ordered, pm))
    }

    fn images(&self) -> Option<Vec<jetfish_engine::ImageQuad>> {
        let grid = self.0.grid();
        let cell_size = self.0.cell_size();
        let mut quads = Vec::new();
        let db_count = self.db_count() as isize;
        let cell_w = cell_size.x.max(1.0);
        for img in self.0.state.buf.images() {
            let full_line = db_count + img.anchor.y as isize;
            let viewport_row = full_line - self.0.ext.view.start as isize;

            // Cull via the image's own intersection method.
            if !img.intersects_viewport(
                full_line,
                self.0.ext.view.start,
                grid.y as usize,
                grid.x as usize,
                cell_size,
            ) {
                log::debug!(target: "image",
                    "hidden: col={} line={} row={viewport_row} viewport={}x{}",
                    img.anchor.x,
                    img.anchor.y,
                    grid.x,
                    grid.y,
                );
                continue;
            }

            // Exact pixel size: kitty `a=p` c/r box, or the native scale.
            let px = img.display_size(cell_size);
            let (w, h) = (px.x, px.y);

            let quad = jetfish_engine::ImageQuad {
                x: img.anchor.x as f32 * cell_w + img.cell_offset.x as f32,
                y: viewport_row as f32 * cell_size.y + img.cell_offset.y as f32,
                w,
                h,
                width: img.size.x,
                height: img.size.y,
                id: img.id,
                version: img.version,
                z_index: img.z_index,
                pixels: img.pixels.clone(),
            };
            log::debug!(target: "image",
                "visible: id={} kind={:?} col={} row={viewport_row} {:?}x{:?} at=({:.0},{:.0}) z={}",
                img.id,
                img.kind,
                img.anchor.x,
                img.size.x,
                img.size.y,
                quad.x,
                quad.y,
                img.z_index,
            );
            quads.push(quad);
        }
        (!quads.is_empty()).then_some(quads)
    }

    fn set_font_size(&mut self, size: f32) {
        self.0.ext.shaping.font.size = size;
        let scale = self.0.ext.shaping.font.scale_factor;
        let scaled_font_size = size * scale;
        let cw = jetfish_text::FontManager::measure_monospace_advance(
            self.0.ext.shaping.font.family.as_deref(),
            scaled_font_size,
        )
        .max(1.0);
        let ch = jetfish_text::FontManager::measure_natural_line_height(
            self.0.ext.shaping.font.family.as_deref(),
            scaled_font_size,
        )
        .max(1.0);
        self.0.state.set_cell_size(cw.ceil() as usize, ch.ceil() as usize);
        self.0.ext.shaping.first_call = true;
        self.0.ext.shaping.layout_gen = self.0.ext.shaping.layout_gen.wrapping_add(1);
        self.0.ext.clear_layout_cache();
        self.0.ext.shaping.line_layouts.clear();
        self.0.ext.clear_line_glyphs();
    }

    fn set_scale_factor(&mut self, scale: f32) {
        if (self.0.ext.shaping.font.scale_factor - scale).abs() < f32::EPSILON {
            return;
        }
        self.0.ext.shaping.font.scale_factor = scale;
        let size = self.0.ext.shaping.font.size;
        self.set_font_size(size);
    }

    fn font_size(&self) -> f32 {
        self.0.ext.shaping.font.size
    }

    fn cell_size(&self) -> Vec2 {
        self.0.cell_size()
    }

    fn rows(&self) -> usize {
        self.0.grid().y as usize
    }

    fn atlas_generation(&self) -> u64 {
        Raster::shared().generation()
    }

    fn pending_raster(&self) -> bool {
        self.0.ext.shaping.pending_raster
    }

    fn viewport_cropped(&self) -> bool {
        true
    }

    fn toggle_blink(&mut self) -> bool {
        self.0.debounce = jetfish_runtime::Cadence::Interactive;
        Phase::toggle_blink()
    }

    fn toggle_cursor_blink(&mut self) -> bool {
        // The host already flipped the shared phase; this only marks the layout
        // dirty.
        self.0.ext.shaping.layout_gen = self.0.ext.shaping.layout_gen.wrapping_add(1);
        true
    }

    /// `SGR 5` text blink.
    ///
    /// Any main/alt cell span carries the blink flag.
    fn has_blink(&self) -> bool {
        self.0.state.has_blink()
    }

    /// `DEC 12` cursor blink, only while this surface is active.
    fn cursor_blink(&self) -> bool {
        self.0.state.cursor_blink() && self.0.ext.view.activated
    }
}
