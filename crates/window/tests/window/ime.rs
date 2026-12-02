// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn full_window_centers_the_cursor() {
    // Full window, no padding, no scroll: a 1-cell cursor at (10, 3) with a
    // 8×16 cell centers at (10.5, 3.0) cells.
    let (x, y, w, h) = ime_cursor_area(
        U16Vec2::new(10, 3),
        1,
        Vec2::new(8.0, 16.0),
        0,
        Vec4::new(0.0, 0.0, 1.0, 1.0),
        Vec2::ZERO,
        UVec2::new(800, 600),
    );
    assert_eq!((x, y, w, h), (84.0, 48.0, 8.0, 16.0));
}

#[test]
fn padding_offsets_the_cursor() {
    let (x, y, _, _) = ime_cursor_area(
        U16Vec2::new(0, 0),
        1,
        Vec2::new(8.0, 16.0),
        0,
        Vec4::new(0.0, 0.0, 1.0, 1.0),
        Vec2::new(4.0, 8.0),
        UVec2::new(800, 600),
    );
    assert_eq!((x, y), (8.0, 8.0));
}

#[test]
fn split_origin_offsets_by_the_rect() {
    // Right half of a horizontal split: origin.x = 0.5 × 800 = 400.
    let (x, _, _, _) = ime_cursor_area(
        U16Vec2::new(0, 0),
        1,
        Vec2::new(8.0, 16.0),
        0,
        Vec4::new(0.5, 0.0, 0.5, 1.0),
        Vec2::ZERO,
        UVec2::new(800, 600),
    );
    assert_eq!(x, 400.0 + 4.0);
}

#[test]
fn scroll_shifts_the_cursor_down() {
    // Scrolled up 5 lines: the cursor (bottom-anchored) moves down 5 rows.
    let (_, y, _, _) = ime_cursor_area(
        U16Vec2::new(0, 20),
        1,
        Vec2::new(8.0, 16.0),
        5,
        Vec4::new(0.0, 0.0, 1.0, 1.0),
        Vec2::ZERO,
        UVec2::new(800, 600),
    );
    assert_eq!(y, (20.0 + 5.0) * 16.0);
}

#[test]
fn wide_cursor_centers_over_both_cells() {
    // A 2-cell cursor at col 4 centers at (4 + 1) × cell width.
    let (x, _, _, _) = ime_cursor_area(
        U16Vec2::new(4, 0),
        2,
        Vec2::new(8.0, 16.0),
        0,
        Vec4::new(0.0, 0.0, 1.0, 1.0),
        Vec2::ZERO,
        UVec2::new(800, 600),
    );
    assert_eq!(x, (4.0 + 1.0) * 8.0);
}
