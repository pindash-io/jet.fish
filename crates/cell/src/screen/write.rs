// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The streaming write path: printable text → cell runs. The `cat` hot path;
//! stays clustered until a mid-line edit forces materialization.

use std::sync::Arc;

use compact_str::CompactString;

use vtty::TermFlags;

use jetfish_command::Hyperlink;
use jetfish_protocol::Attrs;

use super::{CellScreen, CellState, Flags};
use super::{coerce_cells, cur_line_at};
use crate::line::{Cell, CellWrite, Line, StyleSet};
use crate::line::{prefix_fitting, prefix_fitting_from_widths};

impl CellScreen {
    #[inline]
    pub(crate) fn cur_line(&mut self) -> &mut Line {
        // Defensive: aggressive cursor movement (nvim's startup) can leave
        // `cursor.y` past the last line; pad on access instead of panicking.
        // The hot path checks the length once and indexes directly.
        let y = self.cursor.y;
        if y < self.lines.len() {
            return &mut self.lines[y];
        }
        while self.lines.len() <= y {
            self.lines.push_back(Line::new());
        }
        &mut self.lines[y]
    }

    /// Flush the buffered print run to the current line as one cluster.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub fn flush(&mut self) {
        // Empty-pending must not pay the take/replace round-trip, and must not
        // reset `grapheme_open`: REP leaves it open after its own flush, and a
        // redundant close here would make the next mark attach at instead of
        // before (the `Perform` shim closes for controls).
        if self.pending.is_empty() {
            return;
        }
        #[cfg(debug_assertions)]
        self.pending.debug_assert_valid();
        self.close_grapheme();
        let mut run = self.pending.take();
        self.bump_content();
        let ascii = run.ascii;
        // Printable ASCII is one cell per byte, and the `ASCII` flag is kept
        // incrementally, so the writer below needs no per-byte scan.
        if ascii {
            self.put_ascii_run(run.text.as_bytes());
        } else if run.dfa {
            // Sequence-aware widths (VS16 / ZWJ / ri / keycap / tag merge
            // into the base; a lone width-0 mark is 1 cell). The DFA path is
            // rare, so the UTF-8 re-decode from `run.text` is acceptable here
            // (the simple path above already reuses stored widths).
            let widths = vtty_width::cell_widths(&run.text);
            let mut text = String::with_capacity(run.text.len());
            let mut text_widths: Vec<u8> = Vec::with_capacity(run.text.len());
            let mut width = 0_usize;
            let mut last_base: Option<char> = None;
            for (c, &w) in run.text.chars().zip(widths.iter()) {
                if w > 0 {
                    text.push(c);
                    text_widths.push(w as u8);
                    width += w;
                    last_base = Some(c);
                } else if vtty_width::cell_width(c).is_some()
                    && !text.is_empty()
                {
                    // Zero-width combining mark (U+0301) or ZWJ: attach to the
                    // preceding base (UAX #29 GB9). A ZWJ/VS after a non-emoji
                    // base is a stray (the DFA rejects it).
                    // onto a later base in the same run.
                    let stray = last_base
                        .is_some_and(|b| vtty_width::mark_is_stray(c, b));
                    if !stray {
                        text.push(c);
                        text_widths.push(0);
                    }
                }
                // Elide control chars (cell_width == None).
            }
            if !text.is_empty() {
                // Trailing 0-width marks after a space need per-char processing
                // only from the second mark (the space + mark + mark promotion);
                // a single mark folds in through the bulk `put_run` (seed-30).
                let trimmed = text.trim_end_matches(|c| {
                    vtty_width::cell_width(c) == Some(0)
                });
                let marks = &text[trimmed.len()..];
                if trimmed.len() < text.len()
                    && trimmed.ends_with(' ')
                    && marks.chars().count() >= 2
                {
                    let trimmed_chars = trimmed.chars().count();
                    let marks = marks.to_string();
                    self.put_run(
                        trimmed,
                        width,
                        Some(&text_widths[..trimmed_chars]),
                        true,
                    );
                    for m in marks.chars() {
                        vtty::Perform::print(self, m);
                    }
                } else {
                    self.put_run(&text, width, Some(&text_widths), true);
                }
            }
        } else {
            // Simple run (no emoji/keycap/ri/tag/Jamo sequence, no VS16/VS15/
            // ZWJ, no space+mark+mark promotion): the widths are the
            // intrinsic single-char widths, so the read path derives them:
            // don't store the per-char array.
            let width = run.width;
            if width > 0 {
                // A pure width-2 run (CJK/emoji) appends directly, skipping
                // `append_run`'s mark/ZWJ machinery.
                let direct = run.widths.iter().all(|&w| w == 2)
                    && self.put_wide_run(&run.text, width as u16);
                if !direct {
                    self.put_run(&run.text, width, Some(&run.widths), false);
                }
            }
        }
        // Reuse the emptied run's buffers across flushes. The run is vacuously
        // all-ASCII until a non-ASCII char is pushed, so reset the flag here.
        run.text.clear();
        run.widths.clear();
        run.width = 0;
        run.dfa = false;
        run.ascii = true;
        self.pending = run;
    }

    /// The exclusive wrap column: the DECSLRM right margin + 1 when `col` is
    /// at or left of it, else the screen edge.
    #[inline]
    fn right_limit(&self, col: usize) -> usize {
        if col <= self.buf.margin.y {
            self.buf.margin.y + 1
        } else {
            self.shared.grid.x
        }
    }

    /// Whether autowrap is active at `row`. OSC 133 prompt rows clip at the
    /// right margin instead of wrapping: a too-long cwd is cut, never pushed
    /// onto the next line, which would move the prompt's second line down.
    /// Fish prints the title one row below the marker, so both clip.
    #[inline]
    pub(crate) fn autowrap_at(&self, row: usize) -> bool {
        self.buf.flags.contains(TermFlags::WRAPAROUND)
            && self
                .prompt_start_row
                .is_none_or(|p| row != p && row != p.saturating_add(1))
    }

    /// Advance the cursor `written` cells and apply the right-margin rule:
    /// DECAWM keeps the cursor on the last column and sets the pending-wrap
    /// flag; without DECAWM (or on a prompt row) the cursor clamps there and
    /// the flag stays clear.
    #[inline]
    fn advance_cursor(&mut self, written: usize, right_limit: usize) {
        let start_x = self.cursor.x;
        let row = self.cursor.y;
        self.cursor.x += written;
        if self.autowrap_at(row) {
            let wrap = self.cursor.x >= right_limit;
            self.scratch.set(Flags::WRAP_PENDING, wrap);
            if wrap {
                // The cursor does not leave the right margin; the pending-
                // wrap flag alone triggers the next wrap.
                self.cursor.x = right_limit - 1;
            }
        } else {
            // DECAWM reset (or the prompt's first line): the cursor never
            // leaves the right margin: the overflow clips.
            self.cursor.x = self.cursor.x.min(right_limit - 1);
            self.scratch.set(Flags::WRAP_PENDING, false);
        }
        if !self.buf.images.is_empty() {
            let cell = self.shared.cell.as_vec2();
            erase_sixel_overlap(&mut self.buf, cell, start_x, row, written);
        }
    }

    /// The collapsed width of the leading ZWJ-family continuation in `text`, or
    /// 0 when the run starts fresh. The cached `ZWJ_OPEN` flag can disagree with
    /// the line, so this rechecks the actual trailing ZWJ: the single source of
    /// truth for the merge decision.
    #[inline]
    fn zwj_merge_cells(&self, text: &str, x: usize) -> usize {
        if !self.zwj_open()
            || !self.lines[self.cursor.y].ends_with_zwj_at(
                &self.text,
                self.offset,
                x,
            )
        {
            return 0;
        }
        let Some(first) = text.chars().next() else {
            return 0;
        };
        if !vtty_width::is_zwj_target(first) {
            return 0;
        }
        // The whole continuation prefix merges: the first char plus its
        // trailing 0-width selectors. The DFA's first width already folds
        // them into the base, so read only the first entry.
        vtty_width::cell_widths(text).first().copied().unwrap_or(0)
    }

    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn put_run(
        &mut self,
        text: &str,
        width: usize,
        widths: Option<&[u8]>,
        dfa: bool,
    ) {
        if self.materialize_placeholder_if(text) {
            // The U=1 grid is consumed by the image: write blanks that keep
            // the background (a transparent image blends against it) but clear
            // the fg/underline (the id encoding) so the U+10EEEE tofu doesn't
            // render.
            let blanks = " ".repeat(width);
            let attrs = self
                .pen_attrs()
                .with_fg(Attrs::DEFAULT.fg())
                .with_underline_color(None);
            let right_limit = self.right_limit(self.cursor.x);
            let written =
                self.write_at_cursor(&blanks, width, attrs, false, None, dfa);
            self.advance_cursor(written, right_limit);
            return;
        }
        let attrs = self.pen_attrs();
        let mut rest = text;
        let mut rest_width = width;
        // Per-char DFA widths, parallel to `text.chars()`. The caller passes them
        // when it has them (the flush path), else compute once and reuse across
        // wrap splits, which would otherwise be O(n²) on a long line. `char_off`
        // tracks consumed chars so `rest` can index them.
        let mut width_cache: Option<Vec<u8>> = None;
        let mut char_off = 0_usize;
        // An open trailing ZWJ makes the run's first char a 0-cell continuation
        // merged into the previous grapheme. Those cells must not count toward
        // the wrap split, or a REP'd family at the right margin over-counts
        // (the 78 B).
        let merge_x = self.cursor.x;
        let mut merge_cells = self.zwj_merge_cells(text, merge_x);

        while rest_width > 0 {
            if self.scratch.contains(Flags::WRAP_PENDING)
                && self.autowrap_at(self.cursor.y)
            {
                self.wrap_newline();
            }
            let right_limit = self.right_limit(self.cursor.x);
            let avail = right_limit.saturating_sub(self.cursor.x);
            // Wrap uses the DFA width (a 0-cell ZWJ continuation still
            // occupies its DFA width for the autowrap decision), while the
            // cursor advance uses the collapsed width below.
            let eff = rest_width;
            if eff <= avail {
                let written = match widths {
                    Some(w) => self.write_at_cursor(
                        rest,
                        rest_width,
                        attrs,
                        false,
                        Some(&w[char_off..]),
                        dfa,
                    ),
                    None => self.write_at_cursor(
                        rest, rest_width, attrs, false, None, dfa,
                    ),
                };
                self.advance_cursor(written, right_limit);
                return;
            }
            // Overflowing with a 0-cell first char (a trailing ZWJ's target):
            // write it alone so `write_at_cursor` merges it into the family
            // without consuming a cell, then re-split the rest (the 113 B seed-3
            // `👍 ZWJ REP(3)` divergence).
            if merge_cells > 0 {
                let first = rest.chars().next().unwrap_or(' ');
                // The whole continuation prefix merges: the lead plus its trailing
                // 0-width selectors and marks. Absorb them together, or the second
                // family member is written as a fresh 2-cell base and pushes the
                // tail past the grid (seed 72e).
                let mut first_len = first.len_utf8();
                let mut first_chars = 1_usize;
                let widths = vtty_width::cell_widths(rest);
                for ((i, c), &w) in rest.char_indices().zip(widths.iter()) {
                    if i < first_len {
                        continue;
                    }
                    if w == 0 {
                        first_len = i + c.len_utf8();
                        first_chars += 1;
                    } else {
                        break;
                    }
                }
                if self.buf.flags.contains(TermFlags::WRAPAROUND)
                    && merge_cells > avail
                {
                    // Autowrap on: the continuation's DFA width alone overflows, so
                    // `wrap_width(cell, dfa_w)` makes it a fresh base and the marks
                    // follow on the new line, as in the line screen.
                    self.wrap_newline();
                    self.set_zwj_open(false);
                    merge_cells = 0;
                    continue;
                }
                if rest_width > merge_cells {
                    // Fresh cells follow the 0-cell continuation: write it
                    // as a continuation (advancing to the family's grapheme
                    // end), then let the fresh cells wrap.
                    let written = self.write_at_cursor(
                        &rest[..first_len],
                        merge_cells,
                        attrs,
                        true,
                        None,
                        dfa,
                    );
                    self.cursor.x += written;
                    rest = &rest[first_len..];
                    rest_width = rest_width.saturating_sub(merge_cells);
                    merge_cells = 0;
                    char_off += first_chars;
                    continue;
                }
                if self.buf.flags.contains(TermFlags::WRAPAROUND) {
                    // (autowrap on) The continuation is the whole run (only
                    // 0-width marks follow): the wrap breaks the grapheme, so
                    // the continuation becomes a fresh base on the next line
                    // and the trailing marks attach to that fresh base.
                    self.wrap_newline();
                    self.set_zwj_open(false);
                    merge_cells = 0;
                    continue;
                }
                // (autowrap off) The continuation is the whole run: merge it
                // into the family (0 cells): it never wraps. The cursor
                // still clamps to the right margin (DECAWM reset), like the
                // `eff <= avail` path.
                let written = self.write_at_cursor(
                    rest,
                    merge_cells,
                    attrs,
                    true,
                    None,
                    dfa,
                );
                self.cursor.x =
                    self.cursor.x.saturating_add(written).min(right_limit - 1);
                break;
            }
            if self.prompt_start_row.is_some_and(|p| {
                self.cursor.y == p || self.cursor.y == p.saturating_add(1)
            }) {
                // The OSC 133 prompt title (the cwd) clips at the right edge: write
                // the fitting prefix and drop the overflow, so the cwd is cut where
                // the shell re-prints its truncated version.
                self.write_overflow_prefix(rest, rest_width, avail, attrs);
                self.cursor.x = right_limit - 1;
                self.scratch.set(Flags::WRAP_PENDING, false);
                return;
            }
            if !self.autowrap_at(self.cursor.y) {
                // DECAWM reset: chars past the last column overwrite it, so
                // only the final char of the overflow sticks.
                let bytes =
                    self.write_overflow_prefix(rest, rest_width, avail, attrs);
                if bytes < rest.len() {
                    // The last single-cell char of the overflow (the run past
                    // the fitting prefix) overwrites the rightmost column;
                    // wide chars and trailing selectors are dropped, but a
                    // trailing ZWJ/combining mark still attaches.
                    if let Some(last) = overflow_last_cell(&rest[bytes..]) {
                        self.cursor.x = right_limit - 1;
                        self.write_at_cursor(
                            &last, 1, attrs, false, None, dfa,
                        );
                    }
                }
                self.cursor.x = right_limit - 1;
                self.scratch.set(Flags::WRAP_PENDING, false);
                return;
            }
            // Split the run at the wrap column. ASCII fast path: when the
            // remaining byte count equals the remaining cell count, every
            // char is one cell: split on bytes, no per-char width lookup.
            if rest.len() == rest_width {
                let bytes = avail.min(rest.len());
                self.write_at_cursor(
                    &rest[..bytes],
                    bytes,
                    attrs,
                    false,
                    None,
                    dfa,
                );
                self.wrap_newline();
                rest = &rest[bytes..];
                rest_width -= bytes;
                continue;
            }
            let cached: &[u8] = match widths {
                Some(w) => w,
                None => width_cache.get_or_insert_with(|| {
                    vtty_width::cell_widths(text)
                        .into_iter()
                        .map(|w| w as u8)
                        .collect()
                }),
            };
            let (bytes, cells, n) =
                prefix_fitting_from_widths(rest, &cached[char_off..], avail);
            if bytes == 0 {
                // A single char is wider than the remaining cells (wide char
                // at the last column): move to a fresh line.
                self.wrap_newline();
                continue;
            }
            self.write_at_cursor(
                &rest[..bytes],
                cells,
                attrs,
                false,
                Some(&cached[char_off..char_off + n]),
                dfa,
            );
            self.wrap_newline();
            rest = &rest[bytes..];
            rest_width -= cells;
            char_off += n;
        }
    }

    /// Single-ASCII-byte fast path (the `CSI r;c H <char>` / random-access
    /// overwrite shape). Handles the clean mid-line overwrite and the append;
    /// returns `false` for the rare shapes so the run writer retries with its
    /// full gates.
    #[inline]
    fn put_ascii_byte(&mut self, byte: u8) -> bool {
        let attrs = self.pen_attrs();
        let hyperlink = self.pen_hyperlink.clone();
        let x = self.cursor.x;
        let protected = self.decsdca > 0;
        if self.zwj_open()
            || self.buf.flags.contains(TermFlags::INSERT)
            || protected
            || !self.autowrap_at(self.cursor.y)
            || self.scratch.contains(Flags::WRAP_PENDING)
        {
            return false;
        }
        let right_limit = self.right_limit(x);
        if x >= right_limit {
            return false;
        }
        let cell =
            (!self.buf.images.is_empty()).then(|| self.shared.cell.as_vec2());

        let state = self.state_mut();
        let y = state.cursor.y;
        let line = cur_line_at(&mut state.lines, y);
        let tail_clean = line.tail_clean_for_ascii();
        // A Cells line is a fixed grid: any `x < len` is a clean overwrite
        // (no trailing blanks to truncate).
        let clean_overwrite =
            (tail_clean || matches!(line, Line::Cells(_))) && x < line.len();
        if clean_overwrite {
            line.set_ascii_cell(
                &state.text,
                state.offset,
                &mut state.styles,
                x,
                byte,
                attrs,
                hyperlink,
                protected,
            );
            state.scratch.set(Flags::ZWJ_OPEN, false);
            state.advance_ascii_fast(1, right_limit, cell, x, y);
            return true;
        }
        let appendable = if tail_clean {
            x >= line.len()
        } else {
            line.truncate_trailing_blanks();
            x >= line.len() && !line.ends_with_zwj(&state.text, state.offset)
        };
        if appendable {
            line.pad_to(x);
            let written = line.append_ascii_run(
                &mut state.text,
                state.offset,
                &mut state.styles,
                &[byte],
                1,
                attrs,
                hyperlink,
            ) as usize;
            let spilled = line.clusters_spilled();
            state.scratch.set(
                Flags::NEEDS_FREEZE,
                state.scratch.contains(Flags::NEEDS_FREEZE) || spilled,
            );
            state.advance_ascii_fast(written, right_limit, cell, x, y);
            return true;
        }
        false
    }

    /// Append a standalone width-2 run (CJK/emoji) directly, skipping the
    /// pending buffer and `append_run`'s mark/ZWJ machinery. Returns `false`
    /// to fall back to the run writer.
    #[inline]
    fn put_wide_run(&mut self, text: &str, width: u16) -> bool {
        if self.zwj_open()
            || self.buf.flags.contains(TermFlags::INSERT)
            || self.decsdca > 0
            || !self.autowrap_at(self.cursor.y)
            || self.scratch.contains(Flags::WRAP_PENDING)
        {
            return false;
        }
        let x = self.cursor.x;
        let right_limit = self.right_limit(x);
        if x + width as usize > right_limit {
            return false;
        }
        let attrs = self.pen_attrs();
        let hyperlink = self.pen_hyperlink.clone();
        let cell =
            (!self.buf.images.is_empty()).then(|| self.shared.cell.as_vec2());

        let state = self.state_mut();
        let y = state.cursor.y;
        let line = cur_line_at(&mut state.lines, y);
        line.truncate_trailing_blanks();
        if x < line.len() || line.ends_with_zwj(&state.text, state.offset) {
            return false;
        }
        line.pad_to(x);
        let written = line.append_wide_run(
            &mut state.text,
            state.offset,
            &mut state.styles,
            text,
            width,
            attrs,
            hyperlink,
        ) as usize;
        let spilled = line.clusters_spilled();
        state.scratch.set(
            Flags::NEEDS_FREEZE,
            state.scratch.contains(Flags::NEEDS_FREEZE) || spilled,
        );
        state.advance_ascii_fast(written, right_limit, cell, x, y);
        true
    }

    /// Pure-ASCII bulk append: one cell per byte, no ZWJ/VS/combining, so the
    /// emoji machinery in [`Self::put_run`] is pure overhead. A mid-line
    /// overwrite, IRM, protected cells, DECAWM off, or an open/trailing ZWJ
    /// falls back to [`Self::put_run`].
    #[inline]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn put_ascii_run(&mut self, bytes: &[u8]) {
        debug_assert!(bytes.is_ascii(), "print run must be ASCII");
        if bytes.len() == 1 && self.put_ascii_byte(bytes[0]) {
            return;
        }
        let attrs = self.pen_attrs();
        let hyperlink = self.pen_hyperlink.clone();
        let x = self.cursor.x;
        let cell =
            (!self.buf.images.is_empty()).then(|| self.shared.cell.as_vec2());
        let zwj_open = self.zwj_open();
        let insert_mode = self.buf.flags.contains(TermFlags::INSERT);
        let protected = self.decsdca > 0;
        let autowrap = self.autowrap_at(self.cursor.y);
        let wrap_pending = self.scratch.contains(Flags::WRAP_PENDING);
        let right_limit = self.right_limit(x);
        let avail = right_limit.saturating_sub(x);
        // The line-independent half of the append gate. Anything that breaks
        // the fast-path assumptions falls back to the general writer.
        if zwj_open || insert_mode || protected || !autowrap {
            let text = std::str::from_utf8(bytes).expect("ASCII");
            self.put_run(text, bytes.len(), None, true);
            return;
        }
        // No-wrap fast path (the streaming `cat` hot path): the cursor is
        // past the line end and the run fits: fetch the line once, append
        // straight into it, and advance the cursor inline (no second
        // `cur_line()`/`state_mut()` round-trip).
        if !wrap_pending && bytes.len() <= avail {
            let state = self.state_mut();
            let y = state.cursor.y;
            let line = cur_line_at(&mut state.lines, y);
            // One tail-class check serves both the mid-line overwrite and
            // the append gate below (the hot path otherwise calls it twice).
            let tail_clean = line.tail_clean_for_ascii();
            // Clean-tail mid-line overwrite first (the repaint case): no
            // trailing blanks, so `x < len` is a true mid-line edit: skip
            // the append gate entirely.
            if tail_clean && x < line.len() {
                state.put_ascii_midline_fast(
                    x,
                    y,
                    bytes,
                    attrs,
                    hyperlink,
                    protected,
                    right_limit,
                    cell,
                );
                return;
            }
            // A non-blank, all-ASCII tail means no trailing blanks and no
            // open ZWJ, so the mutating truncate + ZWJ scan can be skipped.
            let appendable = if tail_clean {
                x >= line.len()
            } else {
                line.truncate_trailing_blanks();
                x >= line.len()
                    && !line.ends_with_zwj(&state.text, state.offset)
            };
            if appendable {
                line.pad_to(x);
                let written = line.append_ascii_run(
                    &mut state.text,
                    state.offset,
                    &mut state.styles,
                    bytes,
                    bytes.len() as u16,
                    attrs,
                    hyperlink,
                ) as usize;
                let spilled = line.clusters_spilled();
                state.scratch.set(
                    Flags::NEEDS_FREEZE,
                    state.scratch.contains(Flags::NEEDS_FREEZE) || spilled,
                );
                state.advance_ascii_fast(written, right_limit, cell, x, y);
                return;
            }
            // Mid-line overwrite (the cursor is inside the line): the run
            // already fits with no pending wrap, so `put_run`'s ZWJ-merge +
            // wrap loop is pure overhead: write mid-line directly.
            if x < line.len() {
                state.put_ascii_midline_fast(
                    x,
                    y,
                    bytes,
                    attrs,
                    hyperlink,
                    protected,
                    right_limit,
                    cell,
                );
                return;
            }
            // Cursor at/past the end with a trailing ZWJ on the line: rare,
            // keep the general append path.
            let text = std::str::from_utf8(bytes).expect("ASCII");
            self.put_run(text, bytes.len(), None, true);
            return;
        }
        // Wrap path: still requires the cursor at/past the line end and no
        // open ZWJ tail (a mid-line overwrite goes through the general writer).
        {
            let line = &self.lines[self.cursor.y];
            if x < line.len() || line.ends_with_zwj(&self.text, self.offset) {
                let text = std::str::from_utf8(bytes).expect("ASCII");
                self.put_run(text, bytes.len(), None, true);
                return;
            }
        }
        let mut rest = bytes;
        let mut rest_width = bytes.len();
        while rest_width > 0 {
            if self.scratch.contains(Flags::WRAP_PENDING)
                && self.buf.flags.contains(TermFlags::WRAPAROUND)
            {
                self.wrap_newline();
            }
            // Recompute the limit per iteration: `wrap_newline` moved the
            // cursor (the DECSLRM region depends on the current column).
            let right_limit = self.right_limit(self.cursor.x);
            let avail = right_limit.saturating_sub(self.cursor.x);
            if rest_width <= avail {
                let written = self.append_ascii_at_cursor(
                    rest, rest_width, attrs, hyperlink,
                );
                self.advance_cursor(written, right_limit);
                return;
            }
            // Overflow: ASCII is one cell per byte, so split on bytes (the
            // general path's `rest.len() == rest_width` branch).
            let n = avail.min(rest.len());
            self.append_ascii_at_cursor(
                &rest[..n],
                n,
                attrs,
                hyperlink.clone(),
            );
            self.wrap_newline();
            rest = &rest[n..];
            rest_width -= n;
        }
    }

    /// The append half of [`Self::put_ascii_run`]: pad a leading gap, then
    /// bulk-append. A wrap can land the cursor on a non-empty row, and that
    /// mid-line overwrite falls back to [`Self::write_at_cursor`].
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    #[inline]
    pub(crate) fn append_ascii_at_cursor(
        &mut self,
        bytes: &[u8],
        width: usize,
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> usize {
        let x = self.cursor.x;
        let state = self.state_mut();
        let y = state.cursor.y;
        let line = cur_line_at(&mut state.lines, y);
        if !line.tail_clean_for_ascii() {
            line.truncate_trailing_blanks();
        }
        let styles = &mut state.styles;
        if x < line.len() {
            // Mid-line overwrite: the cursor is inside the line's cells, so
            // the append branch cannot apply. Go straight to the per-char
            // writer; `write_at_cursor` would re-read the same line just to
            // reach the same branch.
            return write_mid_line_ascii(
                line,
                &state.text,
                state.offset,
                styles,
                &mut state.scratch,
                x,
                bytes,
                attrs,
                hyperlink,
                state.decsdca > 0,
            );
        }
        line.pad_to(x);
        let written = line.append_ascii_run(
            &mut state.text,
            state.offset,
            styles,
            bytes,
            width as u16,
            attrs,
            hyperlink,
        ) as usize;
        let spilled = line.clusters_spilled();
        state.scratch.set(
            Flags::NEEDS_FREEZE,
            state.scratch.contains(Flags::NEEDS_FREEZE) || spilled,
        );
        written
    }

    /// Write a run at the cursor. The write path has exactly two modes: at
    /// or past the end of the line the append hot path stays clustered, and
    /// mid-line the write coerces to the cell grid once and sets each
    /// grapheme.
    pub(crate) fn write_at_cursor(
        &mut self,
        text: &str,
        width: usize,
        attrs: Attrs,
        advance_cont: bool,
        widths: Option<&[u8]>,
        dfa: bool,
    ) -> usize {
        let x = self.cursor.x;
        let y = self.cursor.y;
        let state = self.state_mut();
        let line = cur_line_at(&mut state.lines, y);
        let at_end = {
            line.truncate_trailing_blanks();
            x >= line.len()
        };
        if !at_end {
            return self.write_mid_line(text, width, attrs, advance_cont);
        }
        // Append hot path: stays clustered (the line was fetched above, so
        // the append body avoids the second `state_mut`/`cur_line_at`).
        let hyperlink = state.pen_hyperlink.clone();
        let protected = state.decsdca > 0;
        let zwj_open = state.scratch.contains(Flags::ZWJ_OPEN);
        let styles = &mut state.styles;
        // The cursor is past the materialized content (a column gap): a plain
        // mark there materializes a space base (the line's `gap_pad > 0`),
        // which does reopen the grapheme.
        let past_content = x > line.len();
        // Protected printing (DECSCA) must land in the cell-grid shape so the
        // per-cell `protected` bit survives; the clustered append path has no
        // place for it.
        if protected {
            line.coerce_to_cells(&state.text, state.offset);
        }
        line.pad_to(x);
        let text_before = state.text.len();
        let written = line.append_run(
            &mut state.text,
            state.offset,
            styles,
            text,
            width as u16,
            attrs,
            hyperlink,
            protected,
            zwj_open,
            widths,
            dfa,
        ) as usize;
        let text_grew = state.text.len() > text_before;
        let spilled = line.clusters_spilled();
        state.scratch.set(Flags::ZWJ_OPEN, text.ends_with('\u{200D}'));
        // A direct mark reopens the grapheme only when it was written and is a
        // selector or a mark past the content: a plain mark has DFA width 1, and
        // a dropped selector does not reopen. A buffered run sets its own flag in
        // `print_char`.
        state.reopen_after_mark(text, width, text_grew, past_content);
        state.scratch.set(
            Flags::NEEDS_FREEZE,
            state.scratch.contains(Flags::NEEDS_FREEZE) || spilled,
        );
        written
    }

    /// Mid-line write: set each grapheme (coerces to the grid once).
    fn write_mid_line(
        &mut self,
        text: &str,
        width: usize,
        attrs: Attrs,
        advance_cont: bool,
    ) -> usize {
        let x = self.cursor.x;
        let hyperlink = self.pen_hyperlink.clone();
        let insert = self.buf.flags.contains(TermFlags::INSERT);
        let cols = self.shared.grid.x;
        let protected = self.decsdca > 0;
        // Zero-width attachment: with a pending wrap the cursor is still on the
        // rightmost char, else the mark attaches to the cell before it.
        // `grapheme_open` takes the left cell only when the cursor is not pinned.
        let prefer_before = self.grapheme_open()
            && !self.scratch.contains(Flags::WRAP_PENDING);
        let zwj_open = self.zwj_open();
        let state = self.state_mut();
        let y = state.cursor.y;
        let line = cur_line_at(&mut state.lines, y);
        let styles = &mut state.styles;
        if protected {
            line.coerce_to_cells(&state.text, state.offset);
        }
        if insert {
            // IRM (CSI 4h): insert `width` blank cells at the cursor, shifting
            // the tail right, before writing the run.
            let cells = line.coerce_cells(&state.text, state.offset);
            for _ in 0..width {
                cells.insert(x, Cell::null());
            }
            cells.truncate(cols);
        }
        // Pure-ASCII mid-line overwrite fast path (nvim/telescope redraws and
        // the per-cell truecolor benchmark): every byte is one cell with no
        // ZWJ/VS/combining, so the sequence-aware width machinery, and its
        // per-run `cell_widths` Vec is pure overhead.
        if text.is_ascii() {
            let mut col = x;
            for &b in text.as_bytes() {
                line.set_cell(
                    &mut state.text,
                    state.offset,
                    styles,
                    CellWrite {
                        x: col,
                        ch: b as char,
                        combining: None,
                        width: 1,
                        attrs,
                        hyperlink: hyperlink.clone(),
                        protected,
                        prefer_before,
                    },
                );
                col += 1;
            }
            // ASCII never ends with an open ZWJ.
            state.scratch.set(Flags::ZWJ_OPEN, false);
            return col - x;
        }
        {
            write_mid_line_run(
                line,
                &mut state.text,
                state.offset,
                styles,
                &mut state.scratch,
                x,
                text,
                attrs,
                hyperlink,
                protected,
                prefer_before,
                zwj_open,
                advance_cont,
            )
        }
    }

    /// Whether a direct VS16 on the rightmost column must be dropped: a
    /// width-1 VS target with autowrap off would widen past the right margin.
    /// An already-wide base (width 2) attaches normally.
    pub(crate) fn vs16_drops_at_rightmost(&mut self) -> bool {
        if self.buf.flags.contains(TermFlags::WRAPAROUND) {
            return false;
        }
        let x = self.cursor.x;
        if x != self.last_col() {
            return false;
        }
        let state = self.state_mut();
        let y = state.cursor.y;
        let cells =
            coerce_cells(&mut state.lines, &state.text, state.offset, y);
        cells.get(x).is_some_and(vs16_widenable)
    }

    /// VS16 on a base at the rightmost column: the widened grapheme no longer
    /// fits, so rewrap it as the buffered `put_run` does (remove the base, move
    /// to the next line, re-write it), and the VS16 write that follows attaches
    /// there. Returns whether it rewrapped.
    pub(crate) fn rewrap_vs16_base(&mut self) -> bool {
        let x = self.cursor.x;
        if x != self.last_col() {
            return false;
        }
        let (base_ch, base_attrs) = {
            let state = self.state_mut();
            let y = state.cursor.y;
            let cells =
                coerce_cells(&mut state.lines, &state.text, state.offset, y);
            let Some(cell) = cells.get(x) else {
                return false;
            };
            if !vs16_widenable(cell) {
                return false;
            }
            (cell.ch(), cell.attrs(&state.styles))
        };
        // Remove the base from the rightmost cell, wrap, re-write it on the
        // new line.
        self.erase_line_range(x, x + 1, false, false);
        self.wrap_newline();
        let mut buf = [0_u8; 4];
        let encoded = base_ch.encode_utf8(&mut buf);
        self.write_at_cursor(encoded, 1, base_attrs, false, None, true);
        // `write_at_cursor` does not advance the cursor; park it past the
        // re-written base so the VS16 write attaches to the base (col 0) and
        // the widening advances to col 2.
        self.cursor.x = 1;
        true
    }

    /// Write the fitting prefix of an overflowing run (up to `avail` cells)
    /// and return the bytes written. ASCII splits on bytes (one cell each);
    /// a non-ASCII run measures the prefix by display width.
    fn write_overflow_prefix(
        &mut self,
        rest: &str,
        rest_width: usize,
        avail: usize,
        attrs: Attrs,
    ) -> usize {
        let bytes = if rest.len() == rest_width {
            avail.min(rest.len())
        } else {
            prefix_fitting(rest, avail).0
        };
        if bytes > 0 {
            self.write_at_cursor(
                &rest[..bytes],
                avail.min(rest_width),
                attrs,
                false,
                None,
                true,
            );
        }
        bytes
    }
}

/// The last single-cell char of an autowrap-off overflow run, rebuilt with
/// its trailing marks but without the dropped selectors: a wide char drops,
/// and a width-1 base before a VS16/VS15 keeps the base. `None` when the
/// overflow has no writable single-cell base.
fn overflow_last_cell(overflow: &str) -> Option<String> {
    // Find the last real single-cell char (DFA width 1), not a 0-width ZWJ
    // continuation: a `❤` inside `👍 ZWJ ❤ VS16` is 0 cells, so the
    // overflow drops it with the dropped 👍 (the 48 B seed-24 case).
    let ow_widths = vtty_width::cell_widths(overflow);
    let mut start: Option<usize> = None;
    for ((i, c), &w) in overflow.char_indices().zip(ow_widths.iter()) {
        // A single-cell base (DFA width > 0, native 1), not a 0-width
        // continuation: a `❤` inside `👍 ZWJ ❤ VS16` drops with the 👍 (the 48 B
        // seed-24), while a `❤ VS16` base keeps the `❤` (the 25 B case).
        if w > 0 && vtty_width::cell_width(c) == Some(1) {
            start = Some(i);
        }
    }
    let start = start?;
    let base = overflow[start..].chars().next().unwrap_or(' ');
    let mut text = base.to_string();
    let mut prev_zwj = false;
    for c in overflow[start + base.len_utf8()..].chars() {
        if vtty_width::cell_width(c) == Some(0) {
            if !crate::line::is_vs_selector(c) {
                text.push(c);
            }
            // VS16/VS15 widen at the right margin: drop the selector, keep
            // scanning the following ZWJ/combining marks.
        } else if prev_zwj && vtty_width::is_zwj_target(c) {
            // A ZWJ target after the trailing ZWJ is a 0-cell family
            // continuation (GB9), not a new width-2 base: keep it (the 25 B
            // tab/rightmost `❤ VS16 ZWJ 👍` divergence).
            text.push(c);
        } else {
            break;
        }
        prev_zwj = c == '\u{200D}';
    }
    Some(text)
}

/// Remove any Sixel image whose cell extent overlaps the just-written cells.
/// Sixel images live in the cell grid (unlike kitty, a separate layer), so
/// printing over them erases them: foot/wezterm do the same. Kitty/iTerm2
/// images are deleted explicitly (`a=d`), not by overwrites.
#[inline]
fn erase_sixel_overlap(
    buf: &mut jetfish_screen::BufferState,
    cell: glam::Vec2,
    col: usize,
    row: usize,
    width: usize,
) {
    if buf.images.is_empty() {
        return;
    }
    let end = col.saturating_add(width);
    let mut dead = Vec::new();
    for (id, img) in &buf.images {
        if img.kind != jetfish_image::ImageKind::Sixel {
            continue;
        }
        let ext = img.cell_extent(cell);
        let top = img.anchor.y;
        let left = img.anchor.x;
        let bottom = top.saturating_add(ext.y as usize);
        let right = left.saturating_add(ext.x as usize);
        if row >= top && row < bottom && col < right && end > left {
            dead.push(*id);
        }
    }
    for id in dead {
        buf.delete_image(id);
    }
}

/// Whether a VS16 would widen `cell` (a width-1 variation target). A space is
/// never a variation target, so the `ch() != ' '` guard is implied.
#[inline]
fn vs16_widenable(c: &Cell) -> bool {
    c.width() == 1 && vtty_width::is_vs_target(c.ch())
}

impl CellState {
    /// Advance the cursor after an in-place ASCII write and apply the wrap
    /// rule (autowrap is always true on the fast path) plus the
    /// sixel-overlap erase.
    #[inline]
    fn advance_ascii_fast(
        &mut self,
        written: usize,
        right_limit: usize,
        cell: Option<glam::Vec2>,
        start_x: usize,
        y: usize,
    ) {
        self.cursor.x += written;
        let wrap = self.cursor.x >= right_limit;
        self.scratch.set(Flags::WRAP_PENDING, wrap);
        if wrap {
            self.cursor.x = right_limit - 1;
        }
        if let Some(cell) = cell {
            erase_sixel_overlap(&mut self.buf, cell, start_x, y, written);
        }
    }

    /// Write an ASCII run over the cells at the cursor (a true mid-line edit)
    /// and advance.
    #[inline]
    fn put_ascii_midline_fast(
        &mut self,
        x: usize,
        y: usize,
        bytes: &[u8],
        attrs: Attrs,
        hyperlink: Option<Arc<Hyperlink>>,
        protected: bool,
        right_limit: usize,
        cell: Option<glam::Vec2>,
    ) {
        let line = cur_line_at(&mut self.lines, y);
        let written = write_mid_line_ascii(
            line,
            &self.text,
            self.offset,
            &mut self.styles,
            &mut self.scratch,
            x,
            bytes,
            attrs,
            hyperlink,
            protected,
        );
        self.advance_ascii_fast(written, right_limit, cell, x, y);
    }

    /// Reopen the grapheme after a direct width-0 mark was written or dropped. A
    /// written selector or a plain mark past the content reopens; a dropped plain
    /// mark or VS16 does not. A dropped ZWJ at the line end does (seed-311), so a
    /// following mark attaches to the blank at the cursor.
    fn reopen_after_mark(
        &mut self,
        text: &str,
        width: usize,
        text_grew: bool,
        past_content: bool,
    ) {
        if width != 0 {
            return;
        }
        let first = text.chars().next().unwrap_or(' ');
        let is_sel = !vtty_width::Selector::from_char(first).is_none();
        let is_zwj = first == '\u{200D}';
        if (text_grew && (is_sel || past_content)) || (!text_grew && is_zwj) {
            self.scratch.set(Flags::GRAPHEME_OPEN, true);
        }
    }
}

/// Mid-line non-ASCII overwrite through the sequence-aware per-char writer,
/// the same model as the flush path. Takes the fetched line and pen fields so
/// [`CellScreen::write_mid_line`] keeps its single `cur_line_at` borrow.
fn write_mid_line_run(
    line: &mut Line,
    arena: &mut Vec<u8>,
    offset: usize,
    styles: &mut StyleSet,
    scratch: &mut Flags,
    x: usize,
    run: &str,
    attrs: Attrs,
    hyperlink: Option<Arc<Hyperlink>>,
    protected: bool,
    prefer_before: bool,
    zwj_open: bool,
    advance_cont: bool,
) -> usize {
    let widths = vtty_width::cell_widths(run);
    let mut col = x;
    let mut iter = run.chars().zip(widths.iter()).peekable();
    // An open trailing ZWJ makes the run's first char a 0-cell continuation
    // (UAX #29 GB9): merge it into the base cell's combining. `zwj_open` is
    // the grapheme state (cleared by cursor motion/erase, not SGR/REP).
    let skip_lead = if zwj_open {
        let cells = line.coerce_cells(arena, offset);
        cells.open_zwj_lead(&[x, x.saturating_sub(1)])
    } else {
        None
    };
    let mut skip_first = skip_lead.is_some()
        && run.chars().next().is_some_and(vtty_width::is_zwj_target);
    let mut dropped_zwj = false;
    while let Some((c, &w0)) = iter.next() {
        let w = w0.max(1) as u8;
        // Group the following zero-width marks (combining / VS16 /
        // ZWJ-sequence continuations) into this cell.
        let mut combining = CompactString::default();
        crate::line::collect_combining(&mut iter, &mut combining);
        if skip_first {
            // The first char is a 0-cell continuation: append it (and its
            // marks) to the base's combining. On the base's continuation,
            // advance `col = lead + base_width` (the grapheme end); at the
            // base, leave it (overwrite).
            skip_first = false;
            if let Some(lead) = skip_lead {
                let cells = line.coerce_cells(arena, offset);
                cells.merge_zwj_cont(lead, c, &mut combining);
                if advance_cont && x > lead {
                    col = lead + cells[lead].width() as usize;
                }
            }
            continue;
        }
        let cm = if combining.is_empty() {
            None
        } else {
            Some(Arc::new(combining))
        };
        let (written, mark_before) = line.set_cell(
            arena,
            offset,
            styles,
            CellWrite {
                x: col,
                ch: c,
                combining: cm,
                width: w,
                attrs,
                hyperlink: hyperlink.clone(),
                protected,
                prefer_before,
            },
        );
        // A direct plain combining mark does not reopen the grapheme (its
        // DFA width is 1); only a selector (VS16/VS15/ZWJ) or an append-path
        // gap mark does (the 16 B seed-606 `cha k ◌́ CSI-r ◌́` case:
        // the cell reopened on the plain mark while the line closed).
        if w0 == 0
            && !vtty_width::Selector::from_char(c).is_none()
            && written != 0
            && mark_before
        {
            scratch.set(Flags::GRAPHEME_OPEN, true);
        }
        if written == 0 && c == '\u{200D}' {
            // A dropped (stray) ZWJ must not open the joiner: the
            // next emoji is a fresh base, not a 0-cell continuation
            // (the zero-width char is ignored entirely).
            dropped_zwj = true;
        }
        // A 0-width char in the cells path always attaches to a base, so its DFA
        // lone width (1) must not advance the cursor, or the next char lands a
        // cell past the base and opens a blank gap.
        col += if vtty_width::cell_width(c) == Some(0) {
            if written == 2 { 1 } else { 0 }
        } else {
            w as usize
        };
    }
    scratch.set(Flags::ZWJ_OPEN, run.ends_with('\u{200D}') && !dropped_zwj);
    col.saturating_sub(x)
}

/// Mid-line ASCII overwrite: every byte is one cell. Takes the already-
/// fetched line + pen fields so the hot path avoids a second `cur_line_at`
/// and the redundant pen re-reads.
#[inline]
fn write_mid_line_ascii(
    line: &mut Line,
    text: &[u8],
    offset: usize,
    styles: &mut StyleSet,
    scratch: &mut Flags,
    x: usize,
    bytes: &[u8],
    attrs: Attrs,
    hyperlink: Option<Arc<Hyperlink>>,
    protected: bool,
) -> usize {
    if protected {
        line.coerce_to_cells(text, offset);
    }
    let mut col = x;
    for &b in bytes {
        line.set_ascii_cell(
            text,
            offset,
            styles,
            col,
            b,
            attrs,
            hyperlink.clone(),
            protected,
        );
        col += 1;
    }
    scratch.set(Flags::ZWJ_OPEN, false);
    col - x
}
