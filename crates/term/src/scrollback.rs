// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Scrollback trimming, archive and line retrieval.

use super::*;

impl CellTerm {
    /// Trims the ring to the scrollback limit after the final drain
    /// and incrementally inside a large burst.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn trim_and_archive(&mut self, compact: bool) {
        if self.0.state.shared.scrollback_erased {
            self.0.state.shared.scrollback_erased = false;
            self.0.ext.scrollback.archive.clear();
            self.0.ext.clear_layout_cache();
            self.0.ext.clear_line_glyphs();
        }
        let scrollback_limit = self.0.ext.scrollback.limit;
        let grid = self.0.grid();
        // Batch the trim by at most one screenful: the ring re-anchor and arena
        // rebuild run once per viewport, not per line.
        let batch = (grid.y as usize).min(jetfish_globals::SCROLLBACK_TRIM_BATCH);
        // Don't touch the disk, or create the db file unless the ring
        // actually overflows the in-memory limit.
        let keep = (grid.y as usize).max(1).saturating_add(scrollback_limit);
        if self.0.state.lines.len() <= keep.saturating_add(batch) {
            return;
        }
        let need_text = self.0.ext.scrollback.archive.has_headroom();
        let limit = self.0.ext.scrollback.archive.disk_limit;
        // Lazily open the archive on first overflow.
        if self.0.ext.scrollback.archive.db.is_none() {
            self.0.ext.scrollback.archive.db =
                jetfish_scrollback::ScrollbackLog::open_unique().ok();
        }
        let Some(db) = self.0.ext.scrollback.archive.db.as_mut() else {
            // Can't archive: still trim, dropping the overflow lines.
            self.0.state.trim_impl(scrollback_limit, compact, false, batch, |_| {});
            return;
        };
        // Stream the trimmed lines into the archive, no intermediate `String`
        // buffer.
        let appended =
            db.append_lines_stream(&mut self.0.ext.scrollback.archive.line_count, limit, |emit| {
                self.0.state.trim_impl(scrollback_limit, compact, need_text, batch, emit);
            });
        if appended.is_ok_and(|n| n > 0) {
            self.0.ext.clear_layout_cache();
        }
    }

    /// Returns the number of disk-archived scrollback lines ahead
    /// of the in-memory lines, `0` in the alternate screen.
    pub(crate) fn db_count(&self) -> usize {
        if self.0.state.is_alt() {
            0
        } else {
            self.0.ext.scrollback.archive.line_count.max(0) as usize
        }
    }

    /// Returns the scrollable line count used by layout, scrollbar, and
    /// selection hit-testing. Trailing blanks are trimmed, but never the
    /// cursor's row or the one below it.
    pub(crate) fn scroll_line_count(&self) -> usize {
        if self.0.state.is_alt() || self.0.ext.resize.saw_sync || self.0.ext.resize.post_tui {
            self.0.state.line_count()
        } else {
            let content = self.0.state.content_line_count();
            let cursor = self.0.state.cursor_row();
            let keep = if cursor < content {
                (cursor + 2).min(self.0.state.line_count())
            } else {
                (cursor + 1).min(self.0.state.line_count())
            };
            content.max(keep)
        }
    }
}

/// Fetches an archived scrollback line, older than the in-memory ring as text.
pub(crate) fn archived_text(db: Option<&jetfish_scrollback::ScrollbackLog>, abs: usize) -> String {
    db.and_then(|db| db.fetch_line(abs as i64)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_line_count_keeps_one_blank_below_a_content_cursor() {
        // `Ctrl+U` kills the wrapped tail: the cursor moves up onto content and the
        // cleared row below becomes a trailing blank. The scrollable count must
        // keep that one blank so the view doesn't scroll back a row as the line
        // clears.
        let (mut term, _tx) = bench_term();
        let p = &mut term.0.parser;
        let s = &mut term.0.state;
        p.advance(s, b"a\nb\nc\nd\ne");
        p.advance(s, b"\x1b[A\x1b[J");
        s.flush();
        assert_eq!(s.content_line_count(), 4, "rows 0..3 are content");
        assert_eq!(term.scroll_line_count(), 5, "keeps the cleared row below");
    }
}
