// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `GpuState` unit tests: frame-build geometry, buffer change-detection,
//! and the render-pass draw-order helpers.

use glam::{U16Vec2, Vec2, Vec4};

use jetfish_engine::{Geometry, Input, Lifecycle, Selection};
use jetfish_primitive::{GlyphKind, GlyphPrimitive};

use super::*;
use crate::scroll::{YShift, compute_y_shift};
use crate::utils::rect::union_rect;
use crate::window::{SplitDirection, Tab};
use crate::{RenderConfig, SharedConfig, TerminalSurface};

// buffer change-detection hash

#[test]
fn post_tui_short_buffer_stays_top_anchored() {
    // zi's exit leaves a short buffer (5 content lines) in a 28-row
    // viewport. The sub-cell remainder (28px here) must not push the
    // content down: it stays at the top (y_shift 0).
    assert_eq!(post_tui_shift(1036.0, 36.0, false), 0.0);
}

#[test]
fn post_tui_overflowing_buffer_holds_the_bottom_glue() {
    // A raw buffer that still overflows the viewport keeps the grid
    // glued to the bottom edge by the sub-cell remainder.
    assert_eq!(post_tui_shift(1036.0, 36.0, true), 28.0);
    // No remainder → no shift.
    assert_eq!(post_tui_shift(1008.0, 36.0, true), 0.0);
}

#[test]
fn buf_hash_is_deterministic_and_distinguishes_content() {
    assert_eq!(buf_hash(b"cursor on"), buf_hash(b"cursor on"));
    assert_ne!(buf_hash(b"cursor on"), buf_hash(b"cursor off"));
    assert_ne!(buf_hash(&[0_u8; 4]), buf_hash(&[1_u8; 4]));
}

// compute_y_shift resize-anchor rules

const CELL: f32 = 34.0;

fn shift(
    text_bottom: f32,
    viewport_h: f32,
    scroll_y: f32,
    anchor: ScrollAnchor,
    content_overflows: bool,
) -> f32 {
    compute_y_shift(YShift {
        text_bottom,
        viewport_h,
        cell_h: CELL,
        scroll_y,
        viewport_cropped: true,
        anchor,
        bottom_up: false,
        content_overflows,
    })
}

#[test]
fn yshift_auto_glues_bottom_anchored_content() {
    // A buffer that overflows the viewport bottom-anchors: the glue is
    // the leftover margin, so the prompt rides the viewport bottom
    // ( whole-cell jump).
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL; // 850
    let text_bottom = grid_h - 8.0; // 842
    assert_eq!(
        shift(text_bottom, vh, 0.0, ScrollAnchor::Auto, true),
        vh - grid_h // 4, the margin
    );
}

#[test]
fn yshift_sub_cell_viewport_clamps_the_glue_to_zero() {
    // A viewport smaller than one cell must not shift the grid up
    // (the old negative glue made the prompt jump off-screen as a resize
    // crossed the one-row boundary).
    let vh = 32.0; // < CELL (34)
    let grid_h = CELL; // snapped_grid_h clamps to one cell
    let text_bottom = grid_h - 8.0;
    assert_eq!(shift(text_bottom, vh, 0.0, ScrollAnchor::Auto, true), 0.0);
}

#[test]
fn yshift_shrink_transient_with_ink_bottom_snaps_to_the_cell() {
    // The shrink transient whose last row has no cell background: `text_bottom`
    // ends a descent short of the content's cell, so the glue must snap up to
    // it (the prompt's cell bottom stays pinned).
    let vh = 174.0;
    let grid_h = (vh / CELL).floor() * CELL; // 5 cells = 170
    let ink = grid_h + CELL - 8.0; // the 6-row old content's ink = 196
    assert_eq!(
        shift(ink, vh, 0.0, ScrollAnchor::Auto, true),
        vh - (grid_h + CELL) // 174 - 204 = -30
    );
}

#[test]
fn yshift_grow_transient_glues_the_old_content_cell() {
    // The grow transient: the old content is a whole cell shorter than the
    // new grid. Glue the content's own cell so the prompt's cell bottom is
    // pinned for the one frame before the shell reflows.
    let vh = 238.0; // 7 cells
    let content = 204.0; // 6 cells: the old rows
    assert_eq!(
        shift(content, vh, 0.0, ScrollAnchor::Auto, true),
        vh - content // 238 - 204 = 34
    );
}

#[test]
fn yshift_shrink_transient_with_cell_bottom_glues_negative() {
    // The shrink transient with a cell background: the old content is a
    // whole-cell multiple taller than the new grid. The negative shift
    // pins the content's bottom (the prompt) and clips the top.
    let vh = 552.0;
    let content = 578.0; // 17 cells: the old rows
    assert_eq!(
        shift(content, vh, 0.0, ScrollAnchor::Auto, true),
        vh - content // 552 - 578 = -26
    );
}

#[test]
fn yshift_auto_keeps_short_content_top_anchored() {
    // A short buffer (fresh prompt) stays at the top: no glue.
    assert_eq!(shift(68.0, 854.0, 0.0, ScrollAnchor::Auto, false), 0.0);
}

#[test]
fn yshift_short_prompt_in_tiny_viewport_stays_top() {
    // A 2-line prompt in a 3-row viewport fits: top-anchored.
    let vh = 102.0; // 3 rows × 34
    let text_bottom = 68.0; // bottom of row 1 = top of row 2
    assert_eq!(shift(text_bottom, vh, 0.0, ScrollAnchor::Auto, false), 0.0);
}

#[test]
fn yshift_bottom_anchor_glues_only_when_filled() {
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL;
    // Overflowing → glue to the cell bottom (the margin).
    assert_eq!(
        shift(grid_h - 8.0, vh, 0.0, ScrollAnchor::Bottom, true),
        vh - grid_h
    );
    // Fits → top-anchored, not glued to the bottom.
    assert_eq!(shift(68.0, vh, 0.0, ScrollAnchor::Bottom, false), 0.0);
}

#[test]
fn yshift_off_follows_the_auto_rule() {
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL;
    let text_bottom = grid_h - 8.0;
    assert_eq!(
        shift(text_bottom, vh, 0.0, ScrollAnchor::Off, true),
        vh - grid_h,
        "overflowing content must glue for Off"
    );
    assert_eq!(shift(68.0, vh, 0.0, ScrollAnchor::Off, false), 0.0);
}

#[test]
fn yshift_top_anchors_at_zero() {
    // The ALT screen is a fixed top-anchored grid: no shift. The
    // statusline is nvim's content, so the terminal must not shift the
    // grid to chase it.
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL;
    for text_bottom in [grid_h, grid_h + 0.2] {
        assert_eq!(
            shift(text_bottom, vh, 0.0, ScrollAnchor::Top, true),
            0.0,
            "the alt screen does not shift the grid"
        );
    }
}

#[test]
fn yshift_center_centers_the_content() {
    let vh = 854.0;
    let text_bottom = 500.0;
    assert_eq!(
        shift(text_bottom, vh, 0.0, ScrollAnchor::Center, false),
        (vh - text_bottom) * 0.5
    );
}

#[test]
fn yshift_glue_tracks_the_window_one_pixel_at_a_time() {
    // Growing the window by 1px must move the glued content by 1px:
    // not jump by a whole cell when `rows` steps (the 197 jitter).
    let grid_h = 850.0;
    let text_bottom = grid_h - 8.0;
    let before = shift(text_bottom, 854.0, 0.0, ScrollAnchor::Auto, true);
    let after = shift(text_bottom, 855.0, 0.0, ScrollAnchor::Auto, true);
    assert_eq!(after - before, 1.0);
}

#[test]
fn yshift_sub_cell_at_bottom_keeps_bottom_glue() {
    // A sub-cell scroll (< cell_h) is still the bottom anchor: the glue
    // applies without the sub-cell remainder (no partial line is shown).
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL;
    let text_bottom = grid_h - 8.0;
    assert_eq!(
        shift(text_bottom, vh, 5.0, ScrollAnchor::Auto, true),
        vh - grid_h
    );
}

#[test]
fn yshift_overflowing_buffer_ignores_cursor_blink_ink() {
    // The bottom-anchor is driven by the buffer overflowing, not the rendered
    // ink: the blink must not toggle the glue (the "missing margin-top" jitter).
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL; // 850
    let cursor_on = grid_h; // cursor block reaches the cell bottom
    let cursor_off = grid_h - CELL - 8.0; // prompt on the row above
    // A full blink cycle (on → off → on) keeps the same glue for both
    // the `Auto` and the explicit `Bottom` anchors.
    for anchor in [ScrollAnchor::Auto, ScrollAnchor::Bottom] {
        for ink in [cursor_on, cursor_off, cursor_on] {
            assert_eq!(
                shift(ink, vh, 0.0, anchor, true),
                vh - grid_h,
                "blink must not toggle the glue (anchor={anchor:?})",
            );
        }
    }
}

#[test]
fn yshift_overflowing_buffer_glues_an_overhanging_glyph() {
    // A powerline separator overhangs its cell (ink bottom = grid_h + 2).
    // The glue is the leftover margin, never `margin - cell_h`.
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL; // 850
    let overhang = grid_h + 2.0;
    assert_eq!(
        shift(overhang, vh, 0.0, ScrollAnchor::Auto, true),
        vh - grid_h
    );
}

#[test]
fn yshift_short_buffer_with_cursor_block_stays_top() {
    // The inverse of the blink toggle: a buffer that fits the viewport stays
    // top-anchored even when the cursor block makes the ink reach the cell
    // bottom (the old ink-based heuristic bottom-anchored it).
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL; // 850
    let cursor_block_ink = grid_h; // cursor block reaches the cell bottom
    assert_eq!(
        shift(cursor_block_ink, vh, 0.0, ScrollAnchor::Auto, false),
        0.0,
        "a fitting buffer must stay top-anchored despite the cursor block"
    );
}

#[test]
fn yshift_top_anchor_scrolled_up_stays_top_anchored() {
    // The ALT screen scrolled up (rare) is still top-anchored: no shift.
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL;
    let text_bottom = grid_h;
    assert_eq!(
        compute_y_shift(YShift {
            text_bottom,
            viewport_h: vh,
            cell_h: CELL,
            scroll_y: CELL * 2.0 + 5.0,
            viewport_cropped: true,
            anchor: ScrollAnchor::Top,
            bottom_up: false,
            content_overflows: true,
        }),
        0.0
    );
}

#[test]
fn yshift_scrolled_up_is_top_anchored() {
    // Scrolled up a full cell (or more): the engine renders the visible
    // window at y=0, so there is no bottom glue and no sub-cell shift.
    let vh = 854.0;
    let grid_h = (vh / CELL).floor() * CELL;
    let text_bottom = grid_h; // full buffer
    assert_eq!(
        compute_y_shift(YShift {
            text_bottom,
            viewport_h: vh,
            cell_h: CELL,
            scroll_y: CELL,
            viewport_cropped: true,
            anchor: ScrollAnchor::Bottom,
            bottom_up: false,
            content_overflows: true,
        }),
        0.0
    );
    // Sub-cell scrolled-up: still top-anchored (no sub-cell shift).
    assert_eq!(
        compute_y_shift(YShift {
            text_bottom,
            viewport_h: vh,
            cell_h: CELL,
            scroll_y: CELL * 2.0 + 5.0,
            viewport_cropped: true,
            anchor: ScrollAnchor::Bottom,
            bottom_up: false,
            content_overflows: true,
        }),
        0.0
    );
}

#[test]
fn yshift_uncropped_bottom_up_hugs_bottom() {
    let y = compute_y_shift(YShift {
        text_bottom: 68.0,
        viewport_h: 854.0,
        cell_h: CELL,
        scroll_y: 0.0,
        viewport_cropped: false,
        anchor: ScrollAnchor::Auto,
        bottom_up: true,
        content_overflows: false,
    });
    assert_eq!(y, 854.0 - 68.0);
}

#[test]
fn yshift_uncropped_overflow_shifts_up() {
    let y = compute_y_shift(YShift {
        text_bottom: 900.0,
        viewport_h: 854.0,
        cell_h: CELL,
        scroll_y: 0.0,
        viewport_cropped: false,
        anchor: ScrollAnchor::Auto,
        bottom_up: false,
        content_overflows: false,
    });
    assert_eq!(y, 854.0 - 900.0);
}

#[test]
fn yshift_uncropped_short_stays_zero() {
    let y = compute_y_shift(YShift {
        text_bottom: 68.0,
        viewport_h: 854.0,
        cell_h: CELL,
        scroll_y: 0.0,
        viewport_cropped: false,
        anchor: ScrollAnchor::Auto,
        bottom_up: false,
        content_overflows: false,
    });
    assert_eq!(y, 0.0);
}

struct TestEngine;
crate::stub_rendering!(TestEngine, 16.0);

impl Input for TestEngine {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
}

impl Geometry for TestEngine {}

impl Lifecycle for TestEngine {}

impl Selection for TestEngine {}

/// Records `report_focus` calls so the surface event wiring is assertable.
struct FocusRecordingEngine {
    calls: Arc<std::sync::Mutex<Vec<bool>>>,
}

crate::stub_rendering!(FocusRecordingEngine, 16.0);

impl Input for FocusRecordingEngine {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
    fn report_focus(&mut self, focused: bool) {
        self.calls.lock().unwrap().push(focused);
    }
}

impl Geometry for FocusRecordingEngine {}

impl Lifecycle for FocusRecordingEngine {}

impl Selection for FocusRecordingEngine {}

/// Records `set_color_scheme` calls so the surface event wiring is assertable.
struct ColorSchemeRecordingEngine {
    schemes: Arc<std::sync::Mutex<Vec<u8>>>,
}

crate::stub_rendering!(ColorSchemeRecordingEngine, 16.0);

impl Input for ColorSchemeRecordingEngine {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
}

impl Geometry for ColorSchemeRecordingEngine {}

impl Lifecycle for ColorSchemeRecordingEngine {
    fn set_color_scheme(&mut self, scheme: u8) {
        self.schemes.lock().unwrap().push(scheme);
    }
}

impl Selection for ColorSchemeRecordingEngine {}

fn shared() -> SharedConfig {
    SharedConfig {
        scale_factor: 1.0,
        render: RenderConfig {
            gamma: [0.5, 0.5, 0.5, 0.3],
            ..RenderConfig::default()
        },
        scroll_anchor: ScrollAnchor::Auto,
    }
}

fn surface_with_engine(engine: jetfish_engine::Engine) -> TerminalSurface {
    TerminalSurface::new(engine, &shared())
}

fn surface(rect: Vec4) -> TerminalSurface {
    let mut s = surface_with_engine(Box::new(TestEngine));
    s.rect = rect;
    s
}

#[test]
fn focused_event_forwards_to_engine() {
    let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut s = surface_with_engine(Box::new(FocusRecordingEngine {
        calls: calls.clone(),
    }));
    s.handle_event(&winit::event::WindowEvent::Focused(true), &mut None);
    s.handle_event(&winit::event::WindowEvent::Focused(false), &mut None);
    assert_eq!(*calls.lock().unwrap(), vec![true, false]);
}

#[test]
fn theme_changed_forwards_to_engine() {
    let schemes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut s = surface_with_engine(Box::new(ColorSchemeRecordingEngine {
        schemes: schemes.clone(),
    }));
    s.handle_event(
        &winit::event::WindowEvent::ThemeChanged(winit::window::Theme::Light),
        &mut None,
    );
    s.handle_event(
        &winit::event::WindowEvent::ThemeChanged(winit::window::Theme::Dark),
        &mut None,
    );
    assert_eq!(*schemes.lock().unwrap(), vec![2, 1]);
}

#[test]
fn union_and_area() {
    assert_eq!(
        union_rect(
            Vec4::new(0.0, 0.0, 1.0, 1.0),
            Vec4::new(1.0, 0.0, 1.0, 1.0)
        ),
        Vec4::new(0.0, 0.0, 2.0, 1.0)
    );
    assert_eq!(
        union_rect(
            Vec4::new(0.0, 0.0, 1.0, 0.5),
            Vec4::new(0.0, 0.5, 1.0, 0.5)
        ),
        Vec4::new(0.0, 0.0, 1.0, 1.0)
    );
}

#[test]
fn split_right_halves_width() {
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0));
}

#[test]
fn split_down_halves_height() {
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5));
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 1.0, 0.5));
}

#[test]
fn nested_split_right_then_down() {
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    // Focus the right half (B) and split it vertically.
    tab.focused = 1;
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 0.5));
    assert_eq!(tab.surfaces[2].rect, Vec4::new(0.5, 0.5, 0.5, 0.5));
}

#[test]
fn rects_derive_pixel_rects() {
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    assert_eq!(
        tab.rects(Vec4::new(0.0, 0.0, 1000.0, 500.0)).collect::<Vec<_>>(),
        vec![
            Vec4::new(0.0, 0.0, 500.0, 500.0),
            Vec4::new(500.0, 0.0, 500.0, 500.0)
        ]
    );
}

#[test]
fn close_focuses_sibling() {
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    tab.focused = 1; // close B (right) → backward sibling A
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 1);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 1.0));
    assert_eq!(tab.hovered, 0);
    assert_eq!(tab.focused, 0);
}

#[test]
fn close_first_surface_absorbs_into_forward_sibling() {
    // A | B horizontal. Close A (left) → forward sibling B absorbs A.
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    tab.focused = 0; // close A
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 1);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 1.0)); // B
}

#[test]
fn close_nested_focuses_split_sibling_not_outer() {
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A | B
    tab.focused = 1;
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B → B(top), C(bottom)
    tab.focused = 1; // close B (top-right)
    assert!(!tab.close_active());
    // Remaining: A (left) and C (bottom-right). C absorbs B → full right.
    assert_eq!(tab.surfaces.len(), 2);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0));
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0));
}

#[test]
fn close_vertical_then_horizontal_keeps_vertical_split() {
    // A B (vertical/top-bottom); B C (horizontal/left-right); close B →
    // A C vertical, B's space absorbed by C.
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A top, B bottom
    tab.focused = 1;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B left, C right
    tab.focused = 1; // close B
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 2);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5)); // A top
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 1.0, 0.5)); // C bottom (absorbed B)
}

#[test]
fn close_absorbs_into_sibling_band_proportionally() {
    // A B vertical; B C horizontal; C D horizontal; close B → C and D
    // share B's space proportionally (1:1).
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A top, B bottom
    tab.focused = 1;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B left, C right
    tab.focused = 2;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // C left, D right
    tab.focused = 1; // close B
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 3);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5)); // A top
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 0.5, 0.5)); // C bottom-left
    assert_eq!(tab.surfaces[2].rect, Vec4::new(0.5, 0.5, 0.5, 0.5)); // D bottom-right
    // Pixel rects follow the normalized rects.
    assert_eq!(
        tab.rects(Vec4::new(0.0, 0.0, 1000.0, 500.0)).collect::<Vec<_>>(),
        vec![
            Vec4::new(0.0, 0.0, 1000.0, 250.0),
            Vec4::new(0.0, 250.0, 500.0, 250.0),
            Vec4::new(500.0, 250.0, 500.0, 250.0),
        ]
    );
}

#[test]
fn close_deep_horizontal_band_expands_all_siblings() {
    // A B vertical; B C, C D, D E horizontal; close B → C D E share B's
    // space proportionally (preserving 2:1:1).
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A top, B bottom
    tab.focused = 1;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B left, C right
    tab.focused = 2;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // C left, D right
    tab.focused = 3;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // D left, E right
    tab.focused = 1; // close B
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 4);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5)); // A top
    // Original C:D:E widths were .25:.125:.125 (2:1:1), preserved.
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 0.5, 0.5)); // C
    assert_eq!(tab.surfaces[2].rect, Vec4::new(0.5, 0.5, 0.25, 0.5)); // D
    assert_eq!(tab.surfaces[3].rect, Vec4::new(0.75, 0.5, 0.25, 0.5)); // E
}

#[test]
fn close_absorbs_into_vertically_split_sibling_band() {
    // A B vertical; B C horizontal; C D vertical; close B → C and D absorb
    // B (each full width, keeping their 1:1 vertical ratio).
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A top, B bottom
    tab.focused = 1;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B left, C right
    tab.focused = 2;
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // C top, D bottom
    tab.focused = 1; // close B
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 3);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 1.0, 0.5)); // A top
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.0, 0.5, 1.0, 0.25)); // C bottom-top
    assert_eq!(tab.surfaces[2].rect, Vec4::new(0.0, 0.75, 1.0, 0.25)); // D bottom-bottom
}

#[test]
fn close_top_left_of_2x2_grid_absorbs_into_the_vertical_sibling() {
    // 2×2 grid: A_top A_bottom | B_top B_bottom. Closing A_top must give
    // A_bottom the full left column, not flatten the top row into B_top.
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A | B
    tab.focused = 0;
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A → A_top, A_bottom
    tab.focused = 2;
    tab.split(
        SplitDirection::Vertical,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B → B_top, B_bottom
    tab.focused = 0; // close A_top
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 3);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0)); // A_bottom full-left
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 0.5)); // B_top
    assert_eq!(tab.surfaces[2].rect, Vec4::new(0.5, 0.5, 0.5, 0.5)); // B_bottom
}

#[test]
fn close_middle_of_three_horizontal_panes_expands_right_sibling() {
    // A (50%) | B (25%) | C (25%). Closing the middle B gives C the
    // full right band (50%), leaving A at 50%.
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A | B
    tab.focused = 1;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B | C
    tab.focused = 1; // close B
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 2);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0)); // A
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0)); // C
}

#[test]
fn close_right_of_three_horizontal_panes_expands_left_sibling() {
    // A (50%) | B (25%) | C (25%). Closing the right C gives B the
    // full right band (50%), leaving A at 50%.
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A | B
    tab.focused = 1;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B | C
    tab.focused = 2; // close C
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 2);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0)); // A
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0)); // B
}

#[test]
fn close_left_of_three_horizontal_panes_expands_both_siblings() {
    // A (50%) | B (25%) | C (25%). Closing the left A gives B and C
    // each 50% (they share A's space proportionally, 1:1).
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // A | B
    tab.focused = 1;
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ); // B | C
    tab.focused = 0; // close A
    assert!(!tab.close_active());
    assert_eq!(tab.surfaces.len(), 2);
    assert_eq!(tab.surfaces[0].rect, Vec4::new(0.0, 0.0, 0.5, 1.0)); // B
    assert_eq!(tab.surfaces[1].rect, Vec4::new(0.5, 0.0, 0.5, 1.0)); // C
}

#[test]
fn hover_focus_sets_active_not_focused() {
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    tab.hovered = 0;
    tab.focused = 0;
    tab.hover_at(Vec2::new(750.0, 250.0), Vec4::new(0.0, 0.0, 1000.0, 500.0)); // hover right half
    assert_eq!(tab.hovered, 1);
    assert_eq!(tab.focused, 0); // click focus unchanged
}

#[test]
fn click_focus_sets_active_and_focused() {
    let mut tab = Tab::new(surface(Vec4::new(0.0, 0.0, 1.0, 1.0)));
    tab.split(
        SplitDirection::Horizontal,
        false,
        surface(Vec4::new(0.0, 0.0, 1.0, 1.0)),
    );
    tab.focus_clicked(
        Vec2::new(750.0, 250.0),
        Vec4::new(0.0, 0.0, 1000.0, 500.0),
    );
    assert_eq!(tab.hovered, 1);
    assert_eq!(tab.focused, 1);
}

fn glyph(page: u32) -> Primitive {
    Primitive::Glyph(GlyphPrimitive::new(
        Vec2::new(0.0, 0.0),
        Vec2::new(8.0, 16.0),
        0.0,
        U16Vec2::ZERO,
        U16Vec2::ZERO,
        0xFFFF_FFFF,
        GlyphKind::Outline,
        page,
    ))
}

/// A solid rect on `page` (the cell-background class of primitive).
fn solid(page: u32) -> Primitive {
    let mut p = Primitive::solid(0.0, 0.0, 8.0, 16.0, 0xFFFF_FFFF);
    p.set_page(page);
    p
}

/// A rounded rect on `page` (the scrollbar class of primitive).
fn rounded(page: u32) -> Primitive {
    let mut p = Primitive::rounded(0.0, 0.0, 8.0, 16.0, 0xFFFF_FFFF);
    p.set_page(page);
    p
}

/// `build_vertices` partitions glyphs by z-layer (path under/over vs
/// atlas glyphs) and emits one contiguous range per atlas page, with no
/// zero-count gaps.
#[test]
fn build_vertices_partitions_path_and_glyph_pages() {
    // Text sorted by page [0, 0, 1, 2], plus a path-under solid on page 0
    // and a path-over rounded on the synthetic page 3.
    let mut visible = vec![glyph(0), glyph(0), glyph(1), glyph(2)];
    visible.insert(0, solid(0));
    visible.push(rounded(3));

    let mut scratch = VertexScratch::default();
    build_vertices(&visible, 3, &mut scratch);
    // Path: [under (1 solid), over (1 rounded)]: two ranges.
    assert_eq!(scratch.path_ranges, vec![(0, 1), (1, 1)]);
    assert_eq!(scratch.path_vertices.len(), 2);
    // Glyph: one contiguous (start, count) range per page, no gaps.
    assert_eq!(scratch.glyph_page_ranges.len(), 3);
    for &(_, count) in &scratch.glyph_page_ranges {
        assert!(count > 0);
    }
    let total: u32 = scratch.glyph_page_ranges.iter().map(|&(_, c)| c).sum();
    assert_eq!(total as usize, scratch.glyph_vertices.len());
    assert_eq!(scratch.glyph_vertices.len(), 4);
}

/// The vertex carries the run's color as it is.
///
/// No table, no index to resolve, so a green-then-red bar (htop) keeps its
/// order trivially.
#[test]
fn build_vertices_carries_the_color_inline() {
    let green = 0x6666_800A;
    let red = 0x9A2E_2E99;
    let tint = |color: u32| {
        let mut g = glyph(0);
        if let Some(gl) = g.glyph_mut() {
            gl.color = color;
        }
        g
    };
    let visible = vec![tint(green), tint(red), tint(red)];

    let mut scratch = VertexScratch::default();
    build_vertices(&visible, 1, &mut scratch);
    // The vertex is byte-swapped for `unpack4x8unorm`, nothing else.
    let fg: Vec<u32> = scratch.glyph_vertices.iter().map(|v| v.fg).collect();
    assert_eq!(
        fg,
        vec![green.swap_bytes(), red.swap_bytes(), red.swap_bytes()]
    );
    assert_eq!(scratch.glyph_vertices[0].bg, 0);
}

/// Each pipeline's vertex is only as wide as its shader needs.
///
/// A color is one packed `u32` unpacked by the shader, the kind rides in
/// `uv_packed`'s top bits, and the image vertex carries no colors at all.
#[test]
fn vertex_structs_are_pipeline_sized() {
    use super::pipeline::{GlyphVertex, ImageVertex, PathVertex};
    assert_eq!(size_of::<GlyphVertex>(), 32, "glyph vertex");
    assert_eq!(size_of::<PathVertex>(), 24, "path vertex");
    assert_eq!(size_of::<ImageVertex>(), 24, "image vertex");
}

/// `pack_uv` round-trips the 14-bit texture origin + 3-bit kind.
#[test]
fn pack_uv_round_trips_origin_and_kind() {
    use super::pipeline::pack_uv;
    for (x, y, ct) in [(0, 0, 0), (2048, 1024, 1), (16383, 1, 2)] {
        let packed = pack_uv(x, y, ct);
        assert_eq!(packed & 0x3FFF, x, "atlas_x");
        assert_eq!((packed >> 14) & 0x3FFF, y, "atlas_y");
        assert_eq!(packed >> 29, ct, "kind");
    }
}

/// The primitive kinds carry the shader's `kind`; these are the numbers the
/// WGSL branches on.
#[test]
fn kind_discriminants_match_the_shaders() {
    use jetfish_primitive::{GlyphKind, PathShape};
    // glyph.wesl: 0 = alpha mask, 1 = RGBA (COLR and embedded bitmaps alike).
    assert_eq!(GlyphKind::Outline.kind(), 0);
    assert_eq!(GlyphKind::Color.kind(), 1);
    assert_eq!(GlyphKind::Bitmap.kind(), 1);
    assert_eq!(size_of::<GlyphKind>(), 4, "kind is one u32");
    // path.wesl: 0 = rect, 1 = rounded, 2 = curly.
    assert_eq!(PathShape::Solid.kind(), 0);
    assert_eq!(PathShape::Rounded.kind(), 1);
    assert_eq!(PathShape::Curly.kind(), 2);
    assert_eq!(size_of::<PathShape>(), 4, "kind is one u32");
}

/// Each pipeline's vertex layout must supply exactly the `@location`s its
/// shader reads: a missing or extra one is a validation error at pipeline
/// creation, which only a real device would report.
#[test]
fn vertex_layouts_match_shader_inputs() {
    use super::pipeline::{
        glyph_buffer_layout, image_buffer_layout, path_buffer_layout,
    };

    fn shader_locations(source: &str) -> Vec<u32> {
        let block = &source[source.find("struct VertexInput").unwrap()..];
        let block = &block[..block.find('}').unwrap()];
        let mut found: Vec<u32> = block
            .split("@location(")
            .skip(1)
            .filter_map(|rest| rest[..rest.find(')').unwrap()].parse().ok())
            .collect();
        found.sort_unstable();
        found
    }

    for (label, source, layout) in [
        (
            "glyph",
            include_str!(concat!(env!("OUT_DIR"), "/glyph.wgsl")),
            glyph_buffer_layout(),
        ),
        (
            "path",
            include_str!(concat!(env!("OUT_DIR"), "/path.wgsl")),
            path_buffer_layout(),
        ),
        (
            "image",
            include_str!(concat!(env!("OUT_DIR"), "/image.wgsl")),
            image_buffer_layout(),
        ),
    ] {
        let mut have: Vec<u32> =
            layout.attributes.iter().map(|a| a.shader_location).collect();
        have.sort_unstable();
        assert_eq!(
            shader_locations(source),
            have,
            "{label}: shader inputs must match the vertex layout"
        );
    }
}
