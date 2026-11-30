// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The per-line builder: it walks parley's lines and emits the runs the atlas
//! probe and the quad build consume.

use glam::Vec2;
use parley::{GlyphRun, Layout, Line, PositionedLayoutItem};
use skrifa::instance::NormalizedCoord;

use jetfish_protocol::Result;

use crate::font::FontManager;
use crate::glyph::kind::GlyphKind;

use super::ColorBrush;
use super::positioned::{PositionedGlyph, PositionedGlyphs, RunCursor};
use super::runs::GlyphRunInfo;

/// One glyph run's grid placement and font kind, from the pre-pass. Kept as
/// one vector because the three facts always travel together (indexed by run
/// position).
struct RunGrid {
    start_x: f32,
    /// Start cell of the run (the pre-pass's grid position in whole cells).
    /// A run's cell range is [start, `next_start`).
    start_cell: usize,
    is_color: bool,
    is_bitmap: bool,
    size_bits: u32,
}

impl RunGrid {
    /// The pre-pass over a line's runs: each run's start x (grid-accumulated
    /// pixels), start cell, and color/bitmap/size-bits kind. The whole-line
    /// width model owns every run's advance, never the font advance.
    fn grids(
        line: &Line<'_, ColorBrush>,
        widths: &[usize],
        cjk_cell_w: f32,
    ) -> Vec<Self> {
        let mut x = 0.0_f32;
        let mut ci = 0_usize; // char index into `widths`
        glyph_runs(*line)
            .map(|gr| {
                let run = gr.run();
                let first_gid =
                    gr.positioned_glyphs().next().map_or(0, |pg| pg.id);
                let (is_color, is_bitmap, size_bits) = FontManager::font_info(
                    run.font(),
                    run.font_size(),
                    first_gid,
                );
                let grid = Self {
                    start_x: x,
                    start_cell: if cjk_cell_w > 0.0 {
                        (x / cjk_cell_w).round() as usize
                    } else {
                        0
                    },
                    is_color,
                    is_bitmap,
                    size_bits,
                };
                if is_color || is_bitmap {
                    // Advance by the glyph count, then consume trailing
                    // 0-width continuation chars (VS16, ZWJ) so the cell
                    // count matches the width model. `run.text_range()` is
                    // wrong for style-split color runs (it spans the line).
                    let mut n = gr.glyphs().count();
                    while ci + n < widths.len() && widths[ci + n] == 0 {
                        n += 1;
                    }
                    x += widths[ci..ci + n].iter().sum::<usize>() as f32
                        * cjk_cell_w;
                    ci += n;
                } else {
                    // Mask run: 1 glyph ↔ 1 char (ligatures tolerated).
                    for _ in gr.glyphs() {
                        x += widths.get(ci).copied().unwrap_or(1) as f32
                            * cjk_cell_w;
                        ci += 1;
                    }
                }
                grid
            })
            .collect()
    }
}

struct GlyphRunBuilder<'a> {
    line: Line<'a, ColorBrush>,
    text: &'a str,
    cjk_cell_w: f32,
    widths: Vec<usize>,
    grids: Vec<RunGrid>,
    line_baseline: f32,
    run_idx: usize,
    last_snapped: f32,
}

impl<'a> GlyphRunBuilder<'a> {
    fn new(
        line: Line<'a, ColorBrush>,
        text: &'a str,
        cjk_cell_w: f32,
    ) -> Self {
        // Pre-pass widths: the whole-line width model owns every run's
        // advance (a fallback ᄀ has a ~1-cell font advance but a 2-cell grid
        // width).
        let mut widths = vtty_width::cell_widths(text);
        let chars = text.chars();
        // A ZWSP (U+200B) breaker splits a composing base + mark so parley does
        // not compose them (`e`+U+0301 → `é`). The mark anchors over its base (0
        // cells), but the whole-text DFA sees a lone mark (1 cell) because ZWSP is
        // not a base, so zero it.
        let mut prev = chars.clone().next();
        for (i, c) in chars.clone().enumerate().skip(1) {
            if prev == Some('\u{200B}') && vtty_width::cell_width(c) == Some(0)
            {
                widths[i] = 0;
            }
            prev = Some(c);
        }
        let grids = RunGrid::grids(&line, &widths, cjk_cell_w);
        // The line's common baseline (parley aligns every run on it),
        // snapped once so all runs share one whole-pixel baseline: a
        // per-run fractional baseline wobbles ±1px on resize and splits a
        // line's ASCII vs fallback glyphs onto different rows.
        let line_baseline = glyph_runs(line)
            .map(|gr| gr.baseline())
            .fold(0.0_f32, f32::max)
            .round();
        Self {
            line,
            text,
            cjk_cell_w,
            widths,
            grids,
            line_baseline,
            run_idx: 0,
            last_snapped: 0.0,
        }
    }

    fn into_runs(mut self) -> impl Iterator<Item = Result<GlyphRunInfo>> + 'a {
        let glyph_runs = glyph_runs(self.line);
        glyph_runs.map(move |glyph_run| self.build_run(glyph_run))
    }

    fn build_run(
        &mut self,
        glyph_run: GlyphRun<'_, ColorBrush>,
    ) -> Result<GlyphRunInfo> {
        let run = glyph_run.run();
        let font = run.font();
        // Glyphs render at their natural size (never scaled); only
        // the cell position advances by the grid width.
        let font_size = run.font_size();
        let g = &self.grids[self.run_idx];
        let (is_color, is_bitmap, size_bits) =
            (g.is_color, g.is_bitmap, g.size_bits);
        let coords = run
            .normalized_coords()
            .iter()
            .map(|c| NormalizedCoord::from_bits(c.to_bits()))
            .collect::<Vec<_>>();

        let run_start = if self.cjk_cell_w > 0.0 {
            if run.is_rtl() {
                (glyph_run.offset() / self.cjk_cell_w).round()
                    * self.cjk_cell_w
            } else {
                self.grids[self.run_idx].start_x
            }
        } else {
            glyph_run.offset()
        };
        self.run_idx += 1;

        let glyphs =
            self.position_glyphs(&glyph_run, is_color, is_bitmap, run_start);
        let metrics = FontManager::block_metrics(font.data.data(), font_size)?;
        Ok(GlyphRunInfo::new(
            font,
            font_size,
            size_bits,
            is_color,
            is_bitmap,
            coords,
            glyph_run.style().brush.packed(),
            self.line_baseline,
            glyphs,
            metrics.z,
        ))
    }

    fn position_glyphs(
        &mut self,
        glyph_run: &GlyphRun<'_, ColorBrush>,
        is_color: bool,
        is_bitmap: bool,
        run_start: f32,
    ) -> Vec<PositionedGlyph> {
        if self.cjk_cell_w <= 0.0 {
            return glyph_run
                .positioned_glyphs()
                .map(|pg| PositionedGlyph {
                    id: pg.id,
                    pos: Vec2::new(pg.x, pg.y),
                    cells: 0,
                    kind: GlyphKind::Text,
                    block_char: 0,
                })
                .collect();
        }
        let baseline = self.line_baseline;
        // The width model owns the color/bitmap run's per-glyph cell count:
        // each positive-advance glyph takes the model's per-char width in
        // order (never the font advance).
        let start_cell = self.grids[self.run_idx - 1].start_cell;
        let total_cells: usize = self.widths.iter().sum();
        let end_cell =
            self.grids.get(self.run_idx).map_or(total_cells, |g| g.start_cell);
        // Skip leading 0-width chars (ZWSP breaker + a mark) at the cell
        // boundary: they belong to the previous run's base. A 0-cell run
        // (trailing marks) has no positive char: start at the boundary
        // char.
        let start_char = if end_cell > start_cell {
            vtty_width::cell_col_char_from_widths(&self.widths, start_cell)
        } else {
            vtty_width::cell_col_char_ceil_from_widths(
                &self.widths,
                start_cell,
            )
        };
        let end_char =
            vtty_width::cell_col_char_end_from_widths(&self.widths, end_cell);
        // Slice the whole-line widths by the char range, not `cell_widths`
        // over the run's sub-string, or a mark after an internal ZWSP
        // re-widens without its base.
        let positive: Vec<usize> = if is_color || is_bitmap {
            self.widths[start_char..end_char]
                .iter()
                .filter(|&&w| w > 0)
                .copied()
                .collect()
        } else {
            Vec::new()
        };
        // Borrow the mask-run widths to spot a width-0 mark whose font
        // advance is a full cell (Lilex's U+0320).
        let mask_widths: &[usize] = if !is_color && !is_bitmap {
            &self.widths[start_char..end_char]
        } else {
            &[]
        };
        // The run's chars, aligned 1:1 with `gi` (to flag Nerd Font icons).
        let run_chars = self
            .text
            .chars()
            .skip(start_char)
            .take(end_char.saturating_sub(start_char));
        // The run's total glyph count (incl. zero-advance ZWJ
        // continuations); counting only positive-advance glyphs would
        // miscount a no-ligature ZWJ family as 1:1 and over-scale it.
        let total_glyphs = glyph_run.glyphs().count();
        let cursor =
            RunCursor::new(run_start, positive, mask_widths, run_chars);
        PositionedGlyphs {
            glyphs: glyph_run.glyphs(),
            cursor,
            is_color,
            is_bitmap,
            total_glyphs,
            cjk_cell_w: self.cjk_cell_w,
            baseline,
            last_snapped: &mut self.last_snapped,
        }
        .collect()
    }
}
/// Collect glyph-run metadata from the layout.
#[fastrace::trace]
pub fn collect_glyph_runs<'a>(
    layout: &'a Layout<ColorBrush>,
    viewport_top: f32,
    viewport_bottom: f32,
    cjk_cell_w: f32,
    text: &'a str,
) -> impl rayon::iter::ParallelIterator<Item = Result<GlyphRunInfo>> + 'a {
    use rayon::prelude::*;

    // Collect visible lines first (a cheap scan), then build run metadata
    // lazily per line as the caller drains. The per-call line count is
    // bounded by the viewport, not the scrollback.
    let lines: Vec<_> = layout
        .lines()
        .filter(move |line| {
            let m = line.metrics();
            // Hide a line once it is entirely outside the viewport. Use the
            // line box (`block_*_coord`), not the content block: the content
            // block excludes the leading, so a line whose cell row still
            // overlaps would be dropped.
            let above = m.block_max_coord < viewport_top;
            let below = m.block_min_coord > viewport_bottom;
            !above && !below
        })
        .collect();

    lines.into_par_iter().flat_map_iter(move |line| {
        GlyphRunBuilder::new(line, text, cjk_cell_w).into_runs()
    })
}
/// The positioned glyph runs of a line (inline boxes skipped). Mirrors
/// parley's `Line::runs`, but for the positioned `GlyphRun`.
fn glyph_runs<'a>(
    line: Line<'a, ColorBrush>,
) -> impl Iterator<Item = GlyphRun<'a, ColorBrush>> + 'a {
    line.items().filter_map(|item| match item {
        PositionedLayoutItem::GlyphRun(glyph_run) => Some(glyph_run),
        PositionedLayoutItem::InlineBox(_) => None,
    })
}
