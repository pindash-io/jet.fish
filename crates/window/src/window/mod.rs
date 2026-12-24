// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window, tab, and event-loop management, winit `ApplicationHandler`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use compact_str::CompactString;
use glam::{U16Vec2, UVec2, Vec2, Vec4};
use jetfish_geometry::RectExt;
use jetfish_gpu::pipeline::{GpuContext, GpuSetup, SharedPipeline, create_msaa_tex};
use jetfish_gpu::{GpuState, SharedAtlas, SharedGpu};
use jetfish_protocol::Result;
use muda::dpi::PhysicalSize;
use snafu::{OptionExt, ResultExt};
use winit::window::{
    ImeCapabilities, ImeEnableRequest, ImeHint, ImePurpose, ImeRequest, ImeRequestData,
};

mod config;
mod events;
mod input;
mod render;
mod resize;
mod shell;
mod tab;
mod tabs;

pub(crate) use config::EngineFactory;
pub use config::{RenderConfig, SpawnRequest};
use shell::TabShell;
pub(crate) use tab::{SplitDirection, Tab};

use crate::TerminalSurface;
pub(crate) use crate::app::WindowAction;
use crate::utils::rect::pixel_rect;

/// The idle wake interval for scroll/sync keep-alive and pending debounce.
pub(crate) const IDLE_WAKE: Duration = Duration::from_millis(16);

/// The wake interval while a surface is mid-frame.
pub(crate) const FRAME_WAKE: Duration = Duration::from_millis(4);

/// The cursor/text blink interval, flips the blink phase every ~500 ms.
pub(crate) const BLINK_INTERVAL: Duration = Duration::from_millis(500);

/// The OS window + GPU resources of a [`Window`].
pub(crate) struct Renderer {
    pub(crate) window: Arc<dyn winit::window::Window>,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) msaa_tex: Option<wgpu::Texture>,
    pub(crate) gpu: GpuState,
}

/// A single OS window: a shared surface and one or more tabs.
pub(crate) struct Window {
    pub(crate) id: winit::window::WindowId,
    /// The OS window and GPU resources.
    pub(crate) renderer: Renderer,
    pub(crate) shell: TabShell,
    /// The `presentWithTransaction` flag, enabled during a macOS live resize.
    pub(crate) resizing: bool,
    /// The last `Resized` event.
    pub(crate) resize_at: Option<Instant>,
    /// The window's physical-to-logical pixel scale.
    pub(crate) scale_factor: f32,
    /// The last IME cursor position key `(cell, scroll_lines)`.
    pub(crate) last_ime_cell: Option<(U16Vec2, i64)>,
    /// Whether the IME has been enabled.
    pub(crate) ime_enabled: bool,
    /// The redraw-queued flag, which coalesces `request_redraw`.
    pub(crate) redraw_queued: std::cell::Cell<bool>,
    /// The time the pending redraw was queued.
    redraw_queued_at: std::cell::Cell<Option<Instant>>,
    /// True while the OS reports the window as occluded.
    is_occluded: bool,
    /// True while the window has keyboard focus.
    is_focused: bool,
}

impl Window {
    /// Creates the OS window + shared surface, attaching
    /// `surface` as the first tab.
    pub(crate) fn new(
        el: &dyn winit::event_loop::ActiveEventLoop,
        gpu: &GpuContext,
        mut surface: TerminalSurface,
        shared: &mut Option<SharedGpu>,
        title: Option<&str>,
        class: Option<&str>,
        activation_token: Option<CompactString>,
    ) -> Result<Self> {
        let attrs = window_attrs(&surface, title, class, activation_token.as_deref());
        let w = Arc::<dyn winit::window::Window>::from(
            el.create_window(attrs)
                .whatever_context::<_, jetfish_protocol::Error>("failed to create window")?,
        );
        let id = w.id();
        let scale_factor = reconcile_scale(&*w, &mut surface);
        surface.resize.last_origin_y = w.outer_position().ok().map(|p| p.y);
        crate::platform::set_background(&*w, surface.bg_color);

        let s = gpu
            .instance
            .create_surface(w.clone())
            .whatever_context::<_, jetfish_protocol::Error>("failed to create surface")?;
        crate::platform::configure_surface(&s, surface.bg_color);
        let caps = s.get_capabilities(&gpu.adapter);
        let cfg = surface_config(&caps, w.surface_size())?;
        s.configure(&gpu.device, &cfg);

        let shared_gpu = shared_gpu_or_build(gpu, cfg.format, &surface, shared);
        let renderer = init_renderer(gpu, w, s, &cfg, shared_gpu, &mut surface);

        let mut window = Self {
            id,
            renderer,
            shell: TabShell::new(vec![Tab::new(surface)]),
            scale_factor,
            last_ime_cell: None,
            ime_enabled: false,
            redraw_queued: std::cell::Cell::new(false),
            redraw_queued_at: std::cell::Cell::new(None),
            is_occluded: false,
            is_focused: true,
            resizing: false,
            resize_at: None,
        };
        // The `Resized` event may not be delivered for a fresh window, so size
        // the grid explicitly.
        window.relayout_active();
        // Render the first frame: a second window's glyphs may already be
        // cached, so no PTY wake will arrive.
        window.request_redraw();
        Ok(window)
    }

    /// Returns the window rect `(0, 0, w, h)` in physical px.
    pub(crate) const fn rect(&self) -> Vec4 {
        let c = &self.renderer.config;
        Vec4::new(0.0, 0.0, c.width as f32, c.height as f32)
    }

    pub(crate) fn request_redraw(&self) {
        // An occluded window must not reach `get_current_texture`; this gate
        // is the macOS/X11 safety net.
        if self.is_occluded {
            return;
        }
        // Coalesce: skip the second `request_redraw` this turn.
        if self.redraw_queued.replace(true) {
            return;
        }
        self.redraw_queued_at.set(Some(Instant::now()));
        self.renderer.window.request_redraw();
    }

    /// Polls every surface's engine.
    pub(crate) fn poll_all(&mut self) -> (bool, bool) {
        self.shell.poll_all()
    }
}

/// Builds the winit attributes, applying the title, class, activation token,
/// and the surface's padded preferred size.
fn window_attrs(
    surface: &TerminalSurface,
    title: Option<&str>,
    class: Option<&str>,
    activation_token: Option<&str>,
) -> winit::window::WindowAttributes {
    let mut attrs = crate::platform::window_attributes(
        winit::window::WindowAttributes::default().with_title(title.unwrap_or("Jetfish")),
        class,
        activation_token,
    );
    let mut size = surface.engine.preferred_size();
    if size.x > 0 && size.y > 0 {
        // Add the window padding, logical: physical px around the grid.
        let p = surface.padding;
        let s = surface.scale_factor.max(f32::EPSILON);
        size.x += ((p.left + p.right) * s).round() as u32;
        size.y += ((p.top + p.bottom) * s).round() as u32;
        attrs = attrs.with_surface_size(PhysicalSize::new(size.x, size.y));
    }
    attrs
}

/// Reconciles the surface scale with the window's display, resizing when the
/// window landed on a different monitor than the engine was seeded from.
fn reconcile_scale(window: &dyn winit::window::Window, surface: &mut TerminalSurface) -> f32 {
    let scale_factor = window.scale_factor() as f32;
    if (scale_factor - surface.scale_factor).abs() > f32::EPSILON {
        surface.scale_factor = scale_factor;
        surface.engine.set_scale_factor(scale_factor);
        let size = surface.engine.preferred_size();
        if size.x > 0 && size.y > 0 {
            let _ = window.request_surface_size(PhysicalSize::new(size.x, size.y).into());
        }
    }
    scale_factor
}

/// Picks the format, present mode, and alpha mode, and builds the config.
fn surface_config(
    caps: &wgpu::SurfaceCapabilities,
    size: PhysicalSize<u32>,
) -> Result<wgpu::SurfaceConfiguration> {
    let format = caps
        .formats
        .iter()
        .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
        .copied()
        .or_else(|| caps.formats.first().copied())
        .whatever_context::<_, jetfish_protocol::Error>("no compatible surface format")?;
    // RENDER_ATTACHMENT only: COPY_DST would force a per-drawable readable
    // backing, ~2× the surface memory.
    // Fifo, vsync, is the stable default; Mailbox judders when the frame rate
    // doesn't divide the refresh rate.
    // Opaque: the background is fully opaque; premultiplied alpha flashed black
    // on some compositors.
    Ok(wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: size.width,
        height: size.height,
        present_mode: caps
            .present_modes
            .iter()
            .copied()
            .find(|m| *m == wgpu::PresentMode::Fifo)
            .or_else(|| {
                caps.present_modes.iter().copied().find(|m| *m == wgpu::PresentMode::Mailbox)
            })
            .unwrap_or(wgpu::PresentMode::Immediate),
        alpha_mode: caps
            .alpha_modes
            .iter()
            .copied()
            .find(|m| *m == wgpu::CompositeAlphaMode::Opaque)
            .or_else(|| caps.alpha_modes.first().copied())
            .whatever_context::<_, jetfish_protocol::Error>("no surface alpha mode")?,
        desired_maximum_frame_latency: 2,
        view_formats: vec![],
    })
}

/// Builds the shared pipelines, atlas, and globals on the first window, then
/// clones into the rest.
fn shared_gpu_or_build(
    gpu: &GpuContext,
    format: wgpu::TextureFormat,
    surface: &TerminalSurface,
    shared: &mut Option<SharedGpu>,
) -> SharedGpu {
    if let Some(s) = shared {
        return s.clone();
    }
    let s = SharedGpu {
        pipeline: Arc::new(SharedPipeline::new(&gpu.device, format)),
        atlas: Arc::new(std::sync::Mutex::new(SharedAtlas::empty())),
        globals_buf: jetfish_gpu::pipeline::create_globals_buf(&gpu.device, &surface.globals()),
    };
    *shared = Some(s.clone());
    s
}

/// Probes the surface layout, builds the per-window GPU state, and wires the
/// surface's renderer.
fn init_renderer(
    gpu: &GpuContext,
    window: Arc<dyn winit::window::Window>,
    surface: wgpu::Surface<'static>,
    config: &wgpu::SurfaceConfiguration,
    shared: SharedGpu,
    term: &mut TerminalSurface,
) -> Renderer {
    term.probe_layout(config);
    let (aw, ah) = term.atlas_size();
    let state = GpuState::new(
        GpuSetup { device: &gpu.device, queue: &gpu.queue, window: Some(window.clone()) },
        shared,
        aw,
        ah,
    );
    term.init_render(window.clone(), &state);
    term.rect = Vec4::new(0.0, 0.0, 1.0, 1.0);
    Renderer {
        window,
        surface,
        config: config.clone(),
        msaa_tex: (jetfish_gpu::config::msaa_samples() > 1)
            .then(|| create_msaa_tex(&gpu.device, config.width, config.height, config.format)),
        gpu: state,
    }
}

/// Returns the focused index after removing a window.
#[inline]
pub(crate) const fn focus_after_remove(focused: usize, removed: usize, new_len: usize) -> usize {
    if removed < focused {
        return focused - 1;
    }
    if removed == focused {
        return focused_window_index(focused, new_len);
    }
    focused
}

/// Clamps a window index into `[0, len)`, or `0` when there are no windows.
#[inline]
pub(crate) const fn focused_window_index(focused: usize, len: usize) -> usize {
    let last = len.saturating_sub(1);
    if focused > last { last } else { focused }
}

/// Returns the IME cursor area `(pos, size)` in window physical px.
fn ime_cursor_area(
    cell: U16Vec2,
    cursor_width: u16,
    cell_size: Vec2,
    scroll_lines: i64,
    rect: Vec4,
    pad: Vec2,
    window_size: UVec2,
) -> (Vec2, Vec2) {
    let origin = rect.pos() * window_size.as_vec2();
    let width = cursor_width.max(1) as f32;
    let pos =
        origin + pad + cell_size * (cell.as_vec2() + Vec2::new(width / 2.0, scroll_lines as f32));
    (pos, cell_size)
}

#[cfg(test)]
mod tests {
    //! Shared test stubs for the window module's unit tests, split by concern.

    pub(super) use std::sync::{Arc, Mutex};
    pub(super) use std::time::Instant;

    pub(super) use glam::{U16Vec2, UVec2, Vec2, Vec4};
    pub(super) use jetfish_engine::{
        Display, Engine, Geometry, Host, Input, Lifecycle, Selection, Theme,
    };
    use jetfish_geometry::ScrollAnchor;

    pub(super) use super::{
        SplitDirection, Tab, TabShell, focus_after_remove, focused_window_index, ime_cursor_area,
    };
    pub(super) use crate::utils::rect::{rect_contains, union_rect};
    pub(super) use crate::{RenderConfig, SharedConfig, TerminalSurface};

    mod focus {
        use winit::keyboard::ModifiersState;

        use super::*;

        #[test]
        fn click_focus_uses_last_known_cursor_position() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());
            // After a right-split, the new, right surface is the split base.
            assert_eq!(w.tabs[0].focused, 1);

            // No cursor position known yet: the click must keep the current focus
            // instead of assuming the top-left surface.
            w.cursor_pos = None;
            w.focus_clicked(win_rect());
            assert_eq!(w.tabs[0].focused, 1, "unknown click position keeps the current focus");

            // Cursor on the left half: the click focuses the left surface.
            w.cursor_pos = Some(Vec2::new(200.0, 300.0));
            w.focus_clicked(win_rect());
            assert_eq!(w.tabs[0].focused, 0);
        }

        #[test]
        fn modifiers_propagate_to_all_surfaces() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());

            // Cmd pressed, then released, while the new, right surface is active.
            w.set_modifiers(ModifiersState::META);
            w.set_modifiers(ModifiersState::empty());

            // Click the left pane; its cached modifiers must be empty.
            w.cursor_pos = Some(Vec2::new(200.0, 300.0));
            w.focus_clicked(win_rect());
            assert_eq!(w.modifiers(), ModifiersState::empty());
        }

        #[test]
        fn window_focus_loss_blurs_all_surfaces() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());
            // The active, right surface is focused; the left is not.
            assert!(w.tabs[0].surfaces[1].focused);
            w.blur_all();
            assert!(!w.tabs[0].surfaces[0].focused);
            assert!(!w.tabs[0].surfaces[1].focused);
        }

        #[test]
        fn window_focus_gain_reactivates_active_surface() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());
            w.blur_all();
            assert!(!w.tabs[0].surfaces[1].focused);
            // Regaining focus re-activates only the active, right surface.
            w.reactivate();
            assert!(w.tabs[0].surfaces[1].focused);
            assert!(!w.tabs[0].surfaces[0].focused);
        }

        /// Engine that records `report_focus` and `set_color_scheme` calls, so the
        /// `DEC 1004` and `DEC 2031` wiring is assertable without a window.
        pub(super) struct AppearanceRecorder {
            focus: Arc<Mutex<Vec<bool>>>,
            scheme: Arc<Mutex<Vec<u8>>>,
        }

        crate::stub_rendering!(AppearanceRecorder, 14.0);

        impl Input for AppearanceRecorder {
            fn report_focus(&mut self, focused: bool) {
                self.focus.lock().unwrap().push(focused);
            }
        }

        impl Geometry for AppearanceRecorder {}

        impl Lifecycle for AppearanceRecorder {}

        impl Theme for AppearanceRecorder {
            fn set_color_scheme(&mut self, scheme: u8) {
                self.scheme.lock().unwrap().push(scheme);
            }
        }

        impl Selection for AppearanceRecorder {}
        impl Display for AppearanceRecorder {}
        impl Host for AppearanceRecorder {}

        type FocusCalls = Arc<Mutex<Vec<bool>>>;
        type SchemeCalls = Arc<Mutex<Vec<u8>>>;

        fn appearance_surface() -> (TerminalSurface, FocusCalls, SchemeCalls) {
            let focus = Arc::new(Mutex::new(Vec::new()));
            let scheme = Arc::new(Mutex::new(Vec::new()));
            let shared = SharedConfig {
                scale_factor: 2.0,
                render: RenderConfig::default(),
                scroll_anchor: ScrollAnchor::Bottom,
            };
            let engine = AppearanceRecorder { focus: focus.clone(), scheme: scheme.clone() };
            let surface = TerminalSurface::new(Box::new(engine) as Engine, &shared);
            (surface, focus, scheme)
        }

        #[test]
        fn focus_event_forwards_to_the_engine() {
            let (mut s, focus, _) = appearance_surface();
            s.handle_event(&winit::event::WindowEvent::Focused(true), &mut None);
            s.handle_event(&winit::event::WindowEvent::Focused(false), &mut None);
            assert_eq!(*focus.lock().unwrap(), vec![true, false]);
        }

        #[test]
        fn theme_change_forwards_the_light_and_dark_scheme() {
            let (mut s, _, scheme) = appearance_surface();
            s.handle_event(
                &winit::event::WindowEvent::ThemeChanged(winit::window::Theme::Light),
                &mut None,
            );
            s.handle_event(
                &winit::event::WindowEvent::ThemeChanged(winit::window::Theme::Dark),
                &mut None,
            );
            // Light is 2 and dark is 1, the values `DEC 2031` reports.
            assert_eq!(*scheme.lock().unwrap(), vec![2, 1]);
        }
    }
    mod geometry {
        use super::*;

        #[test]
        fn rect_contains_uses_half_open_edges() {
            let r = Vec4::new(0.0, 0.0, 100.0, 50.0);
            assert!(rect_contains(r, Vec2::new(0.0, 0.0)));
            assert!(rect_contains(r, Vec2::new(99.9, 49.9)));
            // The right/bottom edge belongs to the next split, not this one.
            assert!(!rect_contains(r, Vec2::new(100.0, 25.0)));
            assert!(!rect_contains(r, Vec2::new(50.0, 50.0)));
        }

        #[test]
        fn union_rect_covers_both() {
            let a = Vec4::new(0.0, 0.0, 50.0, 100.0);
            let b = Vec4::new(50.0, 0.0, 50.0, 100.0);
            assert_eq!(union_rect(a, b), Vec4::new(0.0, 0.0, 100.0, 100.0));
        }

        #[test]
        fn focused_window_index_clamps_into_range() {
            // No windows: 0, the spawn path checks `is_empty` separately.
            assert_eq!(focused_window_index(0, 0), 0);
            // Stale focus after a close clamps to the last window.
            assert_eq!(focused_window_index(5, 3), 2);
            // In-range focus is unchanged.
            assert_eq!(focused_window_index(1, 3), 1);
            assert_eq!(focused_window_index(0, 1), 0);
        }

        #[test]
        fn focus_after_remove_shifts_and_clamps() {
            // Closing a window before the focused one shifts focus down.
            assert_eq!(focus_after_remove(2, 0, 2), 1);
            assert_eq!(focus_after_remove(1, 0, 2), 0);
            // Closing the focused window falls to the window in its slot.
            assert_eq!(focus_after_remove(1, 1, 2), 1);
            // Closing the last window, also focused clamps to the new last.
            assert_eq!(focus_after_remove(2, 2, 2), 1);
            // Closing a window after the focused one leaves focus unchanged.
            assert_eq!(focus_after_remove(0, 2, 2), 0);
            assert_eq!(focus_after_remove(0, 1, 2), 0);
        }
    }
    mod ime {
        use super::*;

        #[test]
        fn full_window_centers_the_cursor() {
            // Full window, no padding, no scroll: a 1-cell cursor at (10, 3) with
            // a 8×16 cell centers at (10.5, 3.0) cells.
            let (pos, size) = ime_cursor_area(
                U16Vec2::new(10, 3),
                1,
                Vec2::new(8.0, 16.0),
                0,
                Vec4::new(0.0, 0.0, 1.0, 1.0),
                Vec2::ZERO,
                UVec2::new(800, 600),
            );
            assert_eq!(pos, Vec2::new(84.0, 48.0));
            assert_eq!(size, Vec2::new(8.0, 16.0));
        }

        #[test]
        fn padding_offsets_the_cursor() {
            let (pos, _) = ime_cursor_area(
                U16Vec2::new(0, 0),
                1,
                Vec2::new(8.0, 16.0),
                0,
                Vec4::new(0.0, 0.0, 1.0, 1.0),
                Vec2::new(4.0, 8.0),
                UVec2::new(800, 600),
            );
            assert_eq!(pos, Vec2::new(8.0, 8.0));
        }

        #[test]
        fn split_origin_offsets_by_the_rect() {
            // Right half of a horizontal split: origin.x = 0.5 × 800 = 400.
            let (pos, _) = ime_cursor_area(
                U16Vec2::new(0, 0),
                1,
                Vec2::new(8.0, 16.0),
                0,
                Vec4::new(0.5, 0.0, 0.5, 1.0),
                Vec2::ZERO,
                UVec2::new(800, 600),
            );
            assert_eq!(pos.x, 400.0 + 4.0);
        }

        #[test]
        fn scroll_shifts_the_cursor_down() {
            // Scrolled up 5 lines: the cursor, bottom-anchored moves down 5 rows.
            let (pos, _) = ime_cursor_area(
                U16Vec2::new(0, 20),
                1,
                Vec2::new(8.0, 16.0),
                5,
                Vec4::new(0.0, 0.0, 1.0, 1.0),
                Vec2::ZERO,
                UVec2::new(800, 600),
            );
            assert_eq!(pos.y, (20.0 + 5.0) * 16.0);
        }

        #[test]
        fn wide_cursor_centers_over_both_cells() {
            // A 2-cell cursor at col 4 centers at 4 + 1 × cell width.
            let (pos, _) = ime_cursor_area(
                U16Vec2::new(4, 0),
                2,
                Vec2::new(8.0, 16.0),
                0,
                Vec4::new(0.0, 0.0, 1.0, 1.0),
                Vec2::ZERO,
                UVec2::new(800, 600),
            );
            assert_eq!(pos.x, (4.0 + 1.0) * 8.0);
        }
    }
    mod poll {
        use super::*;

        #[test]
        fn poll_all_drains_every_surface_and_reports_generation_advance() {
            let polls = Arc::new(Mutex::new(0));
            let generation = Arc::new(Mutex::new(0));
            let mut w = TabShell::with_tabs(vec![Tab::new(polling_surface(
                polls.clone(),
                generation.clone(),
                1,
            ))]);
            w.tabs[0].split(
                SplitDirection::Horizontal,
                false,
                polling_surface(polls.clone(), generation.clone(), 1),
            );

            let (pending, needs_redraw) = w.poll_all();

            assert_eq!(*polls.lock().unwrap(), 2, "both surfaces polled");
            assert!(pending, "poll reports data arrived");
            assert!(needs_redraw, "generation advanced → redraw needed");
            assert_eq!(*generation.lock().unwrap(), 2, "each poll advanced the gen");
        }

        #[test]
        fn poll_all_without_data_keeps_the_frame_idle() {
            let polls = Arc::new(Mutex::new(0));
            let generation = Arc::new(Mutex::new(0));
            // `advance: 0` = poll finds nothing, returns `Ok(false)`.
            let mut w = TabShell::with_tabs(vec![Tab::new(polling_surface(
                polls.clone(),
                generation.clone(),
                0,
            ))]);

            let (pending, needs_redraw) = w.poll_all();

            assert_eq!(*polls.lock().unwrap(), 1);
            assert!(!pending, "no data → no keep-alive");
            assert!(!needs_redraw, "generation unchanged → no redraw");
            assert_eq!(*generation.lock().unwrap(), 0);
        }
    }
    mod scroll {
        use super::*;

        #[test]
        fn route_scroll_stays_bound_to_the_owner_surface() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());
            // The right surface started the gesture; hover later moved to the
            // left surface, active is 0. Momentum must still reach the owner.
            let owner = w.tabs[0].surfaces[1].id;
            w.tabs[0].hovered = 0;
            w.scroll_owner = Some(owner);
            let ev = winit::event::WindowEvent::MouseWheel {
                device_id: Some(winit::event::DeviceId::from_raw(0)),
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
                phase: winit::event::TouchPhase::Moved,
                source: winit::event::ScrollSource::Wheel,
            };
            w.route_scroll(&ev);
            assert!(w.tabs[0].surfaces[1].scroll.dirty, "owner got the scroll");
            assert!(!w.tabs[0].surfaces[0].scroll.dirty, "non-owner active surface is untouched");
        }

        #[test]
        fn route_scroll_without_owner_routes_to_active() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());
            w.tabs[0].hovered = 1;
            let ev = winit::event::WindowEvent::MouseWheel {
                device_id: Some(winit::event::DeviceId::from_raw(0)),
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
                phase: winit::event::TouchPhase::Moved,
                source: winit::event::ScrollSource::Wheel,
            };
            w.route_scroll(&ev);
            assert!(w.tabs[0].surfaces[1].scroll.dirty);
            assert!(!w.tabs[0].surfaces[0].scroll.dirty);
        }

        #[test]
        fn discrete_wheel_routes_to_the_hovered_surface_each_time() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());

            let wheel = |w: &mut TabShell| {
                w.route_wheel(&winit::event::WindowEvent::MouseWheel {
                    device_id: Some(winit::event::DeviceId::from_raw(0)),
                    delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
                    phase: winit::event::TouchPhase::Moved,
                    source: winit::event::ScrollSource::Wheel,
                });
            };

            // Hover the right pane and scroll: it reaches the right pane and does
            // not pin a gesture owner, a discrete wheel has no Start/End phase.
            w.tabs[0].hovered = 1;
            wheel(&mut w);
            assert!(w.tabs[0].surfaces[1].scroll.dirty);
            assert!(!w.tabs[0].surfaces[0].scroll.dirty);
            assert!(w.scroll_owner.is_none(), "discrete wheel must not pin a scroll owner");

            // Hover the left pane and scroll again: the discrete wheel must not
            // stay bound to the right pane from the previous wheel.
            for s in &mut w.tabs[0].surfaces {
                s.scroll.dirty = false;
            }
            w.tabs[0].hovered = 0;
            wheel(&mut w);
            assert!(w.tabs[0].surfaces[0].scroll.dirty);
            assert!(!w.tabs[0].surfaces[1].scroll.dirty);
        }

        #[test]
        fn release_clears_the_thumb_drag_on_the_owner_pane() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());

            // A thumb drag started on the left pane; the mouse wandered over the
            // right pane before the release.
            w.tabs[0].surfaces[0].scroll.drag = true;
            w.tabs[0].hovered = 1;

            let ev = winit::event::WindowEvent::PointerButton {
                device_id: Some(winit::event::DeviceId::from_raw(0)),
                state: winit::event::ElementState::Released,
                position: winit::dpi::PhysicalPosition::new(0.0, 0.0),
                primary: true,
                button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
                is_macos_activation_click: false,
            };
            if let Some(s) = w.mouse_surface_mut() {
                s.handle_event(&ev, &mut None);
            }

            assert!(
                !w.tabs[0].surfaces[0].scroll.drag,
                "release cleared the drag on the owner pane"
            );
        }
    }
    mod split {
        use super::*;

        #[test]
        fn split_right_halves_and_focuses_new() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            assert_eq!(tab.surfaces.len(), 2);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0));
            // The new surface becomes the split base.
            assert_eq!(tab.focused, 1);
            assert_eq!(tab.hovered, 1);
        }

        #[test]
        fn split_left_inserts_before() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, true, surface());
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0));
            assert_eq!(tab.focused, 0);
        }

        #[test]
        fn split_down_stacks_vertically() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Vertical, false, surface());
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 1.0, 0.5));
        }

        #[test]
        fn split_twice_creates_a_three_pane_layout() {
            // Right-split, then split the right half vertically: 3 panes.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface()); // [L, R]
            tab.split(SplitDirection::Vertical, false, surface()); // R: top/bottom
            assert_eq!(tab.surfaces.len(), 3);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 0.5));
            assert_eq!(tab.surfaces[2].rect, Vec4::new(0.5, 0.5, 0.5, 0.5));
        }

        #[test]
        fn rects_scales_normalized_to_pixel() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            let mut rects = tab.rects(Vec4::new(0.0, 0.0, 800.0, 600.0));
            assert_eq!(rects.next(), Some(Vec4::new(0.0, 0.0, 400.0, 600.0)));
            assert_eq!(rects.next(), Some(Vec4::new(400.0, 0.0, 400.0, 600.0)));
        }

        #[test]
        fn hover_at_routes_to_surface_under_cursor() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            let win = Vec4::new(0.0, 0.0, 800.0, 600.0);
            tab.hover_at(Vec2::new(200.0, 300.0), win);
            assert_eq!(tab.hovered, 0);
            tab.hover_at(Vec2::new(600.0, 300.0), win);
            assert_eq!(tab.hovered, 1);
        }

        #[test]
        fn hover_at_does_not_switch_the_focused_surface() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            // The new, right surface is the split base + cursor focus.
            assert!(tab.surfaces[1].focused);
            assert!(!tab.surfaces[0].focused);
            // Hovering the left surface routes scroll there, but the cursor
            // stays on the split base.
            tab.hover_at(Vec2::new(200.0, 300.0), Vec4::new(0.0, 0.0, 800.0, 600.0));
            assert_eq!(tab.hovered, 0);
            assert!(!tab.surfaces[0].focused);
            assert!(tab.surfaces[1].focused);
        }

        #[test]
        fn hovered_surface_shows_its_scrollbar() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            let win = Vec4::new(0.0, 0.0, 800.0, 600.0);

            // Hover the left, blurred pane: it becomes the wheel target, so
            // its scrollbar shows even though the cursor stays on the right.
            tab.hover_at(Vec2::new(200.0, 300.0), win);
            assert!(tab.surfaces[0].hovered);
            assert!(!tab.surfaces[1].hovered);

            // Hover back to the right, focused pane: the hover flag flips.
            tab.hover_at(Vec2::new(600.0, 300.0), win);
            assert!(tab.surfaces[1].hovered);
            assert!(!tab.surfaces[0].hovered);
        }

        #[test]
        fn split_deactivates_the_old_surface_and_activates_the_new() {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let mut tab = Tab::new(activated_surface(calls.clone()));
            tab.split(SplitDirection::Horizontal, false, activated_surface(calls.clone()));
            // `Tab::new` activates the first surface; `split` then deactivates
            // the old surface and activates the new one.
            assert_eq!(*calls.lock().unwrap(), vec![true, false, true]);
        }

        #[test]
        fn focus_clicked_sets_the_split_base() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            let win = Vec4::new(0.0, 0.0, 800.0, 600.0);
            tab.focus_clicked(Vec2::new(200.0, 300.0), win);
            assert_eq!(tab.hovered, 0);
            assert_eq!(tab.focused, 0);
        }

        #[test]
        fn close_active_expands_sibling_to_fill() {
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface()); // focused = right
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 1);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 1.0));
        }

        #[test]
        fn close_active_single_surface_returns_true() {
            let mut tab = Tab::new(surface());
            assert!(tab.close_active());
        }

        #[test]
        fn focus_split_cycles_surfaces() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());
            w.tabs[0].split(SplitDirection::Horizontal, false, surface());
            assert_eq!(w.tabs[0].surfaces.len(), 3);
            // After two right-splits, the last new surface is active, index 2.
            assert_eq!(w.tabs[0].hovered, 2);
            w.focus_split(1); // wraps 2: 0
            assert_eq!(w.tabs[0].hovered, 0);
            w.focus_split(1);
            assert_eq!(w.tabs[0].hovered, 1);
            w.focus_split(1);
            assert_eq!(w.tabs[0].hovered, 2);
            w.focus_split(1); // wraps again
            assert_eq!(w.tabs[0].hovered, 0);
            w.focus_split(-1); // wraps backward 0: 2
            assert_eq!(w.tabs[0].hovered, 2);
        }

        #[test]
        fn split_resize_passes_split_view_size_in_all_directions() {
            // Left / right / top / bottom splits must each send the engine, and hence nvim
            // via SIGWINCH, its own view size, never the shared window.
            for (dir, before, expected) in [
                (SplitDirection::Horizontal, true, Vec2::new(400.0, 600.0)), // left
                (SplitDirection::Horizontal, false, Vec2::new(400.0, 600.0)), // right
                (SplitDirection::Vertical, true, Vec2::new(800.0, 300.0)),   // top
                (SplitDirection::Vertical, false, Vec2::new(800.0, 300.0)),  // bottom
            ] {
                let resizes = Arc::new(Mutex::new(Vec::new()));
                let mut tab = Tab::new(surface());
                tab.split(dir, before, recording_surface(resizes.clone()));
                let mut w = TabShell::with_tabs(vec![tab]);
                w.relayout_active(win_rect());
                assert_eq!(*resizes.lock().unwrap(), vec![expected], "dir={dir:?} before={before}");
            }
        }

        /// Closing a pane gives its band to the siblings that shared it.
        ///
        /// Both panes of the split band take the freed space in proportion to their
        /// prior widths, so a `2:1:1` row of panes stays `2:1:1` after the leftmost of
        /// them closes.
        #[test]
        fn close_absorbs_into_the_sibling_band_proportionally() {
            // A top; B C D in a row below.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Vertical, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.focused = 1;
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 3);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 0.5, 0.5));
            assert_eq!(tab.surfaces[2].rect, Vec4::new(0.5, 0.5, 0.5, 0.5));
        }

        #[test]
        fn close_left_of_a_row_expands_every_sibling() {
            // A | B; B | C. Closing A leaves B at 50% and C at 50%.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.focused = 0;
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 2);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0));
        }

        #[test]
        fn close_middle_of_a_row_expands_its_forward_sibling() {
            // A | B; B | C. Closing B gives C the full right half.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.focused = 1;
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 2);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0));
        }

        #[test]
        fn close_right_of_a_row_expands_its_backward_sibling() {
            // A | B; B | C. Closing C gives B the full right half.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.focused = 2;
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 2);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0));
        }

        #[test]
        fn close_nested_pane_focuses_the_split_sibling() {
            // A | B; B on top, C below. Closing B leaves A and C, C taking the full
            // right half.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.split(SplitDirection::Vertical, false, surface());
            tab.focused = 1;
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 2);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0));
            assert_eq!(tab.focused, 1);
        }

        #[test]
        fn close_vertical_pane_keeps_the_vertical_split() {
            // A on top, B below; B left, C right. Closing B leaves A and C stacked.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Vertical, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.focused = 1;
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 2);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 1.0, 0.5));
        }

        #[test]
        fn close_corner_of_a_grid_keeps_the_column() {
            // `2x2` grid. Closing the top-left pane gives the pane beneath it the
            // whole left column instead of flattening the top row.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.focused = 0;
            tab.split(SplitDirection::Vertical, false, surface());
            tab.focused = 2;
            tab.split(SplitDirection::Vertical, false, surface());
            tab.focused = 0;
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 3);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 0.5));
            assert_eq!(tab.surfaces[2].rect, Vec4::new(0.5, 0.5, 0.5, 0.5));
        }

        #[test]
        fn close_deep_band_keeps_the_sibling_width_ratio() {
            // A on top; B C D E in a row below. Closing B leaves C D E sharing the
            // row in their original `2:1:1` ratio.
            let mut tab = Tab::new(surface());
            tab.split(SplitDirection::Vertical, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.split(SplitDirection::Horizontal, false, surface());
            tab.focused = 1;
            assert!(!tab.close_active());
            assert_eq!(tab.surfaces.len(), 4);
            assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5));
            assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 0.5, 0.5));
            assert_eq!(tab.surfaces[2].rect, Vec4::new(0.5, 0.5, 0.25, 0.5));
            assert_eq!(tab.surfaces[3].rect, Vec4::new(0.75, 0.5, 0.25, 0.5));
        }
    }
    mod tabs {
        use super::*;

        #[test]
        fn switch_tab_wraps_around() {
            let mut w = TabShell::with_tabs(vec![
                Tab::new(surface()),
                Tab::new(surface()),
                Tab::new(surface()),
            ]);
            w.switch_tab(1);
            assert_eq!(w.active_idx, 1);
            w.switch_tab(1);
            assert_eq!(w.active_idx, 2);
            w.switch_tab(1); // wraps forward
            assert_eq!(w.active_idx, 0);
            w.switch_tab(-1); // wraps backward
            assert_eq!(w.active_idx, 2);
        }

        #[test]
        fn switch_to_tab_ignores_out_of_range() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
            w.switch_to_tab(1);
            assert_eq!(w.active_idx, 1);
            w.switch_to_tab(99); // out of range: no-op
            assert_eq!(w.active_idx, 1);
        }

        #[test]
        fn close_tab_adjusts_active_index() {
            let mut w = TabShell::with_tabs(vec![
                Tab::new(surface()),
                Tab::new(surface()),
                Tab::new(surface()),
            ]);
            w.active_idx = 2;
            assert!(!w.close_tab());
            assert_eq!(w.tabs.len(), 2);
            assert_eq!(w.active_idx, 1); // clamped down from 2
        }

        #[test]
        fn close_last_tab_returns_true() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface())]);
            assert!(w.close_tab());
        }

        // Tab switch must present immediately, not wait out a stale resize
        // coalesce armed by the switch-time `handle_resize`.

        #[test]
        fn switch_tab_clears_stale_resize_coalescing() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
            w.tabs[1].surfaces[0].resize.pending = Some(Instant::now());
            w.switch_tab(1);
            assert!(w.tabs[1].surfaces[0].resize.pending.is_none());
        }

        #[test]
        fn switch_to_tab_clears_stale_resize_coalescing() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
            w.tabs[1].surfaces[0].resize.pending = Some(Instant::now());
            w.switch_to_tab(1);
            assert!(w.tabs[1].surfaces[0].resize.pending.is_none());
        }

        #[test]
        fn close_tab_clears_stale_resize_coalescing_on_the_new_active_tab() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
            w.active_idx = 0;
            w.tabs[1].surfaces[0].resize.pending = Some(Instant::now());
            assert!(!w.close_tab());
            assert!(w.tabs[0].surfaces[0].resize.pending.is_none());
        }

        #[test]
        fn active_title_reflects_the_focused_surface() {
            let mut w = TabShell::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
            w.tabs[1].surfaces[0].title = "btm".into();
            w.switch_to_tab(1);
            assert_eq!(w.active_title(), "btm");
        }

        #[test]
        fn active_title_falls_back_to_the_default() {
            let w = TabShell::with_tabs(vec![Tab::new(surface())]);
            assert_eq!(w.active_title(), "Jetfish");
        }
    }

    /// `TextEngine` that does nothing.
    ///
    /// Enough to construct a `TerminalSurface` for layout/focus tests without a
    /// GPU or PTY.
    pub(super) struct DummyEngine;
    crate::stub_rendering!(DummyEngine, 14.0);

    impl Input for DummyEngine {}

    impl Geometry for DummyEngine {
        fn full_height(&self) -> f32 {
            1000.0
        }
    }

    impl Lifecycle for DummyEngine {}

    impl Selection for DummyEngine {}

    crate::stub_facets!(DummyEngine);

    pub(super) fn surface() -> TerminalSurface {
        let shared = SharedConfig {
            scale_factor: 2.0,
            render: RenderConfig::default(),
            scroll_anchor: ScrollAnchor::Bottom,
        };
        TerminalSurface::new(Box::new(DummyEngine) as Engine, &shared)
    }

    /// Engine that records `set_activated` calls, for split-focus assertions.
    /// Shared across the surfaces of one test tab, so the recording order follows
    /// `update_focus_flags`' iteration order.
    pub(super) struct ActivatedRecorder {
        calls: Arc<Mutex<Vec<bool>>>,
    }
    crate::stub_rendering!(ActivatedRecorder, 14.0);

    impl Input for ActivatedRecorder {
        fn set_activated(&mut self, activated: bool) {
            self.calls.lock().unwrap().push(activated);
        }
    }

    impl Geometry for ActivatedRecorder {
        fn full_height(&self) -> f32 {
            1000.0
        }
    }

    impl Lifecycle for ActivatedRecorder {}

    impl Selection for ActivatedRecorder {}

    crate::stub_facets!(ActivatedRecorder);

    pub(super) fn activated_surface(calls: Arc<Mutex<Vec<bool>>>) -> TerminalSurface {
        let shared = SharedConfig {
            scale_factor: 2.0,
            render: RenderConfig::default(),
            scroll_anchor: ScrollAnchor::Bottom,
        };
        TerminalSurface::new(Box::new(ActivatedRecorder { calls }) as Engine, &shared)
    }

    impl TabShell {
        pub(super) fn with_tabs(tabs: Vec<Tab>) -> Self {
            Self::new(tabs)
        }
    }

    /// Test window rect, `800x600` physical px.
    pub(super) fn win_rect() -> Vec4 {
        Vec4::new(0.0, 0.0, 800.0, 600.0)
    }

    /// Engine that records `resize` calls, for relayout assertions.
    pub(super) struct RecordingEngine {
        resizes: Arc<Mutex<Vec<Vec2>>>,
    }

    crate::stub_rendering!(RecordingEngine, 14.0);

    impl Input for RecordingEngine {}

    impl Geometry for RecordingEngine {
        fn resize(&mut self, size: Vec2) {
            self.resizes.lock().unwrap().push(size);
        }
    }

    impl Lifecycle for RecordingEngine {}

    impl Selection for RecordingEngine {}

    crate::stub_facets!(RecordingEngine);

    pub(super) fn recording_surface(resizes: Arc<Mutex<Vec<Vec2>>>) -> TerminalSurface {
        let shared = SharedConfig {
            scale_factor: 2.0,
            render: RenderConfig::default(),
            scroll_anchor: ScrollAnchor::Bottom,
        };
        TerminalSurface::new(Box::new(RecordingEngine { resizes }) as Engine, &shared)
    }

    /// Engine whose `poll` advances its layout generation by a caller-controlled
    /// amount: the observable half of the wake-before-redraw fix.
    pub(super) struct PollingEngine {
        polls: Arc<Mutex<usize>>,
        generation: Arc<Mutex<u64>>,
        advance: u64,
    }

    crate::stub_rendering!(PollingEngine, 14.0);

    impl Input for PollingEngine {}

    impl Geometry for PollingEngine {}

    impl Lifecycle for PollingEngine {
        fn poll(&mut self) -> Result<bool, jetfish_protocol::Error> {
            *self.polls.lock().unwrap() += 1;
            *self.generation.lock().unwrap() += self.advance;
            Ok(self.advance > 0)
        }

        fn layout_generation(&self) -> u64 {
            *self.generation.lock().unwrap()
        }
    }

    impl Selection for PollingEngine {}

    crate::stub_facets!(PollingEngine);

    pub(super) fn polling_surface(
        polls: Arc<Mutex<usize>>,
        generation: Arc<Mutex<u64>>,
        advance: u64,
    ) -> TerminalSurface {
        let shared = SharedConfig {
            scale_factor: 2.0,
            render: RenderConfig::default(),
            scroll_anchor: ScrollAnchor::Bottom,
        };
        TerminalSurface::new(
            Box::new(PollingEngine { polls, generation, advance }) as Engine,
            &shared,
        )
    }
}
