// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-line run builder.

use glam::Vec2;
use jetfish_primitive::GlyphKind;
use jetfish_protocol::Result;
use jetfish_text::glyph::{GlyphClass, GlyphFill};
use jetfish_text::{ColorBrush, FontInfo, FontManager, GlyphRunInfo, PositionedGlyph};
use parley::{GlyphRun, Layout, Line, PositionedLayoutItem};
use skrifa::instance::NormalizedCoord;

use super::positioned::{PositionedGlyphs, RunCursor};

/// A run's grid placement, indexed by run position.
struct RunGrid {
    start_x: f32,
    /// The start cell of the run, the pre-pass's grid position in whole cells. A
    /// run's cell range is [start, `next_start`).
    start_cell: usize,
}

impl RunGrid {
    /// The pre-pass over a line's runs: the start x and start cell. A run's
    /// advance comes from the whole-line width model, not the font.
    fn grids(
        line: &Line<'_, ColorBrush>,
        text: &str,
        widths: &[usize],
        cjk_cell_w: f32,
    ) -> Vec<Self> {
        let mut x = 0.0_f32;
        let mut ci = 0_usize; // char index into `widths`
        glyph_runs(*line)
            .map(|gr| {
                let run = gr.run();
                let grid = Self {
                    start_x: x,
                    start_cell: if cjk_cell_w > 0.0 {
                        (x / cjk_cell_w).round() as usize
                    } else {
                        0
                    },
                };
                // Advance by chars, not glyphs: ligatures merge, dropped chars yield none.
                let glyph_count = gr.glyphs().count();
                let remaining = widths.len().saturating_sub(ci);
                // One cluster walk computes both the source char count and the
                // shaping glyph count, instead of two `.map(..).sum()` passes.
                let (cluster_chars, shaping_glyphs) = {
                    let mut chars = 0;
                    let mut glyphs = 0;
                    for c in run.clusters() {
                        chars += text[c.text_range()].chars().count();
                        glyphs += c.glyphs().count();
                    }
                    (chars, glyphs)
                };
                let char_count = if glyph_count == shaping_glyphs && cluster_chars <= remaining {
                    cluster_chars
                } else {
                    // A style-split run consumes one char per positive-advance glyph.
                    let positive = gr.glyphs().filter(|g| g.advance > 0.0).count();
                    let mut n = 0;
                    let mut pos = 0;
                    while ci + n < widths.len() && pos < positive {
                        if widths[ci + n] > 0 {
                            pos += 1;
                        }
                        n += 1;
                    }
                    let zero = glyph_count - positive;
                    let mut z = 0;
                    while ci + n < widths.len() && z < zero && widths[ci + n] == 0 {
                        n += 1;
                        z += 1;
                    }
                    n.min(remaining)
                };
                x += widths[ci..ci + char_count].iter().sum::<usize>() as f32 * cjk_cell_w;
                ci += char_count;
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
    /// Every char is a single cell, no wide/combining/emoji: the fast path
    /// in `position_glyphs` can map glyphs `1:1` to cells.
    simple: bool,
    grids: Vec<RunGrid>,
    line_baseline: f32,
    run_idx: usize,
    last_snapped_x: f32,
    render_pen: f32,
    /// The last run's parsed font, reused when the next run uses the same
    /// font, a line's runs usually share one. The font id is the cache key.
    font_info: Option<(u64, FontInfo<'a>)>,
}

impl<'a> GlyphRunBuilder<'a> {
    fn new(line: Line<'a, ColorBrush>, text: &'a str, cjk_cell_w: f32) -> Self {
        // Pre-pass widths: the whole-line width model owns every run's advance, a
        // fallback `ᄀ` has a ~1-cell font advance but a 2-cell grid width.
        let mut widths = vtty_width::cell_widths(text);
        let chars = text.chars();
        // A ZWSP breaker keeps the mark from precomposing with its base.
        let mut prev = None;
        for (i, c) in chars.enumerate() {
            if prev == Some('\u{200B}') && vtty_width::cell_width(c) == Some(0) {
                widths[i] = 0;
            }
            prev = Some(c);
        }
        // A line of only single-cell *plain text* chars, no wide/combining, no block
        // fill, icon, powerline or box drawing, takes the fast path.
        let simple = widths.iter().all(|&w| w == 1)
            && text.chars().all(|c| {
                !GlyphFill::new(c).is_some()
                    && matches!(GlyphClass::new(1, 0, Some(c)), GlyphClass::Text)
            });
        let grids = RunGrid::grids(&line, text, &widths, cjk_cell_w);
        // The line's common baseline, snapped once, not per-run.
        let line_baseline =
            glyph_runs(line).map(|gr| gr.baseline()).fold(0.0_f32, f32::max).round();
        Self {
            line,
            text,
            cjk_cell_w,
            widths,
            simple,
            grids,
            line_baseline,
            run_idx: 0,
            last_snapped_x: 0.0,
            render_pen: 0.0,
            font_info: None,
        }
    }

    fn into_runs(mut self) -> impl Iterator<Item = Result<GlyphRunInfo>> + 'a {
        let glyph_runs = glyph_runs(self.line);
        glyph_runs.flat_map(move |glyph_run| match self.build_run(glyph_run) {
            Ok(infos) => infos.into_iter().map(Ok).collect::<Vec<_>>(),
            Err(e) => vec![Err(e)],
        })
    }

    fn build_run(&mut self, glyph_run: GlyphRun<'a, ColorBrush>) -> Result<Vec<GlyphRunInfo>> {
        let run = glyph_run.run();
        let font = run.font();
        let font_size = run.font_size();
        // Reuse the cached parsed font across a line's runs.
        let font_id = font.data.id();
        let font_info = match self.font_info.take() {
            Some((id, fi)) if id == font_id => fi,
            _ => FontInfo::new(font, font_size),
        };
        let coords = run
            .normalized_coords()
            .iter()
            .map(|c| NormalizedCoord::from_bits(c.to_bits()))
            .collect::<Vec<_>>();

        let run_start = if self.cjk_cell_w > 0.0 {
            // LTR/RTL runs pin to the cell grid, not the 1e9 shaping line.
            self.grids[self.run_idx].start_x
        } else {
            glyph_run.offset()
        };
        self.run_idx += 1;

        let glyphs = self.position_glyphs(&glyph_run, run_start, &font_info);
        let metrics = FontManager::block_metrics(font.data.data(), font_size)?;
        let brush = glyph_run.style().brush.packed();
        let baseline = self.line_baseline;
        // A run can mix bitmap and outline glyphs; split for a homogeneous kind.
        let mut infos = Vec::new();
        let mut seg: Vec<PositionedGlyph> = Vec::new();
        let mut seg_kind: Option<GlyphKind> = None;
        let mut seg_bits: u32 = 0;
        for g in glyphs {
            let (gk, gb) = font_info.glyph_info(g.id);
            match seg_kind {
                Some(k) if k != gk => {
                    infos.push(GlyphRunInfo::new(
                        font,
                        font_size,
                        seg_bits,
                        k,
                        coords.clone(),
                        brush,
                        baseline,
                        core::mem::take(&mut seg),
                        metrics.z,
                    ));
                }
                _ => {}
            }
            seg_kind = Some(gk);
            seg_bits = gb;
            seg.push(g);
        }
        if let Some(kind) = seg_kind {
            infos.push(GlyphRunInfo::new(
                font, font_size, seg_bits, kind, coords, brush, baseline, seg, metrics.z,
            ));
        }
        self.font_info = Some((font_id, font_info));
        Ok(infos)
    }

    fn position_glyphs(
        &mut self,
        glyph_run: &GlyphRun<'_, ColorBrush>,
        run_start: f32,
        font_info: &FontInfo<'_>,
    ) -> Vec<PositionedGlyph> {
        if self.cjk_cell_w <= 0.0 {
            return glyph_run
                .positioned_glyphs()
                .map(|pg| PositionedGlyph {
                    id: pg.id,
                    pos: Vec2::new(pg.x, pg.y),
                    render_x: pg.x,
                    cell_col: 0,
                    mono: true,
                    proportional: false,
                    packed_end: pg.x + pg.advance,
                    cells: 0,
                    kind: GlyphClass::Text,
                    block_char: 0,
                })
                .collect();
        }
        // Fast path: pure single-cell LTR monospace maps glyphs 1:1.
        if self.simple && !glyph_run.run().is_rtl() {
            let glyphs: Vec<_> = glyph_run.positioned_glyphs().collect();
            let start_cell = self.grids[self.run_idx - 1].start_cell;
            let end_cell = self
                .grids
                .get(self.run_idx)
                .map_or_else(|| self.widths.iter().sum::<usize>(), |g| g.start_cell);
            let char_count = end_cell - start_cell;
            let monospace = glyphs.len() == char_count
                && glyphs.iter().all(|g| (g.advance - self.cjk_cell_w).abs() < 0.5);
            if monospace {
                let mut out = Vec::with_capacity(glyphs.len());
                for (i, pg) in glyphs.iter().enumerate() {
                    let snapped = run_start + i as f32 * self.cjk_cell_w;
                    // The packed x is the cell pen, not the font advance.
                    let render_x = snapped;
                    out.push(PositionedGlyph {
                        id: pg.id,
                        // `pg.y` already includes the run baseline, see `GlyphRun::positioned_glyphs`,
                        // unlike the cluster `g.y` the slow path offsets by the line baseline.
                        pos: Vec2::new(snapped, pg.y),
                        render_x,
                        cell_col: (start_cell + i) as u32,
                        mono: false,
                        proportional: false,
                        packed_end: render_x + self.cjk_cell_w,
                        cells: 1,
                        kind: GlyphClass::Text,
                        block_char: 0,
                    });
                }
                self.render_pen += char_count as f32 * self.cjk_cell_w;
                self.last_snapped_x =
                    run_start + char_count.saturating_sub(1) as f32 * self.cjk_cell_w;
                return out;
            }
        }
        let baseline = self.line_baseline;
        // The width model owns the color/bitmap run's per-glyph cell count.
        let start_cell = self.grids[self.run_idx - 1].start_cell;
        let total_cells = self.widths.iter().sum();
        let end_cell = self.grids.get(self.run_idx).map_or(total_cells, |g| g.start_cell);
        // Skip leading 0-width chars; they belong to the previous base.
        let widths = vtty_width::TextWidths::new(self.text, &self.widths);
        // RTL runs are in visual order; derive the char range from the text.
        // `run_start`, which is the left-to-right display order.
        let run = glyph_run.run();
        let (start_char, end_char) = if run.is_rtl() {
            let br = run.text_range();
            let sc = self.text[..br.start].chars().count();
            let ec = self.text[..br.end].chars().count();
            (sc, ec)
        } else {
            let sc = if end_cell > start_cell {
                widths.char_at(start_cell)
            } else {
                widths.char_ceil(start_cell)
            };
            let ec = widths.char_end(end_cell);
            (sc, ec)
        };
        // Slice the whole-line widths by char range, not the sub-string.
        let positive: Vec<usize> =
            self.widths[start_char..end_char].iter().filter(|&&w| w > 0).copied().collect();
        // Borrow mask-run widths to spot a 0-width mark with a full-cell advance.
        let mask_widths: &[usize] = &self.widths[start_char..end_char];
        // The run's chars, aligned `1:1` with `gi`, to flag Nerd Font icons.
        let run_chars =
            self.text.chars().skip(start_char).take(end_char.saturating_sub(start_char));
        // Count all glyphs, incl. zero-advance ZWJ continuations.
        let total_glyphs = glyph_run.glyphs().count();
        let cursor = RunCursor::new(run_start, positive, mask_widths, run_chars);
        // Narrow clusters to this run's char range; cell positions own the map.
        let start_byte =
            self.text.char_indices().nth(start_char).map_or(self.text.len(), |(b, _)| b);
        let end_byte = self.text.char_indices().nth(end_char).map_or(self.text.len(), |(b, _)| b);
        let clusters = if run.is_rtl() {
            run.visual_clusters()
                .filter(move |c| c.text_range().start < end_byte && c.text_range().end > start_byte)
                .collect::<Vec<_>>()
        } else {
            run.clusters()
                .filter(move |c| c.text_range().start < end_byte && c.text_range().end > start_byte)
                .collect::<Vec<_>>()
        };
        PositionedGlyphs {
            clusters: clusters.into_iter(),
            pending: Vec::new(),
            pending_idx: 0,
            scratch_glyphs: Vec::new(),
            scratch_masks: Vec::new(),
            cursor,
            text: self.text,
            font_info,
            total_glyphs,
            cjk_cell_w: self.cjk_cell_w,
            baseline,
            last_snapped_x: &mut self.last_snapped_x,
            render_pen: &mut self.render_pen,
            cluster_ligated: false,
            cluster_non_ascii: false,
        }
        .collect()
    }
}

/// Collects glyph-run metadata from the layout.
#[fastrace::trace]
pub fn collect_glyph_runs<'a>(
    layout: &'a Layout<ColorBrush>,
    viewport_top: f32,
    viewport_bottom: f32,
    cjk_cell_w: f32,
    text: &'a str,
) -> impl Iterator<Item = Result<GlyphRunInfo>> + 'a {
    // Collect visible lines first, then build run metadata lazily.
    //
    // Sequential: one line at a time, cheaper than a rayon spawn.
    let lines: Vec<_> = layout
        .lines()
        .filter(move |line| {
            let m = line.metrics();
            // Hide a line once it's entirely outside the viewport.
            let above = m.block_max_coord < viewport_top;
            let below = m.block_min_coord > viewport_bottom;
            !above && !below
        })
        .collect();

    lines.into_iter().flat_map(move |line| GlyphRunBuilder::new(line, text, cjk_cell_w).into_runs())
}

/// Returns the positioned glyph runs of a line, inline boxes skipped.
fn glyph_runs<'a>(
    line: Line<'a, ColorBrush>,
) -> impl Iterator<Item = GlyphRun<'a, ColorBrush>> + 'a {
    line.items().filter_map(|item| match item {
        PositionedLayoutItem::GlyphRun(glyph_run) => Some(glyph_run),
        PositionedLayoutItem::InlineBox(_) => None,
    })
}
