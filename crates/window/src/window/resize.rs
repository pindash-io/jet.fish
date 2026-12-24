// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window resize and scale handling.

use super::*;

impl Window {
    pub(crate) fn resize(&mut self, size: PhysicalSize<u32>) {
        // A minimized or briefly-unmapped surface reports `0x0`; reconfiguring
        // the swapchain would pin a stale frame.
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.sync_surface_size();
        // Sizing runs once per frame in `redraw`, via `sync_surface_size`.
        self.request_redraw();
    }

    /// Rewrites each surface's view uniform, matrix, and viewport.
    pub(crate) fn update_surface_views(&mut self) {
        let gpu = &self.renderer.gpu;
        for s in self.shell.active_surfaces_mut() {
            s.state.update_view(gpu, s.size);
        }
    }

    /// Applies a new window scale factor, re-deriving cell sizes and relaying
    /// out every surface.
    pub(crate) fn set_scale_factor(&mut self, scale_factor: f32) {
        if (self.scale_factor - scale_factor).abs() < f32::EPSILON {
            return;
        }
        self.scale_factor = scale_factor;
        for s in self.shell.tabs.iter_mut().flat_map(|t| t.surfaces.iter_mut()) {
            s.set_scale_factor(scale_factor);
        }
        // The accompanying `Resized` event relayouts and redraws at the correct
        // size; doing so here would use the stale scale.
    }

    /// Reconfigures the swapchain and MSAA to the current window size.
    ///
    /// Returns `true` when reconfigured to a new size.
    pub(crate) fn sync_surface_size(&mut self) -> bool {
        // Use the actual surface size: a float/unfloat can report `0x0` and
        // winit may never deliver the follow-up, pinning a stale size.
        let actual = self.renderer.window.surface_size();
        if actual.width == 0 || actual.height == 0 {
            return false;
        }
        if self.renderer.config.width == actual.width
            && self.renderer.config.height == actual.height
        {
            return false;
        }
        self.renderer.config.width = actual.width;
        self.renderer.config.height = actual.height;
        let config = &self.renderer.config;
        let device = &self.renderer.gpu.device;
        self.renderer.surface.configure(device, config);
        if jetfish_gpu::config::msaa_samples() > 1
            && let Some(old_msaa_texture) = self.renderer.msaa_tex.replace(create_msaa_tex(
                device,
                config.width,
                config.height,
                config.format,
            ))
        {
            old_msaa_texture.destroy();
        }
        self.update_surface_views();
        self.shell.relayout_all(self.rect());
        true
    }

    /// Toggles Metal's `presentWithTransaction` for a live resize.
    pub(crate) fn set_resizing(&mut self, resizing: bool) {
        if self.resizing == resizing {
            return;
        }
        self.resizing = resizing;
        crate::platform::set_presents_with_transaction(&self.renderer.surface, resizing);
    }
}
