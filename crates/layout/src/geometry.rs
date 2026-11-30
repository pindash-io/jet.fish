// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Layout geometry: cursor placement, cell sizing, and the visible range.

use core::range::Range;

use glam::{USizeVec2, Vec2};
use parley::{Layout, PositionedLayoutItem};

use vtty::CursorStyle;

use jetfish_protocol::ScrollAnchor;
use jetfish_text::ColorBrush;
use jetfish_text::Primitive;

use crate::pages::PageList;

/// A visible logical line's position in the combined text: the absolute line
/// number, its byte range, and its visual top (y).
#[derive(Debug, Clone, Copy)]
pub struct LineRange {
    pub abs_line: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub visual_top: f32,
}

/// The rects a cursor shape needs: a cell-sized background (block cursor,
/// drawn behind the glyphs) and a thin foreground shape (bar / underline,
/// drawn in front).
pub struct CursorRects {
    pub bg: Option<Primitive>,
    pub fg: Option<Primitive>,
}

/// Resolve the cursor's pixel position from its byte offset, returning the
/// line-local x and absolute y.
#[must_use]
pub fn resolve_cursor_pos(
    cursor_byte: usize,
    line_ranges: &[LineRange],
    pages: &PageList,
    cell_w: f32,
) -> Option<Vec2> {
    for r in line_ranges {
        if cursor_byte < r.byte_start || cursor_byte > r.byte_end {
            continue;
        }
        let line = pages.iter().find_map(|p| {
            if r.abs_line >= p.first_line && r.abs_line < p.end_line() {
                p.lines.get(r.abs_line - p.first_line)
            } else {
                None
            }
        })?;
        let layout = line.layout.as_ref()?;
        let local_byte = cursor_byte - r.byte_start;
        let layout_text =
            if line.text.is_empty() { " " } else { line.text.as_str() };
        if let Some(pos) =
            cursor_pos_in_layout(layout, layout_text, local_byte, cell_w)
        {
            return Some(pos + Vec2::new(0.0, r.visual_top));
        }
    }
    None
}

/// Snap a pixel position to its `(row, col)` cell, rounding so float jitter
/// lands on the intended cell.
#[must_use]
#[inline]
pub fn cursor_cell(pos: Vec2, cell: Vec2) -> USizeVec2 {
    jetfish_protocol::px_to_cells_round(pos, cell).as_usizevec2()
}

/// Build the cursor shape rects. The block and underline span `cell.x *
/// cells`; the bar stays thin at the cell's left edge.
#[must_use]
pub fn cursor_shape(
    pos: Vec2,
    cell: Vec2,
    style: CursorStyle,
    color: [f32; 4],
    bar_width: f32,
    underline_height: f32,
    cells: usize,
) -> CursorRects {
    let snap_x = (pos.x / cell.x).round().max(0.0) * cell.x;
    let top = pos.y.max(0.0);
    let span = cell.x * cells.max(1) as f32;
    match style {
        CursorStyle::None => CursorRects { bg: None, fg: None },
        CursorStyle::Block => CursorRects {
            bg: Some(Primitive::solid(
                snap_x,
                top,
                span,
                cell.y.ceil(),
                vtty::rgba_to_u32(color),
            )),
            fg: None,
        },
        CursorStyle::Bar => CursorRects {
            bg: None,
            fg: Some(Primitive::solid(
                pos.x.max(0.0),
                top,
                bar_width,
                cell.y.ceil(),
                vtty::rgba_to_u32(color),
            )),
        },
        CursorStyle::Underline => CursorRects {
            bg: None,
            fg: Some(Primitive::solid(
                snap_x,
                (top + cell.y - underline_height).max(0.0),
                span,
                underline_height,
                vtty::rgba_to_u32(color),
            )),
        },
        // `CursorStyle` is `#[non_exhaustive]`: future variants draw nothing.
        _ => CursorRects { bg: None, fg: None },
    }
}

/// Map a byte offset to its pixel position within one shaped line; the x is
/// cell-grid snapped.
#[must_use]
pub fn cursor_pos_in_layout(
    layout: &Layout<ColorBrush>,
    text: &str,
    byte: usize,
    cell_w: f32,
) -> Option<Vec2> {
    let byte = byte.min(text.len());
    // Locate the visual line containing `byte`. A wrapped logical line is
    // several visual lines; indexing by the logical row (the old code) placed
    // the cursor on the wrong line below any wrap.
    let visual = layout
        .lines()
        .enumerate()
        .find(|(_, l)| {
            let r = l.text_range();
            byte >= r.start && byte < r.end
        })
        .or_else(|| layout.lines().enumerate().next_back());
    // The first visual line's block top is the leading overhang (negative when
    // a fallback glyph's ascent exceeds the 1.2× line height: the fzf `▌`
    // thumb is 3px taller). Subtract it so a cursor on the first line is y=0.
    let first_top =
        layout.lines().next().map_or(0.0, |l| l.metrics().block_min_coord);
    visual.map(|(_, l)| {
        let m = l.metrics();
        // Direction of the line (from its first glyph run).
        let rtl = l
            .items()
            .find_map(|item| match item {
                PositionedLayoutItem::GlyphRun(gr) => Some(gr.run().is_rtl()),
                PositionedLayoutItem::InlineBox(_) => None,
            })
            .unwrap_or(false);
        for item in l.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let run = glyph_run.run();
            let range = run.text_range();
            // Only the run containing `byte` (inclusive of both ends) owns
            // it; a byte at a run boundary belongs to either side and both
            // compute the same visual x.
            if byte < range.start || byte > range.end {
                continue;
            }
            // Match the glyph grid: the run starts on a snapped cell
            // boundary and each cluster advances by its cell width.
            let run_start = (glyph_run.offset() / cell_w).round() * cell_w;
            let mut acc = 0.0_f32;
            for cluster in run.clusters() {
                if byte <= cluster.text_range().start {
                    break;
                }
                let cells: usize = jetfish_protocol::line_cell_width(
                    &text[cluster.text_range()],
                );
                acc += cells as f32 * cell_w;
            }
            let x = if run.is_rtl() {
                let total: usize =
                    jetfish_protocol::line_cell_width(&text[range]);
                run_start + total as f32 * cell_w - acc
            } else {
                run_start + acc
            };
            // y is the cell top relative to the first visual line: subtract
            // the leading overhang (first line → y=0) but keep a wrapped
            // line's own offset below any wrap.
            return Vec2::new(x, m.block_min_coord - first_top);
        }
        // Byte not owned by any run (before the first / after the last): use
        // the direction-aware line edge, snapped to the grid.
        let x = if rtl { m.inline_max_coord } else { m.inline_min_coord }
            + m.offset;
        Vec2::new((x / cell_w).round() * cell_w, m.block_min_coord - first_top)
    })
}
/// Compute how many terminal cells fit in `px`; a tiny epsilon absorbs the
/// f32 jitter in the measured advance.
/// Grid size from a pixel extent: floor so the grid never exceeds the
/// viewport (rounding up showed as the native scrollbar).
#[must_use]
#[inline]
pub fn cells_for_extent(size: Vec2, cell: Vec2) -> Vec2 {
    (size / cell.max(Vec2::ONE)).max(Vec2::ONE).floor()
}

/// Compute the visible line range for an anchor mode.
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
            Range { start, end: (start + rows).min(total_lines) }
        }
        // Center: pin the middle of the content in the middle of the window.
        ScrollAnchor::Center => {
            let start = total_lines.saturating_sub(rows) / 2;
            Range { start, end: (start + rows).min(total_lines) }
        }
        // Bottom (default, and Auto/Off): scroll up from the bottom.
        _ => {
            let end = (total_lines as i64 - scroll_lines).max(0) as usize;
            Range { start: end.saturating_sub(rows), end }
        }
    }
}
