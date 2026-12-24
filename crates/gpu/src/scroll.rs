// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Pure scroll math.
//!
//! Viewport anchoring, scrollbar geometry and resize.

use glam::{FloatExt, Vec2};
pub use jetfish_geometry::ScrollAnchor;

use crate::config::{SCROLLBAR_MARGIN, SCROLLBAR_MIN_THUMB, SCROLLBAR_WIDTH};

/// A viewport-space rectangle with a top-left origin, where `pos` is
/// the top-left and `size` the width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// The top-left corner.
    pub pos: Vec2,
    /// The width and height.
    pub size: Vec2,
}

/// The scrollbar geometry in viewport coordinates, its track and thumb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrollbar {
    /// The full track rect.
    pub track: Rect,
    /// The draggable thumb rect.
    pub thumb: Rect,
    /// The mapping parameters for inverting a thumb drag back to a scroll offset
    /// in content space, not scrollable-range space.
    total: f32,
    rows: f32,
    cell_h: f32,
    viewport_h: f32,
}

/// The inputs to [`compute_y_shift`].
pub struct YShift {
    /// The rendered ink's bottom edge.
    pub text_bottom: f32,
    /// The viewport height.
    pub viewport_h: f32,
    /// The cell height.
    pub cell_h: f32,
    /// The current scroll offset.
    pub scroll_y: f32,
    /// Whether the viewport was cropped to the content.
    pub viewport_cropped: bool,
    /// The scroll anchor mode.
    pub anchor: ScrollAnchor,
    /// Whether the content exceeds the viewport.
    pub content_overflows: bool,
}

impl Scrollbar {
    /// Computes the scrollbar from the viewport, content height and offset, where
    /// the thumb is the content fraction, clamped draggable. `None` when it fits.
    #[must_use]
    pub fn new(
        viewport: Vec2,
        content_h: f32,
        scroll_y: f32,
        cell_h: f32,
        scale_factor: f32,
    ) -> Option<Self> {
        let max_scroll = snapped_scroll_max(content_h, viewport.y, cell_h);
        if max_scroll <= 0.0 {
            return None;
        }
        let scroll_y = scroll_y.clamp(0.0, max_scroll);
        // Thumb width matches the system overlay scrollbar: logical points
        // scaled by DPI, macOS 2x: 16px, the ~8pt system thumb.
        let thumb_w = SCROLLBAR_WIDTH * scale_factor;
        let margin = SCROLLBAR_MARGIN * scale_factor;

        // The thumb maps the viewport's line range in content space, not the
        // scrollable range, which jumped on a height resize. The scroll offset
        // stays fractional, sub-cell, so the thumb tracks it smoothly.
        let total = (content_h / cell_h).floor().max(1.0);
        let rows = (viewport.y / cell_h).floor().max(1.0);
        let scroll_lines = scroll_y / cell_h;
        let view_start = (total - scroll_lines - rows).clamp(0.0, total);
        let view_end = (view_start + rows).min(total);

        // Cap the minimum thumb at the viewport, or a very short window passes
        // an inverted `min > max` to `clamp`.
        let thumb_h = (view_end - view_start) / total * viewport.y;
        let thumb_h = thumb_h.clamp(SCROLLBAR_MIN_THUMB.min(viewport.y), viewport.y);
        // The thumb top is the viewport's top line as a fraction of the
        // content; the min-thumb clamp can push the bottom past the edge.
        let thumb_y = (view_start / total * viewport.y).clamp(0.0, viewport.y - thumb_h);
        let x = viewport.x - thumb_w - margin;
        let track_h = viewport.y - thumb_h;
        Some(Self {
            track: Rect { pos: Vec2::new(x, 0.0), size: Vec2::new(thumb_w, track_h) },
            thumb: Rect { pos: Vec2::new(x, thumb_y), size: Vec2::new(thumb_w, thumb_h) },
            total,
            rows,
            cell_h,
            viewport_h: viewport.y,
        })
    }

    /// Maps a thumb-top y back to a scroll offset, the inverse of
    /// the content-space thumb placement in [`Self::new`].
    #[must_use]
    pub fn scroll_from_thumb_top(&self, thumb_top: f32) -> f32 {
        let view_start = (thumb_top / self.viewport_h).saturate() * self.total;
        let scroll_lines = (self.total - view_start - self.rows).clamp(0.0, self.total - self.rows);
        scroll_lines * self.cell_h
    }
}

/// The vertical glyph shift for a resize/scroll frame.
#[must_use]
pub fn compute_y_shift(s: YShift) -> f32 {
    // No sub-cell scroll: the layout floors `scroll_y` to whole cells, so a
    // fractional remainder would show a partial line.
    if s.viewport_cropped {
        // Glyphs arrive in viewport coords: at the bottom an overflowing buffer
        // is bottom-anchored, a fitting one top-anchored at `y=0`.
        let grid_h = snapped_grid_h(s.viewport_h, s.cell_h);
        let scrolled = s.scroll_y >= s.cell_h;
        return match s.anchor {
            ScrollAnchor::Center => (s.viewport_h - s.text_bottom) * 0.5,
            // ALT, and top anchor: fixed top-anchored grid, shift 0. Gluing it
            // would step the whole grid a cell across a boundary.
            ScrollAnchor::Top => 0.0,
            ScrollAnchor::Bottom | ScrollAnchor::Auto | ScrollAnchor::Off => {
                if scrolled {
                    0.0
                } else if s.content_overflows {
                    // Glue the content's whole-cell bottom, not the grid: for a frame after
                    // SIGWINCH the glyphs are the old rows, so gluing the grid jumps.
                    let rem = (s.text_bottom / s.cell_h).fract();
                    let is_cell_bottom = rem < 0.01 || rem > 0.99;
                    let overflows_grid = s.text_bottom > grid_h + s.cell_h * 0.5;
                    let glue_content = is_cell_bottom || overflows_grid;
                    let glue_h = if glue_content {
                        (s.text_bottom / s.cell_h).ceil().max(1.0) * s.cell_h
                    } else {
                        grid_h
                    };
                    let shift = s.viewport_h - glue_h;
                    // Grid glue clamps at 0; content glue may go negative, which pins the
                    // content's bottom and clips the top during a shrink transient.
                    if glue_content { shift } else { shift.max(0.0) }
                } else {
                    0.0
                }
            }
        };
    }
    if s.text_bottom > s.viewport_h || s.scroll_y > 0.0 {
        // Top-down: shift up so the window's bottom hugs the viewport, kept
        // even when the cropped window is exactly viewport-sized.
        return s.viewport_h - s.text_bottom;
    }
    0.0
}

/// Computes the scroll offset after a resize, keeping content anchored. The
/// anchor modes are documented on [`ScrollAnchor`].
#[must_use]
pub fn anchored_scroll(
    scroll_y: f32,
    cell_h: f32,
    rows_old: f32,
    rows_new: f32,
    max_scroll_y: f32,
    anchor: ScrollAnchor,
    top_resize: bool,
    cursor_abs: f32,
) -> f32 {
    // A buffer that fits has no scrollable range: the offset stays 0 in every
    // anchor mode, so a short buffer never sits at half height.
    if max_scroll_y <= 0.0 {
        return 0.0;
    }
    // `Off` fixes the content: only clamp the offset; the thumb is recalculated
    // from the new viewport/content ratio.
    if anchor == ScrollAnchor::Off {
        return scroll_y.clamp(0.0, max_scroll_y);
    }
    if anchor == ScrollAnchor::Center {
        return max_scroll_y * 0.5;
    }

    // A TUI box taller than the viewport keeps its top, `┌` is one row above the
    // query line; for a shell cursor at the bottom this is 0.
    let total_lines = max_scroll_y / cell_h + rows_new;
    let box_top = cursor_abs - 1.0;
    let follow = ((total_lines - rows_new - box_top).max(0.0) * cell_h).min(max_scroll_y);
    if cursor_abs > 0.0 && follow > scroll_y {
        return follow;
    }

    let at_bottom = scroll_y < cell_h * 0.5;
    let at_top = (max_scroll_y - scroll_y) < cell_h * 0.5;

    if at_bottom {
        return 0.0;
    }
    if at_top {
        return max_scroll_y;
    }

    // Scrolled up a full cell: top-anchored regardless of the resize anchor,
    // bottom-keeping here rendered top-anchored, jumping a cell per row step.
    let keep_top = if scroll_y >= cell_h {
        true
    } else {
        match anchor {
            ScrollAnchor::Top => true,
            ScrollAnchor::Bottom => false,
            ScrollAnchor::Auto => !top_resize,
            ScrollAnchor::Center | ScrollAnchor::Off => {
                unreachable!("handled above")
            }
        }
    };

    if keep_top {
        let frac = scroll_y.rem_euclid(cell_h);
        let scroll_lines = (scroll_y / cell_h).floor();
        let scroll_lines_new = (scroll_lines + rows_old - rows_new).max(0.0);
        (scroll_lines_new * cell_h + frac).min(max_scroll_y)
    } else {
        scroll_y.min(max_scroll_y)
    }
}

/// Snaps to whole cells, minimum one.
#[must_use]
pub fn snapped_grid_h(viewport_h: f32, cell_h: f32) -> f32 {
    let cell = cell_h.max(1.0);
    (viewport_h / cell).floor().max(1.0) * cell
}

/// The scrollable range snapped to whole cells.
#[must_use]
pub fn snapped_scroll_max(content_h: f32, viewport_h: f32, cell_h: f32) -> f32 {
    (content_h - snapped_grid_h(viewport_h, cell_h)).max(0.0)
}

#[cfg(test)]
mod tests {
    use glam::Vec2;
    use jetfish_geometry::ScrollAnchor;

    use super::{YShift, anchored_scroll, compute_y_shift};

    const CELL: f32 = 20.0;

    #[test]
    fn bottom_pins_to_bottom_on_any_resize() {
        for anchor in
            [ScrollAnchor::Auto, ScrollAnchor::Top, ScrollAnchor::Bottom, ScrollAnchor::Off]
        {
            assert_eq!(anchored_scroll(0.0, CELL, 25.0, 20.0, 1000.0, anchor, true, f32::MAX), 0.0);
            assert_eq!(
                anchored_scroll(0.0, CELL, 25.0, 20.0, 1000.0, anchor, false, f32::MAX),
                0.0
            );
        }
        // Slightly above the bottom, within half a cell still pins.
        assert_eq!(
            anchored_scroll(5.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Auto, false, f32::MAX),
            0.0
        );
    }

    #[test]
    fn top_pins_to_top_on_any_resize() {
        let max = 1000.0;
        for anchor in
            [ScrollAnchor::Auto, ScrollAnchor::Top, ScrollAnchor::Bottom, ScrollAnchor::Off]
        {
            assert_eq!(anchored_scroll(max, CELL, 25.0, 20.0, max, anchor, true, f32::MAX), max);
            assert_eq!(anchored_scroll(max, CELL, 25.0, 20.0, max, anchor, false, f32::MAX), max);
        }
        assert_eq!(
            anchored_scroll(max - 5.0, CELL, 25.0, 20.0, max, ScrollAnchor::Auto, true, f32::MAX),
            max
        );
    }

    #[test]
    fn auto_top_edge_resize_scrolled_up_keeps_top_anchored() {
        // Scrolled up, even a top-edge drag keeps the top pinned, the old bottom-
        // keeping made the viewport jump by a cell per row step.
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Auto, true, f32::MAX),
            600.0
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 400.0, ScrollAnchor::Auto, true, f32::MAX),
            400.0
        );
    }

    #[test]
    fn auto_bottom_edge_resize_keeps_top_anchored() {
        let y =
            anchored_scroll(500.0, CELL, 25.0, 30.0, 1000.0, ScrollAnchor::Auto, false, f32::MAX);
        let expected = (500.0 / CELL).floor() - 5.0;
        assert_eq!(y, expected * CELL);

        let y =
            anchored_scroll(500.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Auto, false, f32::MAX);
        let expected = (500.0 / CELL).floor() + 5.0;
        assert_eq!(y, expected * CELL);
    }

    #[test]
    fn scrolled_up_always_keeps_top_anchored() {
        // Scrolled up a full cell, the top line must stay pinned: even for a
        // top-edge resize, which would otherwise keep the bottom and jump.
        let frac = 500.0 % CELL;
        let lines = (500.0 / CELL).floor();
        let expected = (lines + 25.0 - 20.0) * CELL + frac;
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Auto, true, f32::MAX,),
            expected
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Bottom, true, f32::MAX,),
            expected
        );
    }

    #[test]
    fn center_anchor_centers_the_scroll() {
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Center, true, f32::MAX),
            500.0
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Center, false, f32::MAX),
            500.0
        );
        assert_eq!(
            anchored_scroll(0.0, CELL, 25.0, 20.0, 400.0, ScrollAnchor::Center, false, f32::MAX),
            200.0
        );
    }

    #[test]
    fn explicit_anchor_overrides_direction() {
        // Scrolled up, `500 >= cell`, `Bottom` now also keeps the top pinned,
        // top-anchored scrollback, so it matches `Top`.
        let expected = (500.0 / CELL).floor() - 5.0;
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 30.0, 1000.0, ScrollAnchor::Bottom, true, f32::MAX),
            expected * CELL
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 30.0, 1000.0, ScrollAnchor::Bottom, false, f32::MAX),
            expected * CELL
        );

        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 30.0, 1000.0, ScrollAnchor::Top, true, f32::MAX),
            expected * CELL
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 30.0, 1000.0, ScrollAnchor::Top, false, f32::MAX),
            expected * CELL
        );
    }

    #[test]
    fn off_keeps_scroll_offset_fixed() {
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 30.0, 1000.0, ScrollAnchor::Off, true, f32::MAX),
            500.0
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 30.0, 1000.0, ScrollAnchor::Off, false, f32::MAX),
            500.0
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Off, true, f32::MAX),
            500.0
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 1000.0, ScrollAnchor::Off, false, f32::MAX),
            500.0
        );
        // Clamped when the new range shrinks below the offset.
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 400.0, ScrollAnchor::Off, false, f32::MAX),
            400.0
        );
        assert_eq!(
            anchored_scroll(500.0, CELL, 25.0, 20.0, 400.0, ScrollAnchor::Off, true, f32::MAX),
            400.0
        );
    }

    #[test]
    fn fractional_position_is_preserved() {
        let y =
            anchored_scroll(513.0, CELL, 25.0, 30.0, 1000.0, ScrollAnchor::Auto, false, f32::MAX);
        assert!((y % CELL - 13.0).abs() < 0.001, "frac preserved, got {y}");
    }

    #[test]
    fn thumb_tracks_the_resize_anchor() {
        use super::Scrollbar;
        let cell = 36.0;
        let content_h = 42.0 * cell;
        // Simulate the handle_resize flow: recompute scroll, snap to cells,
        // then rebuild the thumb. The thumb top must equal view_start / total
        // of the new viewport.
        let simulate = |scroll_y: f32, rows_old: f32, rows_new: f32, viewport_y: f32| {
            let max_scroll = super::snapped_scroll_max(content_h, viewport_y, cell);
            let y = anchored_scroll(
                scroll_y,
                cell,
                rows_old,
                rows_new,
                max_scroll,
                ScrollAnchor::Auto,
                false,
                f32::MAX,
            );
            let y = (y / cell).floor() * cell;
            let sb = Scrollbar::new(Vec2::new(1360.0, viewport_y), content_h, y, cell, 1.0)
                .expect("content overflows the viewport, a scrollbar is produced");
            (y, sb.thumb.pos.y)
        };

        // Scrolled up 10 lines, grow 25 -> 26 rows, then shrink to 24.
        let (_, top_grow) = simulate(360.0, 25.0, 26.0, 936.0);
        let (_, top_shrink) = simulate(360.0, 25.0, 24.0, 864.0);
        // view_start = 7 in both; the thumb top is 7/42 of the viewport.
        assert!((top_grow - 7.0 / 42.0 * 936.0).abs() < 0.01, "grow={top_grow}");
        assert!((top_shrink - 7.0 / 42.0 * 864.0).abs() < 0.01, "shrink={top_shrink}");
    }

    #[test]
    fn thumb_tracks_the_sub_cell_scroll_and_round_trips() {
        use super::Scrollbar;
        let cell = 36.0;
        let content_h = 42.0 * cell;
        let viewport = Vec2::new(1360.0, 900.0);
        // A sub-cell offset, 1.6 lines scrolled up: the thumb must sit at the
        // fractional position and `scroll_from_thumb_top` must return it back.
        let scroll_y = 57.86;
        let sb = Scrollbar::new(viewport, content_h, scroll_y, cell, 1.0).unwrap();
        let view_start = (42.0_f32 - 57.86 / 36.0 - 25.0).clamp(0.0, 42.0);
        let expected = view_start / 42.0 * 900.0;
        assert!((sb.thumb.pos.y - expected).abs() < 0.01, "thumb={}", sb.thumb.pos.y);
        let back = sb.scroll_from_thumb_top(sb.thumb.pos.y);
        assert!((back - scroll_y).abs() < 0.01, "round-trip must return the scroll, got {back}");
    }

    // compute_y_shift: the resize/scroll glue

    const TEXT_CELL: f32 = 34.0;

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
            cell_h: TEXT_CELL,
            scroll_y,
            viewport_cropped: true,
            anchor,
            content_overflows,
        })
    }

    #[test]
    fn overflowing_buffer_glues_to_the_whole_cell_bottom() {
        // 25 rows of 34px inside 854px leave a 4px margin; the glue is that
        // margin, so the prompt rides the viewport bottom.
        let vh = 854.0;
        let text_bottom = 850.0 - 8.0;
        assert_eq!(shift(text_bottom, vh, 0.0, ScrollAnchor::Auto, true), vh - 850.0);
    }

    #[test]
    fn sub_cell_viewport_does_not_shift_the_grid_up() {
        // A viewport shorter than one cell clamps the glue at zero instead of
        // pushing the prompt off-screen through the one-row boundary.
        let vh = 32.0;
        assert_eq!(shift(TEXT_CELL - 8.0, vh, 0.0, ScrollAnchor::Auto, true), 0.0);
    }

    #[test]
    fn shrink_transient_snaps_to_the_content_cell() {
        // The last row of the old content has no cell background, so the ink
        // stops a descent short of its cell; the glue snaps up to that cell.
        let vh = 174.0;
        let ink = 170.0 + TEXT_CELL - 8.0;
        assert_eq!(shift(ink, vh, 0.0, ScrollAnchor::Auto, true), vh - (170.0 + TEXT_CELL));
    }

    #[test]
    fn grow_transient_glues_the_old_content_cell() {
        // The old content is a whole cell shorter than the new grid; gluing its
        // own cell pins the prompt for the frame before the shell reflows.
        let vh = 238.0;
        assert_eq!(shift(204.0, vh, 0.0, ScrollAnchor::Auto, true), vh - 204.0);
    }

    #[test]
    fn shrink_transient_with_a_cell_background_glues_negative() {
        // A whole-cell-multiple overflow glues negatively, which pins the bottom
        // and clips the top.
        let vh = 552.0;
        assert_eq!(shift(578.0, vh, 0.0, ScrollAnchor::Auto, true), vh - 578.0);
    }

    #[test]
    fn fitting_buffer_stays_top_anchored() {
        assert_eq!(shift(68.0, 854.0, 0.0, ScrollAnchor::Auto, false), 0.0);
        // Two rows of a three-row viewport.
        assert_eq!(shift(68.0, 102.0, 0.0, ScrollAnchor::Auto, false), 0.0);
    }

    #[test]
    fn bottom_anchor_glues_only_an_overflowing_buffer() {
        let vh = 854.0;
        assert_eq!(shift(842.0, vh, 0.0, ScrollAnchor::Bottom, true), vh - 850.0);
        assert_eq!(shift(68.0, vh, 0.0, ScrollAnchor::Bottom, false), 0.0);
    }

    #[test]
    fn off_follows_the_auto_rule() {
        let vh = 854.0;
        assert_eq!(shift(842.0, vh, 0.0, ScrollAnchor::Off, true), vh - 850.0);
        assert_eq!(shift(68.0, vh, 0.0, ScrollAnchor::Off, false), 0.0);
    }

    #[test]
    fn top_anchor_never_shifts() {
        // The alt screen is a fixed grid; chasing nvim's statusline would step
        // the whole grid a cell across a boundary.
        for text_bottom in [850.0, 850.2] {
            assert_eq!(shift(text_bottom, 854.0, 0.0, ScrollAnchor::Top, true), 0.0);
        }
    }

    #[test]
    fn center_anchor_centers_the_content() {
        assert_eq!(shift(500.0, 854.0, 0.0, ScrollAnchor::Center, false), (854.0 - 500.0) * 0.5);
    }

    #[test]
    fn glue_tracks_the_window_one_pixel_at_a_time() {
        // Growing the window by one pixel must move the glued content by one
        // pixel, not jump a whole cell when the row count steps.
        let before = shift(842.0, 854.0, 0.0, ScrollAnchor::Auto, true);
        let after = shift(842.0, 855.0, 0.0, ScrollAnchor::Auto, true);
        assert_eq!(after - before, 1.0);
    }

    #[test]
    fn sub_cell_scroll_at_the_bottom_keeps_the_glue() {
        // The layout floors the offset to whole cells, so a remainder under one
        // cell must not join the glue.
        assert_eq!(shift(842.0, 854.0, 5.0, ScrollAnchor::Auto, true), 854.0 - 850.0);
    }

    #[test]
    fn cursor_blink_does_not_toggle_the_glue() {
        // The glue follows the buffer overflowing, not the rendered ink, or a
        // blinking block cursor would move the grid.
        let grid_h = 850.0;
        let cursor_on = grid_h;
        let cursor_off = grid_h - TEXT_CELL - 8.0;
        for anchor in [ScrollAnchor::Auto, ScrollAnchor::Bottom] {
            for ink in [cursor_on, cursor_off, cursor_on] {
                assert_eq!(
                    shift(ink, 854.0, 0.0, anchor, true),
                    854.0 - grid_h,
                    "anchor={anchor:?}"
                );
            }
        }
    }

    #[test]
    fn overhanging_glyph_still_glues_the_margin() {
        // A powerline separator overhangs its cell; the glue stays the leftover
        // margin, never a margin minus a cell.
        assert_eq!(shift(852.0, 854.0, 0.0, ScrollAnchor::Auto, true), 854.0 - 850.0);
    }

    #[test]
    fn fitting_buffer_with_a_block_cursor_stays_top_anchored() {
        // The inverse of the blink case: ink reaching the cell bottom does not
        // bottom-anchor a buffer that fits.
        assert_eq!(shift(850.0, 854.0, 0.0, ScrollAnchor::Auto, false), 0.0);
    }

    #[test]
    fn scrolled_up_content_is_top_anchored() {
        // A full cell, or more up renders the visible window at zero, so there
        // is neither glue nor sub-cell shift.
        for anchor in [ScrollAnchor::Top, ScrollAnchor::Bottom] {
            for scroll_y in [TEXT_CELL, TEXT_CELL * 2.0 + 5.0] {
                assert_eq!(
                    compute_y_shift(YShift {
                        text_bottom: 850.0,
                        viewport_h: 854.0,
                        cell_h: TEXT_CELL,
                        scroll_y,
                        viewport_cropped: true,
                        anchor,
                        content_overflows: true,
                    }),
                    0.0,
                    "anchor={anchor:?} scroll_y={scroll_y}"
                );
            }
        }
    }

    #[test]
    fn uncropped_viewport_shifts_the_overflow_up() {
        assert_eq!(
            compute_y_shift(YShift {
                text_bottom: 900.0,
                viewport_h: 854.0,
                cell_h: TEXT_CELL,
                scroll_y: 0.0,
                viewport_cropped: false,
                anchor: ScrollAnchor::Auto,
                content_overflows: false,
            }),
            854.0 - 900.0
        );
        assert_eq!(
            compute_y_shift(YShift {
                text_bottom: 68.0,
                viewport_h: 854.0,
                cell_h: TEXT_CELL,
                scroll_y: 0.0,
                viewport_cropped: false,
                anchor: ScrollAnchor::Auto,
                content_overflows: false,
            }),
            0.0
        );
    }
}
