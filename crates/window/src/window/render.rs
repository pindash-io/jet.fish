// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Frame presentation and redraw.

use super::*;

impl Window {
    /// Commits the surface with its current content to unblock winit's frame
    /// callback.
    pub(crate) fn present_now(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        // Reconcile the swapchain with the actual window size first: a workspace
        // move resizes the window off-screen while `RedrawRequested` is throttled.
        self.sync_surface_size();
        let win_rect = self.rect();
        let surface = &self.renderer.surface;
        let msaa_tex = self.renderer.msaa_tex.as_ref();
        let f = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => return,
        };
        for (i, s) in self.shell.active_surfaces_mut().enumerate() {
            // Re-layout first: `sync_surface_size` may have resized the grid,
            // but the cached glyphs are still shaped for the old grid.
            s.redraw_layout(&mut self.renderer.gpu, clipboard);
            let r = pixel_rect(s.rect, win_rect);
            s.render_into(&mut self.renderer.gpu, &f.texture, msaa_tex, r, i == 0);
            s.state.needs_render = false;
        }
        if self.shell.active_surfaces().next().is_some() {
            self.renderer.window.pre_present_notify();
            self.renderer.gpu.queue.present(f);
        }
    }

    /// Recovers a stalled redraw, presenting once to re-request the dropped
    /// Wayland frame callback.
    pub(crate) fn recover_stalled_redraw(
        &mut self,
        stall: Duration,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        // Only a focused window is visible; an occluded one would block in
        // `get_current_texture`.
        if !self.is_focused {
            return;
        }
        if self.redraw_queued.get()
            && self.redraw_queued_at.get().is_some_and(|t| t.elapsed() >= stall)
        {
            log::debug!(target: "recover", "stalled redraw recovered");
            self.present_now(clipboard);
            self.redraw_queued_at.set(Some(Instant::now()));
        }
    }

    pub(crate) fn redraw(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        self.redraw_queued.set(false);
        self.redraw_queued_at.set(None);
        // An occluded window must not reach `get_current_texture`, which can
        // block on Wayland.
        if self.is_occluded {
            return;
        }
        let _frame = jetfish_log::TraceFrame::new("redraw");
        // Poll first so the frame renders the latest data, not the pre-poll
        // state.
        self.poll_all();
        // Reconfigure the swapchain before layout so the texture tracks the
        // window; a reconfigured frame must present.
        let surface_resized = self.sync_surface_size();
        let mut any_render = false;
        {
            for s in self.shell.active_surfaces_mut() {
                s.redraw_layout(&mut self.renderer.gpu, clipboard);
                any_render |= s.state.needs_render;
            }
        }
        // Skip the GPU draw when nothing changed, e.g. a debounce keep-alive
        // poll.
        if !any_render {
            return;
        }
        // Coalesce a resize with the child's staged repaint until the child's
        // data arrives or the `about_to_wait` timeout expires.
        let coalesce = self.shell.active_surfaces().any(|s| {
            // Hold the reflowed frame until the child's redraw lands; ends
            // when the child's data bumps the layout generation.
            (s.engine.framed_output_active() || s.engine.is_main_tui() || !surface_resized)
                && s.resize.pending.is_some()
        });
        if coalesce {
            return;
        }
        // A surface mid-frame has stale glyphs; skip the present.
        if self.shell.active_surfaces().any(|s| s.engine.framed_output_active()) {
            return;
        }
        let win_rect = self.rect();
        let msaa_tex = self.renderer.msaa_tex.as_ref();
        // `get_current_texture` blocks until a swapchain frame is free.
        let Some(f) = self.acquire_frame() else {
            return;
        };
        {
            let config = &self.renderer.config;
            log::debug!(target:
                "swap",
                "config={}x{} texture={}x{}",
                config.width,
                config.height,
                f.texture.width(),
                f.texture.height(),
            );
        }
        {
            for (i, s) in self.shell.active_surfaces_mut().enumerate() {
                let r = pixel_rect(s.rect, win_rect);
                s.render_into(&mut self.renderer.gpu, &f.texture, msaa_tex, r, i == 0);
                s.state.needs_render = false;
            }
            if self.shell.active_surfaces().next().is_some() {
                self.renderer.window.pre_present_notify();
                self.renderer.gpu.queue.present(f);
            }
        }
    }

    /// Acquires the next swapchain frame, handling the surface's error
    /// variants. Returns `None` when the frame must be retried or skipped.
    pub(crate) fn acquire_frame(&self) -> Option<wgpu::SurfaceTexture> {
        let surface = &self.renderer.surface;
        let _span = fastrace::local::LocalSpan::enter_with_local_parent("get_current_texture");
        match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => Some(f),
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                log::debug!(target: "redraw", "get_current_texture=Suboptimal");
                drop(f);
                // Use the window-sized config, not the surface's split rect.
                surface.configure(&self.renderer.gpu.device, &self.renderer.config);
                self.renderer.window.request_redraw();
                None
            }
            wgpu::CurrentSurfaceTexture::Timeout => {
                // The swapchain is busy; retry on the next event.
                log::trace!(target: "redraw", "get_current_texture=Timeout");
                self.renderer.window.request_redraw();
                None
            }
            wgpu::CurrentSurfaceTexture::Occluded => {
                // Occluded, so retrying is pointless: `Occluded(false)` re-arms
                // the redraw.
                log::trace!(target: "redraw", "get_current_texture=Occluded");
                None
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                // The underlying surface changed; reconfigure and retry.
                log::debug!(target: "redraw", "get_current_texture=Outdated");
                surface.configure(&self.renderer.gpu.device, &self.renderer.config);
                self.renderer.window.request_redraw();
                None
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                log::debug!(target: "redraw", "get_current_texture=Lost");
                None
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                log::warn!(target: "redraw", "get_current_texture=Validation");
                None
            }
        }
    }
}
