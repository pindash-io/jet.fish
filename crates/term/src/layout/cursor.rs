// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor and selection geometry.

use super::*;

impl CellTerm {
    /// Returns the selected columns on `abs`, as an end-exclusive `start..end`
    /// range: `None` when the line is not part of the active selection.
    pub(super) fn selected_cols(&self, abs: usize) -> Option<Range<usize>> {
        let grid_x = self.0.grid().x as usize;
        let (anchor, active, rectangle) = match self.0.ext.pointer.selection {
            SelectionState::None => return None,
            SelectionState::Linear { anchor, active } => (anchor, active, false),
            SelectionState::Rect { anchor, active } => (anchor, active, true),
        };
        let (a, b) = if anchor <= active { (anchor, active) } else { (active, anchor) };
        if !(a.line..=b.line).contains(&abs) {
            return None;
        }
        let cols = match (rectangle, a.line == b.line) {
            (true, _) => {
                Range { start: a.col.min(b.col) as usize, end: a.col.max(b.col) as usize + 1 }
            }
            (false, true) => Range { start: a.col as usize, end: b.col as usize + 1 },
            (false, false) if abs == a.line => Range { start: a.col as usize, end: grid_x },
            (false, false) if abs == b.line => Range { start: 0, end: b.col as usize + 1 },
            (false, false) => Range { start: 0, end: grid_x },
        };
        Some(cols)
    }
}

impl CellTerm {
    /// Draws the cursor quads for one layout pass.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn draw_cursor(
        &mut self,
        geom: &ViewGeom,
        glyphs: &mut Vec<Primitive>,
        bgs: &mut Vec<Primitive>,
        decorations: &mut [Primitive],
    ) {
        let col = self.0.state.cursor_col();
        let abs_cursor = geom.cursor_abs;
        let row = abs_cursor.saturating_sub(geom.first_abs);
        let grid_x = self.0.grid().x as usize;
        // Only draw within the normal visible range; the extra top line
        // carries no cursor.
        if abs_cursor < geom.first_abs || row >= geom.rows || col >= grid_x {
            return;
        }

        // Snap to the glyph's leading cell; a cursor on a 2-cell glyph's
        // second cell snaps back.
        let (snapped_col, cursor_cells) = cell_at_col(&self.line_cells_at(abs_cursor), col);
        // Clip a wide glyph whose trailer an alt-screen shrink cut off.
        let cursor_cells = cursor_cells.min(grid_x - snapped_col);
        // The cursor block hugs the packed glyph ink: each cell's left edge
        // maps to the packed pen, not the mono grid.
        let row_glyphs: Vec<&GlyphPrimitive> = glyphs
            .iter()
            .filter_map(|p| p.glyph())
            .filter(|g| (g.pos.y / geom.cell_h).floor() as usize == row)
            .collect();
        let total_cells = self.line_cells_at(abs_cursor).width();
        let boundary = packed_cell_boundaries(&row_glyphs, total_cells, geom.cell_w);
        let cx = boundary[snapped_col.min(total_cells)];
        let cw = (cursor_cells as f32 * geom.cell_w).round();
        let cy = row as f32 * geom.cell_h;
        let ch = geom.cell_h.ceil();
        log::info!(target:
            "cursor",
            "col={col} snapped={snapped_col} cells={cursor_cells} x={cx} w={cw} y={cy} row={row}"
        );
        let fg = u32_to_rgba(self.0.state.shared.theme.defaults.cursor);

        // A blinking cursor is hidden during the blink-off phase; a steady,
        // or blurred cursor is always shown when visible.
        let blink_hidden = self.cursor_blink() && !Phase::cursor_blink_on();
        if blink_hidden || !self.0.state.cursor_visible() {
            // Materialize an invisible default-bg cell so the bottom-anchor
            // glue keeps counting the blank row; only when the cell is blank.
            let blank = self
                .line_cells_at(abs_cursor)
                .columns()
                .find(|(start, _, cell)| col >= *start && col < *start + cell.width() as usize)
                .is_none_or(|(_, _, cell)| {
                    let attrs = cell.attrs(&self.0.state.styles);
                    let bg = self.resolve_pair(attrs, geom).bg;
                    cell.ch() == ' ' && bg == geom.default_bg
                });
            if blank {
                bgs.push(Primitive::solid(cx, cy, cw, ch, geom.default_bg));
            }
            return;
        }

        match (self.0.state.cursor_shape(), self.0.ext.view.activated) {
            (CursorStyle::None, _) => {}
            // Inactive pane: a hollow outline, text shows through.
            (_, false) => {
                bgs.extend(block_cursor_outline(
                    cx,
                    cy,
                    cw,
                    ch,
                    CURSOR_HOLLOW_BORDER_WIDTH as f32,
                    fg,
                ));
            }
            (CursorStyle::Block, true) => {
                let fg = vtty::rgba_to_u32(fg);
                let mut block = Primitive::solid(cx, cy, cw, ch, fg);
                block.set_page(CURSOR_PAGE);
                bgs.push(block);
                jetfish_engine::invert_cursor_cell(
                    glyphs,
                    row,
                    snapped_col,
                    geom.cell_w,
                    geom.cell_h,
                    cw,
                    fg,
                    geom.default_bg,
                );
                // Underlines under the block follow the inverted text
                // (default bg) and lift over the block so they stay visible.
                // Bar/underline/inactive cursors don't invert the text, so
                // their underlines keep their color.
                recolor_underline_under_cursor(
                    decorations,
                    row,
                    geom.cell_h,
                    cx,
                    cw,
                    geom.default_bg,
                );
            }
            (CursorStyle::Bar, true) => {
                let mut bar =
                    Primitive::solid(cx, cy, CURSOR_BAR_WIDTH as f32, ch, vtty::rgba_to_u32(fg));
                bar.set_page(CURSOR_PAGE);
                glyphs.push(bar);
            }
            (CursorStyle::Underline, true) => {
                let uy = (cy + geom.cell_h - CURSOR_UNDERLINE_HEIGHT as f32).max(0.0);
                let mut underline = Primitive::solid(
                    cx,
                    uy,
                    cw,
                    CURSOR_UNDERLINE_HEIGHT as f32,
                    vtty::rgba_to_u32(fg),
                );
                underline.set_page(CURSOR_PAGE);
                glyphs.push(underline);
            }
            // `CursorStyle` is `#[non_exhaustive]`: future variants.
            _ => {}
        }
    }
}

/// Recolors the underline in the cursor's row and column to the cursor's
/// text color and lifts it onto the cursor page, over the block cursor.
///
/// Underlines carry [`PathShape::Underline`], so the match is by shape only.
/// It uses the decoration's own row, not its quad: the curly wave overhangs
/// the cell bottom by a few pixels, so a plain y-overlap would also catch the
/// previous row's wave as the cursor moves down a line.
fn recolor_underline_under_cursor(
    decorations: &mut [Primitive],
    row: usize,
    cell_h: f32,
    cx: f32,
    cw: f32,
    color: u32,
) {
    for prim in decorations {
        let Primitive::Path(p) = prim else {
            continue;
        };
        if !matches!(p.shape, PathShape::Underline(_)) {
            continue;
        }
        let same_row = (p.pos.y / cell_h).floor() as usize == row;
        let overlaps_x = p.pos.x < cx + cw && p.pos.x + p.size.x > cx;
        if same_row && overlaps_x {
            p.color = color;
            p.page_index = CURSOR_PAGE;
        }
    }
}
