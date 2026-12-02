// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Layout geometry.
//!
//! Cell sizing and the visible range.

use core::range::Range;

use glam::Vec2;

use jetfish_geometry::ScrollAnchor;

/// Compute how many terminal cells fit in `px`; a tiny epsilon absorbs the
/// f32 jitter in the measured advance.
/// Grid size from a pixel extent: floor so the grid never exceeds the
/// viewport (rounding up showed as the native scrollbar).
#[must_use]
#[inline]
pub fn cells_for_extent(size: Vec2, cell: Vec2) -> Vec2 {
    (size / cell.max(Vec2::ONE)).max(Vec2::ONE).floor()
}

/// Computes the visible line range for an anchor mode.
#[must_use]
pub fn visible_range_for(
    anchor: ScrollAnchor,
    total_lines: usize,
    rows: usize,
    scroll_lines: i64,
) -> Range<usize> {
    let scroll = scroll_lines.max(0) as usize;
    match anchor {
        // Top: the first visible line is `scroll` (usually 0 for the alt
        // screen's fixed grid), and the window extends `rows` lines down.
        ScrollAnchor::Top => {
            let start = scroll.min(total_lines);
            Range {
                start,
                end: (start + rows).min(total_lines),
            }
        }
        // Center: pin the middle of the content in the middle of the window.
        ScrollAnchor::Center => {
            let start = total_lines.saturating_sub(rows) / 2;
            Range {
                start,
                end: (start + rows).min(total_lines),
            }
        }
        // Bottom (default, and Auto/Off): scroll up from the bottom.
        _ => {
            let end = (total_lines as i64 - scroll_lines).max(0) as usize;
            Range {
                start: end.saturating_sub(rows),
                end,
            }
        }
    }
}
