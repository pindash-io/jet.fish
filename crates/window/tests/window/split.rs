// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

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
    // Right-split, then split the right half vertically → 3 panes.
    let mut tab = Tab::new(surface());
    tab.split(SplitDirection::Horizontal, false, surface()); // [L, R]
    tab.split(SplitDirection::Vertical, false, surface()); // R → top/bottom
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
    // The new (right) surface is the split base + cursor focus.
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

    // Hover the left (blurred) pane: it becomes the wheel target, so
    // its scrollbar shows even though the cursor stays on the right.
    tab.hover_at(Vec2::new(200.0, 300.0), win);
    assert!(tab.surfaces[0].hovered);
    assert!(!tab.surfaces[1].hovered);

    // Hover back to the right (focused) pane: the hover flag flips.
    tab.hover_at(Vec2::new(600.0, 300.0), win);
    assert!(tab.surfaces[1].hovered);
    assert!(!tab.surfaces[0].hovered);
}

#[test]
fn split_deactivates_the_old_surface_and_activates_the_new() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut tab = Tab::new(activated_surface(calls.clone()));
    tab.split(
        SplitDirection::Horizontal,
        false,
        activated_surface(calls.clone()),
    );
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
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    assert_eq!(w.tabs[0].surfaces.len(), 3);
    // After two right-splits, the last new surface is active (index 2).
    assert_eq!(w.tabs[0].hovered, 2);
    w.focus_split(1); // wraps 2 → 0
    assert_eq!(w.tabs[0].hovered, 0);
    w.focus_split(1);
    assert_eq!(w.tabs[0].hovered, 1);
    w.focus_split(1);
    assert_eq!(w.tabs[0].hovered, 2);
    w.focus_split(1); // wraps again
    assert_eq!(w.tabs[0].hovered, 0);
    w.focus_split(-1); // wraps backward 0 → 2
    assert_eq!(w.tabs[0].hovered, 2);
}

#[test]
fn split_resize_passes_split_view_size_in_all_directions() {
    // Left / right / top / bottom splits must each send the engine (and
    // hence nvim via SIGWINCH) its own view size, never the shared window.
    for (dir, before, expected) in [
        (SplitDirection::Horizontal, true, Vec2::new(400.0, 600.0)), // left
        (SplitDirection::Horizontal, false, Vec2::new(400.0, 600.0)), // right
        (SplitDirection::Vertical, true, Vec2::new(800.0, 300.0)),   // top
        (SplitDirection::Vertical, false, Vec2::new(800.0, 300.0)),  // bottom
    ] {
        let resizes = Arc::new(Mutex::new(Vec::new()));
        let mut tab = Tab::new(surface());
        tab.split(dir, before, recording_surface(resizes.clone()));
        let mut w = Window::with_tabs(vec![tab]);
        set_config(&mut w, 800, 600);
        w.relayout_active();
        assert_eq!(
            *resizes.lock().unwrap(),
            vec![expected],
            "dir={dir:?} before={before}"
        );
    }
}
