// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-grid rendering.
//!
//! Turn one line's cells into a styled `(text, spans)`.
//! pair, shape it, rasterize, and assemble glyph quads.

use core::hash::{Hash, Hasher};
use std::sync::Arc;

use glam::Vec2;
use rayon::prelude::*;
use vello_cpu::Pixmap;

use jetfish_engine::tuning::{CURSOR_BAR_WIDTH, CURSOR_UNDERLINE_HEIGHT};
use jetfish_engine::{CellPoint, Rendering};
use jetfish_geometry::ScrollAnchor;
use jetfish_globals::Phase;
use jetfish_layout::collect_glyph_runs;
use jetfish_layout::{build_line_layout, visible_range_for};
use jetfish_line::{Cell, Line};
use jetfish_line::{Materialized, is_wide_lead};
use jetfish_primitive::Primitive;
use jetfish_protocol::Result;
use jetfish_protocol::new_hasher;
use jetfish_text::Raster;
use jetfish_text::build_runs_into;
use log::info;
use vtty::{CursorStyle, SgrFlags, UnderlineStyle};

use super::{CellTerm, LayoutKey, LineGlyphs, LineShape, SelectionState};

pub(crate) mod helpers;
use helpers::*;

thread_local! {
    static SHAPE_MISSES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Take and reset the shape-miss counter (test instrumentation).
#[must_use]
pub fn take_shape_misses() -> u64 {
    SHAPE_MISSES.with(|c| c.replace(0))
}

/// One layout pass's viewport geometry.
///
/// The visible line range, the sub-cell scroll fractions, and the resolved
/// default colors.
#[derive(Clone, Copy)]
struct ViewGeom {
    cell_w: f32,
    cell_h: f32,
    rows: usize,
    atlas_gen: u64,
    scroll_lines: i64,
    first_abs: usize,
    last_abs: usize,
    view_start: usize,
    default_fg: u32,
    default_bg: u32,
    cursor_col: usize,
    cursor_abs: usize,
}

/// The per-frame render accumulation.
///
/// The glyph, background, and decoration quads plus the reusable per-cell
/// color tables.
struct RenderState<'a> {
    glyphs: &'a mut Vec<Primitive>,
    bgs: &'a mut Vec<Primitive>,
    decorations: &'a mut Vec<Primitive>,
    fg_map: ColorMap,
    bg_map: ColorMap,
    resolved: Vec<(u32, u32)>,
    /// Scratch cell buffer reused across `emit_line` calls so a full-frame
    /// layout does not allocate one `Materialized` per visible line.
    cells: Materialized,
    /// Scratch span builder reused across `emit_line` calls (begin/finish).
    spans_builder: CellSpansBuilder,
    had_missing: bool,
}

impl CellTerm {
    /// The selected columns on `abs`, as an inclusive `(start_col, end_col)`
    /// range: `None` when the line is not part of the active selection.
    fn selected_cols(&self, abs: usize) -> Option<(usize, usize)> {
        let grid = self.0.grid();
        let (anchor, active, rectangle) = match self.0.extend.selection {
            SelectionState::None => return None,
            SelectionState::Linear { anchor, active } => (anchor, active, false),
            SelectionState::Rect { anchor, active } => (anchor, active, true),
        };
        let (a, b) = if anchor.line < active.line
            || (anchor.line == active.line && anchor.col <= active.col)
        {
            (anchor, active)
        } else {
            (active, anchor)
        };
        if abs < a.line || abs > b.line {
            return None;
        }
        if rectangle {
            return Some((a.col.min(b.col) as usize, a.col.max(b.col) as usize));
        }
        if a.line == b.line {
            return Some((a.col as usize, b.col as usize));
        }
        if abs == a.line {
            return Some((a.col as usize, grid.x as usize - 1));
        }
        if abs == b.line {
            return Some((0, b.col as usize));
        }
        Some((0, grid.x as usize - 1))
    }

    /// Computes one layout pass's viewport geometry, clearing the line-layout
    /// cache when the atlas generation changed since the last pass.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn view_geom(&mut self, viewport_top: f32, _viewport_h: f32) -> ViewGeom {
        let cell_size = self.0.cell_size();
        let grid = self.0.grid();
        let [cell_w, cell_h] = cell_size.max(Vec2::ONE).to_array();
        let rows = grid.y.max(1) as usize;

        // The atlas may have drained since the last layout (the first layout
        // on an empty atlas misses every glyph and enqueues them). Re-probe
        // instead of serving the stale empty-glyph cache.
        let atlas_gen = Raster::shared().generation();
        if self.0.extend.last_atlas_gen != atlas_gen {
            self.0.extend.last_atlas_gen = atlas_gen;
            self.0.extend.clear_layout_cache();
            self.0.extend.clear_line_glyphs();
        }

        // Scroll position in whole lines (the surface passes the sub-cell
        // remainder separately). Scrolling must change the visible line range,
        // so it participates in the cache key.
        let scroll_lines = (viewport_top / cell_h).floor().max(0.0) as i64;

        let default_fg = self.0.state.shared.theme.defaults.fg;
        let default_bg = self.0.state.shared.theme.defaults.bg;
        // Scrollable content excludes the trailing prefilled blank padding:
        // counting it made `total_lines` grow per row, shifting a bottom-
        // anchored view by a whole line (the 2→3-line jump). The ALT screen's
        // blank rows are grid rows, not padding, so it counts the full count.
        let total_lines = self.db_count() + self.scroll_line_count();
        // Alt screen (nvim/herdr): a fixed top-anchored `rows`-line grid. Main
        // screen: bottom-anchored, scroll up into the unbounded scrollback.
        let anchor = if self.0.state.is_alt() {
            ScrollAnchor::Top
        } else {
            ScrollAnchor::Bottom
        };
        let visible = visible_range_for(anchor, total_lines, rows, scroll_lines);
        let view_start = visible.start;
        // No partial lines: render only whole lines. A line whose top crosses
        // the viewport top, or whose bottom crosses the viewport bottom, is
        // not displayed (no half-visible slivers).
        let first_abs = view_start;
        let last_abs = visible.end;

        // Cursor position for the run break: the cursor cell is isolated in
        // `cell_spans` so ligatures cannot form across it.
        let cursor_col = self.0.state.cursor_col();
        let cursor_abs = self.db_count().saturating_add(
            self.0
                .state
                .cursor_row()
                .min(self.0.state.lines.len().saturating_sub(1)),
        );

        ViewGeom {
            cell_w,
            cell_h,
            rows,
            atlas_gen,
            scroll_lines,
            first_abs,
            last_abs,
            view_start,
            default_fg,
            default_bg,
            cursor_col,
            cursor_abs,
        }
    }

    /// The viewport layout cache key.
    ///
    /// Width, scroll, the visible rows' content hashes, and the cursor state.
    /// Hashing only the visible rows keeps an off-viewport change from
    /// invalidating the layout, and the cursor is included so a cursor-only
    /// change re-renders.
    fn layout_key(
        &self,
        width: f32,
        scroll_lines: i64,
        first_abs: usize,
        last_abs: usize,
    ) -> LayoutKey {
        let mut hasher = new_hasher();
        for abs in first_abs..last_abs {
            self.line_content_hash(abs).hash(&mut hasher);
        }
        self.0.state.cursor_col().hash(&mut hasher);
        self.0.state.cursor_row().hash(&mut hasher);
        (self.0.state.cursor_visible() as u8).hash(&mut hasher);
        (self.0.state.cursor_shape() as u8).hash(&mut hasher);
        self.0.extend.selection.hash(&mut hasher);
        // Hover underline folds into the whole-window key (it changes the
        // decoration pass, not the per-line shape). The line/col join the key:
        // hashing only the URI served a stale underline when the cursor moved
        // to the same URL on another row (Atuin history).
        self.0.extend.hover_hyperlink.hash(&mut hasher);
        self.0.extend.hover_abs_line.hash(&mut hasher);
        self.0.extend.hover_col.hash(&mut hasher);
        LayoutKey {
            width_bits: width.to_bits(),
            scroll_lines,
            content_hash: hasher.finish(),
        }
    }

    /// Draw the cursor quad(s) for one layout pass.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn draw_cursor(
        &mut self,
        geom: &ViewGeom,
        glyphs: &mut Vec<Primitive>,
        bgs: &mut Vec<Primitive>,
    ) {
        let col = self.0.state.cursor_col();
        let abs_cursor = geom.cursor_abs;
        let row = abs_cursor.saturating_sub(geom.view_start);
        let grid_x = self.0.grid().x as usize;
        // Only draw the cursor when it is inside the normal visible range
        // (the extra top line, `view_start - 1`, carries no cursor).
        if abs_cursor < geom.view_start || row >= geom.rows || col >= grid_x {
            return;
        }

        // The block/underline span the full glyph from its leading
        // cell: a cursor on a 2-cell CJK/emoji's second cell snaps
        // back to the leading cell (never offset one cell right).
        let (snapped_col, cursor_cells) = cell_at_col(&self.line_cells_at(abs_cursor), col);
        // A wide glyph whose lead sits at the last column (its
        // trailer clipped by an alt-screen shrink) must not draw the
        // cursor block past the grid.
        let cursor_cells = cursor_cells.min(grid_x - snapped_col);
        let cx = (snapped_col as f32 * geom.cell_w).round();
        let cw = (cursor_cells as f32 * geom.cell_w).round();
        let cy = row as f32 * geom.cell_h;
        let ch = geom.cell_h.ceil();
        let fg = vtty::u32_to_rgba(self.0.state.shared.theme.defaults.cursor);

        // A blinking cursor is hidden during the blink-off phase; a steady
        // (or blurred) cursor is always shown when visible.
        let blink_hidden = self.cursor_blink() && !Phase::cursor_blink_on();
        if blink_hidden || !self.0.state.cursor_visible() {
            // Still materialize the cursor's cell (invisible default-bg) so
            // the bottom-anchor glue keeps counting a blank appended row
            // while the cursor is hidden. Only a blank cell: a non-default-bg
            // cell (a TUI's reverse-video cursor) already has its own bg
            // rect, and this placeholder would cover it.
            let cells = self.line_cells_at(abs_cursor);
            let mut blank = true;
            let mut start = 0;
            for cell in &cells.cells {
                let end = start + cell.width() as usize;
                if col >= start && col < end {
                    let attrs = cell.attrs(&self.0.state.styles);
                    let (_, bg) =
                        self.0
                            .state
                            .resolve_pair(&attrs, geom.default_fg, geom.default_bg);
                    blank = cell.ch() == ' ' && bg == geom.default_bg;
                    break;
                }
                start = end;
            }
            if blank {
                bgs.push(Primitive::solid(cx, cy, cw, ch, geom.default_bg));
            }
            return;
        }

        match (self.0.state.cursor_shape(), self.0.extend.activated) {
            (CursorStyle::None, _) => {}
            // Blurred (inactive) pane: a full-cell hollow outline
            // for every shape, and the text is not inverted (it
            // shows through the outline).
            (_, false) => {
                bgs.extend(block_cursor_outline(cx, cy, cw, ch, fg));
            }
            (CursorStyle::Block, true) => {
                bgs.push(Primitive::solid(cx, cy, cw, ch, vtty::rgba_to_u32(fg)));
                jetfish_engine::invert_cursor_cell(
                    glyphs,
                    row,
                    snapped_col,
                    geom.cell_w,
                    geom.cell_h,
                    cw,
                    vtty::u32_to_rgba(geom.default_bg),
                    fg,
                );
            }
            (CursorStyle::Bar, true) => {
                glyphs.push(Primitive::solid(
                    cx,
                    cy,
                    CURSOR_BAR_WIDTH as f32,
                    ch,
                    vtty::rgba_to_u32(fg),
                ));
            }
            (CursorStyle::Underline, true) => {
                let uy = (cy + geom.cell_h - CURSOR_UNDERLINE_HEIGHT as f32).max(0.0);
                glyphs.push(Primitive::solid(
                    cx,
                    uy,
                    cw,
                    CURSOR_UNDERLINE_HEIGHT as f32,
                    vtty::rgba_to_u32(fg),
                ));
            }
            // `CursorStyle` is `#[non_exhaustive]`: future variants.
            _ => {}
        }
    }

    /// The hovered link's underline range in the joined logical-line text,
    /// or `None` when the hovered cell is not in `line_offsets`. Positional:
    /// only the URL under the cursor underlines, but a wrapped URL spans all
    /// of its physical pieces.
    /// The cell offset of physical line `abs` within its joined logical
    /// line: `emit_line` counts cells, so a char offset would drift by one per
    /// wide glyph or mark before it.
    fn line_cell_offset(&self, line_offsets: &[(usize, usize, usize)], abs: usize) -> usize {
        let mut offset = 0;
        for (line, _, _) in line_offsets {
            if *line == abs {
                return offset;
            }
            offset += self.line_cells_at(*line).cells.len();
        }
        offset
    }

    fn hover_link_range(
        &self,
        line_offsets: &[(usize, usize, usize)],
        line_text: &str,
    ) -> Option<(usize, usize)> {
        let hover = self.0.extend.hover_hyperlink.as_deref()?;
        let (hover_line, hover_line_start, _) = line_offsets
            .iter()
            .copied()
            .find(|(a, _, _)| *a == self.0.extend.hover_abs_line)?;
        let hover_cells = self.line_cells_at(hover_line);
        // `hover_col` is the cell column the pointer hit, so it is the index.
        let hover_cell_idx = self.0.extend.hover_col;
        // Two offsets, one per branch: the cell loop counts cells, and
        // `url_at` counts chars of the joined text.
        let hover_cell = self.line_cell_offset(line_offsets, hover_line) + hover_cell_idx;
        let hover_char = hover_line_start + hover_cell_idx;
        if hover_cells.hyperlink(hover_cell_idx) == Some(hover) {
            // OSC 8: underline the run the pointer is in. A wrapped URL is
            // contiguous across the physical lines, but two occurrences of the
            // same URI on one logical line are not: joining them would
            // underline the text between.
            let mut linked: Vec<usize> = Vec::new();
            for (line, _, _) in line_offsets {
                let cells = self.line_cells_at(*line);
                let base = self.line_cell_offset(line_offsets, *line);
                for ci in 0..cells.cells.len() {
                    if cells.hyperlink(ci) == Some(hover) {
                        linked.push(base + ci);
                    }
                }
            }
            let hit = linked.iter().position(|&a| a == hover_cell)?;
            let mut start = hit;
            while start > 0 && linked[start - 1] + 1 == linked[start] {
                start -= 1;
            }
            let mut end = hit;
            while end + 1 < linked.len() && linked[end + 1] == linked[end] + 1 {
                end += 1;
            }
            Some((linked[start], linked[end] + 1))
        } else {
            crate::url_at(line_text, hover_char).map(|(s, e, _)| (s, e))
        }
    }

    /// The last visible row is a kept trailing blank (Ctrl+U's cleared
    /// wrapped line): materialize its background so the bottom glue stays on
    /// the grid instead of re-anchoring the view down a row.
    fn materialize_last_blank_row(&self, state: &mut RenderState<'_>, geom: &ViewGeom, abs: usize) {
        // Only the bottom-anchored main screen (scrollback above) needs it:
        // a top-anchored short buffer's glue is already 0.
        if geom.first_abs == 0 || abs + 1 != geom.last_abs {
            return;
        }
        let y = ((abs as isize - geom.view_start as isize) as f32 * geom.cell_h).round();
        let w = self.0.grid().x as f32 * geom.cell_w;
        state
            .bgs
            .push(Primitive::solid(0.0, y, w, geom.cell_h, geom.default_bg));
    }

    /// Emits one visible line's glyph, background, and decoration quads.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn emit_line(
        &mut self,
        state: &mut RenderState<'_>,
        geom: &ViewGeom,
        abs: usize,
        decor_t: f32,
        wrap_width: f32,
    ) -> Result<()> {
        let grid = self.0.grid();
        let cell_size = self.0.cell_size();
        // Skip blank padding rows without materializing them: the erase-below
        // fills the viewport with these, and reconstructing each gap into
        // `cols` cells is wasted work.
        if self.line_is_blank(abs, geom.default_fg, geom.default_bg) {
            self.materialize_last_blank_row(state, geom, abs);
            return Ok(());
        }
        // Snap the row top to a whole pixel so adjacent background rects share
        // exact boundaries (ceil'd cell height vs fractional `i * cell_h`
        // leaves a hairline overlap/gap).
        let y = ((abs as isize - geom.view_start as isize) as f32 * geom.cell_h).round();
        // Key the per-line glyph cache by the cheap content hash: an unchanged
        // row reuses its quads and only re-applies the y offset.
        let mut key_hasher = new_hasher();
        self.line_content_hash(abs).hash(&mut key_hasher);
        // The shaping-relevant cursor/selection state, computed once here so
        // the per-line glyph cache key is cheap (no materialization).
        (abs == geom.cursor_abs)
            .then_some(geom.cursor_col)
            .hash(&mut key_hasher);
        self.selected_cols(abs).hash(&mut key_hasher);
        // The hover underline decorates one line, so only *that* line keys
        // differently. Hashing the URI or the hovered line for every row made
        // identical rows (the same link printed twice) share a key, and the
        // first row's underlined quads were reused for the rest.
        let hovered_here =
            self.0.extend.hover_hyperlink.is_some() && abs == self.0.extend.hover_abs_line;
        hovered_here.hash(&mut key_hasher);
        if hovered_here {
            self.0.extend.hover_col.hash(&mut key_hasher);
        }
        let glyph_key = key_hasher.finish();
        if let Some(cached) = self.0.extend.line_glyphs.get(&glyph_key) {
            state
                .glyphs
                .extend(cached.glyphs.iter().map(|g| shift_y(*g, y)));
            state.bgs.extend(cached.bgs.iter().map(|g| shift_y(*g, y)));
            state
                .decorations
                .extend(cached.decorations.iter().map(|g| shift_y(*g, y)));
            return Ok(());
        }
        let mut cells = core::mem::take(&mut state.cells);
        self.line_cells_into(abs, &mut cells);
        // The ALT screen isn't reflowed on resize, so clip stale cells past
        // the grid width, otherwise they render into the neighbour pane.
        cells.cells.truncate(grid.x as usize);
        // A wide glyph straddling the new margin loses its trailer to the
        // truncate, leaving a 2-cell lead overhanging the neighbour pane:
        // blank it; the TUI redraws after SIGWINCH.
        if is_wide_lead(&cells.cells, grid.x as usize - 1) {
            cells.cells[grid.x as usize - 1] = Cell::null();
        }
        let styles = &self.0.state.styles;
        // Skip entirely-blank padding rows (default-bg spaces, no DECORATIONS):
        // the erase-below fills the viewport with these, and each space's empty
        // glyph quad inflated `text_bottom` to the grid bottom (the resize
        // jitter). Dropping their glyphs is invisible.
        state.resolved.clear();
        let mut blank = true;
        for cell in &cells {
            let attrs = cell.attrs(styles);
            let (fg, bg) = self
                .0
                .state
                .resolve_pair(&attrs, geom.default_fg, geom.default_bg);
            if cell.ch() != ' ' || !attrs.span_flags().is_empty() || bg != geom.default_bg {
                blank = false;
            }
            state.resolved.push((fg, bg));
        }
        if blank {
            state.cells = cells;
            self.materialize_last_blank_row(state, geom, abs);
            return Ok(());
        }
        let cursor_col_for_line = (abs == geom.cursor_abs).then_some(geom.cursor_col);
        let selected_cols = self.selected_cols(abs);
        let hash = shape_hash(
            &cells,
            &self.0.state.styles,
            cursor_col_for_line,
            selected_cols,
        );
        // Re-shape only when the row's content/cursor/selection changed: the
        // cached parley layout is rebuilt in place via `build_into` (reusing
        // its buffers), and a width-only change just re-breaks below.
        let needs_reshape = self
            .0
            .extend
            .line_layouts
            .get(&abs)
            .is_none_or(|s| s.hash != hash);
        if needs_reshape {
            SHAPE_MISSES.with(|c| c.set(c.get() + 1));
            state
                .spans_builder
                .begin(cursor_col_for_line, selected_cols);
            for (i, cell) in cells.cells.iter().enumerate() {
                state
                    .spans_builder
                    .push_cell(cell, &self.0.state.styles, cells.combining(i));
            }
            let selection_splits = state.spans_builder.shaping_splits().to_vec();
            let (text, spans, cursor_range) = state.spans_builder.finish();
            let shape = self
                .0
                .extend
                .line_layouts
                .entry(abs)
                .or_insert_with(|| LineShape {
                    layout: parley::Layout::default(),
                    hash,
                    runs: Vec::new(),
                    probe: Vec::new(),
                    atlas_gen: u64::MAX,
                });
            let mut layout_cx = self
                .0
                .extend
                .layout_cx
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let _shape_span =
                fastrace::local::LocalSpan::enter_with_local_parent("build_into_shape");
            build_line_layout(
                &mut shape.layout,
                &mut self.0.extend.font_context,
                &mut layout_cx,
                text,
                (0, text.len()),
                spans,
                self.0.extend.font.clone(),
                cell_size.y,
                vtty::u32_to_rgba(geom.default_fg),
                vtty::u32_to_rgba(geom.default_bg),
                self.0.state.palette_colors(),
                cursor_range,
                &selection_splits,
                self.0.extend.font.ligatures,
            );
            drop(_shape_span);
            shape.layout.break_all_lines(Some(wrap_width.max(200.0)));
            shape.layout.set_alignment(
                parley::Alignment::Start,
                parley::AlignmentOptions::default(),
            );
            shape.runs = collect_glyph_runs(&shape.layout, f32::MIN, f32::MAX, geom.cell_w, text)
                .collect::<Vec<_>>()
                .into_iter()
                .filter_map(Result::ok)
                .collect();
            shape.hash = hash;
            shape.probe.clear();
            shape.atlas_gen = u64::MAX;
        }
        let shape = self
            .0
            .extend
            .line_layouts
            .get_mut(&abs)
            .expect("line shape just inserted");
        // Re-probe only when the atlas generation changed. The probe output (atlas
        // slots and positions) is cached in `LineShape`, so a whole-line scroll
        // re-probes just the entering line; colors and y offset re-apply below.
        let mut line_missing = false;
        if shape.atlas_gen != geom.atlas_gen {
            shape.probe.clear();
            let missing = build_runs_into(
                &mut shape.probe,
                &self.0.extend.resources,
                &shape.runs,
                self.0.extend.first_call,
                Vec2::new(geom.cell_w, geom.cell_h),
            )?;
            line_missing = missing;
            state.had_missing |= missing;
            shape.atlas_gen = geom.atlas_gen;
        }
        let start = state.glyphs.len();
        let b0 = state.bgs.len();
        let d0 = state.decorations.len();
        let _assembly_span = fastrace::local::LocalSpan::enter_with_local_parent("emit_assembly");
        state.glyphs.extend_from_slice(&shape.probe);

        // Map glyphs to cells and set per-glyph fg/bg. The cached layout may
        // carry stale colors (the key excludes them), so fg is always re-applied;
        // `bg_color` is set only for non-default backgrounds, so the shader falls
        // back to the global bg when `bg_color.a == 0`.
        {
            let mut cell_col = 0_usize;
            state.fg_map.clear();
            state.bg_map.clear();
            for (cell, &(fg, bg)) in cells.iter().zip(state.resolved.iter()) {
                let end = cell_col + cell.width() as usize;
                state.fg_map.push((cell_col, end, fg));
                if bg != geom.default_bg {
                    state.bg_map.push((cell_col, end, bg));
                }
                cell_col = end;
            }
            for prim in &mut state.glyphs[start..] {
                // A shape's origin is its cell's left edge (`floor`); a glyph's
                // is its ink, so recover the pen at `pos.x - bearing_x` and
                // round it (a braille `⠸` has a ~9px bearing).
                let col = match prim.glyph() {
                    Some(g) => ((g.pos.x - g.bearing_x) / geom.cell_w).round().max(0.0) as usize,
                    None => (prim.pos().x / geom.cell_w).floor() as usize,
                };
                if let Some(fg) = color_at(&state.fg_map, col) {
                    match prim {
                        Primitive::Path(p) => p.color = fg,
                        _ => {
                            if let Some(g) = prim.glyph_mut() {
                                g.color = fg;
                            }
                        }
                    }
                }
                if let (Some(g), Some(bg)) = (prim.glyph_mut(), color_at(&state.bg_map, col)) {
                    g.bg_color = bg;
                }
                // `i` is the visual row (0 = top of the viewport), so the
                // first visible line lands at y=0 regardless of the absolute
                // scrollback line it came from. Fold the y shift into the
                // color pass: one pass over the just-emitted glyphs.
                *prim = shift_y(*prim, y);
            }
        }

        // Full-cell background rects for non-default backgrounds, merging
        // horizontally adjacent cells of the same resolved bg into one rect (a
        // full-width line is one quad). x/width round to whole pixels to match
        // `collect_glyph_runs`.
        let mut col = 0;
        let mut run: Option<BgRun> = None;
        // Join the logical line across hard-wrapped physical lines so a URL
        // split by the right margin stays one token. The cell loop below
        // counts cells, so the joined offsets are counted in cells too: a
        // wide glyph or a mark makes a char offset disagree with a cell one.
        let (_, line_text, line_offsets) = self.logical_cells_text(abs);
        let line_start = self.line_cell_offset(&line_offsets, abs);
        // The hovered link is positional: only the URL under the cursor is
        // underlined, not every occurrence of the same URI on screen. The
        // range is computed in the joined logical-line text so a URL that
        // wraps across physical lines underlines every piece.
        let hover_range_joined = self.hover_link_range(&line_offsets, &line_text);
        for (i, (cell, &(fg, bg))) in cells.cells.iter().zip(state.resolved.iter()).enumerate() {
            let attrs = cell.attrs(styles);
            let bg = (bg != geom.default_bg).then_some(bg);
            match (run.as_mut(), bg) {
                (Some(r), Some(bg)) if r.color == bg => {
                    // extend the run (the width is re-derived at flush)
                }
                _ => {
                    flush_bg_run(&mut run, col, y, geom.cell_w, geom.cell_h, state.bgs);
                    run = bg.map(|bg| BgRun {
                        start: col,
                        color: bg,
                    });
                }
            }
            // SGR DECORATIONS (underline / strikethrough / overline), plus
            // the Option+hover hyperlink underline.
            let mut flags = attrs.span_flags();
            let mut ul_style = attrs.underline_style();
            if let Some((hs, he)) = hover_range_joined
                && line_start + i >= hs
                && line_start + i < he
            {
                flags.insert(SgrFlags::UNDERLINE);
                if ul_style == UnderlineStyle::None {
                    ul_style = UnderlineStyle::Single;
                }
            }
            if !flags.is_empty() {
                let fg = vtty::u32_to_rgba(fg);
                let w = cell.width() as f32 * geom.cell_w;
                let x = (col as f32 * geom.cell_w).round();
                let ul_color = attrs.underline_color().map(|id| {
                    vtty::u32_to_rgba(self.0.state.active_palette().resolve(
                        id,
                        geom.default_fg,
                        geom.default_bg,
                    ))
                });
                state.decorations.extend(cell_decoration_quads(
                    x,
                    y,
                    w,
                    geom.cell_h,
                    decor_t,
                    fg,
                    flags,
                    ul_style,
                    ul_color,
                ));
            }
            col += cell.width() as usize;
        }
        flush_bg_run(&mut run, col, y, geom.cell_w, geom.cell_h, state.bgs);
        // Cache the assembled line (y-relative) for the next layout's
        // unchanged-row reuse. Skip when this line enqueued missing glyphs
        // (its probe is incomplete until the next raster drain).
        if !line_missing {
            let glyphs = state.glyphs[start..]
                .iter()
                .map(|g| shift_y(*g, -y))
                .collect();
            let bgs = state.bgs[b0..].iter().map(|g| shift_y(*g, -y)).collect();
            let decorations = state.decorations[d0..]
                .iter()
                .map(|g| shift_y(*g, -y))
                .collect();
            self.0.extend.line_glyphs.insert(
                glyph_key,
                LineGlyphs {
                    glyphs,
                    bgs,
                    decorations,
                },
            );
        }
        state.cells = cells;
        Ok(())
    }

    /// Whether `abs` is a clustered line whose cells are all blank spaces
    /// with no DECORATIONS and the default background, so the render path can
    /// skip materializing it.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn line_is_blank(&self, abs: usize, default_fg: u32, default_bg: u32) -> bool {
        let db = self.db_count();
        if abs < db {
            return false;
        }
        let Some(line) = self.0.state.lines.get(abs - db) else {
            return false;
        };
        let Line::Clustered(cl) = line else {
            return false;
        };
        let styles = &self.0.state.styles;
        // The leading gap (`start_col`) uses the blank style (id 0); under
        // DECSCNM reverse even a blank cell resolves to a non-default
        // background, so the line must be drawn.
        if cl.start_col > 0 {
            let (_, bg) = self
                .0
                .state
                .resolve_pair(&styles.attrs(0), default_fg, default_bg);
            if bg != default_bg {
                return false;
            }
        }
        let text = cl.as_str(&self.0.state.text, self.0.state.offset);
        let mut byte = 0;
        for cluster in &cl.clusters {
            let attrs = styles.attrs(cluster.style);
            if !attrs.span_flags().is_empty() {
                return false;
            }
            let (_, bg) = self.0.state.resolve_pair(&attrs, default_fg, default_bg);
            if bg != default_bg {
                return false;
            }
            if !cluster.blank {
                let slice = &text[byte..byte + cluster.text_len as usize];
                if slice.bytes().any(|b| b != b' ') {
                    return false;
                }
            }
            byte += cluster.text_len as usize;
        }
        true
    }
}

impl Rendering for CellTerm {
    fn set_selection(
        &mut self,
        anchor: Option<CellPoint>,
        active: Option<CellPoint>,
        rectangle: bool,
    ) {
        let selection = match (anchor, active) {
            (Some(anchor), Some(active)) if rectangle => SelectionState::Rect { anchor, active },
            (Some(anchor), Some(active)) => SelectionState::Linear { anchor, active },
            _ => SelectionState::None,
        };
        if self.0.extend.selection != selection {
            self.0.extend.selection = selection;
            self.0.extend.layout_gen = self.0.extend.layout_gen.wrapping_add(1);
        }
    }

    /// Records the hovered hyperlink (OSC 8) for the underline decoration;
    /// returns `true` when the link changed, so the caller re-layouts only
    /// then.
    fn set_hover_link(&mut self, uri: Option<&str>, abs_line: usize, col: usize) -> bool {
        // The underline is a decoration, not shaping: only a layout-generation
        // bump forces a whole-window layout (the per-line shape cache excludes
        // decorations). A per-move column bump made it jitter, so the change test
        // compares the link, not the cell.
        let changed = if let Some(uri) = uri {
            self.0.extend.hover_hyperlink.as_deref() != Some(uri)
                || self.0.extend.hover_abs_line != abs_line
        } else {
            self.0.extend.hover_hyperlink.is_some()
        };
        // The column is the hit position, so it is always current: two
        // occurrences of one URI on a line share the link and the line, and a
        // stale column would underline the previous one. Only a link or line
        // change re-lays out.
        self.0.extend.hover_col = col;
        if changed {
            self.0.extend.hover_hyperlink = uri.map(str::to_string);
            self.0.extend.hover_abs_line = abs_line;
            self.0.extend.layout_gen = self.0.extend.layout_gen.wrapping_add(1);
        }
        changed
    }

    /// Render the cell grid into glyph quads + atlas pixmaps. Lives with the
    /// cell→span conversion it drives.
    #[fastrace::trace]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn layout(
        &mut self,
        width: f32,
        viewport_top: f32,
        viewport_bottom: f32,
    ) -> Result<(Arc<Vec<Primitive>>, Vec<Arc<Pixmap>>)> {
        let geom = self.view_geom(viewport_top, viewport_bottom - viewport_top);
        self.0.extend.view_start = geom.view_start;
        let ViewGeom {
            cell_h,
            rows,
            scroll_lines,
            first_abs,
            last_abs,
            ..
        } = geom;

        let key = self.layout_key(width, scroll_lines, first_abs, last_abs);
        // The cursor/blink state is the cache slot, not the key.
        let state_idx = self.0.extend.activated as usize
            | (Phase::blink_on() as usize) << 1
            | (Phase::cursor_blink_on() as usize) << 2;
        if let Some((cached, glyphs)) = &self.0.extend.layout_cache[state_idx]
            && *cached == key
        {
            let pm = self.atlas_pixmaps()?;
            return Ok((Arc::clone(glyphs), pm));
        }

        let mut glyphs = Vec::new();
        let mut bgs = Vec::new();
        let mut decorations = Vec::new();
        // Pre-reserve the per-frame output Vecs to the previous frame's glyph
        // count so a full-viewport relayout doesn't grow them from zero every
        // frame (the grep-pane allocation churn).
        let prev = self.0.extend.prev_glyph_count;
        glyphs.reserve(prev);
        bgs.reserve(prev / 4);
        decorations.reserve(prev / 8);
        let decor_t = (cell_h * 0.08).clamp(1.0, 2.0);
        let mut had_missing = false;

        // The cell grid already wraps at `cols` (the `CellScreen` autowraps
        // every line), so never soft-wrap here: the alt screen clips and the
        // main screen's lines are already ≤ cols cells. Matches the line
        // engine's alt-screen wrap width.
        let wrap_width: f32 = 1e9;

        {
            let mut state = RenderState {
                glyphs: &mut glyphs,
                bgs: &mut bgs,
                decorations: &mut decorations,
                fg_map: ColorMap::new(),
                bg_map: ColorMap::new(),
                resolved: Vec::new(),
                cells: Materialized::default(),
                spans_builder: CellSpansBuilder::default(),
                had_missing,
            };
            for abs in first_abs..last_abs {
                self.emit_line(&mut state, &geom, abs, decor_t, wrap_width)?;
            }
            had_missing = state.had_missing;
        }

        // Bound the shaping cache: keep the visible lines' shape hashes
        // (plus a margin), drop the rest so unbounded scrollback can't grow
        // it forever.
        if self.0.extend.line_layouts.len() > rows.saturating_mul(4).max(64) {
            self.0
                .extend
                .line_layouts
                .retain(|&row, _| (first_abs..last_abs).contains(&row));
            // `retain` keeps the hash table's bucket capacity at the peak;
            // reclaim it once it is far larger than the visible set.
            let layouts = &mut self.0.extend.line_layouts;
            if layouts.capacity() > layouts.len().saturating_mul(4) {
                layouts.shrink_to_fit();
            }
        }

        // Bound the assembled-glyph cache: keep a few screens' worth of
        // unique lines, drop the rest (content-addressed, so clearing is
        // safe: it only forces a re-materialize, never a wrong frame).
        if self.0.extend.line_glyphs.len() > rows.saturating_mul(16).max(256) {
            self.0.extend.line_glyphs.clear();
        }

        self.draw_cursor(&geom, &mut glyphs, &mut bgs);

        // Backgrounds first, so the cursor's solid block draws on top of the
        // cell rect; the page sort re-orders into draw order anyway.
        let mut ordered = bgs;
        ordered.extend(glyphs);
        ordered.extend(decorations);
        // The page sort only needs glyphs grouped by atlas page (draw order
        // within a page is irrelevant), so the unstable parallel sort is
        // safe and scales with a large nvim full-screen redraw.
        ordered.par_sort_unstable_by_key(Primitive::page);

        if ordered.len() > 100_000 {
            info!(target: "mem",
                "eng={} layout_glyphs={} lines={} alt={}",
                self.0.id,
                ordered.len(),
                self.0.state.line_count(),
                self.0.state.is_alt(),
            );
        }
        // Don't cache an incomplete layout (missing glyphs were enqueued):
        // the next layout must re-probe the warmed atlas.
        self.0.extend.prev_glyph_count = ordered.len();
        let ordered = Arc::new(ordered);
        if !had_missing {
            self.0.extend.layout_cache[state_idx] = Some((key, Arc::clone(&ordered)));
        }
        self.0.extend.first_call = false;
        self.0.extend.pending_raster = had_missing;
        let pm = self.atlas_pixmaps()?;
        Ok((ordered, pm))
    }

    fn images(&self) -> Option<Vec<jetfish_engine::ImageQuad>> {
        let grid = self.0.grid();
        let cell_size = self.0.cell_size();
        let mut quads = Vec::new();
        let db_count = self.db_count() as isize;
        let cell_w = cell_size.x.max(1.0);
        for img in self.0.state.buf.images() {
            let full_line = db_count + img.anchor.y as isize;
            let viewport_row = full_line - self.0.extend.view_start as isize;

            // Cull via the image's own intersection method (the same logic
            // the line engine's images() uses: tests exercise it directly).
            if !img.intersects_viewport(
                full_line,
                self.0.extend.view_start,
                grid.y as usize,
                grid.x as usize,
                cell_size,
            ) {
                info!(target: "image",
                    "hidden: col={} line={} row={viewport_row} viewport={}x{}",
                    img.anchor.x,
                    img.anchor.y,
                    grid.x,
                    grid.y,
                );
                continue;
            }

            // Exact pixel size: kitty `a=p` c/r box, or the native scale.
            let px = img.display_size(cell_size);
            let (w, h) = (px.x, px.y);

            let quad = jetfish_engine::ImageQuad {
                x: img.anchor.x as f32 * cell_w + img.cell_offset.x as f32,
                y: viewport_row as f32 * cell_size.y + img.cell_offset.y as f32,
                w,
                h,
                width: img.size.x,
                height: img.size.y,
                id: img.id,
                version: img.version,
                z_index: img.z_index,
                pixels: img.pixels.clone(),
            };
            info!(target: "image",
                "visible: id={} kind={:?} col={} row={viewport_row} {:?}x{:?} at=({:.0},{:.0}) z={}",
                img.id,
                img.kind,
                img.anchor.x,
                img.size.x,
                img.size.y,
                quad.x,
                quad.y,
                img.z_index,
            );
            quads.push(quad);
        }
        (!quads.is_empty()).then_some(quads)
    }

    fn set_font_size(&mut self, size: f32) {
        self.0.extend.font.size = size;
        let scale = self.0.extend.font.scale_factor;
        let scaled_font_size = size * scale;
        let cw = jetfish_text::FontManager::measure_monospace_advance(
            self.0.extend.font.family.as_deref(),
            scaled_font_size,
        )
        .max(1.0);
        let ch = jetfish_text::FontManager::measure_natural_line_height(
            self.0.extend.font.family.as_deref(),
            scaled_font_size,
        )
        .max(1.0);
        self.0
            .state
            .set_cell_size(cw.ceil() as usize, ch.ceil() as usize);
        self.0.extend.first_call = true;
        self.0.extend.layout_gen = self.0.extend.layout_gen.wrapping_add(1);
        self.0.extend.clear_layout_cache();
        self.0.extend.line_layouts.clear();
        self.0.extend.clear_line_glyphs();
    }

    fn set_scale_factor(&mut self, scale: f32) {
        if (self.0.extend.font.scale_factor - scale).abs() < f32::EPSILON {
            return;
        }
        self.0.extend.font.scale_factor = scale;
        let size = self.0.extend.font.size;
        self.set_font_size(size);
    }

    fn font_size(&self) -> f32 {
        self.0.extend.font.size
    }

    fn cell_size(&self) -> Vec2 {
        self.0.cell_size()
    }

    fn rows(&self) -> usize {
        self.0.grid().y as usize
    }

    fn atlas_generation(&self) -> u64 {
        Raster::shared().generation()
    }

    fn pending_raster(&self) -> bool {
        self.0.extend.pending_raster
    }

    fn viewport_cropped(&self) -> bool {
        true
    }

    fn toggle_blink(&mut self) -> bool {
        self.0.debounce = jetfish_runtime::Cadence::Interactive;
        Phase::toggle_blink()
    }

    fn toggle_cursor_blink(&mut self) -> bool {
        // The host already flipped the shared phase once; this only marks
        // the layout dirty so the next redraw re-renders the cursor.
        self.0.extend.layout_gen = self.0.extend.layout_gen.wrapping_add(1);
        true
    }

    /// SGR 5 text blink.
    ///
    /// Any main/alt cell span carries the blink flag.
    fn has_blink(&self) -> bool {
        self.0.state.has_blink()
    }

    /// DEC 12 cursor blink.
    ///
    /// Only while this surface is active (the window focused and this pane
    /// the active split). A blurred/inactive cursor is a steady hollow
    /// outline, never a blinking solid block.
    fn cursor_blink(&self) -> bool {
        self.0.state.cursor_blink() && self.0.extend.activated
    }
}

/// Moves a primitive down by `y` (the visual-row offset).
fn shift_y(mut prim: Primitive, y: f32) -> Primitive {
    let pos = prim.pos();
    prim.set_pos(Vec2::new(pos.x, pos.y + y));
    prim
}
