// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::sync::{Arc, Mutex};

use glam::{U16Vec2, Vec2, Vec4};
use vello_cpu::Pixmap;
use winit::keyboard::ModifiersState;

use jetfish_engine::{CellPoint, Engine, Geometry, Input, Lifecycle, Rendering, Selection};
use jetfish_geometry::ScrollAnchor;
use jetfish_gpu::alt_grid_vscale;
use jetfish_gpu::grid_vscale;
use jetfish_primitive::Primitive;

use super::SelectionMode;
use super::motion_cell_changed;
use super::resize_changes_grid;
use super::scrollbar_thumb_x;
use super::should_forward_motion;
use super::split_local_cursor;
use super::trim_copy;
use super::viewport_cell_at;
use crate::RenderConfig;

#[test]
fn wheel_button_prefers_horizontal_and_maps_direction() {
    // Horizontal wins over vertical, and the macOS convention maps
    // positive x to the wheel-left button (content scrolls left).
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
    // Regression: a very short window (viewport.y < SCROLLBAR_MIN_THUMB)
    // used to call `clamp(SCROLLBAR_MIN_THUMB, viewport.y)` with
    // `min > max` and panic. The thumb must fill the whole tiny track.
    let viewport = Vec2::new(1330.0, 26.0);
    let sb = jetfish_gpu::scroll::Scrollbar::new(viewport, 1000.0, 0.0, 60.0, 1.0).unwrap();
    assert_eq!(sb.thumb.size.y, viewport.y);
    assert_eq!(sb.track.size.y, 0.0);

    // The normal path: the thumb is the viewport's line fraction of the
    // content (`rows / total`), not the raw px fraction: a leftover
    // margin must not inflate the thumb.
    let viewport = Vec2::new(1330.0, 400.0);
    let sb = jetfish_gpu::scroll::Scrollbar::new(viewport, 1000.0, 0.0, 60.0, 1.0).unwrap();
    assert_eq!(sb.thumb.size.y, 150.0); // 6 rows / 16 lines * 400
    let sb = jetfish_gpu::scroll::Scrollbar::new(viewport, 100_000.0, 0.0, 60.0, 1.0).unwrap();
    assert_eq!(sb.thumb.size.y, jetfish_gpu::config::SCROLLBAR_MIN_THUMB);
}

#[test]
fn scrollbar_thumb_stays_pinned_when_rows_step_on_resize() {
    // The thumb must not jump when `rows` steps on a height resize: the
    // viewport's top line stays pinned, so the thumb must too.
    let cell = 36.0;
    let content_h = 42.0 * cell; // 42 lines
    // A pinned top line: view_start = 42 - scroll_lines - rows = 7.
    let a =
        jetfish_gpu::scroll::Scrollbar::new(Vec2::new(1360.0, 900.0), content_h, 360.0, cell, 1.0)
            .unwrap();
    let b =
        jetfish_gpu::scroll::Scrollbar::new(Vec2::new(1360.0, 894.0), content_h, 396.0, cell, 1.0)
            .unwrap();
    // The thumb top is `view_start / total * viewport`: pinned.
    let expected_a = 7.0 / 42.0 * 900.0;
    let expected_b = 7.0 / 42.0 * 894.0;
    assert!(
        (a.thumb.pos.y - expected_a).abs() < 0.001,
        "a={}",
        a.thumb.pos.y
    );
    assert!(
        (b.thumb.pos.y - expected_b).abs() < 0.001,
        "b={}",
        b.thumb.pos.y
    );
    // The two thumb tops differ only by the viewport's own height change.
    assert!((a.thumb.pos.y - b.thumb.pos.y).abs() < 2.0);
}

#[test]
fn motion_forwarding_gates_on_mouse_modes() {
    // DEC 1003 (any-motion) forwards every move, even hover without a
    // button held.
    assert!(should_forward_motion(true, false, false, false));
    assert!(should_forward_motion(true, false, true, false));
    // DEC 1002 (button-motion) forwards only while a button is held:
    // pi's fullscreen selection drags rely on this.
    assert!(should_forward_motion(false, true, true, false));
    assert!(!should_forward_motion(false, true, false, false));
    // No mouse motion tracking → never forward.
    assert!(!should_forward_motion(false, false, true, false));
    assert!(!should_forward_motion(false, false, false, false));
    // A local text-selection drag always suppresses forwarding, even in
    // any-motion mode (Shift-click selection).
    assert!(!should_forward_motion(true, false, true, true));
    assert!(!should_forward_motion(false, true, true, true));
}

#[test]
fn motion_dedup_forwards_only_on_cell_change() {
    let cell = |x, y| U16Vec2::new(x, y);
    // The first motion event always forwards (no previous cell).
    assert!(motion_cell_changed(None, cell(5, 3)));
    // A sub-cell pixel jitter maps to the same cell: no forward: this is
    // what prevents a spurious Drag/Moved from resetting the child's
    // double-click tracking (herdr/PI).
    assert!(!motion_cell_changed(Some(cell(5, 3)), cell(5, 3)));
    // Crossing a cell boundary forwards again.
    assert!(motion_cell_changed(Some(cell(5, 3)), cell(6, 3)));
    assert!(motion_cell_changed(Some(cell(5, 3)), cell(5, 4)));
    assert!(motion_cell_changed(Some(cell(5, 3)), cell(4, 3)));
}

/// One forwarded mouse event: button, column, row, pressed.
type MouseEvent = (vtty::MouseButton, u16, u16, bool);

/// The recorder's shared event log.
type MouseLog = std::rc::Rc<std::cell::RefCell<Vec<MouseEvent>>>;

/// A `TextEngine` reporting DEC 1002 (button-motion) and recording every
/// forwarded mouse event, so click/drag forwarding is observable.
struct MouseRecorder {
    cell: Vec2,
    rows: usize,
    events: MouseLog,
}

impl Rendering for MouseRecorder {
    fn layout(
        &mut self,
        _w: f32,
        _t: f32,
        _b: f32,
    ) -> jetfish_protocol::Result<(Arc<Vec<Primitive>>, Vec<Arc<Pixmap>>)> {
        Ok((Arc::new(Vec::new()), Vec::new()))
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
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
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

fn mouse_recorder_surface(events: MouseLog) -> super::TerminalSurface {
    super::TerminalSurface::new(
        Box::new(MouseRecorder {
            cell: Vec2::new(9.0, 18.0),
            rows: 24,
            events,
        }) as Engine,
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
    s.cursor_pos = Vec2::new(9.0, 18.0); // cell (1,1)
    s.handle_event(&left_press(), &mut None);
    // A sub-cell jitter between press and release stays in cell (1,1).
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
    s.cursor_pos = Vec2::new(9.0, 18.0); // cell (1,1)
    s.handle_event(&left_press(), &mut None);
    s.handle_event(&pointer_moved(18.0, 18.0), &mut None); // cell (2,1)
    assert_eq!(
        *events.borrow(),
        vec![
            (vtty::MouseButton::Left, 1, 1, true),
            (vtty::MouseButton::Motion, 2, 1, true),
        ],
        "a real drag must forward the motion"
    );
}

#[test]
fn cell_at_floors_sub_cell_pixel_jitter_to_the_same_cell() {
    // The dedup relies on `cell_at` flooring pixel → cell, so a 1-pixel
    // jitter within a cell never changes the reported cell. Cell is 9×18.
    let cell = |p: Vec2| {
        (p / Vec2::new(9.0, 18.0))
            .floor()
            .max(Vec2::ZERO)
            .as_u16vec2()
    };
    let at = |x: f32, y: f32| cell(Vec2::new(x, y));
    assert_eq!(at(20.0, 40.0), at(20.9, 40.9)); // same cell
    assert_eq!(at(20.0, 40.0), U16Vec2::new(2, 2));
    assert_ne!(at(20.0, 40.0), at(27.0, 40.0)); // crossed x boundary
    assert_ne!(at(20.0, 40.0), at(20.0, 54.0)); // crossed y boundary
}

#[test]
fn viewport_cell_at_shifts_for_sub_cell_scroll() {
    // 9×18 cells, scrolled up 4px (`frac = 4`): the glyphs shift down by
    // 4px, so a click in the top 4px of a row maps to the row above, not
    // the row below.
    let cell = |x: f32, y: f32| viewport_cell_at(Vec2::new(x, y), Vec2::new(9.0, 18.0), 4.0);
    assert_eq!(cell(0.0, 17.0), U16Vec2::new(0, 0)); // bottom of row 0
    assert_eq!(cell(0.0, 21.0), U16Vec2::new(0, 0)); // top of row 1 shifted → row 0
    assert_eq!(cell(0.0, 22.0), U16Vec2::new(0, 1)); // past the frac → row 1
    assert_eq!(cell(0.0, 3.0), U16Vec2::new(0, 0)); // sliver clamps to row 0
    // No scroll: frac 0, the top of row 1 is row 1.
    let flat = |x: f32, y: f32| viewport_cell_at(Vec2::new(x, y), Vec2::new(9.0, 18.0), 0.0);
    assert_eq!(flat(0.0, 18.0), U16Vec2::new(0, 1));
}

#[test]
fn viewport_cell_at_subtracts_the_bottom_anchor_margin() {
    // 9×18 cells, 5-row grid, viewport inner height 99px (5.5 cells): the
    // bottom-anchor glue shifts content down by the 9px leftover. A click
    // near a cell's bottom must map to that cell.
    let margin = 99.0 - 5.0 * 18.0; // 9px
    let cell = |x: f32, y: f32| viewport_cell_at(Vec2::new(x, y), Vec2::new(9.0, 18.0), margin);
    assert_eq!(cell(0.0, 89.0), U16Vec2::new(0, 4)); // bottom of row 4
    assert_eq!(cell(0.0, 98.0), U16Vec2::new(0, 4)); // shifted → still row 4
    assert_eq!(cell(0.0, 8.0), U16Vec2::new(0, 0)); // top clamps to row 0
}

#[test]
fn alt_grid_vscale_keeps_glyph_size() {
    // The stretch was removed: glyph/cell sizes stay fixed on resize, so
    // the sub-cell margin is a gap, not a stretch.
    assert_eq!(alt_grid_vscale(99.0, 18.0, true, false), 1.0);
    assert_eq!(alt_grid_vscale(90.0, 18.0, true, false), 1.0);
    assert_eq!(alt_grid_vscale(99.0, 18.0, false, false), 1.0);
    assert_eq!(alt_grid_vscale(99.0, 18.0, true, true), 1.0);
}

#[test]
fn grid_vscale_keeps_glyph_size() {
    // Neither the main nor the alt screen stretches; the grid reflows,
    // glyph/cell sizes stay fixed.
    assert_eq!(grid_vscale(false, 99.0, 18.0, true, false), 1.0);
    assert_eq!(grid_vscale(true, 99.0, 18.0, true, false), 1.0);
}

#[test]
fn alt_grid_click_maps_to_the_unstretched_row() {
    // Without the stretch the effective cell height is the natural 18px,
    // so a click maps to the un-stretched row.
    let vscale = alt_grid_vscale(99.0, 18.0, true, false);
    let cell_h = 18.0 * vscale;
    let cell = |y: f32| viewport_cell_at(Vec2::new(0.0, y), Vec2::new(9.0, cell_h), 0.0);
    assert_eq!(cell(17.0), U16Vec2::new(0, 0));
    assert_eq!(cell(18.0), U16Vec2::new(0, 1));
}

#[test]
fn scrollbar_thumb_x_anchors_to_the_surface_not_the_grid() {
    // The scrollbar is window chrome: its margin sits at the window/split
    // right edge. The grid's right padding must not inset the thumb (the
    // old grid-relative x left it `padding.right` too far from the edge).
    assert!((scrollbar_thumb_x(800.0, 6.0, 1.0) - 791.0).abs() < 0.01);
    // 2x DPI doubles both the thumb width and the margin.
    assert!((scrollbar_thumb_x(800.0, 12.0, 2.0) - 782.0).abs() < 0.01);
}

#[test]
fn surface_cursor_keeps_the_padding_local_cursor_drops_it() {
    // `local_cursor` maps to grid coords (padding subtracted) for cell
    // selection; `surface_cursor` keeps surface coords for overlay
    // hit-testing (the scrollbar thumb is drawn in surface coords).
    let mut surface = selection_surface(Vec2::new(9.0, 18.0), 5);
    surface.rect = Vec4::new(0.0, 0.0, 1.0, 1.0);
    let pad = surface.pad();
    assert_eq!(surface.surface_cursor(100.0, 50.0), Vec2::new(100.0, 50.0));
    assert_eq!(
        surface.local_cursor(100.0, 50.0),
        Vec2::new(100.0 - pad.x, 50.0 - pad.y),
    );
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

/// A `TextEngine` that records `resize` calls, so the window shell's
/// resize propagation can be asserted without a GPU/window.
struct ResizeRecorder {
    resizes: Arc<Mutex<Vec<Vec2>>>,
    layouts: Arc<Mutex<usize>>,
    cell: Vec2,
}

impl Rendering for ResizeRecorder {
    fn layout(
        &mut self,
        _w: f32,
        _t: f32,
        _b: f32,
    ) -> jetfish_protocol::Result<(Arc<Vec<Primitive>>, Vec<Arc<Pixmap>>)> {
        *self.layouts.lock().unwrap() += 1;
        Ok((Arc::new(Vec::new()), Vec::new()))
    }

    fn set_font_size(&mut self, _size: f32) {}
    fn font_size(&self) -> f32 {
        14.0
    }

    fn cell_size(&self) -> Vec2 {
        self.cell
    }
}

impl Input for ResizeRecorder {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
}

impl Geometry for ResizeRecorder {
    fn resize(&mut self, size: Vec2) {
        self.resizes.lock().unwrap().push(size);
    }
}

impl Lifecycle for ResizeRecorder {}

impl Selection for ResizeRecorder {}

/// A freshly created surface sizes its grid from the window's actual dims
/// immediately (no `Resized` event is guaranteed for a new window).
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
    assert_eq!(*resizes.lock().unwrap(), vec![Vec2::new(800.0, 600.0)]);
}

/// The engine sizes its grid from the padding-adjusted inner extent;
/// passing the full window size made the scroll math disagree by the padding.
#[test]
fn handle_resize_subtracts_padding_before_sizing_the_grid() {
    let resizes = Arc::new(Mutex::new(Vec::new()));
    let engine: Engine = Box::new(ResizeRecorder {
        resizes: resizes.clone(),
        layouts: Arc::new(Mutex::new(0)),
        cell: Vec2::new(17.0, 36.0),
    });
    let render = RenderConfig {
        padding: jetfish_geometry::Padding {
            top: 10.0,
            right: 10.0,
            bottom: 10.0,
            left: 10.0,
        },
        ..RenderConfig::default()
    };
    let shared = super::SharedConfig {
        scale_factor: 2.0,
        render,
        scroll_anchor: ScrollAnchor::Bottom,
    };
    let mut surface = super::TerminalSurface::new(engine, &shared);
    surface.handle_resize(800, 600);
    // 10px logical padding × scale 2.0 = 20px physical per side.
    assert_eq!(
        *resizes.lock().unwrap(),
        vec![Vec2::new(800.0 - 40.0, 600.0 - 40.0)]
    );
}

/// A rapid drag reflows on every `Resized` but defers the glyph layout/upload
/// to the next `redraw_layout` (per-event layout lagged and left the old
/// drawable stretched: the "lazy afterimage").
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
    assert_eq!(*resizes.lock().unwrap(), vec![Vec2::new(800.0, 600.0)]);
    assert_eq!(*layouts.lock().unwrap(), 0, "layout is deferred");
    assert!(
        surface.resize_dirty,
        "the resize must flag the next redraw for layout"
    );
}

/// A `TextEngine` with a fixed cursor row and scrollback height, so the
/// input-scroll helper can be asserted without a GPU/window.
struct ScrollInputRecorder {
    cell: Vec2,
    rows: usize,
    cursor_row: u16,
    full_height: f32,
    is_alt: bool,
}

impl Rendering for ScrollInputRecorder {
    fn layout(
        &mut self,
        _w: f32,
        _t: f32,
        _b: f32,
    ) -> jetfish_protocol::Result<(Arc<Vec<Primitive>>, Vec<Arc<Pixmap>>)> {
        Ok((Arc::new(Vec::new()), Vec::new()))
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

impl Input for ScrollInputRecorder {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
}

impl Geometry for ScrollInputRecorder {
    fn cursor_cell(&self) -> U16Vec2 {
        U16Vec2::new(0, self.cursor_row)
    }

    fn full_height(&self) -> f32 {
        self.full_height
    }

    fn is_alt(&self) -> bool {
        self.is_alt
    }
}

impl Lifecycle for ScrollInputRecorder {}

impl Selection for ScrollInputRecorder {}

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
    surface.scroll_target = 18.0;
    surface.scroll_to_input_if_offscreen();
    assert_eq!(surface.scroll_target, 0.0, "offscreen input scrolls to it");

    // Half a cell: the cursor is still in the viewport → no scroll.
    let mut surface = scroll_input_surface(39);
    surface.scroll_target = 9.0;
    surface.scroll_to_input_if_offscreen();
    assert_eq!(surface.scroll_target, 9.0, "visible input stays put");
}

#[test]
fn typing_scrolls_when_the_cursor_sits_above_the_bottom() {
    // Cursor five rows above the bottom: scrolling fewer than five rows
    // keeps it in view; five or more pushes it out.
    let mut surface = scroll_input_surface(35);
    surface.scroll_target = 4.0 * 18.0;
    surface.scroll_to_input_if_offscreen();
    assert_eq!(surface.scroll_target, 4.0 * 18.0, "still in the viewport");

    surface.scroll_target = 5.0 * 18.0;
    surface.scroll_to_input_if_offscreen();
    assert_eq!(surface.scroll_target, 0.0, "cursor is offscreen");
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

    assert!(
        !surface.scrollbar_show(),
        "hover alone must not reveal the scrollbar"
    );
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
    // Even a scrolled-up target must not move: the alt screen has no
    // scrollback to return to.
    surface.scroll_target = 18.0;
    surface.scroll_to_input_if_offscreen();
    assert_eq!(surface.scroll_target, 18.0, "alt screen must not scroll");
}

#[test]
fn scroll_suppressed_covers_resize_and_scroll_to_input() {
    let mut surface = scroll_input_surface(39);
    assert!(
        !surface.scroll_suppressed(),
        "a fresh surface has no active debounce"
    );
    // Simulate a scroll-to-input: the momentum debounce arms.
    surface.scroll_target = 18.0;
    surface.scroll_to_input_if_offscreen();
    assert!(
        surface.scroll_suppressed(),
        "scroll-to-input arms the momentum debounce"
    );
    // A fresh resize debounce also suppresses, on its own.
    let mut surface = scroll_input_surface(39);
    surface.last_resize = crate::utils::time::Timer::now();
    assert!(
        surface.scroll_suppressed(),
        "a resize gesture also suppresses scroll"
    );
}

#[test]
fn scrollbar_thumb_none_when_content_fits_the_viewport() {
    // No scrollback → no thumb.
    let viewport = Vec2::new(400.0, 600.0);
    assert_eq!(
        jetfish_gpu::scroll::Scrollbar::new(viewport, 600.0, 0.0, 60.0, 1.0),
        None
    );
    assert_eq!(
        jetfish_gpu::scroll::Scrollbar::new(viewport, 400.0, 0.0, 60.0, 1.0),
        None
    );
}

#[test]
fn scrollbar_thumb_size_is_the_viewport_fraction_of_content() {
    // viewport 600, content 1200 → thumb is half the viewport (300).
    let geom = jetfish_gpu::scroll::Scrollbar::new(Vec2::new(400.0, 600.0), 1200.0, 0.0, 60.0, 1.0)
        .unwrap();
    assert!((geom.thumb.size.y - 300.0).abs() < 0.01);
    assert!((geom.track.size.y - 300.0).abs() < 0.01);
    assert_eq!(geom.thumb.pos.x, geom.track.pos.x);
}

#[test]
fn scrollbar_thumb_position_tracks_the_bottom_and_top() {
    // scroll_y = 0 is the bottom → thumb at the bottom of the track.
    let geom = jetfish_gpu::scroll::Scrollbar::new(Vec2::new(400.0, 600.0), 1200.0, 0.0, 60.0, 1.0)
        .unwrap();
    assert!((geom.thumb.pos.y - geom.track.size.y).abs() < 0.01);

    // scroll_y = max is the top → thumb at the top.
    let geom =
        jetfish_gpu::scroll::Scrollbar::new(Vec2::new(400.0, 600.0), 1200.0, 600.0, 60.0, 1.0)
            .unwrap();
    assert!(geom.thumb.pos.y.abs() < 0.01);
}

#[test]
fn scrollbar_thumb_drag_round_trips_to_the_same_scroll_offset() {
    // Dragging the thumb to its current position must map back to the
    // same scroll offset: `scroll_from_thumb_top` is the exact inverse of
    // the content-space thumb placement in `Scrollbar::new`.
    let viewport = Vec2::new(400.0, 600.0);
    let cell = 60.0;
    let content_h = 42.0 * cell; // 42 lines, 2520px
    for scroll_y in [0.0, 60.0, 360.0, 900.0, 1920.0] {
        let geom =
            jetfish_gpu::scroll::Scrollbar::new(viewport, content_h, scroll_y, cell, 1.0).unwrap();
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
    // Content shrank (clear / alt-exit): a stale scroll_y past the new
    // max must clamp instead of pushing the thumb off-track.
    let geom =
        jetfish_gpu::scroll::Scrollbar::new(Vec2::new(400.0, 600.0), 900.0, 10_000.0, 60.0, 1.0)
            .unwrap();
    // max_scroll = 300; clamped scroll_y = 300 = top → thumb at top.
    assert!(geom.thumb.pos.y.abs() < 0.01);
    assert!(geom.track.size.y > 0.0);
}

#[test]
fn scrollbar_max_scroll_snaps_to_whole_cells() {
    // A viewport with a sub-cell margin (610 = 16*36 + 34) must not shorten
    // the scrollable range: `max_scroll` snaps to whole cells.
    let viewport = Vec2::new(400.0, 610.0);
    let cell_h = 36.0;
    let content_h = 100.0 * cell_h;
    let max = (content_h - (viewport.y / cell_h).floor() * cell_h).max(0.0);
    assert_eq!(max, 3024.0); // (100 - 16) * 36
    let geom = jetfish_gpu::scroll::Scrollbar::new(viewport, content_h, max, cell_h, 1.0).unwrap();
    assert!(
        geom.thumb.pos.y.abs() < 0.01,
        "thumb must reach the top at max_scroll"
    );
}

#[test]
fn snapped_scroll_max_is_a_whole_cell_multiple() {
    // The raw `content - viewport` range is fractional when the viewport
    // has a sub-cell margin; the snapped range must be a whole-cell
    // multiple so `floor(scroll_y / cell_h)` reaches line 0 exactly.
    let cell_h: f32 = 36.0;
    let content_h: f32 = 100.0 * cell_h; // 3600
    let viewport_h: f32 = 610.0; // 16 cells + 34px margin
    let raw: f32 = (content_h - viewport_h).max(0.0); // 2990
    let snapped = super::snapped_scroll_max(content_h, viewport_h, cell_h);
    assert_eq!(snapped, 3024.0);
    assert!((snapped % cell_h).abs() < 0.001, "whole cells");
    assert_ne!(raw, snapped, "the margin must not shorten the range");
    // At the snapped max, the whole-cell scroll offset is exactly the
    // number of scrollable cells.
    assert_eq!((snapped / cell_h).round() as i64, 84);
}

#[test]
fn snapped_scroll_max_handles_exact_and_fitting_viewports() {
    // Exact grid (no margin): snapped == raw.
    assert_eq!(
        super::snapped_scroll_max(3600.0, 612.0, 36.0),
        3600.0 - 612.0
    );
    // Content fits the grid: no scrollable range.
    assert_eq!(super::snapped_scroll_max(576.0, 610.0, 36.0), 0.0);
    // Content shorter than the grid also has no range.
    assert_eq!(super::snapped_scroll_max(500.0, 610.0, 36.0), 0.0);
}

/// A sub-cell viewport (< 1 cell) must still count as one cell, matching
/// the engine's `cells_for_extent` (floors to 1).
#[test]
fn snapped_scroll_max_clamps_a_sub_cell_viewport_to_one_cell() {
    let cell_h = 34.0;
    let content_h = 100.0 * cell_h; // 3400
    // 20px and 42px viewports are both one row (the engine clamps to 1),
    // so their snapped scroll ranges must be identical.
    let a = super::snapped_scroll_max(content_h, 20.0, cell_h);
    let b = super::snapped_scroll_max(content_h, 42.0, cell_h);
    assert_eq!(a, b, "sub-cell viewports must share the 1-cell range");
    assert_eq!(a, content_h - cell_h);
    // 0-height still clamps to one cell rather than zero.
    assert_eq!(
        super::snapped_scroll_max(content_h, 0.0, cell_h),
        content_h - cell_h
    );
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

// Selection highlight placement (scroll + resize)

/// A `TextEngine` with a fixed cell grid and a whole-cell
/// `viewport_start_line`, so the selection-highlight rows can be asserted
/// without a GPU or window.
struct SelectionEngine {
    cell: Vec2,
    rows: usize,
    alt: std::rc::Rc<std::cell::Cell<bool>>,
    tracking: std::rc::Rc<std::cell::Cell<bool>>,
}

impl Rendering for SelectionEngine {
    fn layout(
        &mut self,
        _w: f32,
        _t: f32,
        _b: f32,
    ) -> jetfish_protocol::Result<(Arc<Vec<Primitive>>, Vec<Arc<Pixmap>>)> {
        Ok((Arc::new(Vec::new()), Vec::new()))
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
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
    fn mouse_mode(&self) -> u16 {
        if self.tracking.get() { 1000 } else { 0 }
    }
}

impl Geometry for SelectionEngine {
    fn is_alt(&self) -> bool {
        self.alt.get()
    }
}

impl Lifecycle for SelectionEngine {}

impl Selection for SelectionEngine {
    fn viewport_start_line(&self, scroll_px: f32) -> usize {
        (scroll_px / self.cell.y.max(1.0)).floor().max(0.0) as usize
    }
}

fn selection_surface(cell: Vec2, rows: usize) -> super::TerminalSurface {
    super::TerminalSurface::new(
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
    )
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
    if cfg!(target_os = "macos") {
        ModifiersState::META
    } else {
        ModifiersState::ALT
    }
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
    surface.selection_anchor = Some(CellPoint { col: 1, line: 10 });
    surface.selection_active = Some(CellPoint { col: 5, line: 12 });
    surface.selection_rectangle = false;
    surface.selection_mode = SelectionMode::Cell;
    surface.selecting = true;
    surface.alt_drag_anchor = Some(CellPoint { col: 1, line: 10 });

    // Enter the alt screen (nvim/herdr): the selection's abs-line coords
    // reference the main screen's content, so it must be cleared.
    alt.set(true);
    surface.sync_selection();
    assert_eq!(surface.selection_anchor, None);
    assert_eq!(surface.selection_active, None);
    assert!(!surface.selection_rectangle);
    assert!(!surface.selecting);
    assert_eq!(surface.alt_drag_anchor, None);

    // Leaving the alt screen clears a fresh alt-screen selection too.
    surface.selection_anchor = Some(CellPoint { col: 2, line: 3 });
    surface.selection_active = Some(CellPoint { col: 4, line: 5 });
    alt.set(false);
    surface.sync_selection();
    assert_eq!(surface.selection_anchor, None);
    assert_eq!(surface.selection_active, None);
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
    // A prior selection (e.g. Shift+drag) is still visible.
    surface.selection_anchor = Some(CellPoint { col: 1, line: 10 });
    surface.selection_active = Some(CellPoint { col: 5, line: 12 });
    surface.selection_rectangle = false;
    surface.selection_mode = SelectionMode::Cell;
    surface.alt_drag_anchor = Some(CellPoint { col: 2, line: 3 });

    // A plain left-press (no Shift) with mouse tracking on is forwarded
    // to the child, not a local gesture: it must clear the old selection.
    surface.handle_event(&left_press(), &mut None);
    assert_eq!(surface.selection_anchor, None);
    assert_eq!(surface.selection_active, None);
    assert_eq!(surface.alt_drag_anchor, None);
}

#[test]
fn selection_drag_autoscrolls_at_the_top_edge() {
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.cursor_pos = Vec2::new(9.0, -18.0); // above the viewport top
    s.selection_anchor = Some(CellPoint { col: 1, line: 10 });
    s.selection_active = Some(CellPoint { col: 1, line: 10 });
    s.selecting = true;
    s.selection_mode = SelectionMode::Cell;
    assert!(s.selection_drag_autoscroll(), "at the edge → auto-scroll");
    assert_eq!(
        s.selection_active,
        Some(CellPoint { col: 1, line: 0 }),
        "the active edge clamps to the top row"
    );
}

#[test]
fn selection_drag_autoscroll_is_idle_inside_the_viewport() {
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.cursor_pos = Vec2::new(9.0, 180.0); // inside the viewport
    s.selection_anchor = Some(CellPoint { col: 1, line: 10 });
    s.selection_active = Some(CellPoint { col: 1, line: 10 });
    s.selecting = true;
    s.selection_mode = SelectionMode::Cell;
    assert!(
        !s.selection_drag_autoscroll(),
        "inside the viewport → no auto-scroll"
    );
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
    s.selection_anchor = Some(CellPoint { col: 1, line: 5 });
    s.selection_active = Some(CellPoint { col: 1, line: 8 });
    s.handle_scroll(&wheel_line());
    // One wheel-up notch (LineDelta y=1) scrolls content down by 1 line
    // (the unit step is the line height).
    assert_eq!(
        s.selection_anchor,
        Some(CellPoint { col: 1, line: 6 }),
        "the anchor follows the content down"
    );
    assert_eq!(
        s.selection_active,
        Some(CellPoint { col: 1, line: 9 }),
        "the active edge follows the content down"
    );
}

#[test]
fn option_click_does_not_start_a_text_selection() {
    // Option+click is a link open gesture, not a text selection. The
    // old code still collapsed the selection on Option+press, so the
    // release copied a spurious cell (and opened the link on top).
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.cursor_pos = Vec2::new(2.0, 2.0);
    s.modifiers = link_modifier();
    s.handle_event(&left_press(), &mut None);
    assert!(
        s.alt_drag_anchor.is_some(),
        "Option+press is a pending link click"
    );
    assert!(
        s.selection_anchor.is_none(),
        "Option+press must not start a selection"
    );

    s.handle_event(&left_release(), &mut None);
    assert!(s.alt_drag_anchor.is_none());
    assert!(
        s.selection_anchor.is_none(),
        "Option+click opens a link instead of copying a selection"
    );
}

#[test]
fn option_drag_past_threshold_starts_rectangle_selection() {
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.cursor_pos = Vec2::new(0.0, 0.0);
    s.modifiers = link_modifier();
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
    assert!(
        s.alt_drag_anchor.is_none(),
        "the drag consumes the pending link click"
    );
    assert!(s.selecting, "Option+drag starts a selection");
    assert!(
        s.selection_rectangle,
        "Option+drag is a rectangle selection"
    );
    assert_eq!(s.selection_anchor, Some(CellPoint { col: 0, line: 0 }));
    assert_eq!(s.selection_active, Some(CellPoint { col: 1, line: 0 }));
}

#[test]
fn selection_rects_draws_a_single_cell_selection() {
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.selection_anchor = Some(CellPoint { col: 2, line: 0 });
    s.selection_active = Some(CellPoint { col: 2, line: 0 });
    let rects = s.selection_rects();
    assert_eq!(rects.len(), 1, "a one-cell selection must still highlight");
    assert_eq!(rects[0].pos().x, 2.0 * 9.0);
    assert_eq!(rects[0].size().x, 9.0);
}

#[test]
fn single_click_without_drag_never_selects_a_cell() {
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.cursor_pos = Vec2::new(0.0, 0.0);
    s.handle_event(&left_press(), &mut None);
    assert_eq!(
        s.selection_anchor, None,
        "a plain press must not select a cell"
    );
    assert_eq!(s.selection_active, None);
    s.handle_event(&left_release(), &mut None);
    assert_eq!(s.selection_anchor, None);
    assert_eq!(s.selection_active, None);
}

#[test]
fn content_shift_ignores_the_sub_cell_remainder_when_scrolled() {
    let s = selection_surface(Vec2::new(9.0, 18.0), 24);
    assert_eq!(s.content_shift(18.0 * 2.0 + 7.0), 0.0);
}

#[test]
fn selection_rects_cull_lines_above_during_sub_cell_scroll() {
    // `scroll_y = 2 cells + half a cell`: the line above the viewport is
    // filtered out (no sliver), so its selection highlight is culled too.
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.scroll_y = 18.0 * 2.0 + 9.0; // frac = 9.0, view_start = 2
    s.selection_anchor = Some(CellPoint { col: 0, line: 1 }); // the line above (row -1)
    s.selection_active = Some(CellPoint { col: 2, line: 2 }); // row 0
    let rects = s.selection_rects();
    let ys: Vec<f32> = rects.iter().map(|r| r.pos().y).collect();
    assert_eq!(
        ys,
        vec![0.0],
        "the line above the viewport must not highlight"
    );
}

#[test]
fn selection_rects_skip_lines_above_the_viewport() {
    // Lines above the viewport are filtered out (no sub-cell slivers),
    // so they must not be drawn over row 0.
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.scroll_y = 18.0 * 2.0 + 9.0; // view_start = 2
    s.selection_anchor = Some(CellPoint { col: 0, line: 0 }); // row -2: above
    s.selection_active = Some(CellPoint { col: 0, line: 3 }); // row 1
    let rects = s.selection_rects();
    let ys: Vec<f32> = rects.iter().map(|r| r.pos().y).collect();
    assert_eq!(
        ys,
        vec![0.0, 18.0],
        "rows above the viewport must be culled"
    );
}

#[test]
fn selection_rects_full_width_matches_the_grid_on_resize() {
    // A viewport width with a sub-cell margin (100px, 9px cells) has 11 grid
    // columns; the full-width highlight spans 11 cells, not `ceil`'s 12.
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.rect = Vec4::new(0.0, 0.0, 100.0, 1.0); // state is None → viewport_w = rect.z
    s.selection_anchor = Some(CellPoint { col: 0, line: 0 });
    s.selection_active = Some(CellPoint { col: 1, line: 2 }); // lines 0..2; line 1 is full-width
    let rects = s.selection_rects();
    // Line 1 (middle) is the full-width row.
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
    // Triple-click stores the active column as the `u16::MAX` "full
    // line" sentinel. The highlight must clamp that to the grid width
    // (`viewport_cols`), not draw a 65535-cell rect.
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.rect = Vec4::new(0.0, 0.0, 100.0, 1.0); // 11 grid columns
    s.selection_anchor = Some(CellPoint { col: 0, line: 5 });
    s.selection_active = Some(CellPoint {
        col: u16::MAX,
        line: 5,
    });
    let rects = s.selection_rects();
    assert_eq!(rects.len(), 1);
    let r = &rects[0];
    assert_eq!(r.pos().x, 0.0);
    assert_eq!(
        r.size().x,
        99.0,
        "full-line highlight must span 11 cells, not u16::MAX"
    );
}

#[test]
fn selection_rects_follow_a_double_clicked_word_on_scroll() {
    // Whole-cell scroll: view_start = floor(36/18) = 2. The word on line
    // 5 (cols 2..=6) moves to viewport row 3, same columns.
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.scroll_y = 18.0 * 2.0;
    s.selection_anchor = Some(CellPoint { col: 2, line: 5 });
    s.selection_active = Some(CellPoint { col: 6, line: 5 });
    let rects = s.selection_rects();
    assert_eq!(rects.len(), 1);
    let r = &rects[0];
    assert_eq!(r.pos().x, 2.0 * 9.0, "word x must not move on scroll");
    assert_eq!(r.pos().y, (5 - 2) as f32 * 18.0, "word follows the scroll");
    assert_eq!(r.size().x, (6 + 1 - 2) as f32 * 9.0);
}

#[test]
fn selection_rects_follow_a_triple_clicked_line_on_scroll() {
    // Triple-click on line 5, scrolled up two cells: the full-line
    // highlight lands on viewport row 3 and spans the whole grid.
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.rect = Vec4::new(0.0, 0.0, 100.0, 1.0); // 11 grid columns
    s.scroll_y = 18.0 * 2.0;
    s.selection_anchor = Some(CellPoint { col: 0, line: 5 });
    s.selection_active = Some(CellPoint {
        col: u16::MAX,
        line: 5,
    });
    let rects = s.selection_rects();
    assert_eq!(rects.len(), 1);
    let r = &rects[0];
    assert_eq!(r.pos().x, 0.0);
    assert_eq!(r.pos().y, (5 - 2) as f32 * 18.0);
    assert_eq!(r.size().x, 11.0 * 9.0);
}

#[test]
fn selection_rects_follow_a_word_when_resizing_width() {
    // A double-clicked word is stored in absolute columns, so a width
    // resize must not shift its highlight (hard-wrap: the text does not
    // reflow). Only the full-width rows track the new grid width.
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.rect = Vec4::new(0.0, 0.0, 200.0, 1.0); // 22 grid columns
    s.selection_anchor = Some(CellPoint { col: 2, line: 5 });
    s.selection_active = Some(CellPoint { col: 6, line: 5 });
    let rects = s.selection_rects();
    assert_eq!(rects.len(), 1);
    let r = &rects[0];
    assert_eq!(r.pos().x, 2.0 * 9.0);
    assert_eq!(r.size().x, (6 + 1 - 2) as f32 * 9.0);
    // A multi-line selection's middle rows span the new grid width.
    s.selection_anchor = Some(CellPoint { col: 0, line: 0 });
    s.selection_active = Some(CellPoint { col: 1, line: 2 });
    let rects = s.selection_rects();
    assert_eq!(rects.len(), 3); // lines 0, 1, 2
    assert_eq!(rects[1].size().x, 22.0 * 9.0, "middle row spans 22 cells");
}

#[test]
fn selection_rects_cull_a_selection_scrolled_fully_off() {
    // The selected line is entirely above the viewport (row < -1): no
    // highlight rects may be produced.
    let mut s = selection_surface(Vec2::new(9.0, 18.0), 24);
    s.scroll_y = 18.0 * 5.0; // view_start = 5
    s.selection_anchor = Some(CellPoint { col: 0, line: 2 }); // row 2 - 5 = -3: culled
    s.selection_active = Some(CellPoint { col: 3, line: 2 });
    assert!(s.selection_rects().is_empty());
}

#[test]
fn resize_changes_grid_only_when_cols_or_rows_shift() {
    let cell = Vec2::new(9.0, 18.0);
    // Pixel-only: same cols/rows, the extra px is the padding remainder.
    assert!(!resize_changes_grid(
        Vec2::new(1880.0, 1994.0),
        Vec2::new(1880.0, 1996.0),
        cell,
    ));
    // Width crosses a column boundary.
    assert!(resize_changes_grid(
        Vec2::new(1880.0, 1996.0),
        Vec2::new(1890.0, 1996.0),
        cell,
    ));
    // Height crosses a row boundary.
    assert!(resize_changes_grid(
        Vec2::new(1880.0, 1996.0),
        Vec2::new(1880.0, 2016.0),
        cell,
    ));
}
