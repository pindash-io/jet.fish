// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window, tab, and event-loop management (winit `ApplicationHandler`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use compact_str::CompactString;
use glam::{U16Vec2, UVec2, Vec2, Vec4};
use snafu::{OptionExt, ResultExt};
use winit::window::{
    ImeCapabilities, ImeEnableRequest, ImeHint, ImePurpose, ImeRequest, ImeRequestData,
};

use jetfish_gpu::pipeline::{GpuContext, SharedPipeline, create_msaa_tex};

use crate::TerminalSurface;
use crate::utils::rect::pixel_rect;

/// Idle wake interval for the scroll/sync keep-alive and pending-debounce
/// wake (`Duration::from_millis` is const, so this is a real `Duration`).
const IDLE_WAKE: Duration = Duration::from_millis(16);

/// Wake interval while a surface is mid-frame.
///
/// Short enough for the implicit alt frame's settle to fire between
/// live-resize events.
const FRAME_WAKE: Duration = Duration::from_millis(4);

mod app;
mod config;
mod handler;
mod tab;

pub use app::App;
use app::WindowAction;
pub(crate) use config::EngineFactory;
pub use config::{RenderConfig, SpawnRequest};
pub(crate) use tab::{SplitDirection, Tab};

/// One OS window.
///
/// A shared surface + one or more tabs.
pub(crate) struct Window {
    pub(crate) id: winit::window::WindowId,
    pub(crate) window: Option<Arc<dyn winit::window::Window>>,
    pub(crate) surface: Option<wgpu::Surface<'static>>,
    pub(crate) config: Option<wgpu::SurfaceConfiguration>,
    pub(crate) msaa_tex: Option<wgpu::Texture>,

    pub(crate) tabs: Vec<Tab>,
    pub(crate) active_tab: usize,

    /// The size the swapchain was last configured for (0 = not configured).
    /// Tracked separately from `msaa_tex` because single-sample (no MSAA)
    /// always has `msaa_tex = None`, so it can't serve as the size marker.
    surface_size: UVec2,
    /// macOS live-resize state (presentWithTransaction batching); inert on
    /// other platforms.
    pub(crate) resize: crate::platform::LiveResize,
    pub(crate) shared_pipeline: Option<SharedPipeline>,
    /// The window's physical-to-logical pixel scale (from
    /// `winit::Window::scale_factor()`).
    pub(crate) scale_factor: f32,
    /// Id of the surface that owns the current scroll gesture.
    pub(crate) scroll_owner: Option<u64>,
    /// Last known cursor position in window physical px (`None` until the
    /// first `CursorMoved`/`Touch`). Click focus uses this, since winit's
    /// `MouseInput` carries no position.
    pub(crate) cursor_pos: Option<Vec2>,
    /// Last IME cursor position key `(cell, scroll_lines)`, to avoid
    /// re-sending the Wayland `set_ime_cursor_area` request when the cursor
    /// hasn't moved.
    pub(crate) last_ime_cell: Option<(U16Vec2, i64)>,
    /// Whether the IME has been enabled (the first `Enable` request done).
    pub(crate) ime_enabled: bool,
    /// Coalesces `request_redraw` so a PTY burst renders one frame per
    /// event-loop turn instead of one frame per data chunk (flicker).
    pub(crate) redraw_queued: std::cell::Cell<bool>,
    /// When the currently-pending redraw was queued (for stall recovery).
    redraw_queued_at: std::cell::Cell<Option<Instant>>,
    /// True while the OS reports the window as occluded (e.g. on another
    /// workspace): the redraw path is skipped so `get_current_texture` never
    /// blocks on an occluded Wayland surface.
    is_occluded: bool,
    /// True while the window has keyboard focus. On Wayland this is the only
    /// reliable proxy for "visible": the stall-recovery present is gated on
    /// it so an occluded window never reaches `get_current_texture`.
    is_focused: bool,
}

impl Window {
    /// The active tab's focused surface (mutable).
    ///
    /// The pane whose cursor blinks, and the one that receives keys, paste,
    /// and IME.
    fn focused_surface_mut(&mut self) -> Option<&mut TerminalSurface> {
        let tab = self.tabs.get_mut(self.active_tab)?;
        tab.surfaces.get_mut(tab.focused)
    }

    /// The active tab's hovered surface (mutable).
    fn hovered_surface_mut(&mut self) -> Option<&mut TerminalSurface> {
        let tab = self.tabs.get_mut(self.active_tab)?;
        Some(&mut tab.surfaces[tab.hovered])
    }

    /// The surface owning the current mouse interaction.
    ///
    /// The thumb-drag surface (if any), else the hovered surface. Moves and
    /// the release during a thumb drag must reach the drag owner even when
    /// the mouse has wandered over a neighbouring pane.
    fn mouse_surface_mut(&mut self) -> Option<&mut TerminalSurface> {
        let tab = &mut self.tabs[self.active_tab];
        if let Some(i) = tab.surfaces.iter().position(|s| s.scrollbar_drag) {
            return Some(&mut tab.surfaces[i]);
        }
        Some(&mut tab.surfaces[tab.hovered])
    }

    /// The active tab's focused surface: the pane whose cursor blinks.
    fn focused_surface(&self) -> Option<&TerminalSurface> {
        let tab = self.tabs.get(self.active_tab)?;
        tab.surfaces.get(tab.focused)
    }

    /// The active tab's hovered surface.
    fn hovered_surface(&self) -> Option<&TerminalSurface> {
        let tab = self.tabs.get(self.active_tab)?;
        Some(&tab.surfaces[tab.hovered])
    }

    pub(crate) fn modifiers(&self) -> winit::keyboard::ModifiersState {
        self.tabs
            .get(self.active_tab)
            .and_then(|t| t.surfaces.get(t.hovered))
            .map(|s| s.modifiers)
            .unwrap_or_default()
    }

    pub(crate) const fn rect(&self) -> Vec4 {
        match &self.config {
            Some(c) => Vec4::new(0.0, 0.0, c.width as f32, c.height as f32),
            None => Vec4::ZERO,
        }
    }

    pub(crate) fn request_redraw(&self) {
        // An occluded window must not reach `get_current_texture`: on Wayland
        // it can block waiting for a frame callback that never arrives.
        // winit's Wayland backend already throttles `RedrawRequested` via
        // `wl_surface.frame` callbacks (so occluded surfaces don't redraw);
        // this gate is the macOS/X11 `Occluded` safety net.
        if self.is_occluded {
            return;
        }
        // Coalesce: if a redraw is already queued for this event-loop turn,
        // skip the second `w.request_redraw()`: winit may dispatch each call
        // as a separate `RedrawRequested`, rendering a burst one frame per
        // chunk (which flickers and backs the swapchain up).
        if self.redraw_queued.replace(true) {
            return;
        }
        self.redraw_queued_at.set(Some(Instant::now()));
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// Poll every surface's engine (drain PTY data + run the layout
    /// debounce). Returns `(any_pending, needs_redraw)`: `any_pending` when a
    /// surface still has debounced data (keep the loop alive), `needs_redraw`
    /// when any layout generation advanced (the next redraw re-lays out).
    pub(crate) fn poll_all(&mut self) -> (bool, bool) {
        let mut any_pending = false;
        let mut needs_redraw = false;
        for s in self.tabs.iter_mut().flat_map(|t| t.surfaces.iter_mut()) {
            let gen_before = s.engine.layout_generation();
            let polled = match s.engine.poll() {
                Ok(p) => p,
                Err(e) => {
                    println!("poll failed: {e}");
                    false
                }
            };
            let gen_advanced = s.engine.layout_generation() != gen_before;
            // The child's frame landed when the generation advanced: clear
            // pending so the coalesce presents it. Do not require `polled`: an ALT
            // screen's self-contained sync settles on a later no-data poll, so the
            // bump happens on a poll that returns false (the frozen frame).
            if gen_advanced {
                s.resize_pending = None;
            }
            needs_redraw |= gen_advanced;
            any_pending |= polled;
        }
        (any_pending, needs_redraw)
    }

    /// Creates the OS window + shared surface, attaching `surface` as the first tab.
    pub(crate) fn new(
        el: &dyn winit::event_loop::ActiveEventLoop,
        gpu: &GpuContext,
        mut surface: TerminalSurface,
        title: Option<&str>,
        class: Option<&str>,
        activation_token: Option<CompactString>,
    ) -> Result<Self, jetfish_protocol::Error> {
        let mut attrs = crate::platform::window_attributes(
            winit::window::WindowAttributes::default().with_title(title.unwrap_or("Jetfish")),
            class,
            activation_token.as_deref(),
        );
        let mut size = surface.engine.preferred_size();
        if size.x > 0 && size.y > 0 {
            // Add the window padding (logical → physical px) around the grid.
            let p = surface.padding;
            let s = surface.scale_factor.max(f32::EPSILON);
            size.x += ((p.left + p.right) * s).round() as u32;
            size.y += ((p.top + p.bottom) * s).round() as u32;
            attrs = attrs.with_surface_size(winit::dpi::PhysicalSize::new(size.x, size.y));
        }
        let w = Arc::<dyn winit::window::Window>::from(
            el.create_window(attrs)
                .whatever_context::<_, jetfish_protocol::Error>("failed to create window")?,
        );
        // Native IME (CJK/emoji composition), enabled lazily on the first
        // `position_ime`, which also places the popup. The engine was seeded from
        // the primary monitor's scale factor, but the window may be on another
        // display, so reconcile before the first layout so cells match the DPI.
        // size matches the real DPI.
        let scale_factor = w.scale_factor() as f32;
        if (scale_factor - surface.scale_factor).abs() > f32::EPSILON {
            surface.scale_factor = scale_factor;
            surface.engine.set_scale_factor(scale_factor);
            let size = surface.engine.preferred_size();
            if size.x > 0 && size.y > 0 {
                let _ =
                    w.request_surface_size(winit::dpi::PhysicalSize::new(size.x, size.y).into());
            }
        }
        surface.last_origin_y = w.outer_position().ok().map(|p| p.y);
        crate::platform::set_background(&*w, surface.bg_color);

        let s = gpu
            .instance
            .create_surface(w.clone())
            .whatever_context::<_, jetfish_protocol::Error>("failed to create surface")?;
        crate::platform::configure_surface(&s, surface.bg_color);
        let caps = s.get_capabilities(&gpu.adapter);
        let sz = w.surface_size();
        let fmt = caps
            .formats
            .iter()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .copied()
            .or_else(|| caps.formats.first().copied())
            .whatever_context::<_, jetfish_protocol::Error>(
                "no compatible surface format for the GPU adapter",
            )?;
        // RENDER_ATTACHMENT only: the surface is drawn via a clear render
        // pass, never copied into. Adding COPY_DST would make wgpu set
        // CAMetalLayer.framebufferOnly = false, which forces Metal to keep
        // a private readable backing per drawable (~2× surface GPU memory).
        let cfg = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: fmt,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: sz.width,
            height: sz.height,
            // Fifo (vsync, no tearing, no frame dropping) is the stable
            // terminal default. Mailbox can judder when the frame rate does
            // not divide the refresh rate, so it is only a fallback.
            present_mode: caps
                .present_modes
                .iter()
                .copied()
                .find(|m| *m == wgpu::PresentMode::Fifo)
                .or_else(|| {
                    caps.present_modes
                        .iter()
                        .copied()
                        .find(|m| *m == wgpu::PresentMode::Mailbox)
                })
                .unwrap_or(wgpu::PresentMode::Immediate),
            // Opaque: the terminal background is fully opaque, so there is
            // no need to composite with alpha. A premultiplied alpha mode
            // made the background flash black on some compositors.
            alpha_mode: caps
                .alpha_modes
                .iter()
                .copied()
                .find(|m| *m == wgpu::CompositeAlphaMode::Opaque)
                .or_else(|| caps.alpha_modes.first().copied())
                .whatever_context::<_, jetfish_protocol::Error>(
                    "no surface alpha mode for the GPU adapter",
                )?,
            desired_maximum_frame_latency: 2,
            view_formats: vec![],
        };
        s.configure(&gpu.device, &cfg);

        let pipeline = SharedPipeline::new(&gpu.device, cfg.format);
        surface.init_gpu(gpu, cfg.clone(), w.clone(), &pipeline);
        surface.rect = Vec4::new(0.0, 0.0, 1.0, 1.0);

        let mut window = Self {
            id: w.id(),
            window: Some(w),
            surface: Some(s),
            config: Some(cfg.clone()),
            msaa_tex: (jetfish_gpu::config::msaa_samples() > 1)
                .then(|| create_msaa_tex(&gpu.device, cfg.width, cfg.height, cfg.format)),
            surface_size: UVec2::new(cfg.width, cfg.height),
            shared_pipeline: Some(pipeline),
            tabs: vec![Tab::new(surface)],
            active_tab: 0,
            scale_factor,
            scroll_owner: None,
            cursor_pos: None,
            last_ime_cell: None,
            ime_enabled: false,
            redraw_queued: std::cell::Cell::new(false),
            redraw_queued_at: std::cell::Cell::new(None),
            is_occluded: false,
            is_focused: true,
            resize: crate::platform::LiveResize::default(),
        };
        // Size the grid from the actual window size. The `Resized` event is
        // not guaranteed to be delivered for a freshly created window (and may
        // arrive before the tab is attached), so initialize explicitly:
        // otherwise the terminal keeps the config-default cols×rows.
        window.relayout_active();
        // Render the first frame: the surface may already have its glyphs
        // cached in the shared atlas (e.g. a second window with identical
        // content), so the drain queue is empty and no PTY wake will arrive.
        window.request_redraw();
        Ok(window)
    }

    /// Init a surface's GPU resources against the window's config, window,
    /// and shared pipeline. Returns false (and logs) when the window isn't
    /// created yet.
    fn init_surface_gpu(&self, gpu: &GpuContext, surface: &mut TerminalSurface, who: &str) -> bool {
        let Some(cfg) = self.config.clone() else {
            println!("{who}: window not created");
            return false;
        };
        let Some(w) = self.window.clone() else {
            println!("{who}: window not created");
            return false;
        };
        let Some(pipeline) = self.shared_pipeline.as_ref() else {
            println!("{who}: pipeline not created");
            return false;
        };
        surface.init_gpu(gpu, cfg, w, pipeline);
        true
    }

    pub(crate) fn add_tab(&mut self, gpu: &GpuContext, mut surface: TerminalSurface) {
        if !self.init_surface_gpu(gpu, &mut surface, "add_tab") {
            return;
        }
        surface.rect = Vec4::new(0.0, 0.0, 1.0, 1.0);
        self.tabs.push(Tab::new(surface));
        self.active_tab = self.tabs.len() - 1;
        // Size the new tab's grid from the current window size (same
        // rationale as `create`: no `Resized` event is guaranteed).
        self.relayout_active();
        self.request_redraw();
    }

    pub(crate) fn switch_tab(&mut self, delta: i32) {
        let n = self.tabs.len();
        if n == 0 {
            return;
        }
        self.active_tab = (self.active_tab as i32 + delta).rem_euclid(n as i32) as usize;
        self.activate_tab();
    }

    pub(crate) fn switch_to_tab(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.active_tab = i;
            self.activate_tab();
        }
    }

    /// Common post-switch work.
    ///
    /// Focus flags, force a render, refresh the titlebar, and drop any stale
    /// resize coalescing so the switch presents immediately. The tab's grid
    /// is already current: `relayout_all` resizes every tab on `Resized`.
    fn activate_tab(&mut self) {
        self.tabs[self.active_tab].update_focus_flags();
        self.mark_active_tab_render();
        {
            let tab = &mut self.tabs[self.active_tab];
            for s in &mut tab.surfaces {
                s.resize_pending = None;
            }
        }
        self.sync_title();
        self.request_redraw();
    }

    /// The active tab's focused-surface OSC 0/2 title, or the default.
    fn active_title(&self) -> &str {
        self.tabs
            .get(self.active_tab)
            .and_then(|t| t.surfaces.get(t.focused))
            .map(|s| s.title.as_str())
            .filter(|t| !t.is_empty())
            .unwrap_or("Jetfish")
    }

    /// Refresh the titlebar title + proxy icon from the active tab's
    /// focused surface.
    fn sync_title(&self) {
        let Some(w) = &self.window else { return };
        w.set_title(self.active_title());
        if let Some(cwd) = self
            .tabs
            .get(self.active_tab)
            .and_then(|t| t.surfaces.get(t.focused))
            .and_then(|s| s.cwd.as_deref())
        {
            crate::platform::set_represented_url(&**w, cwd);
        }
    }

    /// Each tab's focused-pane window title (OSC 0/2), for the Dock menu.
    pub(crate) fn tab_titles(&self) -> Vec<String> {
        self.tabs
            .iter()
            .map(|t| {
                t.surfaces
                    .get(t.focused)
                    .map(|s| s.title.clone())
                    .unwrap_or_default()
            })
            .collect()
    }

    /// Force the active tab's surfaces to redraw. Without this, switching
    /// tabs leaves the previous tab's glyphs + terminal images on the
    /// swapchain: `redraw()` skips the GPU pass when every surface reports
    /// `needs_render == false`, and an idle tab's surfaces are exactly that.
    fn mark_active_tab_render(&mut self) {
        for s in &mut self.tabs[self.active_tab].surfaces {
            if let Some(st) = s.state.as_mut() {
                st.needs_render = true;
            }
        }
    }

    /// Remove the active tab. Returns true when no tabs remain (close window).
    pub(crate) fn close_tab(&mut self) -> bool {
        if self.tabs.is_empty() {
            return true;
        }
        self.tabs.remove(self.active_tab);
        self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
        if self.tabs.is_empty() {
            true
        } else {
            self.activate_tab();
            false
        }
    }

    pub(crate) fn add_split(
        &mut self,
        dir: SplitDirection,
        before: bool,
        gpu: &GpuContext,
        mut surface: TerminalSurface,
    ) {
        if !self.init_surface_gpu(gpu, &mut surface, "add_split") {
            return;
        }
        self.tabs[self.active_tab].split(dir, before, surface);
        self.relayout_active();
        self.request_redraw();
    }

    pub(crate) fn relayout_active(&mut self) {
        let win_rect = self.rect();
        self.tabs[self.active_tab].relayout(win_rect);
    }

    /// Relayout every tab's surfaces (a window resize). Each tab is a
    /// full-window view with its own splits, so a window-size change must
    /// reach every surface's engine, otherwise a background tab's shell/nvim
    /// never gets SIGWINCH and redraws at a stale size when switched to.
    pub(crate) fn relayout_all(&mut self) {
        let win_rect = self.rect();
        for tab in &mut self.tabs {
            tab.relayout(win_rect);
        }
    }

    pub(crate) fn focus_split(&mut self, delta: i32) {
        let tab = &mut self.tabs[self.active_tab];
        let n = tab.surfaces.len();
        if n == 0 {
            return;
        }
        tab.hovered = (tab.hovered as i32 + delta).rem_euclid(n as i32) as usize;
        tab.focused = tab.hovered;
        tab.update_focus_flags();
        self.request_redraw();
    }

    /// Remove the focused surface. Returns true when the window has no tabs left.
    pub(crate) fn close_surface(&mut self) -> bool {
        let tab = &mut self.tabs[self.active_tab];
        if tab.close_active() {
            return self.close_tab();
        }
        self.relayout_active();
        self.sync_title();
        self.request_redraw();
        false
    }

    /// Paste the system clipboard into the active surface.
    pub(crate) fn paste(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let Some(s) = self.focused_surface_mut() else {
            return;
        };
        s.paste(clipboard);
        self.request_redraw();
    }

    /// Commit an IME composition into the active surface.
    pub(crate) fn ime_commit(&mut self, text: &str) {
        let Some(s) = self.focused_surface_mut() else {
            return;
        };
        s.engine.handle_paste(text);
        self.request_redraw();
    }

    /// Position the native IME popup at the active surface's cursor cell.
    pub(crate) fn position_ime(&mut self) {
        let Some(w) = self.window.clone() else {
            return;
        };
        let (cell, cursor_width, cell_size, scroll_lines, rect, pad) = {
            let Some(surf) = self.focused_surface() else {
                return;
            };
            let cell_size = surf.engine.cell_size().max(Vec2::ONE);
            (
                surf.engine.cursor_cell(),
                surf.engine.cursor_width(),
                cell_size,
                (surf.scroll_y / cell_size.y).floor() as i64,
                surf.rect,
                surf.pad(),
            )
        };
        // Skip the Wayland `set_ime_cursor_area` request when the cursor cell
        // and scroll line are unchanged: key repeat/hover would otherwise
        // send one request per event during a live-grep pane.
        let key = (cell, scroll_lines);
        if self.ime_enabled && self.last_ime_cell == Some(key) {
            return;
        }
        self.last_ime_cell = Some(key);
        let win = w.surface_size();
        let (x, y, w_px, h_px) = ime_cursor_area(
            cell,
            cursor_width,
            cell_size,
            scroll_lines,
            rect,
            pad,
            UVec2::new(win.width, win.height),
        );
        let pos = winit::dpi::PhysicalPosition::new(x, y);
        let size = winit::dpi::PhysicalSize::new(w_px, h_px);
        let request_data = ImeRequestData::default()
            .with_hint_and_purpose(ImeHint::NONE, ImePurpose::Normal)
            .with_cursor_area(pos.into(), size.into());
        if self.ime_enabled {
            let _ = w.request_ime_update(ImeRequest::Update(request_data));
        } else {
            // The first request must enable the IME (winit disables it by
            // default; `Update` before `Enable` fails with `NotEnabled`).
            let capabilities = ImeCapabilities::new()
                .with_cursor_area()
                .with_hint_and_purpose();
            if let Some(enable) = ImeEnableRequest::new(capabilities, request_data)
                && w.request_ime_update(ImeRequest::Enable(enable)).is_ok()
            {
                self.ime_enabled = true;
            }
        }
    }

    /// Zoom the active surface's font (Cmd+= / Cmd+- / Cmd+0). The surface
    /// re-lays out and requests a redraw itself.
    pub(crate) fn zoom_font(&mut self, delta: f32) {
        let Some(s) = self.focused_surface_mut() else {
            return;
        };
        s.zoom_font(delta);
    }

    /// Copies the active surface's selection (Cmd+C).
    pub(crate) fn copy_selection(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let Some(s) = self.focused_surface_mut() else {
            return;
        };
        s.copy_selection(clipboard);
    }

    /// Copies the active surface's most recent command output.
    pub(crate) fn copy_command_output(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let Some(s) = self.focused_surface_mut() else {
            return;
        };
        if let Some(text) = s.engine.command_output_text()
            && !text.is_empty()
            && let Some(cb) = clipboard
        {
            let _ = cb.set_text(&text);
        }
    }

    /// Close the active surface if its terminal child exited (eof).
    /// Returns true when the window has no tabs left.
    pub(crate) fn close_exited(&mut self) -> bool {
        if self.tabs.is_empty() {
            return true;
        }
        let hovered = self.tabs[self.active_tab].hovered;
        let exited = self.tabs[self.active_tab].surfaces[hovered].engine.exited();
        if exited {
            self.tabs[self.active_tab].focused = hovered;
            return self.close_surface();
        }
        false
    }

    pub(crate) fn resize(&mut self, sz: winit::dpi::PhysicalSize<u32>) {
        // A 0-sized surface (minimized / briefly unmapped while floating)
        // must not reconfigure the swapchain: a 0x0 drawable renders
        // transparent and `sync_surface_size` would pin that stale frame.
        if sz.width == 0 || sz.height == 0 {
            return;
        }
        // Only record the new size here. Reconfiguring the swapchain and
        // recreating the MSAA texture on every `Resized` event makes macOS
        // live-resize flicker (the layer and the MSAA briefly disagree about
        // size). `sync_surface_size` applies the resize once per frame, right
        // before the swapchain acquire in `redraw`.
        if let Some(config) = &mut self.config {
            config.width = sz.width;
            config.height = sz.height;
        }
        self.relayout_all();
        self.request_redraw();
    }

    /// Applies a new window scale factor (the window moved between displays).
    /// Every surface re-derives its cell size and re-lays out; the `Resized`
    /// event that accompanies the scale change reconfigures the swapchain.
    pub(crate) fn set_scale_factor(&mut self, scale_factor: f32) {
        if (self.scale_factor - scale_factor).abs() < f32::EPSILON {
            return;
        }
        self.scale_factor = scale_factor;
        for s in self.tabs.iter_mut().flat_map(|t| t.surfaces.iter_mut()) {
            s.set_scale_factor(scale_factor);
        }
        // Don't relayout or redraw here: the `Resized` event that accompanies
        // the scale change does both, with the correct physical size. Doing it
        // now would use the stale size/scale and render a stretched frame.
    }

    /// Reconfigure the swapchain/MSAA to the current window size, coalesced
    /// into `redraw` so they stay in lockstep with the frame being drawn (a
    /// live resize delivers `Resized` faster than frames). Returns true when
    /// reconfigured to a new size: the caller must not coalesce that frame
    /// (the drawable just resized; skipping the present pins the old frame).
    fn sync_surface_size(&mut self) -> bool {
        // Reconcile with the actual surface size, not just the last
        // `SurfaceResized`: a float/unfloat can resize the surface while the 0×0
        // intermediate is ignored (or winit never delivers the follow-up), which
        // would pin the swapchain at the stale tiled size and render blank.
        // (transparent/blank).
        let mut size_changed = false;
        if let Some(w) = &self.window {
            let actual = w.surface_size();
            if actual.width > 0
                && actual.height > 0
                && let Some(config) = &mut self.config
                && (config.width != actual.width || config.height != actual.height)
            {
                config.width = actual.width;
                config.height = actual.height;
                size_changed = true;
            }
        }
        if size_changed {
            // Resize the engine grid to the new size (the same work
            // `resize()` does when the event is delivered).
            self.relayout_all();
        }
        let Some(config) = self.config.as_ref() else {
            return false;
        };
        let (w, h) = (config.width, config.height);
        // Never configure a 0-sized drawable: it renders transparent and can
        // happen transiently while a window is minimized or floated.
        if w == 0 || h == 0 {
            return false;
        }
        if self.surface_size == UVec2::new(w, h) {
            return false;
        }
        let Some(st) = self
            .tabs
            .first_mut()
            .and_then(|t| t.surfaces.first_mut())
            .and_then(|s| s.state.as_mut())
        else {
            return false;
        };
        if let Some(surface) = &self.surface {
            surface.configure(&st.device, config);
        }
        self.msaa_tex = (jetfish_gpu::config::msaa_samples() > 1)
            .then(|| create_msaa_tex(&st.device, w, h, config.format));
        self.surface_size = UVec2::new(w, h);
        true
    }

    /// Toggle Metal's `presentWithTransaction`.
    ///
    /// On during a live resize (batches the reflow frame with the child's
    /// frame, no A/B flash), off otherwise for immediate presents.
    fn set_resizing(&mut self, resizing: bool) {
        if !self.resize.set(resizing) {
            return;
        }
        #[cfg(target_os = "macos")]
        {
            let Some(config) = self.config.clone() else {
                return;
            };
            // The flag affects presentation behavior and only takes effect after
            // a reconfigure of the swapchain.
            let Some(st) = self
                .tabs
                .first_mut()
                .and_then(|t| t.surfaces.first_mut())
                .and_then(|s| s.state.as_mut())
            else {
                return;
            };

            let Some(surface) = &self.surface else {
                return;
            };

            // SAFETY: `as_hal` is the wgpu-provided safe downcast to the Metal
            // backend; the layer is valid for the surface's lifetime.
            unsafe {
                if let Some(surface) = &self.surface
                    && let Some(hal) = surface.as_hal::<wgpu::hal::api::Metal>()
                {
                    let layer = hal.render_layer().lock();
                    layer.setPresentsWithTransaction(resizing);
                }
            }

            // Turning on is followed by the size-change reconfigure in
            // `sync_surface_size` (the next redraw), which also picks up the
            // layer flag: reconfigure there instead of double-configuring here.
            // Turning off has no size change, so reconfigure now to apply the
            // flag off.
            if resizing {
                return;
            }
            surface.configure(&st.device, &config);
        }
    }

    /// Commit the surface with its current content to unblock winit's frame
    /// callback: a window moved across workspaces can have its pending
    /// `wl_surface.frame` callback dropped by the compositor, which stalls
    /// `RedrawRequested`, and one commit re-fires it. Renders first, since
    /// presenting a fresh swapchain texture would flash black.
    fn present_now(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        log::info!(target: "recover", "present_now (render+commit)");
        // Reconcile the swapchain with the actual window size first: a workspace
        // move resizes the window while `RedrawRequested` is throttled (off-screen),
        // so `redraw()` never ran `sync_surface_size` and presenting would draw at
        // the stale tiled size.
        // floating window.
        self.sync_surface_size();
        let win_rect = self.rect();
        let Some(surface) = self.surface.as_ref() else {
            return;
        };
        let msaa_tex = self.msaa_tex.as_ref();
        let f = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => return,
        };
        for (i, s) in self.tabs[self.active_tab].surfaces.iter_mut().enumerate() {
            // Re-layout before rendering: `sync_surface_size` above may have
            // resized the grid (resize_dirty), but the cached glyphs are
            // still shaped for the old grid. Rendering them as-is pins the
            // stale tiled frame onto the floating window.
            s.redraw_layout(clipboard);
            let r = pixel_rect(s.rect, win_rect);
            s.render_into(&f.texture, msaa_tex, r, i == 0);
            if let Some(st) = s.state.as_mut() {
                st.needs_render = false;
            }
        }
        if let Some(st) = self.tabs[self.active_tab]
            .surfaces
            .first()
            .and_then(|s| s.state.as_ref())
        {
            if let Some(w) = &self.window {
                w.pre_present_notify();
            }
            st.queue.present(f);
        }
    }

    /// A redraw pending past `stall` has likely had its Wayland frame callback
    /// dropped (e.g. the window was moved across workspaces). Present once to
    /// re-request the callback and unblock the throttle.
    pub(crate) fn recover_stalled_redraw(
        &mut self,
        stall: Duration,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        // Only a focused window is guaranteed visible; an occluded window
        // would block in `get_current_texture`.
        if !self.is_focused {
            return;
        }
        if self.redraw_queued.get()
            && self
                .redraw_queued_at
                .get()
                .is_some_and(|t| t.elapsed() >= stall)
        {
            log::info!(target: "recover", "stalled redraw recovered");
            self.present_now(clipboard);
            self.redraw_queued_at.set(Some(Instant::now()));
        }
    }

    pub(crate) fn redraw(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        self.redraw_queued.set(false);
        self.redraw_queued_at.set(None);
        // A redraw already in flight when the window became occluded must
        // not reach `get_current_texture` (it can block on Wayland). The flag
        // is reset above so the next `Occluded(false)` re-arms cleanly.
        if self.is_occluded {
            return;
        }
        let _frame = jetfish_log::TraceFrame::new("redraw");
        // Poll the PTY first so the frame renders the latest data, not the
        // pre-poll state. Otherwise a resize's queued redraw presents the
        // reflowed buffer (the old grid re-wrapped), then the child's frame
        // a pump later: the reflow-vs-settled A/B flicker.
        self.poll_all();
        // Reconfigure the swapchain/MSAA to the recorded size before the
        // layout loop so the surface texture tracks the window and the old
        // frame is never stretched/clipped. A reconfigure means the drawable
        // size changed: that frame must present, not coalesce.
        let surface_resized = self.sync_surface_size();
        let mut any_render = false;
        {
            for s in &mut self.tabs[self.active_tab].surfaces {
                s.redraw_layout(clipboard);
                any_render |= s.state.as_ref().is_some_and(|st| st.needs_render);
            }
        }
        // Nothing changed since the last frame (e.g. a debounce keep-alive
        // poll): skip the GPU draw entirely instead of re-rendering stale
        // glyphs every frame during a PTY burst.
        if !any_render {
            return;
        }
        // Coalesce a resize with the child's staged repaint: skip presenting
        // the reflowed-but-not-redrawn frame until the child's data arrives
        // (or the timeout in `about_to_wait` expires). except when the
        // swapchain was just reconfigured: the drawable resized, so the old
        // frame must not linger pinned.
        let coalesce = self.tabs[self.active_tab].surfaces.iter().any(|s| {
            // Hold the reflowed frame until the child's redraw lands, even
            // across a swapchain reconfigure. `framed_output_active` covers
            // both `?2026` sync and the alt screen's implicit post-resize
            // frame. Ends when the child's data bumps the layout generation,
            // or the `about_to_wait` timeout (main screen only).
            (s.engine.framed_output_active() || s.engine.is_main_tui() || !surface_resized)
                && s.resize_pending.is_some()
        });
        if coalesce {
            return;
        }
        // A surface mid-frame has stale glyphs (the layout frame gate
        // returned early); presenting them at the just-reconfigured size is
        // the flicker. Skip the present; the frame end re-requests the
        // redraw.
        if self.tabs[self.active_tab]
            .surfaces
            .iter()
            .any(|s| s.engine.framed_output_active())
        {
            return;
        }
        let win_rect = self.rect();
        let Some(surface) = self.surface.as_ref() else {
            return;
        };
        let msaa_tex = self.msaa_tex.as_ref();
        // One frame per RedrawRequested: `get_current_texture` blocks until a
        // swapchain frame is free. Suboptimal reconfigures + re-requests.
        let f = {
            let _span = fastrace::local::LocalSpan::enter_with_local_parent("get_current_texture");
            match surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(f) => f,
                wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                    log::trace!(target: "redraw", "get_current_texture=Suboptimal");
                    drop(f);
                    let Some(st) = self.tabs[self.active_tab].surfaces[0].state.as_ref() else {
                        return;
                    };
                    // The swapchain is the window-sized resource; use the
                    // window config (not the surface's split-sized rect).
                    if let Some(config) = &self.config {
                        surface.configure(&st.device, config);
                    }
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                    return;
                }
                wgpu::CurrentSurfaceTexture::Timeout => {
                    // The swapchain is busy; retry on the next event.
                    log::trace!(target: "redraw", "get_current_texture=Timeout");
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                    return;
                }
                wgpu::CurrentSurfaceTexture::Occluded => {
                    // Occluded: do not retry: `Occluded(false)` re-arms the
                    // redraw.
                    log::trace!(target: "redraw", "get_current_texture=Occluded");
                    return;
                }
                wgpu::CurrentSurfaceTexture::Outdated => {
                    // The underlying surface changed; reconfigure and retry.
                    log::trace!(target: "redraw", "get_current_texture=Outdated");
                    let Some(st) = self.tabs[self.active_tab].surfaces[0].state.as_ref() else {
                        return;
                    };
                    if let Some(config) = &self.config {
                        surface.configure(&st.device, config);
                    }
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                    return;
                }
                wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Validation => {
                    log::trace!(target: "redraw", "get_current_texture=Lost/Validation");
                    return;
                }
            }
        };
        if let Some(config) = &self.config {
            log::info!(target:
                "swap",
                "config={}x{} texture={}x{}",
                config.width,
                config.height,
                f.texture.width(),
                f.texture.height(),
            );
        }
        {
            for (i, s) in self.tabs[self.active_tab].surfaces.iter_mut().enumerate() {
                let r = pixel_rect(s.rect, win_rect);
                s.render_into(&f.texture, msaa_tex, r, i == 0);
                if let Some(st) = s.state.as_mut() {
                    st.needs_render = false;
                }
            }
            if let Some(st) = self.tabs[self.active_tab]
                .surfaces
                .first()
                .and_then(|s| s.state.as_ref())
            {
                if let Some(w) = &self.window {
                    w.pre_present_notify();
                }
                st.queue.present(f);
            }
        }
    }

    pub(crate) fn classify(&self, ev: &winit::event::WindowEvent) -> WindowAction {
        match ev {
            winit::event::WindowEvent::CloseRequested => WindowAction::CloseWindow,
            winit::event::WindowEvent::KeyboardInput {
                event:
                    winit::event::KeyEvent {
                        logical_key: winit::keyboard::Key::Character(c),
                        physical_key,
                        state: winit::event::ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                let mods = self.modifiers();
                use winit::keyboard::{KeyCode, PhysicalKey};
                // Bracket keys are matched by physical key: with Shift, `]`
                // becomes `}` on us layouts, which would break Cmd+Shift+[].
                match physical_key {
                    // Paste: Cmd+V (macOS) / Ctrl+Shift+V (Linux/Windows).
                    PhysicalKey::Code(KeyCode::KeyV) if crate::platform::copy_paste_mods(mods) => {
                        WindowAction::Paste
                    }
                    // Copy-command-output comes before Copy: Cmd+Shift+C
                    // (macOS) also satisfies the Cmd+C copy chord. On other
                    // platforms Ctrl+Shift+C is Copy, so the output copy is
                    // bound to Ctrl+Shift+O instead.
                    PhysicalKey::Code(k)
                        if *k == crate::platform::copy_output_key()
                            && crate::platform::copy_output_chord(mods) =>
                    {
                        WindowAction::CopyCommandOutput
                    }
                    // Copy: Cmd+C (macOS) / Ctrl+Shift+C (Linux/Windows).
                    PhysicalKey::Code(KeyCode::KeyC) if crate::platform::copy_paste_mods(mods) => {
                        WindowAction::Copy
                    }
                    // Standard alternates (foot/kitty/ghostty): Ctrl+Insert
                    // copies, Shift+Insert pastes.
                    PhysicalKey::Code(KeyCode::Insert)
                        if mods.control_key() && !mods.shift_key() && !mods.meta_key() =>
                    {
                        WindowAction::Copy
                    }
                    PhysicalKey::Code(KeyCode::Insert)
                        if mods.shift_key() && !mods.control_key() && !mods.meta_key() =>
                    {
                        WindowAction::Paste
                    }
                    // Font zoom: Cmd+= / Cmd+- / Cmd+0 (macOS convention:
                    // `=` is the unshifted `+` key).
                    PhysicalKey::Code(KeyCode::Equal) if mods.meta_key() => WindowAction::ZoomIn,
                    PhysicalKey::Code(KeyCode::Minus) if mods.meta_key() => WindowAction::ZoomOut,
                    PhysicalKey::Code(KeyCode::Digit0) if mods.meta_key() => {
                        WindowAction::ZoomReset
                    }
                    // Scroll to the prompt (Cmd+↓) / scrollback top (Cmd+↑)
                    // the standard terminal jump when scrolled away.
                    PhysicalKey::Code(KeyCode::ArrowDown)
                        if mods.meta_key() && !mods.shift_key() =>
                    {
                        WindowAction::ScrollToPrompt
                    }
                    PhysicalKey::Code(KeyCode::ArrowUp) if mods.meta_key() && !mods.shift_key() => {
                        WindowAction::ScrollToTop
                    }
                    PhysicalKey::Code(KeyCode::BracketRight)
                        if mods.meta_key() && mods.shift_key() =>
                    {
                        WindowAction::NextTab
                    }
                    PhysicalKey::Code(KeyCode::BracketLeft)
                        if mods.meta_key() && mods.shift_key() =>
                    {
                        WindowAction::PrevTab
                    }
                    PhysicalKey::Code(KeyCode::BracketRight) if mods.meta_key() => {
                        WindowAction::NextSplit
                    }
                    PhysicalKey::Code(KeyCode::BracketLeft) if mods.meta_key() => {
                        WindowAction::PrevSplit
                    }
                    _ => match c.as_str() {
                        "n" if mods.meta_key() && !mods.shift_key() => WindowAction::NewWindow,
                        "t" if mods.meta_key() && !mods.shift_key() => WindowAction::NewTab,
                        "w" if mods.meta_key() && mods.alt_key() && mods.shift_key() => {
                            WindowAction::CloseAllWindows
                        }
                        "w" if mods.meta_key() && mods.alt_key() => WindowAction::CloseTab,
                        "w" if mods.meta_key() && !mods.shift_key() => WindowAction::CloseSurface,
                        "w" if mods.meta_key() && mods.shift_key() => WindowAction::CloseWindow,
                        "d" if mods.meta_key() && !mods.shift_key() => WindowAction::SplitRight,
                        "d" if mods.meta_key() && mods.shift_key() => WindowAction::SplitDown,
                        "o" if mods.meta_key() && mods.shift_key() => WindowAction::SplitLeft,
                        "i" if mods.meta_key() && mods.shift_key() => WindowAction::SplitUp,
                        c if mods.meta_key()
                            && !mods.shift_key()
                            && c.len() == 1
                            && c.chars().all(|ch| ch.is_ascii_digit()) =>
                        {
                            WindowAction::SwitchTab(
                                c.parse::<usize>().unwrap_or(1).saturating_sub(1),
                            )
                        }
                        _ => WindowAction::None,
                    },
                }
            }
            winit::event::WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                WindowAction::ImeCommit(text.to_string())
            }
            winit::event::WindowEvent::Ime(winit::event::Ime::Enabled)
            | winit::event::WindowEvent::Ime(winit::event::Ime::Preedit(_, _)) => {
                WindowAction::ImePosition
            }
            _ => WindowAction::None,
        }
    }

    /// Route scroll to the surface under `pos` (physical px).
    pub(crate) fn hover_at(&mut self, pos: Vec2) {
        let win_rect = self.rect();
        self.tabs[self.active_tab].hover_at(pos, win_rect);
    }

    pub(crate) fn handle_event(
        &mut self,
        ev: winit::event::WindowEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        match ev {
            // The mouse leaving the window must not blur the cursor: the
            // window is still focused; only a split-pane focus change or the
            // OS focus loss (`Focused(false)`) changes the cursor.
            winit::event::WindowEvent::PointerLeft { .. } => {}
            winit::event::WindowEvent::PointerEntered { .. } => {
                // The pointer is over the window, so it is definitely visible:
                // a stalled redraw (the Wayland frame callback dropped when the
                // window moved across workspaces) can be recovered safely here,
                // even without focus.
                if self.redraw_queued.get() {
                    self.present_now(clipboard);
                }
                if let Some(s) = self.hovered_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            winit::event::WindowEvent::Focused(true) => {
                // Regaining focus re-activates the active pane: the blur_all
                // on Focused(false) deactivated every pane, so fold the
                // window focus back into the active pane's `activated` flag.
                self.is_focused = true;
                self.tabs[self.active_tab].update_focus_flags();
                // A workspace move can drop the pending frame callback,
                // stalling `RedrawRequested`. Clear the coalesce flag and
                // commit the surface once so the compositor re-fires the
                // callback and the throttle unblocks.
                self.redraw_queued.set(false);
                self.present_now(clipboard);
                self.request_redraw();
                if let Some(s) = self.hovered_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            winit::event::WindowEvent::Focused(false) => {
                self.is_focused = false;
                // The OS window lost focus: fade the scrollbar overlays so
                // they don't linger while another app is frontmost. Still
                // route to the active surface so DEC 1004 focus reporting
                // reaches the child.
                for tab in &mut self.tabs {
                    tab.blur_all();
                }
                self.request_redraw();
                if let Some(s) = self.hovered_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            winit::event::WindowEvent::SurfaceResized(sz) if sz.width > 0 && sz.height > 0 => {
                self.resize.begin();
                self.set_resizing(true);
                self.resize(sz);
            }
            winit::event::WindowEvent::ScaleFactorChanged {
                scale_factor,
                mut surface_size_writer,
            } => {
                // Keep the logical size (and thus the grid) stable across the
                // scale change: request the equivalent physical size for the
                // new scale instead of letting the grid reflow twice (once
                // for the scale, then again for the compositor's resize).
                if let Some(config) = &self.config {
                    let w = config.width as f64 / self.scale_factor as f64 * scale_factor;
                    let h = config.height as f64 / self.scale_factor as f64 * scale_factor;
                    let _ = surface_size_writer.request_surface_size(
                        winit::dpi::PhysicalSize::new(w.round() as u32, h.round() as u32),
                    );
                }
                self.set_scale_factor(scale_factor as f32);
            }
            winit::event::WindowEvent::RedrawRequested => {
                self.redraw(clipboard);
            }
            winit::event::WindowEvent::Occluded(false) => {
                // The window became visible again: re-arm the redraw path
                // that was skipped while occluded, replacing the stale frame.
                self.is_occluded = false;
                self.request_redraw();
            }
            winit::event::WindowEvent::Occluded(true) => {
                // Stop driving redraws for this window while it is occluded.
                // Clear any pending redraw so `Occluded(false)` re-arms from a
                // clean state (`redraw_queued` isn't left stale).
                self.is_occluded = true;
                self.redraw_queued.set(false);
            }
            winit::event::WindowEvent::MouseWheel { delta, phase, .. } => {
                // A trackpad gesture (PixelDelta) binds momentum to the surface that
                // started it, so a focus switch mid-gesture must not redirect it. A
                // discrete wheel (LineDelta) sends a lone `Moved` with no
                // `Started`/`Ended`, so route it to the hovered surface each time.
                let target =
                    self.tabs[self.active_tab].surfaces[self.tabs[self.active_tab].hovered].id;
                match phase {
                    winit::event::TouchPhase::Started => {
                        self.scroll_owner = Some(target);
                        self.route_scroll(&ev);
                    }
                    winit::event::TouchPhase::Moved => {
                        if matches!(delta, winit::event::MouseScrollDelta::PixelDelta(_))
                            && self.scroll_owner.is_none()
                        {
                            self.scroll_owner = Some(target);
                        }
                        self.route_scroll(&ev);
                    }
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                        self.scroll_owner = None;
                    }
                }
            }
            winit::event::WindowEvent::PointerMoved { position, .. } => {
                // Hover-to-focus: route scroll/scrollbar to the surface
                // currently under the mouse. Record the position so the next
                // click can focus the surface that was actually clicked.
                self.cursor_pos = Some(Vec2::new(position.x as f32, position.y as f32));
                self.hover_at(Vec2::new(position.x as f32, position.y as f32));
                self.request_redraw();
                if let Some(s) = self.mouse_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            winit::event::WindowEvent::PointerButton {
                state: winit::event::ElementState::Pressed,
                ..
            } if matches!(
                &ev,
                winit::event::WindowEvent::PointerButton {
                    button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
                    ..
                }
            ) =>
            {
                // Click focuses the surface: it becomes the split base. Use
                // the last known cursor position; before any PointerMoved the
                // position is unknown, so keep the current focus rather than
                // assuming the top-left surface.
                let win_rect = self.rect();
                if let Some(c) = self.cursor_pos {
                    self.tabs[self.active_tab].focus_clicked(c, win_rect);
                }
                self.request_redraw();
                if let Some(s) = self.hovered_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            winit::event::WindowEvent::PointerButton {
                state: winit::event::ElementState::Released,
                ..
            } if matches!(
                &ev,
                winit::event::WindowEvent::PointerButton {
                    button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
                    ..
                }
            ) =>
            {
                // The release must reach the surface that owns the current
                // interaction (a thumb drag or a selection), not the hovered
                // one: releasing over a neighbouring pane would otherwise
                // leave the drag flag set and scroll on the next move.
                if let Some(s) = self.mouse_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            winit::event::WindowEvent::PointerButton {
                state, position, ..
            } => {
                let is_touch = matches!(
                    &ev,
                    winit::event::WindowEvent::PointerButton {
                        button: winit::event::ButtonSource::Touch { .. },
                        ..
                    }
                );
                if is_touch {
                    // Touch taps/drags arrive as pointer events; route them
                    // to the surface under the finger.
                    let x = position.x as f32;
                    let y = position.y as f32;
                    let phase = match state {
                        winit::event::ElementState::Pressed => winit::event::TouchPhase::Started,
                        winit::event::ElementState::Released => winit::event::TouchPhase::Ended,
                    };
                    if state == winit::event::ElementState::Pressed {
                        self.cursor_pos = Some(Vec2::new(x, y));
                        self.hover_at(Vec2::new(x, y));
                    }
                    if let Some(s) = self.hovered_surface_mut() {
                        s.forward_touch(phase, x, y);
                    }
                    self.request_redraw();
                } else if let Some(s) = self.hovered_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            winit::event::WindowEvent::ModifiersChanged(mods) => {
                // Modifiers are window-global but cached per surface for
                // selection and hyperlink logic. Routing the change only to the
                // active surface leaves the others stale: after Cmd+D the left pane
                // still thinks Cmd is held, so a plain `d` re-splits. Propagate to
                // every surface.
                let state = mods.state();
                for s in &mut self.tabs[self.active_tab].surfaces {
                    s.modifiers = state;
                }
                if let Some(s) = self.hovered_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            // Keys and IME follow the cursor's pane; the pointer arms above
            // follow the pointer.
            winit::event::WindowEvent::KeyboardInput { .. } | winit::event::WindowEvent::Ime(_) => {
                if let Some(s) = self.focused_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
            ev => {
                if let Some(s) = self.hovered_surface_mut() {
                    s.handle_event(&ev, clipboard);
                }
            }
        }
    }

    /// Route a wheel event to the surface that owns the current scroll
    /// gesture (if any), else the active surface. Momentum stays bound to the
    /// owner even when hover-to-focus moves `active` elsewhere mid-gesture.
    pub(crate) fn route_scroll(&mut self, ev: &winit::event::WindowEvent) {
        let tab = &mut self.tabs[self.active_tab];
        if let Some(owner) = self.scroll_owner
            && let Some(s) = tab.surfaces.iter_mut().find(|s| s.id == owner)
        {
            s.handle_scroll(ev);
            return;
        }
        tab.surfaces[tab.hovered].handle_scroll(ev);
    }

    /// Jump the active surface's scroll to `target` px from the bottom
    /// (`0` = the prompt; `f32::MAX` clamps to the scrollback top).
    pub(crate) fn scroll_active_to(&mut self, target: f32) {
        let Some(s) = self.hovered_surface_mut() else {
            return;
        };
        s.scroll_to(target);
        self.request_redraw();
    }
}

/// The focus index after removing a window.
///
/// Before-focus closes shift down; the focused close falls to the shifted
/// slot.
#[inline]
fn focus_after_remove(focused: usize, removed: usize, new_len: usize) -> usize {
    if removed < focused {
        return focused - 1;
    }
    if removed == focused {
        return focused_window_index(focused, new_len);
    }
    focused
}

/// Clamp a window index into `[0, len)`; `0` when there are no windows.
#[inline]
fn focused_window_index(focused: usize, len: usize) -> usize {
    focused.min(len.saturating_sub(1))
}

/// The IME cursor area `(x, y, w, h)` in window physical px for a cursor cell.
/// Offsets by the split origin + padding, centers on the cursor width, and
/// shifts down by the scroll line offset.
fn ime_cursor_area(
    cell: U16Vec2,
    cursor_width: u16,
    cell_size: Vec2,
    scroll_lines: i64,
    rect: Vec4,
    pad: Vec2,
    window_size: UVec2,
) -> (f32, f32, f32, f32) {
    let origin = Vec2::new(rect.x, rect.y) * Vec2::new(window_size.x as f32, window_size.y as f32);
    let width = cursor_width.max(1) as f32;
    let x = origin.x + pad.x + (cell.x as f32 + width / 2.0) * cell_size.x;
    let y = origin.y + pad.y + (cell.y as f32 + scroll_lines as f32) * cell_size.y;
    (x, y, cell_size.x, cell_size.y)
}

#[cfg(test)]
#[path = "../../tests/window/mod.rs"]
mod tests;
