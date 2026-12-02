// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-background, glyph-color, and decoration passes.

use parley::{Layout, Line, PositionedLayoutItem};
use rayon::prelude::*;

use jetfish_color::Palette;
use jetfish_color::resolve_rgba;
use jetfish_globals::Phase;
use jetfish_primitive::Primitive;
use jetfish_protocol::Spans;
use jetfish_text::ColorBrush;
use vtty::{DEFAULT_BG_ID, DEFAULT_FG_ID};
use vtty::{StyleFlags, UnderlineStyle};

use crate::line_text::SpanMap;

/// The shared per-layout inputs for the cell-background / decoration /
/// glyph-color passes.
#[derive(Clone, Copy, Debug)]
pub struct CellView<'a> {
    /// The shaped layout.
    pub layout: &'a Layout<ColorBrush>,
    /// The combined text the layout was built from.
    pub text: &'a str,
    /// Combined-text byte to state-byte mapping.
    pub span_map: &'a SpanMap,
    /// The SGR spans.
    pub spans: &'a Spans,
    /// The palette resolving style colors.
    pub palette: &'a Palette,
    /// The combined text length.
    pub text_len: usize,
    /// The cell width (logical px).
    pub cell_w: f32,
}

impl CellView<'_> {
    /// The cell background at a combined-text byte, or `default_bg` for
    /// archived bytes (whose spans are unknown).
    fn bg_at(&self, byte: usize, default_bg: [f32; 4]) -> [f32; 4] {
        let state_byte = self.span_map.to_state_byte(byte, self.text_len);
        if state_byte == usize::MAX {
            default_bg
        } else {
            resolve_rgba(
                self.palette,
                self.spans.bg_at(state_byte, DEFAULT_BG_ID),
                default_bg,
                default_bg,
            )
        }
    }

    /// The (foreground, flags) at a combined-text byte.
    fn style_at(
        &self,
        byte: usize,
        default_fg: [f32; 4],
        default_bg: [f32; 4],
    ) -> ([f32; 4], StyleFlags) {
        let state_byte = self.span_map.to_state_byte(byte, self.text_len);
        if state_byte == usize::MAX {
            (default_fg, StyleFlags::empty())
        } else {
            let (fg_id, flags) = self
                .spans
                .style_at(state_byte, DEFAULT_FG_ID, Phase::blink_on());
            (
                resolve_rgba(self.palette, fg_id, default_fg, default_bg),
                flags,
            )
        }
    }

    /// The (underline style, color) at a combined-text byte.
    fn underline_at(
        &self,
        byte: usize,
        default_fg: [f32; 4],
        default_bg: [f32; 4],
    ) -> (UnderlineStyle, Option<[f32; 4]>) {
        let state_byte = self.span_map.to_state_byte(byte, self.text_len);
        if state_byte == usize::MAX {
            (UnderlineStyle::None, None)
        } else {
            let (style, color_id) = self.spans.underline_at(state_byte);
            let color = color_id.map(|id| resolve_rgba(self.palette, id, default_fg, default_bg));
            (style, color)
        }
    }
}

/// A line's resolved direction and snapped right edge.
struct LineDirection {
    rtl: bool,
    right_edge: f32,
}

impl LineDirection {
    /// The line's dominant direction and its snapped right edge.
    fn new(vl: &Line<'_, ColorBrush>, cell_w: f32) -> Self {
        let rtl = vl
            .items()
            .find_map(|item| match item {
                PositionedLayoutItem::GlyphRun(gr) => Some(gr.run().is_rtl()),
                PositionedLayoutItem::InlineBox(_) => None,
            })
            .unwrap_or(false);
        let right_edge = (vl.metrics().inline_max_coord / cell_w).round() * cell_w;
        Self { rtl, right_edge }
    }
}

/// Walks a line's cells in visual order, accumulating the x position and
/// returning each cell's snapped left edge plus rendered width.
struct CellCursor {
    rtl: bool,
    snap: bool,
    ltr_x: f32,
    rtl_right: f32,
}

impl CellCursor {
    const fn new(rtl: bool, right_edge: f32, snap: bool) -> Self {
        Self {
            rtl,
            snap,
            ltr_x: 0.0,
            rtl_right: right_edge,
        }
    }

    /// Advance past a `w`-wide char, returning its cell x and rendered width.
    fn advance(&mut self, w: f32) -> (f32, f32) {
        let round = |v: f32| if self.snap { v.round() } else { v };
        if self.rtl {
            // Logical char 0 is the rightmost cell; walk leftward.
            let x = round(self.rtl_right - w);
            let wr = self.rtl_right - x;
            self.rtl_right = x;
            (x, wr)
        } else {
            let x = round(self.ltr_x);
            let next = round(self.ltr_x + w);
            let wr = next - x;
            self.ltr_x += w;
            (x, wr)
        }
    }
}

/// A full-cell background quad.
#[derive(Clone, Copy, Debug)]
pub struct CellBgQuad {
    /// Left edge, logical px.
    pub x: f32,
    /// Top edge, logical px.
    pub y: f32,
    /// Width, logical px.
    pub w: f32,
    /// RGBA color.
    pub color: [f32; 4],
}

/// Builds the full-cell background quads, sized by each char's cell width so
/// they line up with the snapped glyphs.
impl<'a> CellView<'a> {
    /// Builds the full-cell background quads, sized by each char's cell width.
    pub fn build_bgs(self, default_bg: [f32; 4]) -> impl ParallelIterator<Item = CellBgQuad> + 'a {
        let CellView {
            layout,
            text,
            text_len,
            cell_w,
            ..
        } = self;
        // Collect the lines first and iterate with `into_par_iter` (indexed
        // parallel) rather than `par_bridge`: `par_bridge` + `flat_map_iter`
        // yields quads in a non-deterministic order (rayon's unindexed bridge),
        // so the same layout produced a different quad order every call. Indexed
        // `into_par_iter` preserves order, and the per-line `cell_x` accumulation
        // stays serial within each line.
        let lines: Vec<_> = layout.lines().collect();
        // Snap row tops to the whole-pixel grid. Parley accumulates the fractional
        // line_height, so 3rd+ rows drift to 65/99/… instead of 66/100/…: a 1px
        // seam. Do not add `first_top` (the leading overhang) back: the cell screen
        // renders `row * cell_h` from 0, and anchoring to the overhang shifts every
        // rect up ~2px off the glyph grid.
        let first_top = lines
            .first()
            .map_or(0.0, |l| l.metrics().block_min_coord.round());
        let cell_h = lines
            .first()
            .map_or(1.0, |l| l.metrics().line_height.ceil().max(1.0));
        lines.into_par_iter().flat_map_iter(move |vl| {
            let m = vl.metrics();
            let y = ((m.block_min_coord - first_top) / cell_h).round() * cell_h;
            let range = vl.text_range();
            let vtext = &text[range.start.min(text.len())..range.end.min(text.len())];
            let widths = vtty_width::cell_widths(vtext);
            let dir = LineDirection::new(&vl, cell_w);
            let mut cursor = CellCursor::new(dir.rtl, dir.right_edge, true);
            vtext
                .char_indices()
                .map(|(i, _)| i)
                .zip(widths)
                .filter_map(move |(i, cw)| {
                    let byte = (range.start + i).min(text_len);
                    let bg = self.bg_at(byte, default_bg);
                    let (x, wr) = cursor.advance(cw as f32 * cell_w);
                    (bg != default_bg && wr > 0.0).then_some(CellBgQuad {
                        x,
                        y,
                        w: wr,
                        color: bg,
                    })
                })
        })
    }
}

/// One visual line's cell-mapping metadata.
#[derive(Clone, Copy)]
struct LineInfo {
    start: usize,
    end: usize,
    rtl: bool,
    total_cells: usize,
    left_cell: usize,
}

/// Sets each glyph's `bg_color` from the cell's SGR background, so the
/// gamma-corrected alpha matches the cell behind the glyph.
impl CellView<'_> {
    /// Applies each glyph's background color.
    pub fn apply_bg_to_glyphs(&self, glyphs: &mut [Primitive], cell_h: f32, default_bg: [f32; 4]) {
        let CellView {
            layout,
            text,
            text_len,
            cell_w,
            ..
        } = *self;
        // Per-visual-line cell metadata: (start, end, rtl, total_cells, left_cell).
        // `left_cell` is the box cell index where the line's text starts: 0 for
        // ltr, `right_edge_cells - total_cells` for a right-aligned rtl line.
        let lines: Vec<LineInfo> = layout
            .lines()
            .map(|l| {
                let r = l.text_range();
                let vtext = &text[r.start.min(text_len)..r.end.min(text_len)];
                let total_cells = jetfish_protocol::line_cell_width(vtext);
                let dir = LineDirection::new(&l, cell_w);
                let left_cell = if dir.rtl {
                    (dir.right_edge / cell_w).round() as usize - total_cells
                } else {
                    0
                };
                LineInfo {
                    start: r.start,
                    end: r.end,
                    rtl: dir.rtl,
                    total_cells,
                    left_cell,
                }
            })
            .collect();
        glyphs.par_iter_mut().for_each(|g| {
            let Some(g) = g.glyph_mut() else {
                return;
            };
            let row = (g.pos.y / cell_h).floor() as isize;
            // `g.pos.x` is snapped to whole pixels at the cell start; a space's x is
            // exactly the cell start, so `.floor()` of the fractional `cell_w`
            // (e.g. 2150 / 19.2 = 127.97) landed one cell left and took the
            // wrong SGR background. Round to the nearest cell instead.
            let col = (g.pos.x / cell_w).round() as isize;
            if row < 0 || col < 0 {
                return;
            }
            let Some(&LineInfo {
                start,
                end,
                rtl,
                total_cells,
                left_cell,
            }) = lines.get(row as usize)
            else {
                return;
            };
            let vtext = &text[start.min(text_len)..end.min(text_len)];
            // Map the visual cell column back to a logical cell index: rtl lines
            // are mirrored (visual left = logical last). `cell_col_byte`
            // then steps over wide chars in logical order.
            let logical_cell = if rtl {
                let off = (col as usize).saturating_sub(left_cell);
                total_cells.saturating_sub(1).saturating_sub(off)
            } else {
                col as usize
            };
            let byte = start + jetfish_protocol::cell_col_byte(vtext, logical_cell);
            let bg = self.bg_at(byte, default_bg);
            g.bg_color = if bg == default_bg {
                0
            } else {
                vtty::rgba_to_u32(bg)
            };
        });
    }
}

/// Pushes one cell's underline rects for the given style.
fn push_underline(
    rects: &mut Vec<Primitive>,
    x: f32,
    base: f32,
    w: f32,
    color: [f32; 4],
    style: UnderlineStyle,
    decor_t: f32,
) {
    let mk = |x: f32, y: f32, w: f32, color: [f32; 4]| {
        Primitive::solid(x, y, w, decor_t, vtty::rgba_to_u32(color))
    };
    match style {
        UnderlineStyle::Double => {
            rects.push(mk(x, base, w, color));
            rects.push(mk(x, base - decor_t * 2.0, w, color));
        }
        UnderlineStyle::Curly => {
            let seg = (w / 5.0).max(2.0);
            let mut x0 = x;
            let mut up = false;
            while x0 < x + w {
                let sw = seg.min(x + w - x0);
                let yy = if up { base - decor_t } else { base };
                rects.push(mk(x0, yy, sw, color));
                x0 += sw;
                up.toggle();
            }
        }
        UnderlineStyle::Dotted => {
            let dot = (decor_t * 2.0).max(2.0);
            let mut x0 = x;
            while x0 < x + w {
                let sw = dot.min(x + w - x0);
                rects.push(mk(x0, base, sw, color));
                x0 += dot * 2.0;
            }
        }
        UnderlineStyle::Dashed => {
            let dash = (w / 3.0).max(3.0);
            let mut x0 = x;
            while x0 < x + w {
                let sw = dash.min(x + w - x0);
                rects.push(mk(x0, base, sw, color));
                x0 += dash * 1.7;
            }
        }
        UnderlineStyle::Single | UnderlineStyle::None => {
            rects.push(mk(x, base, w, color));
        }
        // `UnderlineStyle` is `#[non_exhaustive]`.
        _ => {}
    }
}

/// Builds the SGR decoration quads (underline / strikethrough / overline) for
/// a whole-window layout.
impl<'a> CellView<'a> {
    /// Builds the SGR decoration quads (underline / strikethrough / overline).
    pub fn build_decorations(
        self,
        cell_h: f32,
        default_fg: [f32; 4],
        default_bg: [f32; 4],
    ) -> impl ParallelIterator<Item = Primitive> + 'a {
        let CellView {
            layout,
            text,
            text_len,
            cell_w,
            ..
        } = self;
        let decor_t = (cell_h * 0.08).clamp(1.0, 2.0);
        let lines: Vec<_> = layout.lines().collect();
        lines.into_par_iter().flat_map_iter(move |vl| {
            let m = vl.metrics();
            let y = m.block_min_coord.round();
            let range = vl.text_range();
            let vtext = &text[range.start.min(text.len())..range.end.min(text.len())];
            let widths = vtty_width::cell_widths(vtext);
            let dir = LineDirection::new(&vl, cell_w);
            let mut cursor = CellCursor::new(dir.rtl, dir.right_edge, false);
            vtext
                .char_indices()
                .map(|(i, _)| i)
                .zip(widths)
                .flat_map(move |(i, cw)| {
                    let byte = (range.start + i).min(text_len);
                    let (fg, flags) = self.style_at(byte, default_fg, default_bg);
                    let (ul_style, ul_color) = self.underline_at(byte, default_fg, default_bg);
                    let w = cw as f32 * cell_w;
                    let x = cursor.advance(w).0;
                    if flags.is_empty() {
                        return Vec::new();
                    }
                    let mut rects = Vec::with_capacity(4);
                    let mk = |x: f32, y: f32, w: f32, color: [f32; 4]| {
                        Primitive::solid(x, y, w, decor_t, vtty::rgba_to_u32(color))
                    };
                    if flags.contains(StyleFlags::UNDERLINE) {
                        push_underline(
                            &mut rects,
                            x,
                            y + cell_h - decor_t,
                            w,
                            ul_color.unwrap_or(fg),
                            ul_style,
                            decor_t,
                        );
                    }
                    if flags.contains(StyleFlags::STRIKETHROUGH) {
                        rects.push(mk(x, y + cell_h * 0.5, w, fg));
                    }
                    if flags.contains(StyleFlags::OVERLINE) {
                        rects.push(mk(x, y, w, fg));
                    }
                    rects
                })
        })
    }
}
