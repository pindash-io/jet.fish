// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Frame redraw and GPU upload.

use super::*;

impl TerminalSurface {
    #[fastrace::trace]
    pub(crate) fn redraw_layout(
        &mut self,
        gpu: &mut GpuState,
        clipboard: &mut Option<arboard::Clipboard>,
    ) -> bool {
        let mut dirty = false;

        // Sync the selection first; it bumps the layout generation.
        self.sync_selection();
        // Follow the TUI box before the layout.
        self.follow_tui_box();
        self.apply_requested_resize(gpu);
        self.poll_osc_events(gpu, clipboard);

        // Follow the scroll target directly.
        self.update_scroll();

        log::trace!(target:
            "redraw",
            "framed={} gen={} last_gen={}",
            self.engine.framed_output_active(),
            self.engine.layout_generation(),
            self.cache.last_layout_gen,
        );

        // Framed output: defer the layout so the burst renders as one frame.
        if self.engine.framed_output_active() {
            return true;
        }

        // Focus change: rebuild the overlay. Use the GPU's atlas gen, not the
        // cache's.
        if self.overlay_dirty {
            self.overlay_dirty = false;
            dirty = true;
            let (selection, ui) = self.overlay();
            if ui != self.cache.cached_ui {
                self.cache.cached_ui = ui.clone();
                let atlas_gen = gpu.atlas_gen();
                self.flush_glyphs(gpu, atlas_gen);
            } else {
                // Selection-only change: rebuild just the selection buffer.
                self.state.update_selection_only(gpu, &selection);
            }
        }

        // Pending scroll: relayout once per frame, not per tick
        if self.scroll.dirty {
            self.scroll.dirty = false;
            dirty = true;
            let size = self.inner_size(self.size);
            match self.engine.poll() {
                Ok(true) => {
                    self.resize.pending = None;
                }
                Ok(false) => {}
                Err(e) => log::error!("poll failed: {e}"),
            }
            self.layout_extend_force(size);
            let atlas_gen = self.engine.atlas_generation();
            if !self.flush_glyphs(gpu, atlas_gen) {
                return dirty;
            }
            self.state.update_view(gpu, self.size);
        }

        // Pending resize: relayout once per frame, not per event.
        if self.resize.dirty {
            self.resize.dirty = false;
            dirty = true;
            self.state.update_view(gpu, self.size);
            // Re-layout at the new grid; re-uploading the stale glyphs would
            // flicker.
            let size = self.inner_size(self.size);
            self.layout_extend_force(size);
            let atlas_gen = self.engine.atlas_generation();
            if !self.flush_glyphs(gpu, atlas_gen) {
                return dirty;
            }
            self.cache.last_atlas_gen = atlas_gen;
        }

        // Layout when new PTY data advanced the generation.
        {
            let needs_layout = self.engine.layout_generation() != self.cache.last_layout_gen;
            if needs_layout {
                dirty = true;
                let size = self.inner_size(self.size);
                self.layout_extend_force(size);
                // Rasterize now and re-layout so `update_glyphs` gets the
                // complete set.
                if Raster::shared().pending() {
                    self.cache.cached_atlas = Vec::new();
                    let _ = Raster::shared().drain(1);
                    // Re-probe to pick up the drained glyphs.
                    self.layout_extend_force(size);
                    dirty = true;
                }
                let atlas_gen = self.engine.atlas_generation();
                if !self.flush_glyphs(gpu, atlas_gen) {
                    return dirty;
                }
                self.cache.last_atlas_gen = atlas_gen;
            }

            // Shared atlas changed: re-probe and re-upload even without new PTY
            // data.
            let atlas_gen = self.engine.atlas_generation();
            if atlas_gen != self.cache.last_atlas_gen {
                self.cache.last_atlas_gen = atlas_gen;
                dirty = true;
                let size = self.inner_size(self.size);
                self.layout_extend_force(size);
                if !self.flush_glyphs(gpu, atlas_gen) {
                    return dirty;
                }
            }
        }

        // Idle: stop requesting frames until the next event.
        if dirty && let Some(w) = &gpu.window {
            w.request_redraw();
        }
        dirty
    }

    /// Applies a host-requested resize, `CSI 8;rows;cols t`. Ignored in the
    /// ALT screen and in split views, where the app adapts via SIGWINCH.
    pub(crate) fn apply_requested_resize(&mut self, gpu: &GpuState) {
        let Some(cells) = self.engine.take_requested_resize() else {
            return;
        };
        // Convert cols/rows to pixels at the request boundary.
        let px = (cells.as_vec2() * self.engine.cell_size()).ceil().max(Vec2::ONE);
        let px_w = px.x as u32;
        let px_h = px.y as u32;
        // Only resize a full-window surface; a split adapts via SIGWINCH.
        let is_full_window = self.is_full_window();
        log::debug!(target:
            "resize",
            "resize-request cols={} rows={} px={px_w}x{px_h} full={is_full_window}",
            cells.x,
            cells.y,
        );
        // Ignore the request in the ALT screen; nvim echoes its stale size
        // back.
        let is_alt = self.engine.is_alt();
        if is_full_window
            && !is_alt
            && let Some(win) = &gpu.window
        {
            // macOS returns `None` even when the resize applies; the `Resized`
            // event follows.
            let _ = win.request_surface_size(winit::dpi::PhysicalSize::new(px_w, px_h).into());
        }
    }

    /// Drains the engine's once-per-redraw `OSC` queue, title, cwd, background,
    /// clipboard, notification, cursor and bell.
    pub(crate) fn poll_osc_events(
        &mut self,
        gpu: &GpuState,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        // `OSC` title / clipboard, polled once per redraw
        if let Some(title) = self.engine.take_title() {
            self.window.set_title(&title);
            // Persist for the Dock menu.
            self.title = title;
        }
        // `OSC 7` working directory: show its folder as the titlebar proxy icon.
        if let Some(cwd) = self.engine.cwd()
            && self.cwd.as_deref() != Some(cwd.as_path())
        {
            self.window.set_represented_url(&cwd);
            self.cwd = Some(cwd.to_path_buf());
        }
        // `OSC 11` can change the bg; keep the chrome in lockstep with the grid.
        let engine_bg = self.engine.default_bg();
        if engine_bg != self.bg_color {
            self.bg_color = engine_bg;
            self.state.set_bg(engine_bg);
            if let Some(w) = gpu.window.as_ref() {
                crate::platform::set_background(&**w, engine_bg);
            }
        }
        if let Some(payload) = self.engine.take_clipboard()
            && let Ok(decoded) = bases::Base64::decode(payload.trim_ascii())
        {
            // Strip control characters except tab/lf/cr, as iTerm2 does.
            let sanitized: Vec<u8> = decoded
                .into_iter()
                .filter(|&c| matches!(c, b'\t' | b'\n' | b'\r' | 0x20..))
                .collect();
            if let Some(cb) = clipboard {
                let _ = cb.set_text(String::from_utf8_lossy(&sanitized));
            }
        }
        // `OSC 9` / `OSC 777` desktop notification, polled once per redraw
        if let Some(msg) = self.engine.take_notification() {
            crate::notify(&msg);
        }
        // `OSC 22` mouse cursor icon, polled once per redraw
        if let Some(name) = self.engine.take_mouse_cursor() {
            self.window.set_cursor(crate::utils::cursor::cursor_icon_from_name(&name));
        }
        // `BEL`: request user attention, flash the window
        if self.engine.take_bell() {
            self.window.request_user_attention(winit::window::UserAttentionType::Informational);
        }
    }

    /// Renders the surface's content into the swapchain texture at `rect`. `clear`
    /// is `true` for the first surface of a frame, which clears the shared MSAA;
    /// subsequent surfaces load to preserve the others.
    #[fastrace::trace]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn render_into(
        &mut self,
        gpu: &mut GpuState,
        swapchain_tex: &wgpu::Texture,
        msaa_tex: Option<&wgpu::Texture>,
        rect: Vec4,
        clear: bool,
    ) {
        // Upload this surface's vertices and view uniform right before drawing.
        let atlas_gen = self.engine.atlas_generation();
        if !self.flush_glyphs(gpu, atlas_gen) {
            return;
        }
        let st = &mut self.state;
        st.update_view(gpu, self.size);
        st.render(gpu, swapchain_tex, msaa_tex, rect, clear);
    }
}

impl TerminalSurface {
    /// Rebuilds the glyph and UI vertex buffers from the cached layout, clearing
    /// `cached_atlas`. Returns `false` when the GPU state is not ready yet.
    pub(crate) fn flush_glyphs(&mut self, gpu: &mut GpuState, atlas_gen: u64) -> bool {
        let (selection, ui) = self.overlay();
        let anchor = self.effective_anchor();
        let content_overflows = self.raw_overflows();
        let inner = self.inner_size(self.size);
        let (glyphs, atlas, images) =
            (&self.cache.cached_glyphs, &self.cache.cached_atlas, &self.cache.cached_images);
        let st = &mut self.state;
        st.update_glyphs(
            gpu,
            self.id,
            self.scale_factor,
            glyphs,
            atlas,
            images,
            GlyphFrame {
                scroll_y: self.scroll.y,
                atlas_gen,
                cell_h: self.engine.cell_size().y,
                viewport_cropped: self.engine.viewport_cropped(),
                is_alt: self.engine.is_alt(),
                anchor,
                content_overflows,
                post_tui: self.engine.post_tui(),
                padding: Vec2::new(self.padding.left, self.padding.top),
                inner,
            },
            selection,
            ui,
        );
        self.cache.cached_atlas = Vec::new();
        true
    }

    /// Probes the surface's initial glyphs into the shared raster.
    pub(crate) fn probe_layout(&mut self, config: &wgpu::SurfaceConfiguration) {
        let size = self.inner_size(Vec2::new(config.width as f32, config.height as f32));
        // Initial layout at window width, probes the shared atlas and enqueues any
        // missing glyph runs.
        self.layout_extend(size);
        // Drop the probe's atlas clones before the drain, which needs unique
        // ownership.
        self.cache.cached_atlas = Vec::new();
        let _ = Raster::shared().drain(1);
        self.layout_extend_force(size);
    }

    /// Returns the render params for this surface's view.
    pub(crate) fn globals(&self) -> GlobalsUniform {
        GlobalsUniform { debug: 0, mode: self.mode, ..Default::default() }
    }

    /// Returns the image-atlas extent from the probe's first pixmap.
    pub(crate) fn atlas_size(&self) -> (u32, u32) {
        self.cache
            .cached_atlas
            .first()
            .map_or((512, 512), |p| (p.width() as u32, p.height() as u32))
    }

    /// Attaches the surface's CPU render state and clears the probe caches.
    pub(crate) fn init_render(&mut self, window: Arc<dyn winit::window::Window>, gpu: &GpuState) {
        self.window = Arc::new(WinitHost(window));
        self.state.init_view(gpu);
        self.cache.glyph_count = self.cache.cached_glyphs.len();
        self.cache.cached_glyphs = Arc::new(Vec::new());
        self.cache.cached_atlas = Vec::new();
    }

    /// Returns the vertical grid stretch for the ALT screen, 1.0 elsewhere.
    pub(crate) fn effective_vscale(&self) -> f32 {
        let cell_h = self.engine.cell_size().y.max(1.0);
        let inner_h = self.inner_size(self.size).y;
        jetfish_gpu::alt_grid_vscale(
            inner_h,
            cell_h,
            matches!(self.effective_anchor(), ScrollAnchor::Top),
            self.scroll.y >= cell_h,
        )
    }
}
