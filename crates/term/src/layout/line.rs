// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-line shaping pipeline.

use super::*;

impl CellTerm {
    /// Materializes the background of a kept trailing blank row, `Ctrl+U`'s cleared
    /// wrapped line.
    #[cold]
    #[inline(never)]
    fn materialize_last_blank_row(&self, state: &mut RenderState<'_>, geom: &ViewGeom, abs: usize) {
        // Only the bottom-anchored main screen needs it.
        if geom.first_abs == 0 || abs + 1 != geom.last_abs {
            return;
        }
        let y = geom.row_y(abs);
        let w = self.0.grid().x as f32 * geom.cell_w;
        state.bgs.push(Primitive::solid(0.0, y, w, geom.cell_h, geom.default_bg));
    }

    /// Bounds the per-line shape and glyph caches once they outgrow the
    /// visible set.
    #[cold]
    #[inline(never)]
    pub(crate) fn bound_shaping_caches(&mut self, rows: usize, first_abs: usize, last_abs: usize) {
        // Keep the visible lines' shape hashes, plus a margin; drop the rest.
        if self.0.ext.shaping.line_layouts.len() > rows.saturating_mul(4).max(64) {
            self.0.ext.shaping.line_layouts.retain(|&row, _| (first_abs..last_abs).contains(&row));
            // `retain` keeps the hash table's bucket capacity at the peak;
            // reclaim it once it is far larger than the visible set.
            let layouts = &mut self.0.ext.shaping.line_layouts;
            if layouts.capacity() > layouts.len().saturating_mul(4) {
                layouts.shrink_to_fit();
            }
        }

        // Keep a few screens' worth of assembled glyph lines, drop the rest,
        // content-addressed, so clearing only forces a re-materialize.
        if self.0.ext.shaping.line_glyphs.len() > rows.saturating_mul(16).max(256) {
            self.0.ext.shaping.line_glyphs.clear();
        }
    }

    /// Emits one visible line's glyph, background, and decoration quads.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn emit_line(
        &mut self,
        state: &mut RenderState<'_>,
        geom: &ViewGeom,
        abs: usize,
        decor_t: f32,
    ) -> Result<()> {
        let grid = self.0.grid();
        // Skip blank padding rows; the erase-below fills the viewport with them.
        if self.line_is_blank(abs, geom) {
            self.materialize_last_blank_row(state, geom, abs);
            return Ok(());
        }
        // Snap the row top to a whole pixel so adjacent rects share boundaries.
        let y = geom.row_y(abs);
        let glyph_key = self.line_cache_key(abs, geom);
        if let Some(cached) = self.0.ext.shaping.line_glyphs.get(&glyph_key) {
            let dy = y - cached.y;
            if dy == 0.0 {
                state.glyphs.extend_from_slice(&cached.glyphs);
                state.bgs.extend_from_slice(&cached.bgs);
                state.decorations.extend_from_slice(&cached.decorations);
            } else {
                state.glyphs.extend(cached.glyphs.iter().map(|g| shift_y(*g, dy)));
                state.bgs.extend(cached.bgs.iter().map(|g| shift_y(*g, dy)));
                state.decorations.extend(cached.decorations.iter().map(|g| shift_y(*g, dy)));
            }
            return Ok(());
        }
        let cells = core::mem::take(&mut state.cells);
        let (cells, blank) = self.materialize_and_resolve(abs, cells, state, geom);
        if blank {
            state.cells = cells;
            self.materialize_last_blank_row(state, geom, abs);
            return Ok(());
        }
        let cell_size = self.0.cell_size();
        self.reshape_line(abs, &cells, cell_size, geom, state);
        let shape =
            self.0.ext.shaping.line_layouts.get_mut(&abs).expect("line shape just inserted");
        // Re-probe only on an atlas generation change; the probe is cached, so a
        // scroll re-probes just the entering line.
        let mut line_missing = false;
        if shape.atlas_gen != geom.atlas_gen {
            shape.probe.clear();
            let missing = build_runs_into(
                &mut shape.probe,
                &self.0.ext.shaping.resources,
                &shape.runs,
                self.0.ext.shaping.first_call,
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

        // Map glyphs to cells and set per-glyph fg/bg; fg is always re-applied,
        // bg only for non-default backgrounds.
        {
            let mut cell_col = 0_usize;
            state.fg_map.clear();
            state.bg_map.clear();
            for (cell, &ColorPair { fg, bg }) in cells.iter().zip(state.resolved.iter()) {
                let end = cell_col + cell.width() as usize;
                state.fg_map.push((Range { start: cell_col, end }, fg));
                if bg != geom.default_bg {
                    state.bg_map.push((Range { start: cell_col, end }, bg));
                }
                cell_col = end;
            }
            for prim in &mut state.glyphs[start..] {
                // A glyph's cell column is stored explicitly, not recovered
                // from its quad position.
                let col = match prim.glyph() {
                    Some(g) => g.cell_col as usize,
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
                // Only a non-default bg is baked in; the shader falls back to
                // the global bg.
                if let (Some(g), Some(bg)) = (prim.glyph_mut(), color_at(&state.bg_map, col)) {
                    g.bg_color = bg;
                }
                // Fold the y shift into the color pass.
                *prim = shift_y(*prim, y);
            }
        }

        // Merge adjacent same-bg cells into one rect, matching the packed ink.
        let total_cells = cells.cells.iter().map(|c| c.width() as usize).sum::<usize>();
        let (packed_left, packed_right) = packed_extents(
            state.glyphs[start..].iter().filter_map(|p| p.glyph()),
            total_cells,
            geom.cell_w,
        );
        let mut col = 0;
        let mut run: Option<BgRun> = None;
        // Join the logical line across wrapped physical lines so a split URL
        // stays one token, counted in cells.
        let (_, line_text, line_offsets) = self.logical_cells_text(abs);
        let line_start = self.line_cell_offset(&line_offsets, abs);
        // Only the URL under the cursor is underlined, across its wrapped
        // pieces.
        let hover_range_joined = self.hover_link_range(&line_offsets, &line_text);
        let styles = &self.0.state.styles;
        for (i, (cell, &ColorPair { fg, bg })) in
            cells.cells.iter().zip(state.resolved.iter()).enumerate()
        {
            let attrs = cell.attrs(styles);
            let bg = (bg != geom.default_bg).then_some(bg);
            match (run.as_mut(), bg) {
                (Some(r), Some(bg)) if r.color == bg => {
                    // extend the run, the width is re-derived at flush
                }
                _ => {
                    flush_bg_run(
                        &mut run,
                        col,
                        y,
                        &packed_left,
                        &packed_right,
                        grid.x as usize,
                        geom.cell_w,
                        geom.cell_h,
                        state.bgs,
                    );
                    run = bg.map(|bg| BgRun { start: col, color: bg });
                }
            }
            // `SGR` DECORATIONS, underline / strikethrough / overline, plus
            // the `Option+hover` hyperlink underline.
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
                let fg = u32_to_rgba(fg);
                let w = geom.cell_width(cell.width() as usize);
                let x = geom.col_x(col);
                let ul_color = attrs.underline_color().map(|id| self.resolve_color(id, geom));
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
        flush_bg_run(
            &mut run,
            col,
            y,
            &packed_left,
            &packed_right,
            grid.x as usize,
            geom.cell_w,
            geom.cell_h,
            state.bgs,
        );
        // Cache the assembled line for unchanged-row reuse; skip while its
        // probe is missing glyphs.
        if !line_missing {
            let glyphs = state.glyphs[start..].to_vec();
            let bgs = state.bgs[b0..].to_vec();
            let decorations = state.decorations[d0..].to_vec();
            self.0
                .ext
                .shaping
                .line_glyphs
                .insert(glyph_key, LineGlyphs { glyphs, bgs, decorations, y });
        }
        state.cells = cells;
        Ok(())
    }

    /// Keys the per-line glyph cache: the cheap content hash plus the
    /// shaping-relevant cursor, selection and hover state.
    fn line_cache_key(&self, abs: usize, geom: &ViewGeom) -> u64 {
        let mut hasher = new_hasher();
        self.line_content_hash(abs).hash(&mut hasher);
        (abs == geom.cursor_abs).then_some(geom.cursor_col).hash(&mut hasher);
        self.selected_cols(abs).hash(&mut hasher);
        // Every line of the hovered logical line may carry the underline, so
        // key them all on the hover state; only the hovered line keys on the
        // column (to tell two occurrences of the same URL apart).
        let hovered_line = self.0.ext.pointer.hyperlink.is_some()
            && self.same_logical_line(abs, self.0.ext.pointer.abs_line);
        hovered_line.hash(&mut hasher);
        if abs == self.0.ext.pointer.abs_line {
            self.0.ext.pointer.col.hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Materializes `abs` into `cells`, clipping stale ALT-screen cells past the
    /// grid width, and resolves each cell's fg/bg into `state.resolved`. Returns
    /// the cells plus `true` when the line is entirely blank, default-bg spaces
    /// with no decorations.
    fn materialize_and_resolve(
        &self,
        abs: usize,
        mut cells: Materialized,
        state: &mut RenderState<'_>,
        geom: &ViewGeom,
    ) -> (Materialized, bool) {
        let grid = self.0.grid();
        self.line_cells_into(abs, &mut cells);
        // The ALT screen isn't reflowed, so clip stale cells past the grid.
        cells.cells.truncate(grid.x as usize);
        // Blank a wide glyph whose trailer the truncate cut off.
        if is_wide_lead(&cells.cells, grid.x as usize - 1) {
            cells.cells[grid.x as usize - 1] = Cell::null();
        }
        // Skip entirely-blank padding rows; dropping their glyphs is invisible.
        let styles = &self.0.state.styles;
        state.resolved.clear();
        let mut blank = true;
        for cell in &cells {
            let attrs = cell.attrs(styles);
            let pair = self.resolve_pair(attrs, geom);
            if cell.ch() != ' ' || !attrs.span_flags().is_empty() || pair.bg != geom.default_bg {
                blank = false;
            }
            state.resolved.push(pair);
        }
        (cells, blank)
    }

    /// Re-shapes the row when its content/cursor/selection changed, rebuilding the
    /// cached parley layout in place.
    fn reshape_line(
        &mut self,
        abs: usize,
        cells: &Materialized,
        cell_size: Vec2,
        geom: &ViewGeom,
        state: &mut RenderState<'_>,
    ) {
        let cursor_col_for_line = (abs == geom.cursor_abs).then_some(geom.cursor_col);
        let selected_cols = self.selected_cols(abs);
        let hash = shape_hash(cells, &self.0.state.styles, cursor_col_for_line, selected_cols);
        // Re-shape only when the row's content/cursor/selection changed.
        let needs_reshape =
            self.0.ext.shaping.line_layouts.get(&abs).is_none_or(|s| s.hash != hash);
        if needs_reshape {
            SHAPE_MISSES.with(|c| c.set(c.get() + 1));
            state.spans_builder.begin(cursor_col_for_line, selected_cols);
            for (i, cell) in cells.cells.iter().enumerate() {
                state.spans_builder.push_cell(cell, &self.0.state.styles, cells.combining(i));
            }
            let selection_splits = state.spans_builder.shaping_splits().to_vec();
            let (text, spans, cursor_range) = state.spans_builder.finish();
            let shape = self.0.ext.shaping.line_layouts.entry(abs).or_insert_with(|| LineShape {
                layout: parley::Layout::default(),
                hash,
                runs: Vec::new(),
                probe: Vec::new(),
                atlas_gen: u64::MAX,
            });
            let mut layout_cx = jetfish_globals::lock(&self.0.ext.shaping.layout_cx);
            let _shape_span =
                fastrace::local::LocalSpan::enter_with_local_parent("build_into_shape");
            build_line_layout(
                &mut shape.layout,
                &mut self.0.ext.shaping.font_context,
                &mut layout_cx,
                text,
                (0, text.len()),
                spans,
                self.0.ext.shaping.font.clone(),
                cell_size.y,
                u32_to_rgba(geom.default_fg),
                u32_to_rgba(geom.default_bg),
                self.0.state.palette_colors(),
                cursor_range,
                &selection_splits,
                self.0.ext.shaping.font.ligatures,
            );
            drop(_shape_span);
            // No max advance: a row is a single line.
            shape.layout.break_all_lines(None);
            shape
                .layout
                .set_alignment(parley::Alignment::Start, parley::AlignmentOptions::default());
            shape.runs = collect_glyph_runs(&shape.layout, f32::MIN, f32::MAX, geom.cell_w, text)
                .filter_map(Result::ok)
                .collect();
            shape.hash = hash;
            shape.probe.clear();
            shape.atlas_gen = u64::MAX;
        }
    }

    /// Returns `true` if `abs` is a clustered line whose cells are all blank
    /// spaces with no DECORATIONS and the default background.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn line_is_blank(&self, abs: usize, geom: &ViewGeom) -> bool {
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
        // The leading gap uses the blank style; `DECSCNM` reverse makes even
        // a blank cell non-default, so the line must be drawn.
        if cl.start_col > 0 {
            let bg = self.resolve_pair(styles.attrs(0), geom).bg;
            if bg != geom.default_bg {
                return false;
            }
        }
        let text = cl.as_str(&self.0.state.text, self.0.state.offset);
        let mut byte = 0;
        for run in &cl.runs {
            let attrs = styles.attrs(run.style);
            if !attrs.span_flags().is_empty() {
                return false;
            }
            let bg = self.resolve_pair(attrs, geom).bg;
            if bg != geom.default_bg {
                return false;
            }
            if !run.blank {
                let slice = &text[byte..byte + run.text_len as usize];
                if slice.bytes().any(|b| b != b' ') {
                    return false;
                }
            }
            byte += run.text_len as usize;
        }
        true
    }
}
