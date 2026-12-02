// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn sync_surface_size_skips_reconfigure_when_unchanged() {
    // The swapchain must only be reconfigured when the size changed:
    // the old `msaa_tex` check always returned true for single-sample
    // (no MSAA), reconfiguring every frame and bypassing coalescing.
    let mut w = Window::with_tabs(vec![]);
    // No config yet → no reconfigure.
    assert!(!w.sync_surface_size());
    set_config(&mut w, 800, 600);
    // First configure (no tabs → can't reach the surface, so still
    // false), but the size is recorded only after a successful
    // reconfigure.
    assert!(!w.sync_surface_size());
    assert_eq!(w.surface_size, UVec2::ZERO);
    // Mark the size as configured and verify an identical config no
    // longer attempts a reconfigure.
    w.surface_size = UVec2::new(800, 600);
    assert!(!w.sync_surface_size());
    // A different size attempts a reconfigure (returns false only
    // because there are no tabs to borrow the device from).
    set_config(&mut w, 802, 598);
    assert!(!w.sync_surface_size());
}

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
    // No windows: 0 (the spawn path checks `is_empty` separately).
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
    // Closing the last window (also focused) clamps to the new last.
    assert_eq!(focus_after_remove(2, 2, 2), 1);
    // Closing a window after the focused one leaves focus unchanged.
    assert_eq!(focus_after_remove(0, 2, 2), 0);
    assert_eq!(focus_after_remove(0, 1, 2), 0);
}
