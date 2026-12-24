// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-grid conversion and quad-building helpers.

use core::hash::{Hash, Hasher};
use core::range::Range;

use jetfish_line::{Cell, Materialized, StyleSet};
use jetfish_primitive::{GlyphPrimitive, Primitive};
use jetfish_protocol::{
    HashMap, HashSet, Span, Spans, grapheme_end, grapheme_start, joins_following_base,
    joins_preceding_base, new_hasher,
};
use jetfish_style::Style;
use vtty::{SgrFlags, UnderlineStyle};

use crate::ligature_pair;

/// The `, start..end, color` run map for a line's cells, one entry per
/// adjacent same-color span.
pub type ColorMap = Vec<(Range<usize>, u32)>;

/// The builder for the cell-to-text+spans conversion.
mod spans;

pub use spans::CellSpansBuilder;

/// Returns the blurred, unfocused block cursor.
#[must_use]
pub fn block_cursor_outline(
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
    thickness: f32,
    fg: [f32; 4],
) -> Vec<Primitive> {
    vec![
        Primitive::solid(cx, cy, cw, thickness, vtty::rgba_to_u32(fg)),
        Primitive::solid(cx, cy + ch - thickness, cw, thickness, vtty::rgba_to_u32(fg)),
        Primitive::solid(cx, cy, thickness, ch, vtty::rgba_to_u32(fg)),
        Primitive::solid(cx + cw - thickness, cy, thickness, ch, vtty::rgba_to_u32(fg)),
    ]
}

/// Returns the color of the cell range containing `col`, or `None`.
#[must_use]
#[inline]
pub fn color_at(map: &ColorMap, col: usize) -> Option<u32> {
    let idx = map.partition_point(|(r, _)| r.start <= col);
    map.get(idx.wrapping_sub(1)).and_then(|(r, c)| r.contains(&col).then_some(*c))
}

/// Returns the `(leading_col, width)` of the cell containing `col`, or
/// `(col, 1)` when `col` is past the line end.
#[must_use]
#[inline]
pub fn cell_at_col(cells: &Materialized, col: usize) -> (usize, usize) {
    let mut start = 0;
    for cell in cells.cells.iter() {
        let end = start + cell.width() as usize;
        if col >= start && col < end {
            return (start, cell.width() as usize);
        }
        start = end;
    }
    (col, 1)
}

/// Computes the packed, proportional left/right edges per cell for a line's
/// glyphs. `packed_left[c]` is the advance origin of the glyph spanning cell
/// `c`, else the grid; `packed_right[c]` is the packed end of the glyph that
/// ends at cell `c`, else the grid.
#[must_use]
pub fn packed_extents<'a>(
    glyphs: impl IntoIterator<Item = &'a GlyphPrimitive>,
    total_cells: usize,
    cell_w: f32,
) -> (Vec<f32>, Vec<f32>) {
    let glyphs: Vec<&GlyphPrimitive> = glyphs.into_iter().collect();
    let mut packed_left: Vec<f32> = (0..=total_cells).map(|i| i as f32 * cell_w).collect();
    let mut packed_right: Vec<f32> = (0..=total_cells).map(|i| i as f32 * cell_w).collect();
    // Lazy: the spacing-cell set and the per-cell mark maps only materialize
    // when the line actually has a proportional glyph or a 0-advance mark. A
    // plain mono line, the common case pays no set/map allocation per line.
    let mut spacing_cells: Option<HashSet<usize>> = None;
    for g in &glyphs {
        let c = g.cell_col as usize;
        // Cells that carry a spacing glyph: a 0-advance mark owns the next
        // cell only when that next cell is empty, a coeng subscript, not when
        // the next base already occupies it, a Tibetan subjoined consonant.
        if !g.mono && g.advance > 0.0 {
            // A multi-cell glyph, a Devanagari conjunct occupies every
            // cell of its span, so a 0-advance mark must not treat the
            // glyph's later cells as empty and overwrite their packed
            // edge with its own ink.
            let span = g.cells.max(1) as usize;
            let set = spacing_cells.get_or_insert_with(HashSet::default);
            for i in 0..span {
                set.insert(c + i);
            }
        }
        // Only spacing glyphs write a cell boundary, a mark has no advance and centers
        // over its base; its centered pos.x must not overwrite the base's packed left
        // edge. The selection/background stays on the cell grid: it highlights whole
        // cells, never the packed ink, so it lines up with the terminal's reverse-
        // video columns.
        if c < total_cells && !g.mono {
            if g.cells == 0 {
                // A 0-cell sign, Khmer coeng `្` extends its base's packed
                // right edge to its ink, not its 0 advance, so the
                // selection and background still cover the sign's ink.
                let ink_end = g.pos.x + g.size.x;
                if c < total_cells && ink_end > packed_right[c + 1] {
                    packed_right[c + 1] = ink_end;
                }
            } else if g.packed_end > g.pos.x {
                // A multi-cell glyph, a conjunct, a ligature fills its whole cell span, so its
                // selection right edge reaches the cell boundary even when the packed advance
                // is narrower; a single-cell glyph keeps its packed end, a proportional base
                // or a reverse-video cursor hugs the packed text.
                let cells = g.cells.max(1) as usize;
                for i in 0..cells {
                    let ci = c + i;
                    if ci <= total_cells {
                        packed_left[ci] = g.packed_end - g.advance;
                    }
                    if ci < total_cells {
                        packed_right[ci + 1] = if cells >= 2 {
                            packed_right[ci + 1].max(g.packed_end)
                        } else {
                            g.packed_end
                        };
                    }
                }
            }
        }
    }
    // A 0-advance mark whose char is the next empty cell, a coeng subscript
    // maps that cell to its ink extent; combine marks per cell with min left
    // and max right, overwriting the grid sentinel.
    let mut mark_left: Option<HashMap<usize, f32>> = None;
    let mut mark_right: Option<HashMap<usize, f32>> = None;
    for g in &glyphs {
        if g.advance == 0.0 && g.packed_end > g.pos.x {
            let ci = g.cell_col as usize + 1;
            if ci <= total_cells && spacing_cells.as_ref().is_none_or(|s| !s.contains(&ci)) {
                mark_left
                    .get_or_insert_with(HashMap::default)
                    .entry(ci)
                    .and_modify(|v| *v = v.min(g.pos.x))
                    .or_insert(g.pos.x);
                if ci < total_cells {
                    mark_right
                        .get_or_insert_with(HashMap::default)
                        .entry(ci + 1)
                        .and_modify(|v| *v = v.max(g.pos.x + g.size.x))
                        .or_insert(g.pos.x + g.size.x);
                }
            }
        }
    }
    if let Some(mark_left) = mark_left {
        for (ci, x) in mark_left {
            packed_left[ci] = x;
        }
    }
    if let Some(mark_right) = mark_right {
        for (ci, x) in mark_right {
            packed_right[ci] = x;
        }
    }
    (packed_left, packed_right)
}

/// A horizontal run of adjacent cells sharing one
/// packed 0xRRGGBBAA color,
/// the end column is the running `col` at flush time.
#[derive(Clone, Copy, Debug)]
pub struct BgRun {
    /// The first cell column of the run.
    pub start: usize,
    /// The resolved background color.
    pub color: u32,
}

/// Flushes a merged background run as one solid quad, if any. The writer
/// behind the adjacent-same-bg merge loop.
#[inline]
pub fn flush_bg_run(
    run: &mut Option<BgRun>,
    col: usize,
    y: f32,
    packed_left: &[f32],
    packed_right: &[f32],
    grid_cols: usize,
    cell_w: f32,
    cell_h: f32,
    bgs: &mut Vec<Primitive>,
) {
    let Some(r) = run.take() else {
        return;
    };
    let start = packed_left.get(r.start).copied().unwrap_or(0.0);
    // A run reaching the full grid width is a row-wide block bg and extends to the
    // mono grid edge; a run ending mid-row, a reverse-video selection or cursor,
    // stops at the last glyph's ink.
    let end = if col == grid_cols {
        col as f32 * cell_w
    } else {
        packed_right.get(col).copied().unwrap_or(start)
    };
    bgs.push(Primitive::solid(start, y, (end - start).max(0.0), cell_h.ceil(), r.color));
}

/// Segments a horizontal line into dashed/dotted pieces of width `seg`
/// stepped by `advance`. The common writer behind the dashed/dotted styles.
pub fn dashed_underline(
    rects: &mut Vec<Primitive>,
    x: f32,
    base: f32,
    w: f32,
    seg: f32,
    advance: f32,
    color: [f32; 4],
    decor_t: f32,
    style: UnderlineStyle,
) {
    let mut x0 = x;
    while x0 < x + w {
        let sw = seg.min(x + w - x0);
        rects.push(Primitive::underline(x0, base, sw, decor_t, vtty::rgba_to_u32(color), style));
        x0 += advance;
    }
}

/// Test-only owned form of the builder. Builds a fresh `CellSpansBuilder` and
/// returns owned `String`/`Spans`, the hot `emit_line` path borrows instead.
#[must_use]
pub fn cell_spans(
    cells: &Materialized,
    styles: &StyleSet,
    cursor_col: Option<usize>,
    selected_cols: Option<Range<usize>>,
) -> (String, Spans, Option<Range<usize>>) {
    let mut b = CellSpansBuilder::default();
    b.begin(cursor_col, selected_cols);
    for (i, cell) in cells.cells.iter().enumerate() {
        b.push_cell(cell, styles, cells.combining(i));
    }
    let (text, spans, cursor) = b.finish();
    (text.to_string(), spans.clone(), cursor)
}

/// Returns the hash of the shaping-relevant cell content. Must match
/// `Line::content_hash`.
#[must_use]
pub fn shape_hash(
    cells: &Materialized,
    styles: &StyleSet,
    cursor_col: Option<usize>,
    selected_cols: Option<Range<usize>>,
) -> u64 {
    let _span = fastrace::local::LocalSpan::enter_with_local_parent("shape_hash");
    let mut h = new_hasher();
    for (i, c) in cells.cells.iter().enumerate() {
        c.ch().hash(&mut h);
        if let Some(cm) = cells.combining(i) {
            cm.hash(&mut h);
        }
        c.width().hash(&mut h);
        c.attrs(styles).hash(&mut h);
    }
    cursor_col.hash(&mut h);
    selected_cols.hash(&mut h);
    h.finish()
}

/// Returns the full-cell background rect for one cell, or `None` when the
/// resolved `bg` equals the default.
#[must_use]
pub fn cell_bg_rect(
    bg: u32,
    cell: &Cell,
    col: usize,
    y: f32,
    cell_w: f32,
    cell_h: f32,
    default_bg: u32,
) -> Option<Primitive> {
    if bg == default_bg {
        return None;
    }
    let x = (col as f32 * cell_w).round();
    let end = ((col + cell.width() as usize) as f32 * cell_w).round();
    Some(Primitive::solid(x, y, (end - x).max(0.0), cell_h.ceil(), bg))
}

/// Builds the `SGR` decoration quads for one cell, mirroring the
/// line engine's styles.
#[must_use]
pub fn cell_decoration_quads(
    x: f32,
    y: f32,
    w: f32,
    cell_h: f32,
    decor_t: f32,
    fg: [f32; 4],
    flags: SgrFlags,
    ul_style: UnderlineStyle,
    ul_color: Option<[f32; 4]>,
) -> Vec<Primitive> {
    let mut rects = Vec::with_capacity(4);
    let mk = |x: f32, y: f32, w: f32, color: [f32; 4]| {
        Primitive::solid(x, y, w, decor_t, vtty::rgba_to_u32(color))
    };
    if flags.contains(SgrFlags::UNDERLINE) {
        let color = ul_color.unwrap_or(fg);
        let base = y + cell_h - decor_t;
        let ul = |x: f32, y: f32, w: f32, style: UnderlineStyle| {
            Primitive::underline(x, y, w, decor_t, vtty::rgba_to_u32(color), style)
        };
        match ul_style {
            UnderlineStyle::Double => {
                rects.push(ul(x, base, w, UnderlineStyle::Double));
                rects.push(ul(x, base - decor_t * 2.0, w, UnderlineStyle::Double));
            }
            UnderlineStyle::Curly => {
                rects.push(curly_quad(x, base, w, decor_t, color));
            }
            UnderlineStyle::Dotted => {
                let dot = (decor_t * 2.0).max(2.0);
                dashed_underline(
                    &mut rects,
                    x,
                    base,
                    w,
                    dot,
                    dot * 2.0,
                    color,
                    decor_t,
                    UnderlineStyle::Dotted,
                );
            }
            UnderlineStyle::Dashed => {
                let dash = (w / 3.0).max(3.0);
                dashed_underline(
                    &mut rects,
                    x,
                    base,
                    w,
                    dash,
                    dash * 1.7,
                    color,
                    decor_t,
                    UnderlineStyle::Dashed,
                );
            }
            UnderlineStyle::Single | UnderlineStyle::None => {
                rects.push(ul(x, base, w, UnderlineStyle::Single));
            }
            _ => {}
        }
    }
    if flags.contains(SgrFlags::STRIKETHROUGH) {
        rects.push(mk(x, y + cell_h * 0.5, w, fg));
    }
    if flags.contains(SgrFlags::OVERLINE) {
        rects.push(mk(x, y, w, fg));
    }
    rects
}

/// Returns the curly-underline wave quad.
///
/// Path shader computes the anti-aliased sine SDF over this bounding box.
/// Centered on the underline baseline.
fn curly_quad(x: f32, base: f32, w: f32, decor_t: f32, color: [f32; 4]) -> Primitive {
    Primitive::underline(
        x,
        base - decor_t,
        w,
        decor_t * 3.0,
        vtty::rgba_to_u32(color),
        UnderlineStyle::Curly,
    )
}
