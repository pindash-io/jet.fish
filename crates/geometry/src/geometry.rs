// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Viewport, scroll-region and margin geometry as pure functions.
//!
//! Columns are 0-based inclusive; rows are 0-based absolute (cell) or 1-based
//! (line).

use glam::{USizeVec2, UVec2, Vec2};

use crate::{CursorPos, Grid, Margins, ScrollRegion};

/// Converts cell-grid coordinates to physical pixels.
///
/// No rounding; the host rounds to the nearest pixel for the window size.
#[inline]
#[must_use]
pub fn cells_to_px(cells: UVec2, cell: Vec2) -> Vec2 {
    cells.as_vec2() * cell
}

/// Converts physical pixels to the next whole cell (ceil).
///
/// A sub-cell viewport is guarded so the grid never divides by zero.
#[inline]
#[must_use]
pub fn px_to_cells(px: Vec2, cell: Vec2) -> UVec2 {
    (px / cell.max(Vec2::splat(1.0))).ceil().as_uvec2()
}

/// Converts physical pixels to the cell containing them (floor).
///
/// Clamped to `>= 0`; the grid-size / hit-test variant (the grid never
/// exceeds the viewport).
#[inline]
#[must_use]
pub fn px_to_cells_floor(px: Vec2, cell: Vec2) -> UVec2 {
    (px / cell.max(Vec2::splat(1.0))).floor().max(Vec2::ZERO).as_uvec2()
}

/// Converts physical pixels to the nearest cell (round), clamped to `>= 0`.
///
/// Cursor hit test, where float jitter should land on the intended cell.
#[inline]
#[must_use]
pub fn px_to_cells_round(px: Vec2, cell: Vec2) -> UVec2 {
    (px / cell.max(Vec2::splat(1.0))).round().max(Vec2::ZERO).as_uvec2()
}

/// Returns the absolute index of the first visible line.
///
/// `nlines - rows` on the main screen (scrollback above),
/// `0` on a fixed grid.
#[must_use]
#[inline]
pub const fn viewport_start(nlines: usize, rows: usize, fixed: bool) -> usize {
    if fixed || rows == 0 { 0 } else { nlines.saturating_sub(rows) }
}

/// Maps a viewport row to an absolute line index.
///
/// Offset by scrollback, clamped to the last line.
#[must_use]
#[inline]
pub fn viewport_row(nlines: usize, rows: usize, fixed: bool, row: usize) -> usize {
    (viewport_start(nlines, rows, fixed) + row).min(nlines.saturating_sub(1))
}

/// Resolves the absolute DECSTBM `[top, bottom]` bounds.
///
/// Offsets by scrollback on the main screen, clamps to `[0, last]`, and
/// collapses to the top row.
#[must_use]
#[inline]
pub fn scroll_bounds(
    nlines: usize,
    rows: usize,
    fixed: bool,
    scroll: ScrollRegion,
) -> ScrollRegion {
    let last = nlines.saturating_sub(1);
    let base = if fixed { 0 } else { nlines.saturating_sub(rows.max(1)) };
    let v =
        (ScrollRegion::splat(base) + scroll).clamp(ScrollRegion::ZERO, ScrollRegion::splat(last));
    ScrollRegion::new(v.x, v.y.max(v.x))
}

/// Returns the inclusive limit for motion toward higher indices (down or
/// right).
///
/// Region edge when at or inside it, else the screen edge.
#[must_use]
#[inline]
pub const fn high_limit(pos: usize, region: usize, screen: usize) -> usize {
    if pos <= region { region } else { screen }
}

/// Returns the inclusive limit for motion toward lower indices (up or left).
///
/// Region edge when at or after it, else the screen edge.
#[must_use]
#[inline]
pub const fn low_limit(pos: usize, region: usize, screen: usize) -> usize {
    if pos >= region { region } else { screen }
}

/// Clamps a cursor column to `[0, last_col]`.
///
/// Columns are `usize`, so only the upper bound clamps.
#[must_use]
#[inline]
pub fn clamp_col(col: usize, last_col: usize) -> usize {
    col.min(last_col)
}

/// Clamps a cursor row to `[0, last_row]`.
#[must_use]
#[inline]
pub fn clamp_row(row: usize, last_row: usize) -> usize {
    row.min(last_row)
}

/// Returns `true` if the scroll region covers the whole viewport.
///
/// `top == 0 && bottom >= rows - 1`; the streaming scrollback fast path keys
/// off this.
#[must_use]
#[inline]
pub const fn is_full_viewport(scroll: ScrollRegion, rows: usize) -> bool {
    scroll.x == 0 && scroll.y >= rows.saturating_sub(1)
}

/// Clamps `(a, b)` to `[0, max]`.
///
/// Returns `None` when `a >= b` (a degenerate region).
#[must_use]
#[inline]
pub fn clamp_pair(a: usize, b: usize, max: usize) -> Option<USizeVec2> {
    let b = b.min(max);
    (a < b).then_some(USizeVec2::new(a, b))
}

/// Returns `true` if a cursor column is outside the DECSLRM horizontal margins.
#[must_use]
#[inline]
pub const fn outside_margins(col0: usize, margin: Margins) -> bool {
    col0 < margin.x || col0 > margin.y
}

/// Returns `true` if LF/RI may proceed given the DECSLRM margins.
///
/// With DECLRMM off a stale `margin` must not gate the motion,
/// so `margin_active` is required.
#[must_use]
#[inline]
pub const fn inside_margins(margin_active: bool, col0: usize, margin: Margins) -> bool {
    !margin_active || !outside_margins(col0, margin)
}

/// Offsets a 1-based cursor by the DECOM origin.
///
/// Scroll top + left margin, clamped to at least `(1, 1)`.
#[must_use]
#[inline]
pub fn origin_offset(pos: CursorPos, scroll_top: usize, margin_left: usize) -> CursorPos {
    CursorPos::new(
        pos.x.saturating_sub(margin_left).max(1),
        pos.y.saturating_sub(scroll_top).max(1),
    )
}

/// Clamps a 1-based cursor to the grid `[1, cols] x [1, rows]`.
///
/// A degenerate `(0, 0)` grid clamps to `(1, 1)`.
#[must_use]
#[inline]
pub fn clamp_to_grid(pos: CursorPos, grid: Grid) -> CursorPos {
    pos.min(grid.max(CursorPos::ONE))
}

/// Returns the cursor home after a DECSTBM/DECSLRM change.
///
/// Viewport top-left, or the origin (scroll top / left margin) under DECOM,
/// as absolute `(col, row)`.
#[must_use]
#[inline]
pub const fn origin_home(
    scroll_top: usize,
    margin_left: usize,
    decom: bool,
    viewport_start: usize,
) -> CursorPos {
    if decom {
        CursorPos::new(margin_left, viewport_start + scroll_top)
    } else {
        CursorPos::new(0, viewport_start)
    }
}

/// Clamps a 0-based inclusive DECRQCRA rectangle to the page size.
#[must_use]
pub fn clamp_rect_to_page(
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
    cols: usize,
    rows: usize,
) -> (usize, usize, usize, usize) {
    let cols = cols.max(1);
    let rows = rows.max(1);
    (top.min(rows), left.min(cols), bottom.min(rows), right.min(cols))
}

/// The anchor mode for keeping the viewport fixed when the window resizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAnchor {
    /// Follow the dragged edge (top edge keeps bottom, bottom keeps top).
    Auto,
    /// Keep the top line fixed.
    Top,
    /// Keep the bottom line fixed.
    Bottom,
    /// Keep the viewport centered.
    Center,
    /// Leave the scroll offset fixed on resize.
    Off,
}

impl ScrollAnchor {
    /// The default anchor.
    ///
    /// Follows the dragged edge while the content overflows; a fitting buffer
    /// stays pinned to the top.
    pub const DEFAULT: Self = Self::Auto;

    /// Parses an anchor name. Unrecognized names fall back to [`Self::Auto`].
    #[must_use]
    pub fn parse(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "top" => Self::Top,
            "bottom" => Self::Bottom,
            "center" | "middle" => Self::Center,
            "off" | "none" | "fixed" => Self::Off,
            _ => Self::Auto,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_low_limits_clamp_to_region_or_screen() {
        // The high limit (down or right) stops at the region edge when at or
        // inside it, and runs to the screen edge when past it.
        assert_eq!(high_limit(5, 10, 23), 10);
        assert_eq!(high_limit(12, 10, 23), 23);
        assert_eq!(high_limit(3, 9, 79), 9); // right: inside: margin
        assert_eq!(high_limit(10, 9, 79), 79); // right: outside: last col
        // The low limit (up or left) stops at the region edge when at or
        // inside it, and runs to the screen edge when before it.
        assert_eq!(low_limit(15, 10, 0), 10);
        assert_eq!(low_limit(8, 10, 0), 0);
        assert_eq!(low_limit(5, 4, 0), 4); // left: inside: margin
        assert_eq!(low_limit(3, 4, 0), 0); // left: outside: col 0
    }

    #[test]
    fn clamp_to_grid_clamps_both_axes() {
        // Inside the grid, the position is unchanged.
        assert_eq!(clamp_to_grid(CursorPos::new(6, 4), Grid::new(80, 24)).to_array(), [6, 4]);
        // Past the edges, clamp to the last column / row.
        assert_eq!(clamp_to_grid(CursorPos::new(101, 101), Grid::new(80, 24)).to_array(), [80, 24]);
        // A degenerate grid clamps to (1, 1).
        assert_eq!(clamp_to_grid(CursorPos::new(5, 5), Grid::new(0, 0)).to_array(), [1, 1]);
    }

    #[test]
    fn scroll_bounds_offsets_and_clamps() {
        // On the main screen with scrollback, the viewport region is offset by
        // nlines-rows.
        let sb = scroll_bounds(30, 24, false, ScrollRegion::new(1, 22));
        assert_eq!(sb.to_array(), [7, 28]); // base 6 + [1, 22]
        // A fixed grid has no offset.
        assert_eq!(scroll_bounds(24, 24, true, ScrollRegion::new(1, 22)).to_array(), [1, 22]);
        // Degenerate region (top > bottom) collapses to the top row.
        assert_eq!(scroll_bounds(24, 24, true, ScrollRegion::new(10, 5)).to_array(), [10, 10]);
    }

    #[test]
    fn is_full_viewport_detects_the_default_region() {
        // A full viewport has top 0 and bottom rows-1.
        assert!(is_full_viewport(ScrollRegion::new(0, 23), 24));
        // Partial region (top > 0 or bottom < rows-1), not full.
        assert!(!is_full_viewport(ScrollRegion::new(1, 23), 24));
        assert!(!is_full_viewport(ScrollRegion::new(0, 22), 24));
        // With rows == 0, the region is trivially full.
        assert!(is_full_viewport(ScrollRegion::new(0, 0), 0));
    }

    #[test]
    fn origin_offset_is_relative_to_the_origin() {
        // Without an offset, the position is unchanged.
        assert_eq!(origin_offset(CursorPos::new(5, 3), 0, 0).to_array(), [5, 3]);
        // An offset by scroll top 2 (0-based) and left margin 4 subtracts both.
        assert_eq!(origin_offset(CursorPos::new(10, 8), 2, 4).to_array(), [6, 6]);
        // Clamps to at least (1, 1) when the cursor is above/left of the origin.
        assert_eq!(origin_offset(CursorPos::new(2, 2), 5, 5).to_array(), [1, 1]);
    }

    #[test]
    fn clamp_pair_rejects_degenerate() {
        // For a valid pair, the high bound is clamped to `max`.
        assert_eq!(clamp_pair(1, 22, 23).unwrap().to_array(), [1, 22]);
        assert_eq!(clamp_pair(1, 99, 23).unwrap().to_array(), [1, 23]);
        assert_eq!(clamp_pair(4, 79, 79).unwrap().to_array(), [4, 79]);
        // A degenerate pair (a >= b) is rejected.
        assert!(clamp_pair(10, 10, 23).is_none());
        assert!(clamp_pair(10, 5, 23).is_none());
        assert!(clamp_pair(6, 5, 79).is_none());
    }

    #[test]
    fn origin_home_is_viewport_or_origin() {
        // Without DECOM, the home is the viewport top-left.
        assert_eq!(origin_home(2, 4, false, 6).to_array(), [0, 6]);
        // With DECOM, the home is the scroll-region top / left margin.
        assert_eq!(origin_home(2, 4, true, 6).to_array(), [4, 8]);
    }

    #[test]
    fn inside_margins_gates_on_declrmm() {
        let m = Margins::new(2, 6);
        // With DECLRMM off, the point is always inside (a stale margin must not
        // gate).
        assert!(inside_margins(false, 0, m));
        assert!(inside_margins(false, 10, m));
        // With DECLRMM on, only points inside the [2, 6] rectangle are inside.
        assert!(inside_margins(true, 2, m));
        assert!(inside_margins(true, 5, m));
        assert!(!inside_margins(true, 1, m));
        assert!(!inside_margins(true, 7, m));
    }

    #[test]
    fn px_to_cells_rounding_variants_clamp_and_guard() {
        let cell = Vec2::new(9.0, 18.0);
        // `ceil` rounds a sub-cell pixel up to the next whole cell.
        assert_eq!(px_to_cells(Vec2::new(1.0, 1.0), cell).to_array(), [1, 1]);
        // `floor` returns the cell containing the pixel, clamped to 0.
        assert_eq!(px_to_cells_floor(Vec2::new(8.0, 17.0), cell).to_array(), [0, 0]);
        assert_eq!(px_to_cells_floor(Vec2::new(9.0, 18.0), cell).to_array(), [1, 1]);
        // `round` returns the nearest cell (float jitter lands on the intended
        // cell).
        assert_eq!(px_to_cells_round(Vec2::new(8.9, 17.9), cell).to_array(), [1, 1]);
        assert_eq!(px_to_cells_round(Vec2::new(0.1, 0.1), cell).to_array(), [0, 0]);
        // Negative pixels clamp to 0, never a negative cell.
        assert_eq!(px_to_cells_floor(Vec2::new(-1.0, -1.0), cell).to_array(), [0, 0]);
        assert_eq!(px_to_cells_round(Vec2::new(-1.0, -1.0), cell).to_array(), [0, 0]);
        // A zero cell size is guarded to 1 so the divide never panics.
        assert_eq!(px_to_cells(Vec2::new(5.0, 5.0), Vec2::ZERO).to_array(), [5, 5]);
    }
}
