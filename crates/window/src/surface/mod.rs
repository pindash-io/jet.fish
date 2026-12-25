// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal surface.
//!
//! Per-window rendering state and `TextEngine` adapter.

use std::sync::Arc;

use compact_str::CompactString;
use glam::{U16Vec2, Vec2, Vec4};
use jetfish_engine::{CellPoint, Engine, GlyphBatch, SelectionKind};
use jetfish_geometry::{RectExt, ScrollAnchor};
use jetfish_gpu::config::{
    MOUSE_DRAG_THRESHOLD_PX, RESIZE_SCROLL_DEBOUNCE, SCROLL_TO_INPUT_DEBOUNCE, SCROLLBAR_FADE_SECS,
    TOUCH_DRAG_THRESHOLD_PX, TOUCH_SCROLL_FACTOR,
};
use jetfish_gpu::pipeline::GlobalsUniform;
use jetfish_gpu::scroll::{Scrollbar, anchored_scroll, snapped_scroll_max};
use jetfish_gpu::{GlyphFrame, GpuState, SurfaceRender};
use jetfish_primitive::Primitive;
use jetfish_text::Raster;

use crate::utils::time::Timer;

mod cache;
use cache::RenderCache;
mod scroll;
use scroll::ScrollState;
mod selection;
use selection::SelectionState;
mod input;
use input::InputState;
mod cell;
mod layout;
mod render;
mod resize;
use resize::ResizeState;

pub(crate) struct SharedConfig {
    pub(crate) scale_factor: f32,
    pub(crate) render: crate::RenderConfig,
    pub(crate) scroll_anchor: ScrollAnchor,
}

/// The selection granularity, single/double/triple click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectionMode {
    /// Single cell.
    Cell,
    /// Whole word, double-click.
    Word,
    /// Whole logical line, triple-click.
    Line,
}

/// The host-window operations a surface needs.
pub(crate) trait WindowHost: Send + Sync {
    fn request_redraw(&self);
    fn surface_size(&self) -> Option<(u32, u32)>;
    fn outer_position(&self) -> Option<(i32, i32)>;
    fn set_title(&self, title: &str);
    fn set_cursor(&self, cursor: winit::cursor::CursorIcon);
    fn set_represented_url(&self, path: &std::path::Path);
    fn request_user_attention(&self, kind: winit::window::UserAttentionType);
}

/// The real winit window host.
pub(crate) struct WinitHost(Arc<dyn winit::window::Window>);

impl WindowHost for WinitHost {
    fn request_redraw(&self) {
        self.0.request_redraw();
    }
    fn surface_size(&self) -> Option<(u32, u32)> {
        let sz = self.0.surface_size();
        Some((sz.width, sz.height))
    }
    fn outer_position(&self) -> Option<(i32, i32)> {
        self.0.outer_position().ok().map(|p| (p.x, p.y))
    }
    fn set_title(&self, title: &str) {
        self.0.set_title(title);
    }
    fn set_cursor(&self, cursor: winit::cursor::CursorIcon) {
        self.0.set_cursor(cursor.into());
    }
    fn set_represented_url(&self, path: &std::path::Path) {
        crate::platform::set_represented_url(self.0.as_ref(), path);
    }
    fn request_user_attention(&self, kind: winit::window::UserAttentionType) {
        self.0.request_user_attention(Some(kind));
    }
}

/// The no-op host for headless tests.
pub(crate) struct NoopHost;

impl WindowHost for NoopHost {
    fn request_redraw(&self) {}
    fn surface_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn outer_position(&self) -> Option<(i32, i32)> {
        None
    }
    fn set_title(&self, _title: &str) {}
    fn set_cursor(&self, _cursor: winit::cursor::CursorIcon) {}
    fn set_represented_url(&self, _path: &std::path::Path) {}
    fn request_user_attention(&self, _kind: winit::window::UserAttentionType) {}
}

/// A terminal surface: engine, GPU state, scroll, and layout.
pub(crate) struct TerminalSurface {
    pub(crate) id: u64,
    pub(crate) engine: Engine,
    /// The font size at launch, `Cmd+0` resets zoom to this.
    pub(crate) default_font_size: f32,
    pub(crate) scale_factor: f32,
    /// The surface's physical size, the split rect extent, set by `handle_resize`.
    pub(crate) size: Vec2,
    /// The host window, redraw requests, `OSC` title/cwd/bg, and sizing.
    pub(crate) window: Arc<dyn WindowHost>,
    /// The layout rect within the window in physical px (x, y, w, h). Full window
    /// for a focused tab. A split cell when multiple surfaces share a tab.
    pub(crate) rect: Vec4,
    /// The `viewport_bottom` value used in the last `layout()` call.
    pub(crate) layout_bottom: f32,
    pub(crate) mode: u32,
    pub(crate) bg_color: [f32; 4],
    pub(crate) padding: jetfish_geometry::Padding,
    pub(crate) scroll_anchor: ScrollAnchor,
    pub(crate) state: SurfaceRender,
    pub(crate) cache: RenderCache,
    pub(crate) scroll: ScrollState,
    pub(crate) selection: SelectionState,
    pub(crate) input: InputState,
    pub(crate) resize: ResizeState,
    /// The last `OSC 0/2` window title, persists after `take_title` consumes it.
    pub(crate) title: CompactString,
    /// The last `OSC 7` working directory, for the titlebar proxy icon.
    pub(crate) cwd: Option<std::path::PathBuf>,
    /// True when this surface is the active, focused one. Blurred surfaces
    /// hide their scrollbar.
    pub(crate) focused: bool,
    /// True when the mouse hovers this surface, the wheel target. Its
    /// scrollbar shows even when a different surface has the cursor.
    pub(crate) hovered: bool,
    /// The overlay-dirty flag, set when focus changed.
    ///
    /// Force a scrollbar overlay rebuild next redraw.
    pub(crate) overlay_dirty: bool,
    /// The last alt-screen state, to hide/show the scrollbar on `?1049h/l`.
    pub(crate) was_alt: bool,
}

impl TerminalSurface {
    pub(crate) fn new(engine: Engine, shared: &SharedConfig) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let last_atlas_gen = engine.atlas_generation();
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            focused: false,
            hovered: false,
            overlay_dirty: false,
            was_alt: engine.is_alt(),
            default_font_size: engine.font_size(),
            engine,
            scale_factor: shared.scale_factor,
            rect: Vec4::new(0.0, 0.0, 1.0, 1.0),
            size: Vec2::ZERO,
            window: Arc::new(NoopHost),
            layout_bottom: 0.0,
            mode: shared.render.mode,
            bg_color: shared.render.bg_color,
            padding: shared.render.padding,
            state: SurfaceRender::create(shared.render.bg_color),
            cache: RenderCache::new(last_atlas_gen),
            scroll_anchor: shared.scroll_anchor,
            title: CompactString::default(),
            cwd: None,
            scroll: ScrollState::new(),
            selection: SelectionState::new(),
            input: InputState::new(),
            resize: ResizeState::new(),
        }
    }

    /// Sets the focus flag, dirtying the overlay on change, and syncs the
    /// engine's `activated` flag.
    pub(crate) fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            self.overlay_dirty = true;
        }
        self.engine.set_activated(focused);
    }

    /// Sets the hover flag, the wheel target.
    pub(crate) const fn set_hovered(&mut self, hovered: bool) {
        if self.hovered != hovered {
            self.hovered = hovered;
            self.overlay_dirty = true;
        }
    }

    /// Queues a redraw on the surface's window.
    pub(crate) fn request_redraw(&self) {
        self.window.request_redraw();
    }
}

/// Converts a window-space cursor position to surface-local coordinates for
/// a normalized split rect.
pub(crate) fn split_local_cursor(window_size: Vec2, rect: Vec4, pos: Vec2) -> Vec2 {
    pos - rect.pos() * window_size
}

/// Returns the overlay scrollbar thumb's left edge in surface coords.
fn scrollbar_thumb_x(surface_width: f32, thumb_w: f32, scale_factor: f32) -> f32 {
    surface_width - thumb_w - jetfish_gpu::config::SCROLLBAR_MARGIN * scale_factor
}

/// Maps a local pixel to a cell, accounting for the sub-cell scroll shift.
pub(crate) fn viewport_cell_at(local: Vec2, cell_size: Vec2, y_shift: f32) -> U16Vec2 {
    let cell_size = cell_size.max(Vec2::ONE);
    let x = (local.x / cell_size.x).floor().max(0.0) as u16;
    let y = ((local.y - y_shift) / cell_size.y).floor().max(0.0) as u16;
    U16Vec2::new(x, y)
}

/// Trims a copied selection, dropping trailing whitespace per line and
/// trailing blank lines.
pub(crate) fn trim_copy(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut out = String::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(line.trim_end_matches([' ', '\t']));
    }
    out
}

/// Returns `true` if a 1003 motion event forwards.
#[inline]
pub(crate) fn motion_cell_changed(last: Option<U16Vec2>, current: U16Vec2) -> bool {
    last != Some(current)
}

/// Returns `true` if a resize changes the cell grid, cols/rows.
#[inline]
fn resize_changes_grid(old_inner: Vec2, new_inner: Vec2, cell: Vec2) -> bool {
    let cell = cell.max(Vec2::ONE);
    (old_inner / cell).max(Vec2::ONE).floor() != (new_inner / cell).max(Vec2::ONE).floor()
}

/// Returns `true` if a cursor-motion event forwards: 1003 every move, 1002
/// only while a button is held, never during a selection drag.
#[inline]
const fn should_forward_motion(
    any_motion: bool,
    button_motion: bool,
    left_held: bool,
    selecting: bool,
) -> bool {
    (any_motion || (button_motion && left_held)) && !selecting
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use glam::{U16Vec2, Vec2, Vec4};
    use jetfish_engine::{
        CellPoint, Display, Engine, Geometry, GlyphBatch, Host, Input, Lifecycle, Rendering,
        Selection, SelectionKind, Theme,
    };
    use jetfish_geometry::ScrollAnchor;
    use jetfish_gpu::{alt_grid_vscale, grid_vscale};
    use jetfish_primitive::{GlyphKind, GlyphPrimitive, Primitive};
    use winit::keyboard::ModifiersState;

    use super::{
        SelectionMode, motion_cell_changed, resize_changes_grid, scrollbar_thumb_x,
        should_forward_motion, split_local_cursor, trim_copy, viewport_cell_at,
    };
    use crate::RenderConfig;

    #[test]
    fn wheel_button_prefers_horizontal_and_maps_direction() {
        // Horizontal wins; macOS maps positive x to wheel-left.
        assert_eq!(
            super::TerminalSurface::wheel_button(1.0, 0.5),
            Some(crate::MouseButton::WheelLeft)
        );
        assert_eq!(
            super::TerminalSurface::wheel_button(-1.0, 0.5),
            Some(crate::MouseButton::WheelRight)
        );
        assert_eq!(
            super::TerminalSurface::wheel_button(0.0, 1.0),
            Some(crate::MouseButton::WheelUp)
        );
        assert_eq!(
            super::TerminalSurface::wheel_button(0.0, -1.0),
            Some(crate::MouseButton::WheelDown)
        );
        assert_eq!(super::TerminalSurface::wheel_button(0.0, 0.0), None);
    }

    #[test]
    fn trim_copy_trims_trailing_whitespace_and_blank_lines() {
        assert_eq!(trim_copy("hello  \n  world\t\n\n"), "hello\n  world");
        assert_eq!(trim_copy("a\nb"), "a\nb");
        assert_eq!(trim_copy("   \n"), "");
    }

    #[test]
    fn scrollbar_thumb_clamps_to_viewport_when_shorter_than_min() {
        // A very short viewport's thumb fills the whole track (no min>max panic).
        let viewport = Vec2::new(1330.0, 26.0);
        let sb = jetfish_gpu::scroll::Scrollbar::new(viewport, 1000.0, 0.0, 60.0, 1.0).unwrap();
        assert_eq!(sb.thumb.size.y, viewport.y);
        assert_eq!(sb.track.size.y, 0.0);

        // The thumb is `rows/total`, not the raw px fraction.
        let viewport = Vec2::new(1330.0, 400.0);
        let sb = jetfish_gpu::scroll::Scrollbar::new(viewport, 1000.0, 0.0, 60.0, 1.0).unwrap();
        assert_eq!(sb.thumb.size.y, 150.0); // 6 rows / 16 lines * 400
        let sb = jetfish_gpu::scroll::Scrollbar::new(viewport, 100_000.0, 0.0, 60.0, 1.0).unwrap();
        assert_eq!(sb.thumb.size.y, jetfish_gpu::config::SCROLLBAR_MIN_THUMB);
    }

    #[test]
    fn scrollbar_thumb_stays_pinned_when_rows_step_on_resize() {
        // The thumb stays pinned when `rows` steps on a height resize.
        let cell = 36.0;
        let content_h = 42.0 * cell; // 42 lines
        // A pinned top line: view_start = 42 - scroll_lines - rows = 7.
        let a = jetfish_gpu::scroll::Scrollbar::new(
            Vec2::new(1360.0, 900.0),
            content_h,
            360.0,
            cell,
            1.0,
        )
        .unwrap();
        let b = jetfish_gpu::scroll::Scrollbar::new(
            Vec2::new(1360.0, 894.0),
            content_h,
            396.0,
            cell,
            1.0,
        )
        .unwrap();
        // The thumb top is `view_start / total * viewport`: pinned.
        let expected_a = 7.0 / 42.0 * 900.0;
        let expected_b = 7.0 / 42.0 * 894.0;
        assert!((a.thumb.pos.y - expected_a).abs() < 0.001, "a={}", a.thumb.pos.y);
        assert!((b.thumb.pos.y - expected_b).abs() < 0.001, "b={}", b.thumb.pos.y);
        // The two thumb tops differ only by the viewport's own height change.
        assert!((a.thumb.pos.y - b.thumb.pos.y).abs() < 2.0);
    }

    #[test]
    fn motion_forwarding_gates_on_mouse_modes() {
        // `DEC 1003` forwards every move, even hover without a button.
        assert!(should_forward_motion(true, false, false, false));
        assert!(should_forward_motion(true, false, true, false));
        // `DEC 1002` forwards only while a button is held.
        assert!(should_forward_motion(false, true, true, false));
        assert!(!should_forward_motion(false, true, false, false));
        // No mouse motion tracking: never forward.
        assert!(!should_forward_motion(false, false, true, false));
        assert!(!should_forward_motion(false, false, false, false));
        // A local selection drag suppresses forwarding even in any-motion.
        assert!(!should_forward_motion(true, false, true, true));
        assert!(!should_forward_motion(false, true, true, true));
    }

    #[test]
    fn motion_dedup_forwards_only_on_cell_change() {
        let cell = |x, y| U16Vec2::new(x, y);
        // The first motion event always forwards, no previous cell.
        assert!(motion_cell_changed(None, cell(5, 3)));
        // Sub-cell jitter maps to the same cell, not forwarded.
        assert!(!motion_cell_changed(Some(cell(5, 3)), cell(5, 3)));
        // Crossing a cell boundary forwards again.
        assert!(motion_cell_changed(Some(cell(5, 3)), cell(6, 3)));
        assert!(motion_cell_changed(Some(cell(5, 3)), cell(5, 4)));
        assert!(motion_cell_changed(Some(cell(5, 3)), cell(4, 3)));
    }

    /// One forwarded mouse event: button, column, row, pressed.
    type MouseEvent = (vtty::MouseButton, u16, u16, bool);

    /// Recorder's shared event log.
    type MouseLog = std::rc::Rc<std::cell::RefCell<Vec<MouseEvent>>>;

    /// TextEngine reporting `DEC 1002` and every forwarded mouse event.
    struct MouseRecorder {
        cell: Vec2,
        rows: usize,
        events: MouseLog,
    }

    impl Rendering for MouseRecorder {
        fn layout(&mut self, _w: f32, _t: f32, _b: f32) -> jetfish_protocol::Result<GlyphBatch> {
            Ok(GlyphBatch::new(Arc::new(Vec::new()), Vec::new()))
        }
        fn set_font_size(&mut self, _size: f32) {}
        fn font_size(&self) -> f32 {
            14.0
        }
        fn cell_size(&self) -> Vec2 {
            self.cell
        }
        fn rows(&self) -> usize {
            self.rows
        }
    }

    impl Input for MouseRecorder {
        fn mouse_mode(&self) -> u16 {
            1002
        }
        fn handle_mouse(&mut self, button: vtty::MouseButton, x: u16, y: u16, pressed: bool) {
            self.events.borrow_mut().push((button, x, y, pressed));
        }
    }

    impl Geometry for MouseRecorder {}
    impl Lifecycle for MouseRecorder {}
    impl Selection for MouseRecorder {}

    crate::stub_facets!(MouseRecorder);

    fn mouse_recorder_surface(events: MouseLog) -> super::TerminalSurface {
        // handle_resize arms the global flag, suppressing forwarding.
        jetfish_globals::Phase::set_resizing(false);
        super::TerminalSurface::new(
            Box::new(MouseRecorder { cell: Vec2::new(9.0, 18.0), rows: 24, events }) as Engine,
            &super::SharedConfig {
                scale_factor: 1.0,
                render: RenderConfig::default(),
                scroll_anchor: ScrollAnchor::Bottom,
            },
        )
    }

    fn pointer_moved(x: f64, y: f64) -> winit::event::WindowEvent {
        winit::event::WindowEvent::PointerMoved {
            device_id: Some(winit::event::DeviceId::from_raw(0)),
            position: winit::dpi::PhysicalPosition::new(x, y),
            primary: true,
            source: winit::event::PointerSource::Mouse,
        }
    }

    #[test]
    fn stationary_click_forwards_the_press_but_no_drag_motion() {
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut s = mouse_recorder_surface(events.clone());
        s.input.cursor = Vec2::new(9.0, 18.0); // cell (1,1)
        jetfish_globals::Phase::set_resizing(false);
        s.handle_event(&left_press(), &mut None);
        // A sub-cell jitter between press and release stays in cell (1,1).
        jetfish_globals::Phase::set_resizing(false);
        s.handle_event(&pointer_moved(9.9, 18.9), &mut None);
        assert_eq!(
            *events.borrow(),
            vec![(vtty::MouseButton::Left, 1, 1, true)],
            "a stationary click must not forward a drag motion"
        );
    }

    #[test]
    fn drag_across_a_cell_boundary_forwards_motion() {
        let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut s = mouse_recorder_surface(events.clone());
        s.input.cursor = Vec2::new(9.0, 18.0); // cell (1,1)
        jetfish_globals::Phase::set_resizing(false);
        s.handle_event(&left_press(), &mut None);
        jetfish_globals::Phase::set_resizing(false);
        s.handle_event(&pointer_moved(18.0, 18.0), &mut None); // cell (2,1)
        assert_eq!(
            *events.borrow(),
            vec![(vtty::MouseButton::Left, 1, 1, true), (vtty::MouseButton::Motion, 2, 1, true),],
            "a real drag must forward the motion"
        );
    }

    #[test]
    fn cell_at_floors_sub_cell_pixel_jitter_to_the_same_cell() {
        // cell_at floors pixel:cell; 1px jitter never changes the cell.
        let cell = |p: Vec2| (p / Vec2::new(9.0, 18.0)).floor().max(Vec2::ZERO).as_u16vec2();
        let at = |x: f32, y: f32| cell(Vec2::new(x, y));
        assert_eq!(at(20.0, 40.0), at(20.9, 40.9)); // same cell
        assert_eq!(at(20.0, 40.0), U16Vec2::new(2, 2));
        assert_ne!(at(20.0, 40.0), at(27.0, 40.0)); // crossed x boundary
        assert_ne!(at(20.0, 40.0), at(20.0, 54.0)); // crossed y boundary
    }

    #[test]
    fn viewport_cell_at_shifts_for_sub_cell_scroll() {
        // scrolled 4px: a click in the top 4px maps to the row above.
        let cell = |x: f32, y: f32| viewport_cell_at(Vec2::new(x, y), Vec2::new(9.0, 18.0), 4.0);
        assert_eq!(cell(0.0, 17.0), U16Vec2::new(0, 0)); // bottom of row 0
        assert_eq!(cell(0.0, 21.0), U16Vec2::new(0, 0)); // top of row 1 shifted: row 0
        assert_eq!(cell(0.0, 22.0), U16Vec2::new(0, 1)); // past the frac: row 1
        assert_eq!(cell(0.0, 3.0), U16Vec2::new(0, 0)); // sliver clamps to row 0
        // No scroll: frac 0, the top of row 1 is row 1.
        let flat = |x: f32, y: f32| viewport_cell_at(Vec2::new(x, y), Vec2::new(9.0, 18.0), 0.0);
        assert_eq!(flat(0.0, 18.0), U16Vec2::new(0, 1));
    }

    #[test]
    fn viewport_cell_at_subtracts_the_bottom_anchor_margin() {
        // The bottom-anchor glue (9px) shifts content; a click maps to that cell.
        let margin = 99.0 - 5.0 * 18.0; // 9px
        let cell = |x: f32, y: f32| viewport_cell_at(Vec2::new(x, y), Vec2::new(9.0, 18.0), margin);
        assert_eq!(cell(0.0, 89.0), U16Vec2::new(0, 4)); // bottom of row 4
        assert_eq!(cell(0.0, 98.0), U16Vec2::new(0, 4)); // shifted: still row 4
        assert_eq!(cell(0.0, 8.0), U16Vec2::new(0, 0)); // top clamps to row 0
    }

    #[test]
    fn alt_grid_vscale_keeps_glyph_size() {
        // No stretch: glyph/cell sizes stay fixed; the margin is a gap.
        assert_eq!(alt_grid_vscale(99.0, 18.0, true, false), 1.0);
        assert_eq!(alt_grid_vscale(90.0, 18.0, true, false), 1.0);
        assert_eq!(alt_grid_vscale(99.0, 18.0, false, false), 1.0);
        assert_eq!(alt_grid_vscale(99.0, 18.0, true, true), 1.0);
    }

    #[test]
    fn grid_vscale_keeps_glyph_size() {
        // Neither screen stretches; the grid reflows, sizes stay fixed.
        assert_eq!(grid_vscale(false, 99.0, 18.0, true, false), 1.0);
        assert_eq!(grid_vscale(true, 99.0, 18.0, true, false), 1.0);
    }

    #[test]
    fn alt_grid_click_maps_to_the_unstretched_row() {
        // Without stretch, the effective cell height is 18px.
        let vscale = alt_grid_vscale(99.0, 18.0, true, false);
        let cell_h = 18.0 * vscale;
        let cell = |y: f32| viewport_cell_at(Vec2::new(0.0, y), Vec2::new(9.0, cell_h), 0.0);
        assert_eq!(cell(17.0), U16Vec2::new(0, 0));
        assert_eq!(cell(18.0), U16Vec2::new(0, 1));
    }

    #[test]
    fn scrollbar_thumb_x_anchors_to_the_surface_not_the_grid() {
        // The scrollbar sits at the window edge, not inset by grid padding.
        assert!((scrollbar_thumb_x(800.0, 6.0, 1.0) - 791.0).abs() < 0.01);
        // 2x DPI doubles both the thumb width and the margin.
        assert!((scrollbar_thumb_x(800.0, 12.0, 2.0) - 782.0).abs() < 0.01);
    }

    #[test]
    fn surface_cursor_keeps_the_padding_local_cursor_drops_it() {
        // `local_cursor` maps to grid coords; `surface_cursor` for overlays.
        let mut surface = selection_surface(Vec2::new(9.0, 18.0), 5);
        surface.rect = Vec4::new(0.0, 0.0, 1.0, 1.0);
        let pad = surface.pad();
        assert_eq!(surface.surface_cursor(100.0, 50.0), Vec2::new(100.0, 50.0));
        assert_eq!(surface.local_cursor(100.0, 50.0), Vec2::new(100.0 - pad.x, 50.0 - pad.y),);
    }

    #[test]
    fn full_window_is_identity() {
        assert_eq!(
            split_local_cursor(
                Vec2::new(800.0, 600.0),
                Vec4::new(0.0, 0.0, 1.0, 1.0),
                Vec2::new(123.0, 456.0),
            ),
            Vec2::new(123.0, 456.0)
        );
    }

    #[test]
    fn right_half_offsets_x_by_half_window() {
        // Two vertical splits: the right surface starts at x = 400.
        assert_eq!(
            split_local_cursor(
                Vec2::new(800.0, 600.0),
                Vec4::new(0.5, 0.0, 0.5, 1.0),
                Vec2::new(450.0, 100.0),
            ),
            Vec2::new(50.0, 100.0)
        );
    }

    #[test]
    fn bottom_half_offsets_y_by_half_window() {
        // Two horizontal splits: the bottom surface starts at y = 300.
        assert_eq!(
            split_local_cursor(
                Vec2::new(800.0, 600.0),
                Vec4::new(0.0, 0.5, 1.0, 0.5),
                Vec2::new(100.0, 350.0),
            ),
            Vec2::new(100.0, 50.0)
        );
    }

    #[test]
    fn quadrant_offsets_both_axes() {
        // 2×2 grid: the bottom-right quadrant starts at (400, 300).
        assert_eq!(
            split_local_cursor(
                Vec2::new(800.0, 600.0),
                Vec4::new(0.5, 0.5, 0.5, 0.5),
                Vec2::new(500.0, 400.0),
            ),
            Vec2::new(100.0, 100.0)
        );
    }

    /// TextEngine that records `resize` calls for assertable propagation.
    struct ResizeRecorder {
        resizes: Arc<Mutex<Vec<Vec2>>>,
        layouts: Arc<Mutex<usize>>,
        cell: Vec2,
    }

    impl Rendering for ResizeRecorder {
        fn layout(&mut self, _w: f32, _t: f32, _b: f32) -> jetfish_protocol::Result<GlyphBatch> {
            *self.layouts.lock().unwrap() += 1;
            Ok(GlyphBatch::new(Arc::new(Vec::new()), Vec::new()))
        }

        fn set_font_size(&mut self, _size: f32) {}
        fn font_size(&self) -> f32 {
            14.0
        }

        fn cell_size(&self) -> Vec2 {
            self.cell
        }
    }

    impl Input for ResizeRecorder {}

    impl Geometry for ResizeRecorder {
        fn resize(&mut self, size: Vec2) {
            self.resizes.lock().unwrap().push(size);
        }
    }

    impl Lifecycle for ResizeRecorder {}

    impl Selection for ResizeRecorder {}

    crate::stub_facets!(ResizeRecorder);

    /// A new surface sizes its grid from the window dims immediately.
    #[test]
    fn handle_resize_propagates_window_size_to_the_engine() {
        let resizes = Arc::new(Mutex::new(Vec::new()));
        let engine: Engine = Box::new(ResizeRecorder {
            resizes: resizes.clone(),
            layouts: Arc::new(Mutex::new(0)),
            cell: Vec2::new(9.0, 18.0),
        });
        let shared = super::SharedConfig {
            scale_factor: 2.0,
            render: RenderConfig::default(),
            scroll_anchor: ScrollAnchor::Bottom,
        };
        let mut surface = super::TerminalSurface::new(engine, &shared);
        surface.handle_resize(800, 600);
        jetfish_globals::Phase::set_resizing(false);
        assert_eq!(*resizes.lock().unwrap(), vec![Vec2::new(800.0, 600.0)]);
    }

    /// The engine sizes from the padding-adjusted inner extent.
    #[test]
    fn handle_resize_subtracts_padding_before_sizing_the_grid() {
        let resizes = Arc::new(Mutex::new(Vec::new()));
        let engine: Engine = Box::new(ResizeRecorder {
            resizes: resizes.clone(),
            layouts: Arc::new(Mutex::new(0)),
            cell: Vec2::new(17.0, 36.0),
        });
        let render = RenderConfig {
            padding: jetfish_geometry::Padding { top: 10.0, right: 10.0, bottom: 10.0, left: 10.0 },
            ..RenderConfig::default()
        };
        let shared =
            super::SharedConfig { scale_factor: 2.0, render, scroll_anchor: ScrollAnchor::Bottom };
        let mut surface = super::TerminalSurface::new(engine, &shared);
        surface.handle_resize(800, 600);
        jetfish_globals::Phase::set_resizing(false);
        // 10px logical padding × scale 2.0 = 20px physical per side.
        assert_eq!(*resizes.lock().unwrap(), vec![Vec2::new(800.0 - 40.0, 600.0 - 40.0)]);
    }

    /// Rapid drag defers glyph upload to the next redraw (lazy afterimage).
    #[test]
    fn handle_resize_defers_layout_to_the_next_redraw() {
        let resizes = Arc::new(Mutex::new(Vec::new()));
        let layouts = Arc::new(Mutex::new(0_usize));
        let engine: Engine = Box::new(ResizeRecorder {
            resizes: resizes.clone(),
            layouts: layouts.clone(),
            cell: Vec2::new(9.0, 18.0),
        });
        let shared = super::SharedConfig {
            scale_factor: 2.0,
            render: RenderConfig::default(),
            scroll_anchor: ScrollAnchor::Bottom,
        };
        let mut surface = super::TerminalSurface::new(engine, &shared);
        surface.handle_resize(800, 600);
        jetfish_globals::Phase::set_resizing(false);
        assert_eq!(*resizes.lock().unwrap(), vec![Vec2::new(800.0, 600.0)]);
        assert_eq!(*layouts.lock().unwrap(), 0, "layout is deferred");
        assert!(surface.resize.dirty, "the resize must flag the next redraw for layout");
    }

    /// TextEngine with a fixed cursor row and scrollback height.
    struct ScrollInputRecorder {
        cell: Vec2,
        rows: usize,
        cursor_row: u16,
        full_height: f32,
        is_alt: bool,
    }

    impl Rendering for ScrollInputRecorder {
        fn layout(&mut self, _w: f32, _t: f32, _b: f32) -> jetfish_protocol::Result<GlyphBatch> {
            Ok(GlyphBatch::new(Arc::new(Vec::new()), Vec::new()))
        }

        fn set_font_size(&mut self, _size: f32) {}
        fn font_size(&self) -> f32 {
            14.0
        }

        fn cell_size(&self) -> Vec2 {
            self.cell
        }

        fn rows(&self) -> usize {
            self.rows
        }
    }

    impl Input for ScrollInputRecorder {}

    impl Geometry for ScrollInputRecorder {
        fn cursor_cell(&self) -> U16Vec2 {
            U16Vec2::new(0, self.cursor_row)
        }

        fn full_height(&self) -> f32 {
            self.full_height
        }
    }

    impl Display for ScrollInputRecorder {
        fn is_alt(&self) -> bool {
            self.is_alt
        }
    }

    impl Lifecycle for ScrollInputRecorder {}
    impl Selection for ScrollInputRecorder {}
    impl Theme for ScrollInputRecorder {}
    impl Host for ScrollInputRecorder {}

    fn scroll_input_surface(cursor_row: u16) -> super::TerminalSurface {
        let engine: Engine = Box::new(ScrollInputRecorder {
            cell: Vec2::new(9.0, 18.0),
            rows: 40,
            cursor_row,
            full_height: 2520.0, // 140 lines * 18px
            is_alt: false,
        });
        let shared = super::SharedConfig {
            scale_factor: 2.0,
            render: RenderConfig::default(),
            scroll_anchor: ScrollAnchor::Bottom,
        };
        super::TerminalSurface::new(engine, &shared)
    }

    #[test]
    fn typing_scrolls_to_input_only_when_offscreen() {
        // Cursor on the bottom row: one full cell scrolled up hides it.
        let mut surface = scroll_input_surface(39);
        surface.scroll.target = 18.0;
        surface.scroll_to_input_if_offscreen();
        assert_eq!(surface.scroll.target, 0.0, "offscreen input scrolls to it");

        // Half a cell: the cursor is still in the viewport: no scroll.
        let mut surface = scroll_input_surface(39);
        surface.scroll.target = 9.0;
        surface.scroll_to_input_if_offscreen();
        assert_eq!(surface.scroll.target, 9.0, "visible input stays put");
    }

    #[test]
    fn typing_scrolls_when_the_cursor_sits_above_the_bottom() {
        // Scrolling fewer than five rows keeps the cursor in view.
        let mut surface = scroll_input_surface(35);
        surface.scroll.target = 4.0 * 18.0;
        surface.scroll_to_input_if_offscreen();
        assert_eq!(surface.scroll.target, 4.0 * 18.0, "still in the viewport");

        surface.scroll.target = 5.0 * 18.0;
        surface.scroll_to_input_if_offscreen();
        assert_eq!(surface.scroll.target, 0.0, "cursor is offscreen");
    }

    #[test]
    fn hover_does_not_reveal_the_scrollbar() {
        let mut surface = scroll_input_surface(39);
        surface.focused = true;

        surface.handle_event(
            &winit::event::WindowEvent::PointerMoved {
                device_id: Some(winit::event::DeviceId::from_raw(0)),
                position: winit::dpi::PhysicalPosition::new(100.0, 100.0),
                primary: true,
                source: winit::event::PointerSource::Mouse,
            },
            &mut None,
        );

        assert!(!surface.scrollbar_show(), "hover alone must not reveal the scrollbar");
    }

    #[test]
    fn typing_does_not_scroll_in_the_alt_screen() {
        let engine: Engine = Box::new(ScrollInputRecorder {
            cell: Vec2::new(9.0, 18.0),
            rows: 40,
            cursor_row: 39,
            full_height: 2520.0,
            is_alt: true,
        });
        let shared = super::SharedConfig {
            scale_factor: 2.0,
            render: RenderConfig::default(),
            scroll_anchor: ScrollAnchor::Bottom,
        };
        let mut surface = super::TerminalSurface::new(engine, &shared);
        // A scrolled-up target must not move (alt has no scrollback).
        surface.scroll.target = 18.0;
        surface.scroll_to_input_if_offscreen();
        assert_eq!(surface.scroll.target, 18.0, "alt screen must not scroll");
    }

    #[test]
    fn scroll_suppressed_covers_resize_and_scroll_to_input() {
        let mut surface = scroll_input_surface(39);
        assert!(!surface.scroll_suppressed(), "a fresh surface has no active debounce");
        // Simulate a scroll-to-input: the momentum debounce arms.
        surface.scroll.target = 18.0;
        surface.scroll_to_input_if_offscreen();
        assert!(surface.scroll_suppressed(), "scroll-to-input arms the momentum debounce");
        // A fresh resize debounce also suppresses, on its own.
        let mut surface = scroll_input_surface(39);
        surface.resize.last = crate::utils::time::Timer::now();
        assert!(surface.scroll_suppressed(), "a resize gesture also suppresses scroll");
    }

    #[test]
    fn scrollbar_thumb_none_when_content_fits_the_viewport() {
        // No scrollback: no thumb.
        let viewport = Vec2::new(400.0, 600.0);
        assert_eq!(jetfish_gpu::scroll::Scrollbar::new(viewport, 600.0, 0.0, 60.0, 1.0), None);
        assert_eq!(jetfish_gpu::scroll::Scrollbar::new(viewport, 400.0, 0.0, 60.0, 1.0), None);
    }

    #[test]
    fn scrollbar_thumb_size_is_the_viewport_fraction_of_content() {
        // viewport 600, content 1200: thumb is half the viewport, 300.
        let geom =
            jetfish_gpu::scroll::Scrollbar::new(Vec2::new(400.0, 600.0), 1200.0, 0.0, 60.0, 1.0)
                .unwrap();
        assert!((geom.thumb.size.y - 300.0).abs() < 0.01);
        assert!((geom.track.size.y - 300.0).abs() < 0.01);
        assert_eq!(geom.thumb.pos.x, geom.track.pos.x);
    }

    #[test]
    fn scrollbar_thumb_position_tracks_the_bottom_and_top() {
        // scroll_y = 0 is the bottom: thumb at the bottom of the track.
        let geom =
            jetfish_gpu::scroll::Scrollbar::new(Vec2::new(400.0, 600.0), 1200.0, 0.0, 60.0, 1.0)
                .unwrap();
        assert!((geom.thumb.pos.y - geom.track.size.y).abs() < 0.01);

        // scroll_y = max is the top: thumb at the top.
        let geom =
            jetfish_gpu::scroll::Scrollbar::new(Vec2::new(400.0, 600.0), 1200.0, 600.0, 60.0, 1.0)
                .unwrap();
        assert!(geom.thumb.pos.y.abs() < 0.01);
    }

    #[test]
    fn scrollbar_thumb_drag_round_trips_to_the_same_scroll_offset() {
        // `scroll_from_thumb_top` is the exact inverse of `Scrollbar::new`.
        let viewport = Vec2::new(400.0, 600.0);
        let cell = 60.0;
        let content_h = 42.0 * cell; // 42 lines, 2520px
        for scroll_y in [0.0, 60.0, 360.0, 900.0, 1920.0] {
            let geom =
                jetfish_gpu::scroll::Scrollbar::new(viewport, content_h, scroll_y, cell, 1.0)
                    .unwrap();
            let back = geom.scroll_from_thumb_top(geom.thumb.pos.y);
            // Whole-cell scroll, so the round trip is exact.
            assert!(
                (back - scroll_y).abs() < 0.01,
                "scroll_y={scroll_y} thumb_y={} back={back}",
                geom.thumb.pos.y
            );
        }
    }

    #[test]
    fn scrollbar_thumb_clamps_a_stale_scroll_offset() {
        // A stale scroll_y clamps to the new max after clear/alt-exit.
        let geom = jetfish_gpu::scroll::Scrollbar::new(
            Vec2::new(400.0, 600.0),
            900.0,
            10_000.0,
            60.0,
            1.0,
        )
        .unwrap();
        // max_scroll = 300; clamped scroll_y = 300 = top: thumb at top.
        assert!(geom.thumb.pos.y.abs() < 0.01);
        assert!(geom.track.size.y > 0.0);
    }

    #[test]
    fn scrollbar_max_scroll_snaps_to_whole_cells() {
        // A sub-cell margin must not shorten the scrollable range.
        let viewport = Vec2::new(400.0, 610.0);
        let cell_h = 36.0;
        let content_h = 100.0 * cell_h;
        let max = (content_h - (viewport.y / cell_h).floor() * cell_h).max(0.0);
        assert_eq!(max, 3024.0); // (100 - 16) * 36
        let geom =
            jetfish_gpu::scroll::Scrollbar::new(viewport, content_h, max, cell_h, 1.0).unwrap();
        assert!(geom.thumb.pos.y.abs() < 0.01, "thumb must reach the top at max_scroll");
    }

    #[test]
    fn snapped_scroll_max_is_a_whole_cell_multiple() {
        // The snapped range is whole-cell so `floor(scroll_y/cell_h)` hits line 0.
        let cell_h: f32 = 36.0;
        let content_h: f32 = 100.0 * cell_h; // 3600
        let viewport_h: f32 = 610.0; // 16 cells + 34px margin
        let raw: f32 = (content_h - viewport_h).max(0.0); // 2990
        let snapped = super::snapped_scroll_max(content_h, viewport_h, cell_h);
        assert_eq!(snapped, 3024.0);
        assert!((snapped % cell_h).abs() < 0.001, "whole cells");
        assert_ne!(raw, snapped, "the margin must not shorten the range");
        // At the snapped max, the offset equals the scrollable cells.
        assert_eq!((snapped / cell_h).round() as i64, 84);
    }

    #[test]
    fn snapped_scroll_max_handles_exact_and_fitting_viewports() {
        // Exact grid, no margin: snapped == raw.
        assert_eq!(super::snapped_scroll_max(3600.0, 612.0, 36.0), 3600.0 - 612.0);
        // Content fits the grid: no scrollable range.
        assert_eq!(super::snapped_scroll_max(576.0, 610.0, 36.0), 0.0);
        // Content shorter than the grid also has no range.
        assert_eq!(super::snapped_scroll_max(500.0, 610.0, 36.0), 0.0);
    }

    /// A sub-cell viewport still counts as one cell (floors to 1).
    #[test]
    fn snapped_scroll_max_clamps_a_sub_cell_viewport_to_one_cell() {
        let cell_h = 34.0;
        let content_h = 100.0 * cell_h; // 3400
        // 20px and 42px viewports are both one row; ranges match.
        let a = super::snapped_scroll_max(content_h, 20.0, cell_h);
        let b = super::snapped_scroll_max(content_h, 42.0, cell_h);
        assert_eq!(a, b, "sub-cell viewports must share the 1-cell range");
        assert_eq!(a, content_h - cell_h);
        // 0-height still clamps to one cell rather than zero.
        assert_eq!(super::snapped_scroll_max(content_h, 0.0, cell_h), content_h - cell_h);
    }

    #[test]
    fn is_full_window_detects_full_and_split_views() {
        let mut surface = super::TerminalSurface::new(
            Box::new(ResizeRecorder {
                resizes: Arc::new(Mutex::new(Vec::new())),
                layouts: Arc::new(Mutex::new(0)),
                cell: Vec2::new(9.0, 18.0),
            }) as Engine,
            &super::SharedConfig {
                scale_factor: 2.0,
                render: RenderConfig::default(),
                scroll_anchor: ScrollAnchor::Bottom,
            },
        );
        surface.rect = Vec4::new(0.0, 0.0, 1.0, 1.0);
        assert!(surface.is_full_window());
        surface.rect = Vec4::new(0.0, 0.0, 0.5, 1.0); // left half
        assert!(!surface.is_full_window());
        surface.rect = Vec4::new(0.0, 0.0, 1.0, 0.5); // top half
        assert!(!surface.is_full_window());
    }

    // Selection highlight placement, scroll + resize

    /// TextEngine with a fixed grid and whole-cell viewport_start_line.
    struct SelectionEngine {
        cell: Vec2,
        rows: usize,
        alt: std::rc::Rc<std::cell::Cell<bool>>,
        tracking: std::rc::Rc<std::cell::Cell<bool>>,
    }

    impl Rendering for SelectionEngine {
        fn layout(&mut self, _w: f32, _t: f32, _b: f32) -> jetfish_protocol::Result<GlyphBatch> {
            Ok(GlyphBatch::new(Arc::new(Vec::new()), Vec::new()))
        }
        fn set_font_size(&mut self, _size: f32) {}
        fn font_size(&self) -> f32 {
            14.0
        }
        fn cell_size(&self) -> Vec2 {
            self.cell
        }

        fn rows(&self) -> usize {
            self.rows
        }
    }

    impl Input for SelectionEngine {
        fn mouse_mode(&self) -> u16 {
            if self.tracking.get() { 1000 } else { 0 }
        }
    }

    impl Geometry for SelectionEngine {
        fn viewport_start_line(&self, scroll_px: f32) -> usize {
            (scroll_px / self.cell.y.max(1.0)).floor().max(0.0) as usize
        }
    }

    impl Display for SelectionEngine {
        fn is_alt(&self) -> bool {
            self.alt.get()
        }
    }

    impl Lifecycle for SelectionEngine {}
    impl Selection for SelectionEngine {}
    impl Theme for SelectionEngine {}
    impl Host for SelectionEngine {}

    fn selection_surface(cell: Vec2, rows: usize) -> super::TerminalSurface {
        let mut s = super::TerminalSurface::new(
            Box::new(SelectionEngine {
                cell,
                rows,
                alt: std::rc::Rc::new(std::cell::Cell::new(true)),
                tracking: std::rc::Rc::new(std::cell::Cell::new(false)),
            }) as Engine,
            &super::SharedConfig {
                scale_factor: 1.0,
                render: RenderConfig::default(),
                scroll_anchor: ScrollAnchor::Bottom,
            },
        );
        // Word mode avoids the live cell-drag path, using kind directly.
        s.selection.kind = SelectionKind::Text;
        s.selection.mode = SelectionMode::Word;
        s
    }

    fn left_press() -> winit::event::WindowEvent {
        winit::event::WindowEvent::PointerButton {
            device_id: Some(winit::event::DeviceId::from_raw(0)),
            state: winit::event::ElementState::Pressed,
            position: winit::dpi::PhysicalPosition::new(0.0, 0.0),
            primary: true,
            button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
            is_macos_activation_click: false,
        }
    }

    fn left_release() -> winit::event::WindowEvent {
        winit::event::WindowEvent::PointerButton {
            device_id: Some(winit::event::DeviceId::from_raw(0)),
            state: winit::event::ElementState::Released,
            position: winit::dpi::PhysicalPosition::new(0.0, 0.0),
            primary: true,
            button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
            is_macos_activation_click: false,
        }
    }

    fn link_modifier() -> ModifiersState {
        if cfg!(target_os = "macos") { ModifiersState::META } else { ModifiersState::ALT }
    }

    #[test]
    fn alt_screen_switch_clears_the_selection() {
        let alt = std::rc::Rc::new(std::cell::Cell::new(false));
        let mut surface = super::TerminalSurface::new(
            Box::new(SelectionEngine {
                cell: Vec2::new(9.0, 18.0),
                rows: 24,
                alt: alt.clone(),
                tracking: std::rc::Rc::new(std::cell::Cell::new(false)),
            }) as Engine,
            &super::SharedConfig {
                scale_factor: 1.0,
                render: RenderConfig::default(),
                scroll_anchor: ScrollAnchor::Bottom,
            },
        );
        // A live selection on the main screen, mid-drag.
        surface.selection.anchor = Some(CellPoint { col: 1, line: 10 });
        surface.selection.active = Some(CellPoint { col: 5, line: 12 });
        surface.selection.rectangle = false;
        surface.selection.mode = SelectionMode::Cell;
        surface.selection.selecting = true;
        surface.selection.alt_drag_anchor = Some(CellPoint { col: 1, line: 10 });

        // Alt screen: the selection's abs-line coords must be cleared.
        alt.set(true);
        surface.sync_selection();
        assert_eq!(surface.selection.anchor, None);
        assert_eq!(surface.selection.active, None);
        assert!(!surface.selection.rectangle);
        assert!(!surface.selection.selecting);
        assert_eq!(surface.selection.alt_drag_anchor, None);

        // Leaving the alt screen clears a fresh alt-screen selection too.
        surface.selection.anchor = Some(CellPoint { col: 2, line: 3 });
        surface.selection.active = Some(CellPoint { col: 4, line: 5 });
        alt.set(false);
        surface.sync_selection();
        assert_eq!(surface.selection.anchor, None);
        assert_eq!(surface.selection.active, None);
    }

    #[test]
    fn forwarded_left_press_clears_the_selection() {
        let mut surface = super::TerminalSurface::new(
            Box::new(SelectionEngine {
                cell: Vec2::new(9.0, 18.0),
                rows: 24,
                alt: std::rc::Rc::new(std::cell::Cell::new(true)),
                tracking: std::rc::Rc::new(std::cell::Cell::new(true)),
            }) as Engine,
            &super::SharedConfig {
                scale_factor: 1.0,
                render: RenderConfig::default(),
                scroll_anchor: ScrollAnchor::Bottom,
            },
        );
        // A prior selection, e.g. `Shift+drag`, is still visible.
        surface.selection.anchor = Some(CellPoint { col: 1, line: 10 });
        surface.selection.active = Some(CellPoint { col: 5, line: 12 });
        surface.selection.rectangle = false;
        surface.selection.mode = SelectionMode::Cell;
        surface.selection.alt_drag_anchor = Some(CellPoint { col: 2, line: 3 });

        // A plain press forwards to the child and clears the selection.
        surface.handle_event(&left_press(), &mut None);
        assert_eq!(surface.selection.anchor, None);
        assert_eq!(surface.selection.active, None);
        assert_eq!(surface.selection.alt_drag_anchor, None);
    }

    #[test]
    fn selection_drag_autoscrolls_at_the_top_edge() {
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.input.cursor = Vec2::new(9.0, -18.0); // above the viewport top
        s.selection.anchor = Some(CellPoint { col: 1, line: 10 });
        s.selection.active = Some(CellPoint { col: 1, line: 10 });
        s.selection.selecting = true;
        s.selection.mode = SelectionMode::Cell;
        assert!(s.selection_drag_autoscroll(), "at the edge → auto-scroll");
        assert_eq!(
            s.selection.active,
            Some(CellPoint { col: 1, line: 0 }),
            "the active edge clamps to the top row"
        );
    }

    #[test]
    fn selection_drag_autoscroll_is_idle_inside_the_viewport() {
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.input.cursor = Vec2::new(9.0, 180.0); // inside the viewport
        s.selection.anchor = Some(CellPoint { col: 1, line: 10 });
        s.selection.active = Some(CellPoint { col: 1, line: 10 });
        s.selection.selecting = true;
        s.selection.mode = SelectionMode::Cell;
        assert!(!s.selection_drag_autoscroll(), "inside the viewport → no auto-scroll");
    }

    fn wheel_line() -> winit::event::WindowEvent {
        winit::event::WindowEvent::MouseWheel {
            device_id: Some(winit::event::DeviceId::from_raw(0)),
            delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
            phase: winit::event::TouchPhase::Moved,
            source: winit::event::ScrollSource::Wheel,
        }
    }

    #[test]
    fn alt_screen_wheel_shifts_the_selection_with_the_content() {
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        // The alt-screen shift path keys off the live cell-drag mode.
        s.selection.mode = SelectionMode::Cell;
        s.selection.anchor = Some(CellPoint { col: 1, line: 5 });
        s.selection.active = Some(CellPoint { col: 1, line: 8 });
        s.handle_scroll(&wheel_line());
        // One wheel notch scrolls content down by one line.
        assert_eq!(
            s.selection.anchor,
            Some(CellPoint { col: 1, line: 6 }),
            "the anchor follows the content down"
        );
        assert_eq!(
            s.selection.active,
            Some(CellPoint { col: 1, line: 9 }),
            "the active edge follows the content down"
        );
    }

    #[test]
    fn option_click_does_not_start_a_text_selection() {
        // `Option+click` opens a link, not a selection; no spurious cell copy.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.input.cursor = Vec2::new(2.0, 2.0);
        s.input.modifiers = link_modifier();
        s.handle_event(&left_press(), &mut None);
        assert!(s.selection.alt_drag_anchor.is_some(), "Option+press is a pending link click");
        assert!(s.selection.anchor.is_none(), "Option+press must not start a selection");

        s.handle_event(&left_release(), &mut None);
        assert!(s.selection.alt_drag_anchor.is_none());
        assert!(
            s.selection.anchor.is_none(),
            "Option+click opens a link instead of copying a selection"
        );
    }

    #[test]
    fn option_drag_past_threshold_starts_rectangle_selection() {
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.input.cursor = Vec2::new(0.0, 0.0);
        s.input.modifiers = link_modifier();
        s.handle_event(&left_press(), &mut None);
        // Move one whole cell past the 4px drag threshold.
        s.handle_event(
            &winit::event::WindowEvent::PointerMoved {
                device_id: Some(winit::event::DeviceId::from_raw(0)),
                position: winit::dpi::PhysicalPosition::new(9.0, 0.0),
                primary: true,
                source: winit::event::PointerSource::Mouse,
            },
            &mut None,
        );
        assert!(s.selection.alt_drag_anchor.is_none(), "the drag consumes the pending link click");
        assert!(s.selection.selecting, "Option+drag starts a selection");
        assert!(s.selection.rectangle, "Option+drag is a rectangle selection");
        assert_eq!(s.selection.anchor, Some(CellPoint { col: 0, line: 0 }));
        assert_eq!(s.selection.active, Some(CellPoint { col: 1, line: 0 }));
    }

    #[test]
    fn selection_rects_draws_a_single_cell_selection() {
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.selection.anchor = Some(CellPoint { col: 2, line: 0 });
        s.selection.active = Some(CellPoint { col: 2, line: 0 });
        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1, "a one-cell selection must still highlight");
        assert_eq!(rects[0].pos().x, 2.0 * 9.0);
        assert_eq!(rects[0].size().x, 9.0);
    }

    #[test]
    fn selection_rects_default_row_kind_aligns_to_the_cell_grid() {
        let cell = Vec2::new(9.0, 18.0);
        let mut s = selection_surface(cell, 5);
        s.selection.kind = SelectionKind::Row; // default; undo the helper's Text
        s.size = Vec2::new(100.0, 90.0);
        // Narrow ink: a glyph-ink span would shrink the highlight.
        s.cache.cached_glyphs = Arc::new(vec![
            glyph_at(0.0, 0, cell.y, 0, 4.0, 9.0, false),
            glyph_at(9.0, 0, cell.y, 1, 4.0, 18.0, false),
            glyph_at(18.0, 0, cell.y, 2, 4.0, 27.0, false),
        ]);
        s.selection.anchor = Some(CellPoint { col: 0, line: 0 });
        s.selection.active = Some(CellPoint { col: 2, line: 0 });
        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 0.0);
        assert_eq!(r.size().x, 3.0 * 9.0, "row kind spans full cells, not ink");
    }

    /// A blank-row drag snaps to whole cells, not a sub-cell sliver.
    #[test]
    fn cell_drag_snaps_to_the_cell_grid() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.selection.mode = SelectionMode::Cell;
        s.size = Vec2::new(340.0, 170.0);
        // Mid-cell press/release on a blank row: the edges snap to the cell grid.
        s.selection.drag_anchor_x = 40.0;
        s.selection.drag_active_x = 160.0;
        s.selection.anchor = Some(CellPoint { col: 2, line: 4 });
        s.selection.active = Some(CellPoint { col: 7, line: 4 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 34.0, "left edge snaps to the cell start");
        assert_eq!(r.pos().x + r.size().x, 170.0, "right edge snaps to the cell end");
    }

    /// A row drag selects whole rows; only anchor/active follow the mouse.
    #[test]
    fn cell_drag_selects_whole_contained_rows() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.selection.mode = SelectionMode::Cell;
        s.size = Vec2::new(340.0, 170.0);
        s.selection.drag_anchor_x = 40.0;
        s.selection.drag_active_x = 100.0;
        s.selection.anchor = Some(CellPoint { col: 2, line: 2 });
        s.selection.active = Some(CellPoint { col: 5, line: 4 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 3, "three rows");
        // Anchor row: from the snapped press cell to the full width.
        assert_eq!(rects[0].pos().x, 34.0);
        assert_eq!(rects[0].pos().x + rects[0].size().x, 340.0);
        // Contained row: the whole row.
        assert_eq!(rects[1].pos().x, 0.0);
        assert_eq!(rects[1].size().x, 340.0);
        // Active row: from 0 to the snapped mouse cell end.
        assert_eq!(rects[2].pos().x, 0.0);
        assert_eq!(rects[2].size().x, 102.0);
    }

    /// Dragging up swaps the edges, each snapped to the cell grid.
    #[test]
    fn cell_drag_up_swaps_the_mouse_edges() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.selection.mode = SelectionMode::Cell;
        s.size = Vec2::new(340.0, 170.0);
        s.selection.drag_anchor_x = 100.0;
        s.selection.drag_active_x = 40.0;
        s.selection.anchor = Some(CellPoint { col: 5, line: 4 });
        s.selection.active = Some(CellPoint { col: 2, line: 2 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 3);
        assert_eq!(rects[0].pos().x, 34.0, "top (active) row snaps to the cell start");
        assert_eq!(rects[0].pos().x + rects[0].size().x, 340.0);
        assert_eq!(rects[1].size().x, 340.0);
        assert_eq!(rects[2].pos().x, 0.0);
        assert_eq!(rects[2].size().x, 102.0, "bottom (anchor) row snaps to the cell end");
    }

    /// A drag edge snaps to the glyph boundary, never cutting in half.
    #[test]
    fn cell_drag_snaps_to_glyph_boundaries() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.selection.mode = SelectionMode::Cell;
        s.size = Vec2::new(340.0, 170.0);
        // Two glyphs: [34, 51) and [51, 68).
        s.cache.cached_glyphs = Arc::new(vec![
            glyph_at(34.0, 4, cell.y, 2, 17.0, 51.0, false),
            glyph_at(51.0, 4, cell.y, 3, 17.0, 68.0, false),
        ]);
        // A mid-glyph drag spans whole glyphs, not the sub-glyph range.
        s.selection.drag_anchor_x = 40.0;
        s.selection.drag_active_x = 60.0;
        s.selection.anchor = Some(CellPoint { col: 2, line: 4 });
        s.selection.active = Some(CellPoint { col: 3, line: 4 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 34.0, "left edge snaps to the glyph start");
        assert_eq!(r.pos().x + r.size().x, 68.0, "right edge snaps to the glyph end");
    }

    /// A glyph quad with ink width and packed advance end.
    fn glyph_at(
        x: f32,
        row: usize,
        ch: f32,
        cell_col: u32,
        ink_w: f32,
        packed_end: f32,
        mono: bool,
    ) -> Primitive {
        Primitive::Glyph(GlyphPrimitive::new(
            Vec2::new(x, row as f32 * ch),
            Vec2::new(ink_w, ch),
            cell_col,
            mono,
            false,
            packed_end,
            packed_end - x,
            U16Vec2::ZERO,
            U16Vec2::ZERO,
            0xffff_ffff,
            GlyphKind::Outline,
            0,
        ))
    }

    /// The highlight hugs the rendered ink, covering the mark's ink edge.
    #[test]
    fn proportional_selection_covers_a_zero_cell_mark_ink() {
        let cell = Vec2::new(17.0, 34.0);
        let mut s = selection_surface(cell, 5);
        s.size = Vec2::new(1360.0, 170.0);
        s.cache.cached_glyphs = Arc::new(vec![
            // cell 2, base
            glyph_at(33.0, 4, cell.y, 2, 14.0, 48.0, false),
            // cell 3, base, ink edge at 48.89
            glyph_at(33.89, 4, cell.y, 3, 15.0, 48.89, false),
            // The stacked mark's ink reaches 54, past the base's advance end.
            glyph_at(34.0, 4, cell.y, 3, 20.0, 48.89, true),
        ]);
        s.selection.anchor = Some(CellPoint { col: 2, line: 4 });
        s.selection.active = Some(CellPoint { col: 3, line: 4 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 33.0, "highlight starts at the first glyph");
        assert_eq!(
            r.pos().x + r.size().x,
            54.0,
            "highlight must cover the mark's ink edge (54), not the base's advance end (48.89)"
        );
    }

    /// Extending across a mark never shrinks the highlight (monotonic).
    #[test]
    fn proportional_selection_widens_non_decreasing() {
        let cell = Vec2::new(17.0, 34.0);
        let mut s = selection_surface(cell, 5);
        s.size = Vec2::new(1360.0, 170.0);
        s.cache.cached_glyphs = Arc::new(vec![
            glyph_at(33.0, 4, cell.y, 2, 14.0, 47.0, false), // ink edge 47
            glyph_at(48.0, 4, cell.y, 3, 15.0, 62.0, false), // ink edge 63
            // The mark's ink (66) overlaps the next glyph; the edge plateaus.
            glyph_at(49.0, 4, cell.y, 3, 17.0, 62.0, true),
            glyph_at(63.0, 4, cell.y, 4, 3.0, 66.0, false), // narrow tsheg, ink 66
            glyph_at(66.0, 4, cell.y, 5, 14.0, 80.0, false), // ink edge 80
        ]);
        s.selection.anchor = Some(CellPoint { col: 2, line: 4 });

        let mut widths = Vec::new();
        for active in 2..=5 {
            s.selection.active = Some(CellPoint { col: active, line: 4 });
            let rects = s.selection_rects();
            assert_eq!(rects.len(), 1);
            widths.push(rects[0].size().x);
        }
        for pair in widths.windows(2) {
            assert!(pair[0] <= pair[1], "highlight must never shrink, got {widths:?}");
        }
    }

    /// A mid-selection is bounded by the selected cells, not a mark's ink.
    #[test]
    fn proportional_selection_from_middle_excludes_the_left_mark_ink() {
        let cell = Vec2::new(17.0, 34.0);
        let mut s = selection_surface(cell, 5);
        s.size = Vec2::new(1360.0, 170.0);
        s.cache.cached_glyphs = Arc::new(vec![
            // The unselected mark's ink reaches 74, past the selected cells.
            glyph_at(33.0, 4, cell.y, 2, 15.0, 48.0, false),
            glyph_at(34.0, 4, cell.y, 2, 40.0, 48.0, true),
            // Cell 3, selected, ink edge 53.
            glyph_at(48.0, 4, cell.y, 3, 5.0, 52.0, false),
            // Cell 4, selected, ink edge 72.
            glyph_at(52.0, 4, cell.y, 4, 20.0, 72.0, false),
        ]);
        s.selection.anchor = Some(CellPoint { col: 3, line: 4 });
        s.selection.active = Some(CellPoint { col: 4, line: 4 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 48.0, "highlight starts at cell 3");
        assert_eq!(
            r.pos().x + r.size().x,
            72.0,
            "highlight must end at the selected ink (72), not the unselected mark's ink (74)"
        );
    }

    /// The pointer reverse-maps through packed glyphs; past it, mono cells.
    #[test]
    fn packed_cell_col_reverse_maps_the_packed_run() {
        let cell = Vec2::new(17.0, 34.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            // Prompt, mono at cells 0..1, advance = 17 each.
            glyph_at(0.0, 4, cell.y, 0, 16.0, 17.0, true),
            glyph_at(17.0, 4, cell.y, 1, 17.0, 34.0, true),
            // Packed run at cells 2..4, packing into 34..66 instead of 34..102.
            glyph_at(34.0, 4, cell.y, 2, 14.0, 48.0, false),
            glyph_at(48.0, 4, cell.y, 3, 3.0, 52.0, false),
            glyph_at(52.0, 4, cell.y, 4, 14.0, 66.0, false),
        ]);

        // Inside the packed run, the pointer follows the visual glyphs.
        assert_eq!(s.packed_cell_col(34.0, 4), Some(2));
        assert_eq!(s.packed_cell_col(50.0, 4), Some(3), "pointer over the tsheg");
        assert_eq!(s.packed_cell_col(60.0, 4), Some(4), "pointer over the base");
        // The prompt stays on the mono grid.
        assert_eq!(s.packed_cell_col(10.0, 4), Some(0));
        assert_eq!(s.packed_cell_col(25.0, 4), Some(1));
        // Past the run the grid continues in mono cells, the cursor cell.
        assert_eq!(s.packed_cell_col(66.0, 4), Some(5));
        assert_eq!(s.packed_cell_col(83.0, 4), Some(6));
    }

    #[test]
    fn single_click_without_drag_never_selects_a_cell() {
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.input.cursor = Vec2::new(0.0, 0.0);
        s.handle_event(&left_press(), &mut None);
        assert_eq!(s.selection.anchor, None, "a plain press must not select a cell");
        assert_eq!(s.selection.active, None);
        s.handle_event(&left_release(), &mut None);
        assert_eq!(s.selection.anchor, None);
        assert_eq!(s.selection.active, None);
    }

    #[test]
    fn content_shift_ignores_the_sub_cell_remainder_when_scrolled() {
        let s = selection_surface(Vec2::new(9.0, 18.0), 24);
        assert_eq!(s.content_shift(18.0 * 2.0 + 7.0), 0.0);
    }

    #[test]
    fn selection_rects_cull_lines_above_during_sub_cell_scroll() {
        // The line above the viewport is filtered out; its highlight too.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.scroll.y = 18.0 * 2.0 + 9.0; // frac = 9.0, view_start = 2
        s.selection.anchor = Some(CellPoint { col: 0, line: 1 }); // the line above (row -1)
        s.selection.active = Some(CellPoint { col: 2, line: 2 }); // row 0
        let rects = s.selection_rects();
        let ys: Vec<f32> = rects.iter().map(|r| r.pos().y).collect();
        assert_eq!(ys, vec![0.0], "the line above the viewport must not highlight");
    }

    #[test]
    fn selection_rects_skip_lines_above_the_viewport() {
        // Lines above the viewport aren't drawn over row 0.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.scroll.y = 18.0 * 2.0 + 9.0; // view_start = 2
        s.selection.anchor = Some(CellPoint { col: 0, line: 0 }); // row -2: above
        s.selection.active = Some(CellPoint { col: 0, line: 3 }); // row 1
        let rects = s.selection_rects();
        let ys: Vec<f32> = rects.iter().map(|r| r.pos().y).collect();
        assert_eq!(ys, vec![0.0, 18.0], "rows above the viewport must be culled");
    }

    #[test]
    fn selection_rects_full_width_matches_the_grid_on_resize() {
        // The full-width highlight spans 11 cells, not ceil's 12.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.size = Vec2::new(100.0, 0.0);
        s.selection.anchor = Some(CellPoint { col: 0, line: 0 });
        s.selection.active = Some(CellPoint { col: 1, line: 2 }); // lines 0..2; line 1 is full-width
        let rects = s.selection_rects();
        // Line 1, middle is the full-width row.
        let full = &rects[1];
        assert_eq!(full.pos().x, 0.0);
        assert_eq!(full.size().x, 99.0, "full-width row must span 11 cells");
        assert!(
            full.pos().x + full.size().x <= 100.0,
            "highlight must not overflow the viewport width"
        );
    }

    #[test]
    fn selection_rects_triple_click_full_line_spans_the_grid() {
        // Triple-click's full-line sentinel clamps to the grid width.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.size = Vec2::new(100.0, 0.0);
        s.selection.anchor = Some(CellPoint { col: 0, line: 5 });
        s.selection.active = Some(CellPoint { col: u16::MAX, line: 5 });
        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 0.0);
        assert_eq!(r.size().x, 99.0, "full-line highlight must span 11 cells, not u16::MAX");
    }

    #[test]
    fn selection_rects_follow_a_double_clicked_word_on_scroll() {
        // view_start=2; the word moves to viewport row 3, same columns.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.scroll.y = 18.0 * 2.0;
        s.selection.anchor = Some(CellPoint { col: 2, line: 5 });
        s.selection.active = Some(CellPoint { col: 6, line: 5 });
        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 2.0 * 9.0, "word x must not move on scroll");
        assert_eq!(r.pos().y, (5 - 2) as f32 * 18.0, "word follows the scroll");
        assert_eq!(r.size().x, (6 + 1 - 2) as f32 * 9.0);
    }

    #[test]
    fn selection_rects_follow_a_triple_clicked_line_on_scroll() {
        // Triple-click scrolled up two cells: the highlight spans the grid.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.size = Vec2::new(100.0, 0.0);
        s.scroll.y = 18.0 * 2.0;
        s.selection.anchor = Some(CellPoint { col: 0, line: 5 });
        s.selection.active = Some(CellPoint { col: u16::MAX, line: 5 });
        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 0.0);
        assert_eq!(r.pos().y, (5 - 2) as f32 * 18.0);
        assert_eq!(r.size().x, 11.0 * 9.0);
    }

    #[test]
    fn selection_rects_follow_a_word_when_resizing_width() {
        // A double-clicked word is absolute; a width resize doesn't shift it.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.size = Vec2::new(200.0, 0.0);
        s.selection.anchor = Some(CellPoint { col: 2, line: 5 });
        s.selection.active = Some(CellPoint { col: 6, line: 5 });
        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 2.0 * 9.0);
        assert_eq!(r.size().x, (6 + 1 - 2) as f32 * 9.0);
        // A multi-line selection's middle rows span the new grid width.
        s.selection.anchor = Some(CellPoint { col: 0, line: 0 });
        s.selection.active = Some(CellPoint { col: 1, line: 2 });
        let rects = s.selection_rects();
        assert_eq!(rects.len(), 3); // lines 0, 1, 2
        assert_eq!(rects[1].size().x, 22.0 * 9.0, "middle row spans 22 cells");
    }

    #[test]
    fn selection_rects_cull_a_selection_scrolled_fully_off() {
        // A line entirely above the viewport produces no highlight.
        let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
        s.scroll.y = 18.0 * 5.0; // view_start = 5
        s.selection.anchor = Some(CellPoint { col: 0, line: 2 }); // row 2 - 5 = -3: culled
        s.selection.active = Some(CellPoint { col: 3, line: 2 });
        assert!(s.selection_rects().is_empty());
    }

    #[test]
    fn resize_changes_grid_only_when_cols_or_rows_shift() {
        let cell = Vec2::new(9.0, 18.0);
        // Pixel-only: same cols/rows, the extra px is the padding remainder.
        assert!(!resize_changes_grid(Vec2::new(1880.0, 1994.0), Vec2::new(1880.0, 1996.0), cell,));
        // Width crosses a column boundary.
        assert!(resize_changes_grid(Vec2::new(1880.0, 1996.0), Vec2::new(1890.0, 1996.0), cell,));
        // Height crosses a row boundary.
        assert!(resize_changes_grid(Vec2::new(1880.0, 1996.0), Vec2::new(1880.0, 2016.0), cell,));
    }

    /// The packed span [c0,c1) is the union of the selected cells' ink.
    fn expected_span(glyphs: &[Primitive], c0: u16, c1: u16) -> (f32, f32) {
        let gs = glyphs.iter().filter_map(|p| p.glyph());
        let x0 = gs
            .clone()
            .filter(|g| g.cell_col as u16 >= c0 && (g.cell_col as u16) < c1 && g.size.x > 0.0)
            .map(|g| g.pos.x)
            .fold(f32::INFINITY, f32::min);
        let x1 = gs
            .filter(|g| g.cell_col as u16 >= c0 && (g.cell_col as u16) < c1 && g.size.x > 0.0)
            .map(|g| g.pos.x + g.size.x)
            .fold(f32::NEG_INFINITY, f32::max);
        (x0, x1)
    }

    /// The highlight matches the union of glyph cells for every drag direction.
    #[test]
    fn selection_span_matches_the_glyph_cells_for_all_drag_directions() {
        let cell = Vec2::new(17.0, 34.0);
        // A negative-bearing base + a stacked mark whose ink overlaps the next cell.
        let glyphs = vec![
            glyph_at(-1.0, 4, cell.y, 0, 16.0, 14.46, false),
            glyph_at(2.0, 4, cell.y, 0, 13.0, 14.46, true),
            glyph_at(14.46, 4, cell.y, 1, 15.0, 29.42, false),
            glyph_at(29.42, 4, cell.y, 2, 5.0, 33.89, false),
            glyph_at(33.89, 4, cell.y, 3, 15.0, 48.09, false),
            glyph_at(34.0, 4, cell.y, 3, 20.0, 48.09, true),
            glyph_at(48.09, 4, cell.y, 4, 5.0, 52.56, false),
            glyph_at(52.56, 4, cell.y, 5, 14.0, 66.28, false),
            glyph_at(66.28, 4, cell.y, 6, 5.0, 70.75, false),
            glyph_at(70.75, 4, cell.y, 7, 13.0, 83.99, false),
        ];

        // (anchor, active) for the four drag directions.
        let cases = [
            ("first-to-right", 0, 7),  // left (first) -> right
            ("middle-to-right", 3, 7), // left (middle) -> right
            ("last-to-left", 7, 0),    // right (last) -> left
            ("middle-to-left", 7, 3),  // right (middle) -> left
        ];

        for (name, anchor, active) in cases {
            let mut s = selection_surface(cell, 5);
            s.size = Vec2::new(1360.0, 170.0);
            s.cache.cached_glyphs = Arc::new(glyphs.clone());
            s.selection.anchor = Some(CellPoint { col: anchor, line: 4 });
            s.selection.active = Some(CellPoint { col: active, line: 4 });

            let rects = s.selection_rects();
            assert_eq!(rects.len(), 1, "{name}: one rect");
            let r = &rects[0];
            let c0 = anchor.min(active);
            let c1 = anchor.max(active) + 1;
            let (ex0, ex1) = expected_span(&glyphs, c0, c1);
            assert!(
                (r.pos().x - ex0).abs() <= 1.0 && (r.pos().x + r.size().x - ex1).abs() <= 1.0,
                "{name}: selection [{c0},{c1}) must match glyph cells [{ex0:.2},{ex1:.2}], got [{:.2},{:.2}]",
                r.pos().x,
                r.pos().x + r.size().x,
            );
        }
    }

    /// Reverse-mapping returns the base's cell, even with a centered mark.
    #[test]
    fn packed_cell_col_maps_a_mark_cell_to_the_base() {
        let cell = Vec2::new(17.0, 34.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            glyph_at(33.0, 4, cell.y, 2, 14.0, 48.0, false), // base
            glyph_at(34.0, 4, cell.y, 2, 20.0, 48.0, true),  // stacked mark
            glyph_at(48.0, 4, cell.y, 3, 5.0, 52.0, false),  // next base
        ]);
        // Any pointer in the base's packed range maps to cell 2.
        for x in [33.0, 40.0, 47.9] {
            assert_eq!(s.packed_cell_col(x, 4), Some(2), "x={x} must map to cell 2");
        }
        // Past the base's packed end, the pointer maps to the next cell.
        assert_eq!(s.packed_cell_col(48.0, 4), Some(3));
    }

    /// The `ทำ` ligature maps its whole advance rect to its lead cell.
    #[test]
    fn packed_cell_col_maps_a_wide_glyphs_trailing_cell() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            // A two-cell ligature: lead cell 2, 34px advance, two 17px cells.
            glyph_at(34.0, 4, cell.y, 2, 32.0, 68.0, false),
        ]);

        assert_eq!(s.packed_cell_col(40.0, 4), Some(2), "lead half maps to cell 2");
        assert_eq!(
            s.packed_cell_col(60.0, 4),
            Some(2),
            "trailing half still maps to the glyph's lead cell"
        );
    }

    /// The active edge maps a wide glyph's trailing half to its trailing cell.
    #[test]
    fn packed_cell_col_sub_maps_a_wide_glyphs_trailing_cell() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            // A two-cell emoji: lead cell 8, advance [136, 170].
            glyph_at(136.85, 4, cell.y, 8, 32.3, 170.0, true),
            // The following `)`: cell 10, advance [170, 187].
            glyph_at(172.0, 4, cell.y, 10, 11.0, 187.0, false),
        ]);

        assert_eq!(s.packed_cell_col_sub(140.0, 4), Some(8), "lead half maps to the lead cell 8");
        assert_eq!(
            s.packed_cell_col_sub(160.0, 4),
            Some(9),
            "trailing half maps to the trailing cell 9"
        );
        assert_eq!(
            s.packed_cell_col_sub(175.0, 4),
            Some(10),
            "past the emoji maps to cell 10 (`)`)"
        );
    }

    /// A drifted ligature's advance rect maps to its lead cell, never sub-cell.
    #[test]
    fn packed_cell_col_maps_a_shifted_ligatures_trailing_cell() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            // `ทำ` ligature: lead cell 20, advance [320.86, 354.86], two cells.
            glyph_at(320.86, 4, cell.y, 20, 32.0, 354.86, false),
            // `ใ`: cell 22, advance [354.86, 370.39].
            glyph_at(356.86, 4, cell.y, 22, 14.0, 370.39, false),
        ]);

        assert_eq!(s.packed_cell_col(330.0, 4), Some(20), "left half maps to the lead cell 20");
        assert_eq!(
            s.packed_cell_col(345.0, 4),
            Some(20),
            "right half still maps to the lead cell 20"
        );
        assert_eq!(s.packed_cell_col(360.0, 4), Some(22), "past the ligature maps to cell 22 (ใ)");
    }

    /// The Tibetan drag: a pointer at the cursor lands on cell 22/23, not 21.
    #[test]
    fn packed_cell_col_at_the_cursor_lands_past_the_last_char() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            // The Tibetan tail, cols 20..=22, with the log's packed_end values.
            glyph_at(210.1954, 4, cell.y, 20, 13.72, 223.9154, false), // ར
            glyph_at(223.9154, 4, cell.y, 21, 13.99, 237.15079, false), // ད
            glyph_at(237.15079, 4, cell.y, 22, 6.86, 244.01079, false), // །
        ]);

        // Inside the last char's packed range the pointer maps to cell 22.
        assert_eq!(s.packed_cell_col(237.16, 4), Some(22));
        assert_eq!(s.packed_cell_col(243.9, 4), Some(22));
        // At the packed end the cursor maps to cell 23; past it mono counts.
        assert_eq!(s.packed_cell_col(244.01079, 4), Some(23));
        assert_eq!(s.packed_cell_col(250.0, 4), Some(23));
    }

    /// A narrow trailing glyph bounds the highlight to its ink, not advance.
    #[test]
    fn proportional_selection_uses_the_ink_not_the_advance() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.size = Vec2::new(1360.0, 170.0);
        s.cache.cached_glyphs = Arc::new(vec![
            glyph_at(237.15079, 4, cell.y, 22, 5.0, 244.01079, false), // ། ink ends 242.15
        ]);
        s.selection.anchor = Some(CellPoint { col: 22, line: 4 });
        s.selection.active = Some(CellPoint { col: 22, line: 4 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 237.15079, "highlight starts at the glyph");
        assert_eq!(
            r.pos().x + r.size().x,
            242.15079,
            "highlight ends at the glyph ink (242.15), not the 244.01 advance"
        );
    }

    /// Dragging past the last glyph skips the empty trailing cells.
    #[test]
    fn proportional_selection_past_the_last_glyph_stays_on_the_ink() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.size = Vec2::new(1360.0, 170.0);
        s.cache.cached_glyphs = Arc::new(vec![
            glyph_at(223.9154, 4, cell.y, 21, 13.99, 237.15079, false), // ད ink 237.91
            glyph_at(237.15079, 4, cell.y, 22, 5.0, 244.01079, false),  // ། ink 242.15
            glyph_at(244.01079, 4, cell.y, 23, 0.0, 261.010_8, false),  // trailing space, no ink
        ]);
        s.selection.anchor = Some(CellPoint { col: 21, line: 4 });
        // Past the text, the highlight stays on the `།`'s ink edge.
        s.selection.active = Some(CellPoint { col: 23, line: 4 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 223.9154, "highlight starts at the ད");
        assert_eq!(
            r.pos().x + r.size().x,
            242.15079,
            "cursor-cell drag must not extend the highlight past the །'s ink"
        );
    }

    /// A glyph before a shifted ligature keeps its own cell.
    #[test]
    fn packed_cell_col_maps_a_glyph_before_a_shifted_ligature() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            // `ไ`: cell 18, packed extent [289.38, 303.2).
            glyph_at(289.38, 4, cell.y, 18, 13.8, 303.2, false),
            // `ทำ` ligature: lead cell 20, cell grid [340, 374).
            glyph_at(320.86, 4, cell.y, 20, 32.0, 354.86, false),
        ]);

        assert_eq!(s.packed_cell_col(300.0, 4), Some(18), "pointer over the ไ maps to cell 18");
    }

    /// A selection covers the coeng subscript's ink on its empty cell.
    #[test]
    fn proportional_selection_covers_a_coeng_subscript_cell() {
        let cell = Vec2::new(17.0, 34.0);
        let mut s = selection_surface(cell, 5);
        s.size = Vec2::new(1360.0, 170.0);
        let sub = Primitive::Glyph(GlyphPrimitive::new(
            Vec2::new(34.0, 4.0 * cell.y),
            Vec2::new(16.0, cell.y),
            2,
            true,
            false,
            51.0,
            0.0, // 0-advance mark: its char is the next cell
            U16Vec2::ZERO,
            U16Vec2::ZERO,
            0xffff_ffff,
            GlyphKind::Outline,
            0,
        ));
        s.cache.cached_glyphs = Arc::new(vec![
            // cell 2, base, ink 36..49
            glyph_at(36.0, 4, cell.y, 2, 13.0, 51.0, false),
            // cell 2, subscript, 0-advance mark whose char is cell 3; ink 34..50
            sub,
            // cell 4, next base
            glyph_at(50.0, 4, cell.y, 4, 26.0, 77.6, false),
        ]);
        s.selection.anchor = Some(CellPoint { col: 3, line: 4 });
        s.selection.active = Some(CellPoint { col: 3, line: 4 });

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 34.0, "highlight starts at the subscript's ink");
        assert_eq!(r.pos().x + r.size().x, 50.0, "highlight ends at the subscript's ink edge");
    }

    /// A two-cell emoji glyph with ink centered in its advance rect.
    fn wide_emoji_at(
        x: f32,
        row: usize,
        ch: f32,
        cell_col: u32,
        ink_w: f32,
        packed_end: f32,
        cells: u8,
    ) -> Primitive {
        let mut g = GlyphPrimitive::new(
            Vec2::new(x, row as f32 * ch),
            Vec2::new(ink_w, ch),
            cell_col,
            true,
            false,
            packed_end,
            packed_end - x,
            U16Vec2::ZERO,
            U16Vec2::ZERO,
            0xffff_ffff,
            GlyphKind::Bitmap,
            0,
        );
        g.cells = cells;
        Primitive::Glyph(g)
    }

    /// A drag edge inside a two-cell emoji snaps to the whole glyph.
    #[test]
    fn cell_drag_snaps_to_a_wide_emoji_boundary() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            // `☝🏻`: cells 0..2, advance rect [0, 34).
            wide_emoji_at(0.0, 4, cell.y, 0, 32.3, 34.0, 2),
            // The following,  at cell 3, advance [51, 68.
            glyph_at(51.0, 4, cell.y, 3, 11.0, 68.0, false),
        ]);
        // A drag edge in the emoji's trailing half still snaps to the whole glyph.
        assert_eq!(s.snap_drag_edge(20.0, 4, false), 0.0, "left edge snaps to the emoji start");
        assert_eq!(s.snap_drag_edge(20.0, 4, true), 34.0, "right edge snaps to the emoji end");
        assert_eq!(s.snap_drag_edge(1.0, 4, false), 0.0, "leading edge still the emoji start");
        // The paren is its own glyph.
        assert_eq!(s.snap_drag_edge(55.0, 4, false), 51.0);
        assert_eq!(s.snap_drag_edge(55.0, 4, true), 68.0);
    }

    /// The `☝🏻 (` drag spans both whole glyphs, not a sub-cell.
    #[test]
    fn selection_rects_cell_drag_over_emoji_and_paren_spans_whole_glyphs() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.selection.mode = SelectionMode::Cell;
        s.size = Vec2::new(340.0, 170.0);
        s.cache.cached_glyphs = Arc::new(vec![
            // `☝🏻`: cells 0..2.
            wide_emoji_at(0.0, 4, cell.y, 0, 32.3, 34.0, 2),
            // The ( at cell 3.
            glyph_at(51.0, 4, cell.y, 3, 11.0, 68.0, false),
        ]);
        // Right-to-left: press on the ( and drag to the emoji's trailing half.
        s.selection.anchor = Some(CellPoint { col: 3, line: 4 });
        s.selection.active = Some(CellPoint { col: 0, line: 4 });
        s.selection.drag_anchor_x = 55.0; // inside the (
        s.selection.drag_active_x = 20.0; // inside the emoji's trailing half

        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 0.0, "the highlight must start at the emoji's leading cell");
        assert_eq!(
            r.pos().x + r.size().x,
            68.0,
            "the highlight must end at the paren's trailing edge"
        );

        // L-to-R, emoji to paren spans the same whole-glyph extent.
        s.selection.anchor = Some(CellPoint { col: 0, line: 4 });
        s.selection.active = Some(CellPoint { col: 3, line: 4 });
        s.selection.drag_anchor_x = 20.0; // inside the emoji
        s.selection.drag_active_x = 55.0; // inside the (
        let rects = s.selection_rects();
        assert_eq!(rects.len(), 1);
        let r = &rects[0];
        assert_eq!(r.pos().x, 0.0);
        assert_eq!(r.pos().x + r.size().x, 68.0);
    }

    /// A two-cell emoji's trailing half maps via `cells`, not advance.
    #[test]
    fn packed_cell_col_sub_uses_the_wide_emojis_cells_field() {
        let cell = Vec2::new(17.0, 36.0);
        let mut s = selection_surface(cell, 5);
        s.cache.cached_glyphs = Arc::new(vec![
            // `☝🏻`: cells 0..2, advance [0, 34).
            wide_emoji_at(0.0, 4, cell.y, 0, 32.3, 34.0, 2),
            // The,  at cell 3, advance [51, 68.
            glyph_at(51.0, 4, cell.y, 3, 11.0, 68.0, false),
        ]);
        assert_eq!(s.packed_cell_col_sub(5.0, 4), Some(0), "leading half maps to the lead cell 0");
        assert_eq!(
            s.packed_cell_col_sub(20.0, 4),
            Some(1),
            "trailing half maps to the trailing cell 1"
        );
        assert_eq!(s.packed_cell_col_sub(55.0, 4), Some(3), "past the emoji maps to the ( cell 3");
    }
}
