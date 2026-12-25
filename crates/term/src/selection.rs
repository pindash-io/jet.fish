// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Selection hit-testing, copy text, and the hover link.

use super::*;
use crate::layout::viewport::visible_cell_index;

impl Selection for CellTerm {
    fn semantic_word_bounds(&self, col: u16, abs_line: usize) -> Option<(u16, u16)> {
        let db = self.db_count();
        if abs_line < db {
            let text = archived_text(self.0.ext.scrollback.archive.db.as_ref(), abs_line);
            let (l, r) = jetfish_protocol::semantic_word_bounds(&text, col as usize);
            return Some((l as u16, r as u16));
        }
        let (l, r) = self.0.state.semantic_word_bounds(col as usize, abs_line - db);
        Some((l as u16, r as u16))
    }

    /// Returns the triple-click logical-line bounds, including soft-wrapped
    /// continuations.
    fn semantic_line_bounds(&self, abs_line: usize) -> (usize, usize) {
        let db = self.db_count();
        if abs_line < db {
            return (abs_line, abs_line + 1);
        }
        let (start, end) = self.0.state.semantic_line_bounds(abs_line - db);
        (db + start, db + end)
    }

    /// Returns the copy-on-select text between two absolute cells. Coordinates
    /// are in the combined line space, in-memory + disk archive;
    /// `line_cells_at` pulls archived lines from the db.
    fn selection_text(&self, anchor: CellPoint, active: CellPoint) -> String {
        let (s, e) = if anchor <= active { (anchor, active) } else { (active, anchor) };
        let mut out = String::new();
        for abs in s.line..=e.line {
            let cells = self.line_cells_at(abs);
            if abs != s.line && !self.wrapped_before(abs) {
                out.push('\n');
            }
            let c0 = if abs == s.line { s.col as usize } else { 0 };
            let c1 = if abs == e.line { e.col as usize + 1 } else { usize::MAX };
            cells.push_range(c0, c1, &mut out);
        }
        out
    }

    /// Returns the rectangular, `Alt+drag` copy between two absolute
    /// cells, in combined space.
    fn selection_text_rectangle(&self, anchor: CellPoint, active: CellPoint) -> String {
        let top = anchor.line.min(active.line);
        let bottom = anchor.line.max(active.line);
        let left = anchor.col.min(active.col) as usize;
        let right = anchor.col.max(active.col) as usize;
        let mut out = String::new();
        for abs in top..=bottom {
            if abs != top {
                out.push('\n');
            }
            self.line_cells_at(abs).push_range(left, right + 1, &mut out);
        }
        out
    }

    /// Returns the most recent command's output, `OSC 133` `C`-to-`A`.
    fn command_output_text(&self) -> Option<String> {
        self.0.state.command_output_text()
    }

    /// Returns the most recent command the user typed, `OSC 133` `B`-to-`C`.
    fn command_text(&self) -> Option<String> {
        self.0.state.command_text()
    }

    /// `OSC 8` hyperlink under a surface-local coordinate.
    fn hyperlink_at(
        &self,
        local_x: f32,
        local_y: f32,
        scroll_px: f32,
    ) -> Option<(String, Option<String>)> {
        let cell_size = self.0.cell_size();
        let cw = cell_size.x.max(1.0);
        let ch = cell_size.y.max(1.0);
        // The sub-cell scroll shifts the glyphs down; the click row must shift
        // back.
        let frac = scroll_px.rem_euclid(ch);
        let col = (local_x / cw).floor().max(0.0) as usize;
        let row = ((local_y - frac) / ch).floor().max(0.0) as usize;
        self.hyperlink_cell_at(self.viewport_start_line(scroll_px) + row, col)
    }

    /// `OSC 8` hyperlink at an absolute line and cell column.
    fn hyperlink_cell_at(&self, abs_line: usize, col: usize) -> Option<(String, Option<String>)> {
        // Archived rows map to `None` here; links are trimmed with the
        // archived text.
        let line = self.line_at(abs_line)?;
        if let Some(h) = line.hyperlink_at(col) {
            return Some((h.uri.to_string(), h.id.as_deref().map(str::to_string)));
        }
        // Fall back to plain-text URL detection on the joined logical line.
        let cells = self.line_cells_at(abs_line);
        let grid_width: usize = cells.cells.iter().map(|c| c.width() as usize).sum();
        if col >= grid_width {
            return None;
        }
        let (_, text, offsets) = self.logical_cells_text(abs_line);
        let line_start = offsets.iter().find(|(a, _, _)| *a == abs_line).map_or(0, |(_, s, _)| *s);
        // `url_at` wants a char index; the joined text is one char per cell
        // entry, so map the grid column through any wide glyphs first.
        let cell_idx = visible_cell_index(&cells.cells, col);
        let char_idx = line_start + cell_idx;
        let detected = url_at(&text, char_idx);
        log::debug!(target:
            "hover",
            "detect abs={abs_line} col={col} -> cell_idx={cell_idx} char_idx={char_idx} url={:?}",
            detected.map(|(_, _, u)| u),
        );
        let (_, _, url) = detected?;
        Some((url.to_string(), None))
    }
}
