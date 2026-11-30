// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-grid conversion and quad-building helpers.

use core::hash::{Hash, Hasher};
use core::range::Range;

use vtty::{SgrFlags, UnderlineStyle};

use jetfish_engine::Primitive;
use jetfish_engine::tuning::CURSOR_HOLLOW_BORDER_WIDTH;
use jetfish_layout::ligature_pair;
use jetfish_protocol::new_hasher;
use jetfish_protocol::{Attrs, Span, Spans, Style};

use crate::CellScreen;
use crate::{Cell, Materialized, StyleSet};

/// The blurred (unfocused) block cursor: a hollow outline, four thin edges
/// instead of the solid fill. The text is not inverted, so it shows through.
#[must_use]
pub fn block_cursor_outline(
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
    fg: [f32; 4],
) -> Vec<Primitive> {
    let thickness = CURSOR_HOLLOW_BORDER_WIDTH as f32;
    vec![
        Primitive::solid(cx, cy, cw, thickness, vtty::rgba_to_u32(fg)),
        Primitive::solid(
            cx,
            cy + ch - thickness,
            cw,
            thickness,
            vtty::rgba_to_u32(fg),
        ),
        Primitive::solid(cx, cy, thickness, ch, vtty::rgba_to_u32(fg)),
        Primitive::solid(
            cx + cw - thickness,
            cy,
            thickness,
            ch,
            vtty::rgba_to_u32(fg),
        ),
    ]
}

/// A `(start, end, color)` run map for a line's cells: one entry per span of
/// adjacent same-color cells. Built by a forward `cell_col` walk, so the
/// `start`s are sorted (enabling the binary search in [`color_at`]).
pub(crate) type ColorMap = Vec<(usize, usize, u32)>;

/// The color of the cell range containing `col`, or `None`. The ranges are
/// sorted by `start` and non-overlapping, so this is a binary search
/// (`partition_point`).
#[inline]
#[must_use]
pub fn color_at(map: &ColorMap, col: usize) -> Option<u32> {
    let idx = map.partition_point(|&(s, _, _)| s <= col);
    let (_, e, c) = map.get(idx.wrapping_sub(1)).copied()?;
    (col < e).then_some(c)
}

/// `(leading_col, width)` of the cell containing `col`, or `(col, 1)` when
/// `col` is past the line end.
#[inline]
#[must_use]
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

/// A horizontal run of adjacent cells sharing one packed 0xRRGGBBAA color
/// (the end column is the running `col` at flush time).
#[derive(Debug)]
pub struct BgRun {
    /// The first cell column of the run.
    pub start: usize,
    /// The resolved background color.
    pub color: u32,
}

/// Flush a merged background run as one solid quad, if any. The shared
/// writer behind the adjacent-same-bg merge loop.
#[inline]
pub fn flush_bg_run(
    run: &mut Option<BgRun>,
    col: usize,
    y: f32,
    cell_w: f32,
    cell_h: f32,
    bgs: &mut Vec<Primitive>,
) {
    let Some(r) = run.take() else {
        return;
    };
    let x = (r.start as f32 * cell_w).round();
    let end = (col as f32 * cell_w).round();
    bgs.push(Primitive::solid(
        x,
        y,
        (end - x).max(0.0),
        cell_h.ceil(),
        r.color,
    ));
}

/// Segment a horizontal line into dashed/dotted pieces of width `seg`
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
) {
    let mut x0 = x;
    while x0 < x + w {
        let sw = seg.min(x + w - x0);
        rects.push(Primitive::solid(
            x0,
            base,
            sw,
            decor_t,
            vtty::rgba_to_u32(color),
        ));
        x0 += advance;
    }
}
/// Builder for the cell → text+spans conversion. Reused across `emit_line`
/// calls (the text/spans buffers are cleared, not reallocated), following
/// parley's `RangedStyleBuilder` begin/finish pattern: `begin` resets the
/// scratch state, `push_cell` appends one cell, `finish` hands out borrows.
#[derive(Debug, Default)]
pub struct CellSpansBuilder {
    text: String,
    spans: Spans,
    cursor_range: Option<Range<usize>>,
    cursor_col: Option<usize>,
    selected_cols: Option<(usize, usize)>,
    shaping_splits: Vec<usize>,
    col: usize,
    last_style: Option<Style>,
    last_inverse: Option<bool>,
    last_selected: Option<bool>,
    last_cell_char: Option<char>,
}

impl CellSpansBuilder {
    /// Reset for a new line.
    pub fn begin(
        &mut self,
        cursor_col: Option<usize>,
        selected_cols: Option<(usize, usize)>,
    ) {
        self.text.clear();
        self.spans.clear();
        self.cursor_range = None;
        self.cursor_col = cursor_col;
        self.selected_cols = selected_cols;
        self.shaping_splits.clear();
        self.col = 0;
        self.last_style = None;
        self.last_inverse = None;
        self.last_selected = None;
        self.last_cell_char = None;
    }

    /// Append one materialized cell (and its combining mark) to the text and
    /// spans, splitting the span when the style/inverse/selection changes.
    pub fn push_cell(
        &mut self,
        cell: &Cell,
        styles: &StyleSet,
        combining: Option<&str>,
    ) {
        let cell_w = cell.width().max(1) as usize;
        let start = self.text.len();
        let selected = self.selected_cols.is_some_and(|(sc0, sc1)| {
            self.col <= sc1 && sc0 < self.col + cell_w
        });
        // Record a shaping split when a selection edge separates two chars
        // that form a multi-cell ligature (`..`, `=>`, `->`, `==`, `||`, …).
        // Single-glyph contextual alternates (a time `:` centered between
        // digits) must not split, or the glyph changes font/baseline.
        if let (Some(prev_selected), Some(prev_char)) =
            (self.last_selected, self.last_cell_char)
            && prev_selected != selected
            && ligature_pair(prev_char, cell.ch())
        {
            self.shaping_splits.push(start);
        }
        self.last_selected = Some(selected);
        self.last_cell_char = Some(cell.ch());
        // A 0-width cell is a lone mark (SGR split a combining mark into its
        // own cell): give it a ZWSP so parley shapes it at its own cell, not
        // merged into the previous grapheme (the accent on the space).
        if cell.width() == 0 {
            self.text.push('\u{200B}');
        }
        // Blank cells are ordinary spaces: width-1 and printable.
        self.text.push(cell.ch());
        if let Some(cm) = combining {
            // ZWSP splits the base↔mark grapheme so parley doesn't precompose
            // (e + U+0301 → é). Only split a canonically-composing pair;
            // VS16/VS15/ZWJ stay with the emoji cluster.
            if cell.ch() != ' '
                && cm.chars().next().is_some_and(|m| {
                    vtty_width::composes_precomposed(cell.ch(), m)
                })
            {
                self.text.push('\u{200B}');
            }
            self.text.push_str(cm);
        }
        let end = self.text.len();
        if let Some(cc) = self.cursor_col
            && self.col <= cc
            && cc < self.col + cell_w
            && start != end
        {
            self.cursor_range = Some(Range { start, end });
        }
        self.col += cell_w;
        if start == end {
            return; // zero-width spacer cell
        }
        let attrs = cell.attrs(styles);
        let style = attrs.to_span_style();
        // SGR 7 inverse is resolved at RGB level and not carried in the span
        // style, but it must still split the span. Selection edges do not
        // split spans here: they are handled by `shaping_splits` above.
        let inverse = attrs.inverse();
        if self.last_style == Some(style) && self.last_inverse == Some(inverse)
        {
            if let Some(sp) = self.spans.last_mut() {
                sp.range.end = end;
            }
        } else {
            self.spans.push(Span::new(Range { start, end }, style));
        }
        self.last_style = Some(style);
        self.last_inverse = Some(inverse);
    }

    /// The built text + spans + cursor range (borrowed from the scratch
    /// buffers).
    #[must_use]
    pub fn finish(&self) -> (&str, &Spans, Option<Range<usize>>) {
        (&self.text, &self.spans, self.cursor_range)
    }

    /// Same-char selection-edge byte offsets that need a shaping split.
    #[must_use]
    pub fn shaping_splits(&self) -> &[usize] {
        &self.shaping_splits
    }
}

/// Test-only owned form of the builder: build a fresh `CellSpansBuilder` and
/// return owned `String`/`Spans` (the hot `emit_line` path borrows instead).
pub fn cell_spans(
    cells: &Materialized,
    styles: &StyleSet,
    cursor_col: Option<usize>,
    selected_cols: Option<(usize, usize)>,
) -> (String, Spans, Option<Range<usize>>) {
    let mut b = CellSpansBuilder::default();
    b.begin(cursor_col, selected_cols);
    for (i, cell) in cells.cells.iter().enumerate() {
        b.push_cell(cell, styles, cells.combining(i));
    }
    let (text, spans, cursor) = b.finish();
    (text.to_string(), spans.clone(), cursor)
}

/// Hash of the shaping-relevant cell content (chars, widths, full style). The
/// full style matters: a partial SGR 7 inverse or a color boundary splits a
/// `...` ligature so each dot recolors from its own cell, and `cursor_col`
/// re-shapes to break ligatures. Must match `Line::content_hash`.
#[cfg_attr(feature = "hotpath", hotpath::measure)]
pub fn shape_hash(
    cells: &Materialized,
    styles: &StyleSet,
    cursor_col: Option<usize>,
    selected_cols: Option<(usize, usize)>,
) -> u64 {
    let _span =
        fastrace::local::LocalSpan::enter_with_local_parent("shape_hash");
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

/// The full-cell background rect for one cell, or `None` when it equals the
/// default.
#[must_use]
pub fn cell_bg_rect(
    state: &CellScreen,
    cell: &Cell,
    styles: &[Attrs],
    col: usize,
    y: f32,
    cell_w: f32,
    cell_h: f32,
    default_fg: u32,
    default_bg: u32,
) -> Option<Primitive> {
    let (_, bg) =
        state.resolve_pair(&cell.attrs(styles), default_fg, default_bg);
    if bg == default_bg {
        return None;
    }
    let x = (col as f32 * cell_w).round();
    let end = ((col + cell.width() as usize) as f32 * cell_w).round();
    Some(Primitive::solid(x, y, (end - x).max(0.0), cell_h.ceil(), bg))
}

/// Build the SGR decoration quads for one cell, mirroring the line engine's
/// styles.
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
        match ul_style {
            UnderlineStyle::Double => {
                rects.push(mk(x, base, w, color));
                rects.push(mk(x, base - decor_t * 2.0, w, color));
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
                );
            }
            UnderlineStyle::Single | UnderlineStyle::None => {
                rects.push(mk(x, base, w, color));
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

/// The curly-underline wave quad: the path shader computes the anti-aliased
/// sine SDF over this bounding box. Centered on the underline baseline.
fn curly_quad(
    x: f32,
    base: f32,
    w: f32,
    decor_t: f32,
    color: [f32; 4],
) -> Primitive {
    Primitive::curly(
        x,
        base - decor_t,
        w,
        decor_t * 3.0,
        vtty::rgba_to_u32(color),
    )
}
