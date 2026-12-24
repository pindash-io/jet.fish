// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Absolute-line access into the in-memory ring and archive.

use super::*;

impl CellTerm {
    /// Returns the in-memory line for an absolute line index, or `None` when
    /// the line is older than the ring and lives in the disk archive.
    pub(crate) fn line_at(&self, abs: usize) -> Option<&jetfish_line::Line> {
        let db = self.db_count();
        self.0.state.lines.get(abs.checked_sub(db)?)
    }

    /// Returns the visible cells for an absolute line index.
    ///
    /// Fetched from the disk archive when the line is older than
    /// the in-memory ring, else from the grid.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn line_cells_at(&self, abs: usize) -> Materialized {
        match self.line_at(abs) {
            Some(l) => l.visible_cells(&self.0.state.text, self.0.state.offset),
            None => {
                let text = archived_text(self.0.ext.scrollback.archive.db.as_ref(), abs);
                Materialized::from_text(&text)
            }
        }
    }

    /// Returns [`Self::line_cells_at`] reusing the caller's
    /// scratch `out` buffers.
    pub(crate) fn line_cells_into(&self, abs: usize, out: &mut Materialized) {
        match self.line_at(abs) {
            Some(l) => {
                l.visible_cells_into(&self.0.state.text, self.0.state.offset, out);
            }
            None => {
                let text = archived_text(self.0.ext.scrollback.archive.db.as_ref(), abs);
                *out = Materialized::from_text(&text);
            }
        }
    }

    /// Joins the cell text of the logical line containing `abs`, returning
    /// the group's start line and each physical line's char range.
    #[must_use]
    pub fn logical_cells_text(&self, abs: usize) -> (usize, String, Vec<(usize, usize, usize)>) {
        let mut start = abs;
        while start > 0 && self.wrapped_before(start) {
            start -= 1;
        }
        let mut text = String::new();
        let mut offsets = Vec::new();
        let mut line = start;
        while let Some(l) = self.line_at(line) {
            let cells = l.visible_cells(&self.0.state.text, self.0.state.offset);
            let start = text.chars().count();
            text.extend(cells.cells.iter().map(|cell| cell.ch()));
            let end = text.chars().count();
            offsets.push((line, start, end));
            if !l.wrapped() {
                break;
            }
            line += 1;
        }
        (start, text, offsets)
    }

    /// Returns the content hash of an absolute line, for the viewport cache key.
    pub(crate) fn line_content_hash(&self, abs: usize) -> u64 {
        match self.line_at(abs) {
            Some(l) => {
                l.content_hash(&self.0.state.text, self.0.state.offset, &self.0.state.styles)
            }
            None => {
                let text = archived_text(self.0.ext.scrollback.archive.db.as_ref(), abs);
                let mut h = new_hasher();
                text.as_bytes().hash(&mut h);
                h.finish()
            }
        }
    }

    /// Returns `true` if the line before absolute line `abs` soft-wraps into
    /// it.
    pub(crate) fn wrapped_before(&self, abs: usize) -> bool {
        abs.checked_sub(1).and_then(|prev| self.line_at(prev)).is_some_and(|l| l.wrapped())
    }

    /// Returns `true` when `a` and `b` belong to the same soft-wrapped
    /// logical line.
    pub(crate) fn same_logical_line(&self, a: usize, b: usize) -> bool {
        let (lo, hi) = (a.min(b), a.max(b));
        let mut line = hi;
        while line > lo && self.wrapped_before(line) {
            line -= 1;
        }
        line == lo
    }
}

#[cfg(test)]
mod tests {
    use jetfish_geometry::Grid;

    use crate::CellScreen;

    #[test]
    fn line_content_hash_is_style_sensitive_but_append_stable() {
        let mut screen = CellScreen::new(Grid::new(10, 0));
        screen.set_rows(3);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, b"hello\n");
        let plain = screen.lines[0].content_hash(&screen.text, screen.offset, &screen.styles);
        // Appending another line below must not change the first line's hash,
        // the frozen-scrollback property: off-viewport rows stay cached.
        parser.advance(&mut screen, b"world\n");
        assert_eq!(
            plain,
            screen.lines[0].content_hash(&screen.text, screen.offset, &screen.styles)
        );
        // Same text but styled red: the hash must change.
        parser.advance(&mut screen, b"\x1b[H\x1b[31mhello\x1b[0m");
        assert_ne!(
            plain,
            screen.lines[0].content_hash(&screen.text, screen.offset, &screen.styles)
        );
    }
}
