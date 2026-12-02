// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Pure scroll math.
//!
//! Viewport anchoring, scrollbar geometry, and resize.

use glam::Vec2;

use glam::FloatExt;
pub use jetfish_geometry::ScrollAnchor;

use crate::config::{SCROLLBAR_MARGIN, SCROLLBAR_MIN_THUMB, SCROLLBAR_WIDTH};

/// Viewport-space rectangle (top-left origin).
///
/// `pos` = top-left, `size` = (width, height).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Top-left corner.
    pub pos: Vec2,
    /// Width and height.
    pub size: Vec2,
}

/// Scrollbar geometry in viewport coordinates.
///
/// The track rect and the thumb rect within it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrollbar {
    /// The full track rect.
    pub track: Rect,
    /// The draggable thumb rect.
    pub thumb: Rect,
    /// Mapping parameters for inverting a thumb drag back to a scroll offset
    /// in content space (not scrollable-range space).
    total: f32,
    rows: f32,
    cell_h: f32,
    viewport_h: f32,
}

/// Inputs to [`compute_y_shift`].
///
/// The rendered ink, viewport, scroll state, and anchor mode. Grouped so the
/// call site names each fact instead of passing eight positional floats and
/// bools.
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
    /// Whether the terminal scrolls bottom-up.
    pub bottom_up: bool,
    /// Whether the content exceeds the viewport.
    pub content_overflows: bool,
}

impl Scrollbar {
    /// Computes the scrollbar from viewport size, content height, and scroll
    /// offset. The thumb height is the viewport's content fraction (clamped
    /// so it stays draggable); `scroll_y` is defensively clamped to the
    /// current max. `None` when the content fits.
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
        // Align the thumb width with the system overlay scrollbar: the
        // constants are in logical points, scaled to physical px by the DPI
        // scale (macOS 2x → 16px, matching the ~8pt system thumb).
        let thumb_w = SCROLLBAR_WIDTH * scale_factor;
        let margin = SCROLLBAR_MARGIN * scale_factor;

        // The thumb maps the viewport's line range in content space, not
        // scrollable-range space: `scroll_y / max_scroll` jumped by the
        // leftover margin when `rows` stepped on a height resize.
        let total = (content_h / cell_h).floor().max(1.0);
        let rows = (viewport.y / cell_h).floor().max(1.0);
        let scroll_lines = (scroll_y / cell_h).floor();
        let view_start = (total - scroll_lines - rows).max(0.0).min(total);
        let view_end = (view_start + rows).min(total);

        // The minimum thumb size must not exceed the viewport itself: a
        // very short window (viewport.y < SCROLLBAR_MIN_THUMB) would
        // otherwise pass an inverted `min > max` to `clamp` and panic.
        let thumb_h = (view_end - view_start) / total * viewport.y;
        let thumb_h = thumb_h.clamp(SCROLLBAR_MIN_THUMB.min(viewport.y), viewport.y);
        // The thumb top is the viewport's top line as a fraction of the
        // content; the min-thumb clamp can push the bottom past the edge.
        let thumb_y = (view_start / total * viewport.y)
            .min(viewport.y - thumb_h)
            .max(0.0);
        let x = viewport.x - thumb_w - margin;
        let track_h = viewport.y - thumb_h;
        Some(Self {
            track: Rect {
                pos: Vec2::new(x, 0.0),
                size: Vec2::new(thumb_w, track_h),
            },
            thumb: Rect {
                pos: Vec2::new(x, thumb_y),
                size: Vec2::new(thumb_w, thumb_h),
            },
            total,
            rows,
            cell_h,
            viewport_h: viewport.y,
        })
    }

    /// Maps a thumb-top y (viewport coords) back to a scroll offset.
    ///
    /// The inverse of the content-space thumb placement in [`Self::new`].
    pub fn scroll_from_thumb_top(&self, thumb_top: f32) -> f32 {
        let view_start = (thumb_top / self.viewport_h).saturate() * self.total;
        let scroll_lines = (self.total - view_start - self.rows)
            .max(0.0)
            .min(self.total - self.rows);
        scroll_lines * self.cell_h
    }
}
/// The vertical glyph shift for a resize/scroll frame.
pub fn compute_y_shift(s: YShift) -> f32 {
    // No sub-cell scroll: the layout floors `scroll_y` to whole cells, so a
    // fractional remainder would show a partial line.
    if s.viewport_cropped {
        // The engine cropped the glyphs into viewport coords (y=0 top). At the
        // bottom (`scroll_y < cell_h`), an overflowing buffer is bottom-anchored
        // (leftover margin to the top); a fitting buffer is top-anchored at y=0.
        let grid_h = snapped_grid_h(s.viewport_h, s.cell_h);
        let scrolled = s.scroll_y >= s.cell_h;
        return match s.anchor {
            ScrollAnchor::Center => (s.viewport_h - s.text_bottom) * 0.5,
            // ALT screen (and top anchor): fixed top-anchored grid, shift=0.
            // Not bottom-anchored/glued: the alt has no scrollback to re-anchor,
            // so any glue steps the whole grid a cell across a boundary.
            ScrollAnchor::Top => 0.0,
            ScrollAnchor::Bottom | ScrollAnchor::Auto | ScrollAnchor::Off => {
                if scrolled {
                    0.0
                } else if s.content_overflows {
                    // Glue the content's whole-cell bottom, not the snapped
                    // grid: for one frame after SIGWINCH the glyphs are the
                    // old rows, so gluing the grid jumps. Glue the grid
                    // instead only when the ink ends a descent short of the
                    // cell (a powerline overhang), so the glue never toggles.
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
                    // Clamp the grid glue to >= 0 (a sub-cell viewport must
                    // not shift the grid up off-screen), but allow the content
                    // glue to go negative: when the old rows are taller than
                    // the viewport (the shrink transient), a negative shift
                    // pins the content's bottom: clipping the top, not the
                    // prompt's bottom.
                    if glue_content { shift } else { shift.max(0.0) }
                } else {
                    0.0
                }
            }
        };
    }
    if s.bottom_up {
        return s.viewport_h - s.text_bottom;
    }
    if s.text_bottom > s.viewport_h || s.scroll_y > 0.0 {
        // Top-down: shift up so the visible window's bottom hugs the
        // viewport bottom. `scroll_y > 0` keeps this anchored even when the
        // cropped page window is exactly viewport-sized.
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
    // A buffer that fits the viewport has no scrollable range: the scroll
    // offset stays 0 (the content is top-anchored: the prompt at the top),
    // regardless of the anchor mode. A short buffer must never sit at half
    // height or follow a dragged edge.
    if max_scroll_y <= 0.0 {
        return 0.0;
    }
    // `Off` fixes the content entirely: scroll_y is only clamped to the new
    // scroll range. The scrollbar thumb position and size are recalculated
    // separately from the new viewport/content ratio.
    if anchor == ScrollAnchor::Off {
        return scroll_y.clamp(0.0, max_scroll_y);
    }
    if anchor == ScrollAnchor::Center {
        return max_scroll_y * 0.5;
    }

    // A TUI box (fzf/zi) taller than the viewport keeps its top in view: the
    // `┌` is one row above the cursor (the query line). Park the box top at
    // the viewport top; for the shell the cursor is at the bottom, so `follow`
    // collapses to 0.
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

    // Scrolled up a full cell: top-anchored regardless of the resize anchor
    // (bottom-keeping here rendered top-anchored, jumping a cell per row step).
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
        let frac = scroll_y % cell_h;
        let scroll_lines = (scroll_y / cell_h).floor();
        let scroll_lines_new = (scroll_lines + rows_old - rows_new).max(0.0);
        (scroll_lines_new * cell_h + frac).min(max_scroll_y)
    } else {
        scroll_y.min(max_scroll_y)
    }
}

/// minimum of one cell, so a sub-cell viewport must agree here, otherwise
/// `snapped_scroll_max` over-reports the scroll range by a whole cell and the
/// top-anchored `scroll_y` jumps by `cell_h` as a <1-row resize crosses the
/// cell boundary (the tiny-viewport jitter).
pub fn snapped_grid_h(viewport_h: f32, cell_h: f32) -> f32 {
    let cell = cell_h.max(1.0);
    (viewport_h / cell).floor().max(1.0) * cell
}

/// The scrollable range snapped to whole cells; every clamp site must use
/// this same value or `scroll_y` jitters.
pub fn snapped_scroll_max(content_h: f32, viewport_h: f32, cell_h: f32) -> f32 {
    (content_h - snapped_grid_h(viewport_h, cell_h)).max(0.0)
}

#[cfg(test)]
#[path = "../tests/scroll/mod.rs"]
mod tests;
