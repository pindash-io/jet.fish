// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use winit::keyboard::ModifiersState;

use super::*;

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

#[test]
fn click_focus_uses_last_known_cursor_position() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    set_config(&mut w, 800, 600);
    // After a right-split, the new (right) surface is the split base.
    assert_eq!(w.tabs[0].focused, 1);

    // No cursor position known yet (no CursorMoved): the click must keep
    // the current focus instead of assuming the top-left surface.
    w.cursor_pos = None;
    w.handle_event(left_press(), &mut None);
    assert_eq!(
        w.tabs[0].focused, 1,
        "unknown click position keeps the current focus"
    );

    // Cursor on the left half: the click focuses the left surface.
    w.cursor_pos = Some(Vec2::new(200.0, 300.0));
    w.handle_event(left_press(), &mut None);
    assert_eq!(w.tabs[0].focused, 0);
}

#[test]
fn modifiers_propagate_to_all_surfaces() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    set_config(&mut w, 800, 600);

    // Cmd pressed, then released, while the new (right) surface is
    // active. Before the fix, the release only reached the right surface,
    // so the left pane still believed Cmd was held.
    w.handle_event(
        winit::event::WindowEvent::ModifiersChanged(winit::event::Modifiers::from(
            ModifiersState::META,
        )),
        &mut None,
    );
    w.handle_event(
        winit::event::WindowEvent::ModifiersChanged(winit::event::Modifiers::from(
            ModifiersState::empty(),
        )),
        &mut None,
    );

    // Click the left pane; its cached modifiers must be empty, so a
    // subsequent plain `d` is typed, not a re-split.
    w.cursor_pos = Some(Vec2::new(200.0, 300.0));
    w.handle_event(left_press(), &mut None);
    assert_eq!(w.modifiers(), ModifiersState::empty());
}

#[test]
fn window_focus_loss_blurs_all_surfaces() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    // The active (right) surface is focused; the left is not.
    assert!(w.tabs[0].surfaces[1].focused);
    w.handle_event(winit::event::WindowEvent::Focused(false), &mut None);
    assert!(!w.tabs[0].surfaces[0].focused);
    assert!(!w.tabs[0].surfaces[1].focused);
}

#[test]
fn window_focus_gain_reactivates_active_surface() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    w.handle_event(winit::event::WindowEvent::Focused(false), &mut None);
    assert!(!w.tabs[0].surfaces[1].focused);
    // Regaining focus re-activates only the active (right) surface.
    w.handle_event(winit::event::WindowEvent::Focused(true), &mut None);
    assert!(w.tabs[0].surfaces[1].focused);
    assert!(!w.tabs[0].surfaces[0].focused);
}
