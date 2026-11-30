// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Grid-cell edits: erase, fill, rectangle attribute ops, and clear. These
//! coerce the edited line to the cell grid.

use std::collections::VecDeque;

use glam::USizeVec2;

use vtty::{SgrFlags, TermFlags};

use jetfish_protocol::Attrs;

use super::MAX_RECT_ROWS;
use super::{CellScreen, Flags};
use super::{clamp_row, coerce_cells, cur_line_at};
use crate::line::{Cell, CellWrite, Line, StyleSet};
use crate::line::{blank_cell, clear_wide_cells, erase_full, is_wide_trailer};

/// A 1-based inclusive screen rectangle (DECSERA / DECFRA / DECCARA /
/// DECRARA coordinates). `top`/`bottom` are rows, `left`/`right` columns.
#[derive(Clone, Copy)]
pub(crate) struct Rect {
    pub(crate) top: usize,
    pub(crate) left: usize,
    pub(crate) bottom: usize,
    pub(crate) right: usize,
}

impl CellScreen {
    /// The DECFRA/DECSERA/DECCARA/DECRARA prologue: clamp the 1-based
    /// `bottom`/`right` to the page, pad the grid to `bottom`, and return the
    /// 0-based bounds with the viewport start.
    fn rect_bounds(
        &mut self,
        bottom: usize,
        right: usize,
    ) -> (usize, usize, usize) {
        self.bump_content();
        let cols = self.shared.grid.x;
        let rows = if self.shared.grid.y > 0 {
            self.shared.grid.y
        } else {
            MAX_RECT_ROWS
        };
        let bottom = bottom.saturating_sub(1).min(rows.saturating_sub(1));
        let right = right.saturating_sub(1).min(cols.saturating_sub(1));
        let vstart = self.viewport_start();
        self.ensure_line(vstart + bottom);
        (bottom, right, vstart)
    }

    /// DECFRA fill: a 1-based inclusive rectangle of `ch` with the current
    /// pen attributes.
    pub(crate) fn fill_rect(&mut self, ch: char, rect: Rect) {
        let Rect { top, left, bottom, right } = rect;
        let (bottom, right, vstart) = self.rect_bounds(bottom, right);
        // A non-printable control char (cell_width == None) is dropped: the
        // fill paints blanks, not raw C0 bytes.
        let cw = vtty_width::cell_width(ch);
        let ch = if cw.is_none() { ' ' } else { ch };
        let width = cw.unwrap_or(1).max(1) as u8;

        let attrs = self.pen_attrs();
        let hyperlink = self.pen_hyperlink.clone();
        for row in top.saturating_sub(1)..=bottom {
            let state = self.state_mut();
            let line = &mut state.lines[vstart + row];
            for col in left.saturating_sub(1)..=right {
                line.set_cell(
                    &mut state.text,
                    state.offset,
                    &mut state.styles,
                    CellWrite {
                        x: col,
                        ch,
                        combining: None,
                        width,
                        attrs,
                        hyperlink: hyperlink.clone(),
                        protected: false,
                        prefer_before: false,
                    },
                );
            }
        }
    }

    /// DECCARA/DECRARA (`CSI … $ r` / `$ t`): change or reverse the bold,
    /// underline, blink and reverse attributes in a rectangle, 1-based and
    /// inclusive like [`Self::fill_rect`].
    pub(crate) fn apply_rect_attrs(
        &mut self,
        rect: Rect,
        set: bool,
        mask: SgrFlags,
        value: SgrFlags,
    ) {
        let Rect { top, left, bottom, right } = rect;
        let (bottom, right, vstart) = self.rect_bounds(bottom, right);

        for row in top.saturating_sub(1)..=bottom {
            let state = self.state_mut();
            let cells = coerce_cells(
                &mut state.lines,
                &state.text,
                state.offset,
                vstart + row,
            );
            for col in left.saturating_sub(1)..=right {
                let styles = &mut state.styles;
                if let Some(cell) = cells.get_mut(col) {
                    let attrs =
                        cell.attrs(styles).apply_rect_attr(mask, value, set);
                    let sid = styles.intern(attrs);
                    cell.set_style_id(sid);
                }
            }
        }
    }

    /// Advance to the next tab stop (`\t`).
    pub(crate) fn tab(&mut self) {
        // HT stops at the DECSLRM right margin, like CHT. Tab is cursor motion,
        // so it clears the pending wrap and the next printable cannot wrap.
        self.scratch.set(Flags::WRAP_PENDING, false);
        let next = self
            .tabs
            .next(self.cursor.x)
            .unwrap_or(self.buf.margin.y.saturating_add(1));
        self.cursor.x = next.min(self.buf.margin.y);
    }

    /// Erase `[start, end)` of the current line (clamped), coercing to the grid
    /// and clearing each cell, or only the unprotected ones when `selective`.
    /// EL=0/1/2 differ only in the range.
    ///
    /// EL/ED blank with the current SGR background, not the default: nvim fills
    /// `PmenuSel` with `CSI K`, so truncating would drop the highlight.
    pub(crate) fn erase_line_range(
        &mut self,
        start: usize,
        end: usize,
        selective: bool,
        preserve: bool,
    ) {
        self.bump_content();
        let cols = self.shared.grid.x;
        let pen_attrs = self.pen_attrs();
        let state = self.state_mut();
        let y = state.cursor.y;
        let line = cur_line_at(&mut state.lines, y);
        // EL=2 (`preserve`) on a clustered line: reset the clusters in place. EL0
        // at column 0 deletes (`preserve=false`), so it must not space-replace.
        if !selective
            && preserve
            && start == 0
            && end == usize::MAX
            && let Line::Clustered(_) = line
        {
            let style = state.styles.intern(pen_attrs);
            line.reset_to_blank(style, cols);
            return;
        }
        // EL0 (to end, delete) on the single-blank-cluster shape: shrink the
        // blank to the cursor column instead of materializing the grid.
        if !selective
            && !preserve
            && pen_attrs == Attrs::DEFAULT
            && let Line::Clustered(cl) = line
            && (cl.truncate_to_end_blank(start) || cl.truncate_to_end(start))
        {
            return;
        }
        let cells = line.coerce_cells(&state.text, state.offset);
        cells.wrapped = false;
        // EL0 with the default pen deletes the cells, so a following mark at the
        // row start has no base and drops (seed-128). EL1/EL2 and any styled
        // erase space-replace (the BCE background).
        if !preserve && pen_attrs == Attrs::DEFAULT {
            let blank = Cell::null();
            clear_wide_cells(cells, start, &blank);
            cells.truncate(start);
            return;
        }
        let blank = blank_cell(&mut state.styles, pen_attrs, false);
        // EL erases to the full grid width, not just the content: a partial
        // line's implicit trailing blanks take the background, and an autowrap-
        // off overflow cell past the grid goes too (seed-12).
        let end = end.min(cols.max(cells.len()));
        erase_full(cells, start, end, selective, &blank);
    }

    /// EL=0: erase from the cursor through the end of the line.
    pub(crate) fn erase_line_to_end(&mut self, selective: bool) {
        // Don't erase a history line above the prompt: the shell's cuu can
        // overshoot one row during a rapid resize.
        if self.prompt_start_row.is_some_and(|p| self.cursor.y < p) {
            return;
        }
        // Skip a scrollback line above the viewport: a TUI's cuu can land past
        // the grid top after a shrink, and erasing that row blanked the history
        // above the box.
        let rows = self.shared.grid.y;
        let len = self.lines.len();
        let viewport_top =
            if self.is_alt() { 0 } else { len.saturating_sub(rows) };
        if rows > 0 && self.cursor.y < viewport_top {
            return;
        }
        let x = self.cursor.x;
        self.erase_line_range(x, usize::MAX, selective, false);
    }

    /// EL=1: erase from the start of the line through the cursor cell
    /// (inclusive), matching xterm.
    pub(crate) fn erase_line_to_start(&mut self, selective: bool) {
        let x = self.cursor.x;
        self.erase_line_range(0, x + 1, selective, true);
    }

    /// EL=2: erase the whole line.
    pub(crate) fn erase_whole_line(&mut self, selective: bool) {
        self.erase_line_range(0, usize::MAX, selective, true);
    }

    pub(crate) fn erase_to_end_of_display(&mut self, selective: bool) {
        self.bump_content();
        let y = self.cursor.y;
        let x = self.cursor.x;
        let cols = self.shared.grid.x;
        let pen_attrs = self.pen_attrs();
        let prompt_row = self.prompt_start_row;
        let alt_active = self.is_alt();
        let rows = self.shared.grid.y;
        let state = self.state_mut();
        let style = state.styles.intern(pen_attrs);
        let len = state.lines.len();
        // Erase the cursor line only at or below the prompt start (the shell's
        // cuu can overshoot into history). A box border below the prompt is the
        // TUI's own, so it is erased even after a shrink (else it would leak `┌`).
        if prompt_row.is_none_or(|p| y >= p) {
            let y = state.cursor.y;
            // Default pen on a clustered row: the erased tail is the implicit
            // blank past the content, so trimming the clusters is the erase. The
            // row keeps its full width.
            let col = state.cursor.x;
            let mut trimmed = false;
            if !selective
                && pen_attrs == Attrs::DEFAULT
                && let Some(Line::Clustered(cl)) = state.lines.get_mut(y)
                && cl.truncate_to_end(col)
            {
                cl.len = cols as u32;
                cl.wrapped = false;
                trimmed = true;
            }
            if !trimmed {
                let cells = coerce_cells(
                    &mut state.lines,
                    &state.text,
                    state.offset,
                    y,
                );
                cells.wrapped = false;
                let blank = blank_cell(&mut state.styles, pen_attrs, true);
                // Erase to the end of the full line width (see
                // erase_line_range).
                let end = cols;
                erase_full(cells, x, end, selective, &blank);
            }
        }
        // Blank the lines below the cursor. Rows a shrink pushed above the
        // viewport are the TUI's own transient content, so blanking them keeps a
        // stale border out of the scrollback.
        let below = y + 1;
        blank_lines_range(
            &mut state.lines,
            below,
            len,
            &state.text,
            state.offset,
            &mut state.styles,
            pen_attrs,
            style,
            cols,
            selective,
        );
        if alt_active {
            return;
        }
        if state.lines.len() >= rows {
            return;
        }
        // The viewport is a fixed `rows` grid; never let the buffer fall
        // below it (blank rows fill the rest of the viewport).
        state.lines.resize(rows, Line::new());
    }

    /// ED=1: erase from the top of the display through the cursor (inclusive).
    pub(crate) fn erase_to_start_of_display(&mut self, selective: bool) {
        self.bump_content();
        let y = self.cursor.y;
        let x = self.cursor.x;
        let cols = self.shared.grid.x;
        let pen_attrs = self.pen_attrs();
        // Blank the viewport rows above the cursor, not the scrollback above the
        // viewport: `cursor.y` is absolute, so start at the viewport top.
        let start = self.viewport_start();
        let state = self.state_mut();
        let style = state.styles.intern(pen_attrs);
        blank_lines_range(
            &mut state.lines,
            start,
            y,
            &state.text,
            state.offset,
            &mut state.styles,
            pen_attrs,
            style,
            cols,
            selective,
        );
        // Blank the cursor line from column 0 through the cursor.
        let y = state.cursor.y;
        let cells =
            coerce_cells(&mut state.lines, &state.text, state.offset, y);
        cells.wrapped = false;
        let blank = blank_cell(&mut state.styles, pen_attrs, true);
        // Erase through the cursor against the full line width.
        let end = (x + 1).min(cols);
        erase_full(cells, 0, end, selective, &blank);
    }

    /// ED=3: erase the scrollback (the saved lines above the viewport).
    pub(crate) fn erase_scrollback(&mut self) {
        self.bump_content();
        // ED=3 erases the scrollback (saved lines above the viewport), not
        // the lines above the cursor. The alt screen has no scrollback.
        let viewport_start = self.viewport_base();
        if viewport_start > 0 {
            self.lines.drain(..viewport_start);
            self.cursor.y = self.cursor.y.saturating_sub(viewport_start);
            // The prompt/output/input markers shift the same as the scrollback
            // trim, or vanish when their row was erased.
            self.shift_markers(viewport_start);
            // The erased scrollback likely dropped the last holders of some
            // SGR styles: compact the style table.
            self.sweep_styles();
        }
        // The engine's disk-archived overflow is scrollback too: signal it
        // to drop the archive so the scrollbar/thumb hide.
        self.shared.scrollback_erased = true;
    }

    /// DECALN (`ESC # 8`): fill the visible grid with 'E' for alignment.
    pub(crate) fn alignment_test(&mut self) {
        self.bump_content();
        // DECALN resets the scroll region and margins to the full screen,
        // disables origin mode, and homes the cursor.
        let cols = self.shared.grid.x;
        let rows = if self.is_alt() {
            self.shared.grid.y.max(1)
        } else {
            self.lines.len()
        };
        self.scroll.x = 0;
        self.scroll.y = rows.saturating_sub(1);
        self.reset_left_right_margin();
        self.buf.flags.set(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN, false);
        self.buf.flags.set(TermFlags::ORIGIN, false);
        let text = "E".repeat(cols);
        let attrs = Attrs::DEFAULT;
        let state = self.state_mut();
        let offset = state.offset;
        let (lines, arena, styles) =
            (&mut state.lines, &mut state.text, &mut state.styles);
        for line in lines.iter_mut().take(rows) {
            *line = Line::new();
            line.append_run(
                arena,
                offset,
                styles,
                &text,
                cols as u16,
                attrs,
                None,
                false,
                false,
                None,
                true,
            );
        }
        self.cursor = USizeVec2::ZERO;
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    pub(crate) fn clear_screen(&mut self) {
        self.bump_content();
        let pen_attrs = self.pen_attrs();
        let cols = self.shared.grid.x;
        let style = self.styles.intern(pen_attrs);
        let rows = self.shared.grid.y.max(1);
        // Construct each blank row fresh: a `repeat_n(blank, rows)` would clone
        // one line per row, and the clear+repaint path pays that every frame.
        if self.is_alt() {
            // Clear the fixed grid to blanks, keeping its height.
            self.lines = (0..rows)
                .map(|_| Line::blank_with_style(style, cols))
                .collect();
        } else {
            // ED=2 clears the viewport only, preserving the scrollback above
            // (ED=3 drops history). Reset the last `rows` lines in place, reusing
            // their cluster allocations.
            let start = self.viewport_start();
            let want = start.saturating_add(rows);
            // The rows this adds are the blank itself, so the fill below skips
            // them; one inline cluster each, no allocation.
            while self.lines.len() < want {
                self.lines.push_back(Line::blank_with_style(style, cols));
            }
            blank_rows(&mut self.lines, start, want, style, cols);
            self.lines.truncate(want);
            self.cursor.y = clamp_row(self.cursor.y, self.last_line_index());
        }
        // ED=2 keeps the cursor position (only `CSI 2J` + `CSI H` homes it).
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// DECSED 2: blank every unprotected cell in the viewport, keeping protected
    /// cells (DECSCA), the scrollback, and the grid shape.
    pub(crate) fn clear_screen_selective(&mut self) {
        self.bump_content();
        let pen_attrs = self.pen_attrs();
        let cols = self.shared.grid.x;
        let start = self.viewport_start();
        let state = self.state_mut();
        let style = state.styles.intern(pen_attrs);
        let len = state.lines.len();
        blank_lines_range(
            &mut state.lines,
            start,
            len,
            &state.text,
            state.offset,
            &mut state.styles,
            pen_attrs,
            style,
            cols,
            true,
        );
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// The common il/dl prologue: commit pending wrap, no-op outside the scroll
    /// region in either dimension, and clamp `n` to the region. Returns
    /// `(n, cursor_y, region_bottom)`, or `None` for a no-op.
    fn line_op_region(&mut self, n: usize) -> Option<(usize, usize, usize)> {
        self.bump_content();
        let sb = self.scroll_bounds();
        // il/dl is a no-op outside the region in either dimension, and a no-op
        // must not clear the pending wrap (only the `defer` clears it).
        if self.cursor.y < sb.x
            || self.cursor.y > sb.y
            || self.outside_margins(self.cursor.x)
        {
            return None;
        }
        self.commit_pending_wrap();
        // Clamp to the remaining rows in the region.
        let n = n.min(sb.y.saturating_sub(self.cursor.y) + 1);
        let region_bottom = self.region_bottom();
        Some((n, self.cursor.y, region_bottom))
    }

    /// The common il/dl epilogue: park the cursor on the region's left margin
    /// and break the (now-stale) soft-wrap from the line above.
    fn line_op_finish(&mut self, y: usize) {
        self.cursor.x = self.buf.margin.x;
        self.clear_wrap_above(y);
    }

    pub(crate) fn insert_lines(&mut self, n: usize) {
        let Some((n, y, region_bottom)) = self.line_op_region(n) else {
            return;
        };
        if self.lines.len() > region_bottom
            && self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN)
            && (self.buf.margin.x != 0 || self.buf.margin.y != self.last_col())
        {
            self.insert_lines_margin(n, y, region_bottom);
        } else {
            for _ in 0..n {
                self.lines.insert(y, Line::new());
                let drop = region_bottom + 1;
                if drop < self.lines.len() {
                    self.lines.remove(drop);
                }
            }
        }
        self.line_op_finish(y);
    }

    /// Delete `n` lines at the cursor (DL), filling the region bottom with a blank
    /// so its size stays fixed. In the main screen's auto mode the region bottom
    /// lies past the content, so nothing is appended and the screen shrinks.
    pub(crate) fn delete_lines(&mut self, n: usize) {
        let Some((n, y, region_bottom)) = self.line_op_region(n) else {
            return;
        };
        if self.lines.len() > region_bottom
            && self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN)
            && (self.buf.margin.x != 0 || self.buf.margin.y != self.last_col())
        {
            self.delete_lines_margin(n, y, region_bottom);
        } else {
            for _ in 0..n {
                if y < self.lines.len() {
                    self.lines.remove(y);
                }
                let at = region_bottom.min(self.lines.len());
                self.lines.insert(at, Line::new());
            }
        }
        self.line_op_finish(y);
    }

    /// IL with an active DECSLRM margin: shift only the cells inside
    /// `[margin.x, margin.y]` down `n` rows, leaving the cells outside them (a
    /// vertical split's other pane). Rows `y..y+n` get blank margin cells.
    fn insert_lines_margin(
        &mut self,
        n: usize,
        y: usize,
        region_bottom: usize,
    ) {
        let column: Vec<Vec<Cell>> =
            (y..=region_bottom).map(|r| self.take_margin_cells(r)).collect();
        let blank =
            vec![Cell::null(); self.buf.margin.y - self.buf.margin.x + 1];
        for (i, r) in (y..=region_bottom).enumerate() {
            let new =
                if i >= n { column[i - n].clone() } else { blank.clone() };
            self.write_margin_cells(r, &new);
        }
    }

    /// DL with an active DECSLRM margin: shift only the cells inside the margins
    /// up `n` rows; the bottom `n` rows get blank margin cells.
    fn delete_lines_margin(
        &mut self,
        n: usize,
        y: usize,
        region_bottom: usize,
    ) {
        let column: Vec<Vec<Cell>> =
            (y..=region_bottom).map(|r| self.take_margin_cells(r)).collect();
        let blank =
            vec![Cell::null(); self.buf.margin.y - self.buf.margin.x + 1];
        for (i, r) in (y..=region_bottom).enumerate() {
            let new = if i + n < column.len() {
                column[i + n].clone()
            } else {
                blank.clone()
            };
            self.write_margin_cells(r, &new);
        }
    }

    /// Materialize row `row` and extract its DECSLRM margin slice, clearing any
    /// wide glyph that straddles the boundary first.
    fn take_margin_cells(&mut self, row: usize) -> Vec<Cell> {
        let left = self.buf.margin.x;
        let right = self.buf.margin.y;
        let state = self.state_mut();
        let cells =
            coerce_cells(&mut state.lines, &state.text, state.offset, row);
        cells.extend_nulls(right + 1);
        clear_margin_boundaries(&mut cells.cells, left, right);
        cells.cells[left..=right].to_vec()
    }

    /// Write the DECSLRM margin slice into row `row`, clearing any wide glyph
    /// that straddles the margin boundary first.
    fn write_margin_cells(&mut self, row: usize, slice: &[Cell]) {
        let left = self.buf.margin.x;
        let right = self.buf.margin.y;
        let state = self.state_mut();
        let cells =
            coerce_cells(&mut state.lines, &state.text, state.offset, row);
        cells.extend_nulls(right + 1);
        clear_margin_boundaries(&mut cells.cells, left, right);
        cells.cells[left..=right].copy_from_slice(slice);
    }
}

/// Selectively blank one line: DECSCA-protected cells survive, everything
/// else takes the pen blank.
fn selective_blank_line(
    line: &mut Line,
    text: &[u8],
    offset: usize,
    styles: &mut StyleSet,
    pen_attrs: Attrs,
    blank_line: &Line,
) {
    let cells = line.coerce_cells(text, offset);
    let has_protected = cells.iter().any(|c| c.protected());
    // No protection (or an empty row): a plain full-width blank, since the
    // per-cell loop would leave an empty row and lose the erase background.
    if !has_protected {
        *line = blank_line.clone();
        return;
    }
    let blank = blank_cell(styles, pen_attrs, true);
    for cell in cells.iter_mut() {
        if !cell.protected() {
            *cell = blank;
        }
    }
}

/// Clear a wide glyph straddling a DECSLRM margin boundary, which the
/// margin-restricted IL/DL shift would otherwise split.
const fn clear_margin_boundaries(
    cells: &mut [Cell],
    left: usize,
    right: usize,
) {
    if left > 0 && is_wide_trailer(cells, left) {
        cells[left - 1] = Cell::null();
        cells[left] = Cell::null();
    }
    if right + 1 < cells.len() && is_wide_trailer(cells, right + 1) {
        cells[right] = Cell::null();
        cells[right + 1] = Cell::null();
    }
}

/// Blank the lines in `[start, end)`: a selective clear skips protected
/// cells, a normal erase replaces each line.
fn blank_lines_range(
    lines: &mut VecDeque<Line>,
    start: usize,
    end: usize,
    text: &[u8],
    offset: usize,
    styles: &mut StyleSet,
    pen_attrs: Attrs,
    style: u16,
    cols: usize,
    selective: bool,
) {
    if !selective {
        blank_rows(lines, start, end, style, cols);
        return;
    }
    // Selective erase keeps protected cells, so it needs a template row.
    let blank_line = Line::blank_with_style(style, cols);
    for line in lines.iter_mut().take(end).skip(start) {
        selective_blank_line(
            line,
            text,
            offset,
            styles,
            pen_attrs,
            &blank_line,
        );
    }
}

/// Blank `start..end` in place, reusing each row's allocation. A cleared row
/// stores its full width, so text extraction and the snapshots see spaces.
fn blank_rows(
    lines: &mut VecDeque<Line>,
    start: usize,
    end: usize,
    style: u16,
    cols: usize,
) {
    let Some(skip) =
        lines.range(start..end).position(|line| !line.is_blank(style, cols))
    else {
        return;
    };
    for line in lines.range_mut(start + skip..end) {
        line.reset_to_blank(style, cols);
    }
}
