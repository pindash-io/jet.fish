// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Viewport geometry and hover mapping.

use super::*;

impl CellTerm {
    /// Computes one layout pass's viewport geometry, clearing the line-layout
    /// cache when the atlas generation changed since the last pass.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn view_geom(&mut self, viewport_top: f32, _viewport_h: f32) -> ViewGeom {
        let cell_size = self.0.cell_size();
        let grid = self.0.grid();
        let [cell_w, cell_h] = cell_size.max(Vec2::ONE).to_array();
        let rows = grid.y.max(1) as usize;

        // The atlas may have drained since the last pass; re-probe instead of
        // serving the stale empty-glyph cache.
        let atlas_gen = Raster::shared().generation();
        if self.0.ext.shaping.last_atlas_gen != atlas_gen {
            self.0.ext.shaping.last_atlas_gen = atlas_gen;
            self.0.ext.clear_layout_cache();
            self.0.ext.clear_line_glyphs();
        }

        // Scroll position in whole lines, part of the cache key.
        let scroll_lines = (viewport_top / cell_h).floor().max(0.0) as i64;

        let default_fg = self.0.state.shared.theme.defaults.fg;
        let default_bg = self.0.state.shared.theme.defaults.bg;
        // Exclude the trailing blank padding; the ALT screen's blank rows are
        // grid rows, so it counts the full count.
        let total_lines = self.db_count() + self.scroll_line_count();
        // ALT screen: top-anchored; MAIN: bottom-anchored into the scrollback.
        let anchor = if self.0.state.is_alt() { ScrollAnchor::Top } else { ScrollAnchor::Bottom };
        let visible = visible_range_for(anchor, total_lines, rows, scroll_lines);
        let first_abs = visible.start;
        let last_abs = visible.end;

        // Cursor position for the run break: the cursor cell is isolated in
        // `cell_spans` so ligatures cannot form across it.
        let cursor_col = self.0.state.cursor_col();
        let cursor_abs = self.db_count().saturating_add(
            self.0.state.cursor_row().min(self.0.state.lines.len().saturating_sub(1)),
        );

        ViewGeom {
            cell_w,
            cell_h,
            rows,
            atlas_gen,
            scroll_lines,
            first_abs,
            last_abs,
            default_fg,
            default_bg,
            cursor_col,
            cursor_abs,
        }
    }

    /// Returns the viewport layout cache key.
    pub(crate) fn layout_key(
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
        self.0.ext.pointer.selection.hash(&mut hasher);
        // Fold hover + line/col into the key, not just the URI.
        self.0.ext.pointer.hyperlink.hash(&mut hasher);
        self.0.ext.pointer.abs_line.hash(&mut hasher);
        self.0.ext.pointer.col.hash(&mut hasher);
        LayoutKey { width_bits: width.to_bits(), scroll_lines, content_hash: hasher.finish() }
    }
}

/// Maps a grid column to the visible-cell index; wide glyphs occupy one
/// visible cell but `width()` grid columns.
pub(crate) fn visible_cell_index(cells: &[Cell], col: usize) -> usize {
    let mut grid = 0;
    for (ci, cell) in cells.iter().enumerate() {
        grid += cell.width() as usize;
        if col < grid {
            return ci;
        }
    }
    cells.len().saturating_sub(1)
}

impl CellTerm {
    /// Returns the starting cell offset of physical line `abs` in the joined
    /// logical line.
    pub(super) fn line_cell_offset(
        &self,
        line_offsets: &[(usize, usize, usize)],
        abs: usize,
    ) -> usize {
        line_offsets
            .iter()
            .take_while(|(line, _, _)| *line != abs)
            .map(|(line, _, _)| self.line_cells_at(*line).cells.len())
            .sum()
    }

    /// Returns the cell range of the hovered hyperlink, if any.
    pub(super) fn hover_link_range(
        &self,
        line_offsets: &[(usize, usize, usize)],
        line_text: &str,
    ) -> Option<(usize, usize)> {
        let hover = self.0.ext.pointer.hyperlink.as_deref()?;
        let (hover_line, hover_line_start, _) =
            line_offsets.iter().copied().find(|(a, _, _)| *a == self.0.ext.pointer.abs_line)?;
        let hover_cells = self.line_cells_at(hover_line);
        // `pointer.col` is a grid column; map it to the visible-cell index,
        // which is what `line_cell_offset` and the underline loop count.
        let hover_cell_idx = visible_cell_index(&hover_cells.cells, self.0.ext.pointer.col);
        // Cell offsets count cells; `url_at` counts chars of the joined text.
        let hover_cell = self.line_cell_offset(line_offsets, hover_line) + hover_cell_idx;
        let hover_char = hover_line_start + hover_cell_idx;
        if hover_cells.hyperlink(hover_cell_idx) == Some(hover) {
            // `OSC 8`: underline the run; a wrapped URL is contiguous across
            // lines, but two occurrences of the same URI are not.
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
            // Expand `hit` to its maximal contiguous run.
            let start =
                linked.get(..=hit)?.windows(2).rposition(|w| w[0] + 1 != w[1]).map_or(0, |i| i + 1);
            let end = linked
                .get(hit..)?
                .windows(2)
                .position(|w| w[0] + 1 != w[1])
                .map_or(linked.len() - 1, |i| hit + i);
            Some((linked[start], linked[end] + 1))
        } else {
            crate::url_at(line_text, hover_char).map(|(s, e, _)| (s, e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::visible_cell_index;

    #[test]
    fn wide_glyph_maps_two_grid_columns_to_one_cell() {
        use jetfish_line::Cell;
        let cells = [
            Cell::glyph_with_extra('📦', 0, 2, false, 0), // two grid columns
            Cell::space(0, false),                        // one column
            Cell::glyph_with_extra('h', 0, 1, false, 0),  // one column
        ];
        assert_eq!(visible_cell_index(&cells, 0), 0, "wide glyph's first column");
        assert_eq!(visible_cell_index(&cells, 1), 0, "wide glyph's second column");
        assert_eq!(visible_cell_index(&cells, 2), 1, "the space after the wide glyph");
        assert_eq!(visible_cell_index(&cells, 3), 2, "the 'h'");
    }
}
