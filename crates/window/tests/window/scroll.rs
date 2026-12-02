// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn route_scroll_stays_bound_to_the_owner_surface() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    // The right surface started the gesture; hover later moved to the
    // left surface (active = 0). Momentum must still reach the owner.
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
    assert!(w.tabs[0].surfaces[1].scroll_dirty, "owner got the scroll");
    assert!(
        !w.tabs[0].surfaces[0].scroll_dirty,
        "non-owner active surface is untouched"
    );
}

#[test]
fn route_scroll_without_owner_routes_to_active() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    w.tabs[0].hovered = 1;
    let ev = winit::event::WindowEvent::MouseWheel {
        device_id: Some(winit::event::DeviceId::from_raw(0)),
        delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
        phase: winit::event::TouchPhase::Moved,
        source: winit::event::ScrollSource::Wheel,
    };
    w.route_scroll(&ev);
    assert!(w.tabs[0].surfaces[1].scroll_dirty);
    assert!(!w.tabs[0].surfaces[0].scroll_dirty);
}

#[test]
fn discrete_wheel_routes_to_the_hovered_surface_each_time() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    set_config(&mut w, 800, 600);

    let wheel = |w: &mut Window| {
        w.handle_event(
            winit::event::WindowEvent::MouseWheel {
                device_id: Some(winit::event::DeviceId::from_raw(0)),
                delta: winit::event::MouseScrollDelta::LineDelta(0.0, 1.0),
                phase: winit::event::TouchPhase::Moved,
                source: winit::event::ScrollSource::Wheel,
            },
            &mut None,
        );
    };

    // Hover the right pane and scroll: it reaches the right pane and does
    // not pin a gesture owner (a discrete wheel has no Start/End phase).
    w.tabs[0].hovered = 1;
    wheel(&mut w);
    assert!(w.tabs[0].surfaces[1].scroll_dirty);
    assert!(!w.tabs[0].surfaces[0].scroll_dirty);
    assert!(
        w.scroll_owner.is_none(),
        "discrete wheel must not pin a scroll owner"
    );

    // Hover the left pane and scroll again: the discrete wheel must not
    // stay bound to the right pane from the previous wheel.
    for s in &mut w.tabs[0].surfaces {
        s.scroll_dirty = false;
    }
    w.tabs[0].hovered = 0;
    wheel(&mut w);
    assert!(w.tabs[0].surfaces[0].scroll_dirty);
    assert!(!w.tabs[0].surfaces[1].scroll_dirty);
}

#[test]
fn release_clears_the_thumb_drag_on_the_owner_pane() {
    let mut w = Window::with_tabs(vec![Tab::new(surface())]);
    w.tabs[0].split(SplitDirection::Horizontal, false, surface());
    set_config(&mut w, 800, 600);

    // A thumb drag started on the left pane; the mouse wandered over the
    // right pane before the release.
    w.tabs[0].surfaces[0].scrollbar_drag = true;
    w.tabs[0].hovered = 1;

    w.handle_event(
        winit::event::WindowEvent::PointerButton {
            device_id: Some(winit::event::DeviceId::from_raw(0)),
            state: winit::event::ElementState::Released,
            position: winit::dpi::PhysicalPosition::new(0.0, 0.0),
            primary: true,
            button: winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left),
            is_macos_activation_click: false,
        },
        &mut None,
    );

    assert!(
        !w.tabs[0].surfaces[0].scrollbar_drag,
        "release cleared the drag on the owner pane"
    );
}
