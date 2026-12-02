// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn switch_tab_wraps_around() {
    let mut w = Window::with_tabs(vec![
        Tab::new(surface()),
        Tab::new(surface()),
        Tab::new(surface()),
    ]);
    w.switch_tab(1);
    assert_eq!(w.active_tab, 1);
    w.switch_tab(1);
    assert_eq!(w.active_tab, 2);
    w.switch_tab(1); // wraps forward
    assert_eq!(w.active_tab, 0);
    w.switch_tab(-1); // wraps backward
    assert_eq!(w.active_tab, 2);
}

#[test]
fn switch_to_tab_ignores_out_of_range() {
    let mut w = Window::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
    w.switch_to_tab(1);
    assert_eq!(w.active_tab, 1);
    w.switch_to_tab(99); // out of range: no-op
    assert_eq!(w.active_tab, 1);
}

#[test]
fn close_tab_adjusts_active_index() {
    let mut w = Window::with_tabs(vec![
        Tab::new(surface()),
        Tab::new(surface()),
        Tab::new(surface()),
    ]);
    w.active_tab = 2;
    assert!(!w.close_tab());
    assert_eq!(w.tabs.len(), 2);
    assert_eq!(w.active_tab, 1); // clamped down from 2
}

#[test]
fn close_last_tab_returns_true() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    assert!(w.close_tab());
}

// Tab switch must present immediately, not wait out a stale resize
// coalesce armed by the switch-time `handle_resize`.

#[test]
fn switch_tab_clears_stale_resize_coalescing() {
    let mut w = Window::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
    w.tabs[1].surfaces[0].resize_pending = Some(Instant::now());
    w.switch_tab(1);
    assert!(w.tabs[1].surfaces[0].resize_pending.is_none());
}

#[test]
fn switch_to_tab_clears_stale_resize_coalescing() {
    let mut w = Window::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
    w.tabs[1].surfaces[0].resize_pending = Some(Instant::now());
    w.switch_to_tab(1);
    assert!(w.tabs[1].surfaces[0].resize_pending.is_none());
}

#[test]
fn close_tab_clears_stale_resize_coalescing_on_the_new_active_tab() {
    let mut w = Window::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
    w.active_tab = 0;
    w.tabs[1].surfaces[0].resize_pending = Some(Instant::now());
    assert!(!w.close_tab());
    assert!(w.tabs[0].surfaces[0].resize_pending.is_none());
}

#[test]
fn active_title_reflects_the_focused_surface() {
    let mut w = Window::with_tabs(vec![Tab::new(surface()), Tab::new(surface())]);
    w.tabs[1].surfaces[0].title = "btm".into();
    w.switch_to_tab(1);
    assert_eq!(w.active_title(), "btm");
}

#[test]
fn active_title_falls_back_to_the_default() {
    let w = Window::with_tabs(vec![Tab::new(surface())]);
    assert_eq!(w.active_title(), "Jetfish");
}
