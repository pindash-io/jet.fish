// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use jetfish_geometry::ScrollAnchor;

use super::anchored_scroll;

const CELL: f32 = 20.0;

#[test]
fn bottom_pins_to_bottom_on_any_resize() {
    for anchor in [
        ScrollAnchor::Auto,
        ScrollAnchor::Top,
        ScrollAnchor::Bottom,
        ScrollAnchor::Off,
    ] {
        assert_eq!(
            anchored_scroll(0.0, CELL, 25.0, 20.0, 1000.0, anchor, true, f32::MAX),
            0.0
        );
        assert_eq!(
            anchored_scroll(0.0, CELL, 25.0, 20.0, 1000.0, anchor, false, f32::MAX),
            0.0
        );
    }
    // Slightly above the bottom (within half a cell) still pins.
    assert_eq!(
        anchored_scroll(
            5.0,
            CELL,
            25.0,
            20.0,
            1000.0,
            ScrollAnchor::Auto,
            false,
            f32::MAX
        ),
        0.0
    );
}

#[test]
fn top_pins_to_top_on_any_resize() {
    let max = 1000.0;
    for anchor in [
        ScrollAnchor::Auto,
        ScrollAnchor::Top,
        ScrollAnchor::Bottom,
        ScrollAnchor::Off,
    ] {
        assert_eq!(
            anchored_scroll(max, CELL, 25.0, 20.0, max, anchor, true, f32::MAX),
            max
        );
        assert_eq!(
            anchored_scroll(max, CELL, 25.0, 20.0, max, anchor, false, f32::MAX),
            max
        );
    }
    assert_eq!(
        anchored_scroll(
            max - 5.0,
            CELL,
            25.0,
            20.0,
            max,
            ScrollAnchor::Auto,
            true,
            f32::MAX
        ),
        max
    );
}

#[test]
fn auto_top_edge_resize_scrolled_up_keeps_top_anchored() {
    // Scrolled up, even a top-edge drag keeps the top pinned (the old
    // bottom-keeping made the viewport jump by a cell per row step).
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            1000.0,
            ScrollAnchor::Auto,
            true,
            f32::MAX
        ),
        600.0
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            400.0,
            ScrollAnchor::Auto,
            true,
            f32::MAX
        ),
        400.0
    );
}

#[test]
fn auto_bottom_edge_resize_keeps_top_anchored() {
    let y = anchored_scroll(
        500.0,
        CELL,
        25.0,
        30.0,
        1000.0,
        ScrollAnchor::Auto,
        false,
        f32::MAX,
    );
    let expected = (500.0 / CELL).floor() - 5.0;
    assert_eq!(y, expected * CELL);

    let y = anchored_scroll(
        500.0,
        CELL,
        25.0,
        20.0,
        1000.0,
        ScrollAnchor::Auto,
        false,
        f32::MAX,
    );
    let expected = (500.0 / CELL).floor() + 5.0;
    assert_eq!(y, expected * CELL);
}

#[test]
fn scrolled_up_always_keeps_top_anchored() {
    // Scrolled up a full cell, the top line must stay pinned: even for a
    // top-edge resize (which would otherwise keep the bottom and jump).
    let frac = 500.0 % CELL;
    let lines = (500.0 / CELL).floor();
    let expected = (lines + 25.0 - 20.0) * CELL + frac;
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            1000.0,
            ScrollAnchor::Auto,
            true,
            f32::MAX,
        ),
        expected
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            1000.0,
            ScrollAnchor::Bottom,
            true,
            f32::MAX,
        ),
        expected
    );
}

#[test]
fn center_anchor_centers_the_scroll() {
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            1000.0,
            ScrollAnchor::Center,
            true,
            f32::MAX
        ),
        500.0
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            1000.0,
            ScrollAnchor::Center,
            false,
            f32::MAX
        ),
        500.0
    );
    assert_eq!(
        anchored_scroll(
            0.0,
            CELL,
            25.0,
            20.0,
            400.0,
            ScrollAnchor::Center,
            false,
            f32::MAX
        ),
        200.0
    );
}

#[test]
fn explicit_anchor_overrides_direction() {
    // Scrolled up (500 >= cell), `Bottom` now also keeps the top pinned
    // (top-anchored scrollback), so it matches `Top`.
    let expected = (500.0 / CELL).floor() - 5.0;
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            30.0,
            1000.0,
            ScrollAnchor::Bottom,
            true,
            f32::MAX
        ),
        expected * CELL
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            30.0,
            1000.0,
            ScrollAnchor::Bottom,
            false,
            f32::MAX
        ),
        expected * CELL
    );

    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            30.0,
            1000.0,
            ScrollAnchor::Top,
            true,
            f32::MAX
        ),
        expected * CELL
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            30.0,
            1000.0,
            ScrollAnchor::Top,
            false,
            f32::MAX
        ),
        expected * CELL
    );
}

#[test]
fn off_keeps_scroll_offset_fixed() {
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            30.0,
            1000.0,
            ScrollAnchor::Off,
            true,
            f32::MAX
        ),
        500.0
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            30.0,
            1000.0,
            ScrollAnchor::Off,
            false,
            f32::MAX
        ),
        500.0
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            1000.0,
            ScrollAnchor::Off,
            true,
            f32::MAX
        ),
        500.0
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            1000.0,
            ScrollAnchor::Off,
            false,
            f32::MAX
        ),
        500.0
    );
    // Clamped when the new range shrinks below the offset.
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            400.0,
            ScrollAnchor::Off,
            false,
            f32::MAX
        ),
        400.0
    );
    assert_eq!(
        anchored_scroll(
            500.0,
            CELL,
            25.0,
            20.0,
            400.0,
            ScrollAnchor::Off,
            true,
            f32::MAX
        ),
        400.0
    );
}

#[test]
fn fractional_position_is_preserved() {
    let y = anchored_scroll(
        513.0,
        CELL,
        25.0,
        30.0,
        1000.0,
        ScrollAnchor::Auto,
        false,
        f32::MAX,
    );
    assert!((y % CELL - 13.0).abs() < 0.001, "frac preserved, got {y}");
}
