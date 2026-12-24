// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The run writers: `put_run` and its ASCII/wide fast paths.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use jetfish_line::{Line, prefix_fitting_from_widths};
use jetfish_style::Attrs;
use vtty::TermFlags;

use super::{CellScreen, Flags, cur_line_at};

impl CellScreen {
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn put_run(&mut self, text: &str, width: usize, widths: Option<&[u8]>, dfa: bool) {
        if self.materialize_placeholder_if(text) {
            // The U=1 grid is consumed: write blanks that keep the bg, a transparent image
            // blends against it, but clear the fg/underline id encoding.
            let blanks = " ".repeat(width);
            let attrs = self.pen_attrs().with_fg(Attrs::DEFAULT.fg()).with_underline_color(None);
            let right_limit = self.right_limit(self.cursor.x);
            let written = self.write_at_cursor(&blanks, width, attrs, false, None, dfa);
            self.advance_cursor(written, right_limit);
            return;
        }
        let attrs = self.pen_attrs();
        let mut rest = text;
        let mut rest_width = width;
        // Per-char DFA widths, computed once and reused across wrap splits.
        let mut width_cache: Option<Vec<u8>> = None;
        let mut char_off = 0_usize;
        // A trailing ZWJ's 0-cell continuation must not count toward the wrap
        // split, or a `REP`'d family at the margin over-counts.
        let merge_x = self.cursor.x;
        let mut merge_cells = self.zwj_merge_cells(text, merge_x);

        while rest_width > 0 {
            if self.scratch.contains(Flags::WRAP_PENDING) && self.autowrap_at(self.cursor.y) {
                self.wrap_newline();
            }
            let right_limit = self.right_limit(self.cursor.x);
            let avail = right_limit.saturating_sub(self.cursor.x);
            // Wrap uses the DFA width, a 0-cell ZWJ continuation still occupies its DFA
            // width for the autowrap decision, while the cursor advance uses the collapsed
            // width below.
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
                    None => self.write_at_cursor(rest, rest_width, attrs, false, None, dfa),
                };
                self.advance_cursor(written, right_limit);
                return;
            }
            // For a 0-cell first char, trailing ZWJ target, write it alone
            // so it merges without consuming a cell, then re-split the rest.
            if merge_cells > 0 {
                let first = rest.chars().next().unwrap_or(' ');
                // Absorb the lead and its trailing selectors/marks together, or
                // the next family member becomes a fresh base and pushes the
                // tail off-grid.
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
                if self.buf.flags.contains(TermFlags::WRAPAROUND) && merge_cells > avail {
                    // With autowrap on, the continuation's DFA width alone
                    // overflows, so it becomes a fresh base and the marks
                    // follow on the new line.
                    self.break_zwj_continuation(&mut merge_cells);
                    continue;
                }
                if rest_width > merge_cells {
                    // Fresh cells follow the 0-cell continuation: write it as a continuation,
                    // advancing to the family's grapheme end, then let the fresh cells wrap.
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
                    // With autowrap on, the wrap breaks the grapheme, so the
                    // continuation becomes a fresh base on the next line.
                    self.break_zwj_continuation(&mut merge_cells);
                    continue;
                }
                // With autowrap off, merge it, 0 cells; it never wraps, and
                // the cursor still clamps to the right margin.
                let written = self.write_at_cursor(rest, merge_cells, attrs, true, None, dfa);
                self.cursor.x = self.cursor.x.saturating_add(written).min(right_limit - 1);
                break;
            }
            if !self.scratch.contains(Flags::INPUT_STARTED)
                && self
                    .prompt_start_row
                    .is_some_and(|p| (p..=p.saturating_add(1)).contains(&self.cursor.y))
            {
                // The `OSC 133` prompt title, cwd clips at the right edge: write
                // the fitting prefix and drop the overflow where the shell
                // re-prints.
                self.write_overflow_prefix(rest, rest_width, avail, attrs);
                self.cursor.x = right_limit - 1;
                self.scratch.set(Flags::WRAP_PENDING, false);
                return;
            }
            if !self.autowrap_at(self.cursor.y) {
                // After a `DECAWM` reset, chars past the last column overwrite
                // it, so only the final char of the overflow sticks.
                let bytes = self.write_overflow_prefix(rest, rest_width, avail, attrs);
                if bytes < rest.len() {
                    // The last single-cell char overwrites the rightmost column;
                    // wide chars and trailing selectors drop, but a trailing
                    // ZWJ/mark still attaches.
                    if let Some(last) = overflow_last_cell(&rest[bytes..]) {
                        self.cursor.x = right_limit - 1;
                        self.write_at_cursor(&last, 1, attrs, false, None, dfa);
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
                self.write_at_cursor(&rest[..bytes], bytes, attrs, false, None, dfa);
                self.wrap_newline();
                rest = &rest[bytes..];
                rest_width -= bytes;
                continue;
            }
            let cached: &[u8] = match widths {
                Some(w) => w,
                None => width_cache.get_or_insert_with(|| {
                    vtty_width::cell_widths(text).into_iter().map(|w| w as u8).collect()
                }),
            };
            let (bytes, cells, n) = prefix_fitting_from_widths(rest, &cached[char_off..], avail);
            if bytes == 0 {
                // A single char is wider than the remaining cells, wide char at the last
                // column: move to a fresh line.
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

    /// Handles the single-ASCII-byte fast path.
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
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        let cell = (!self.buf.images.is_empty()).then(|| self.shared.cell.as_vec2());
        #[cfg(not(any(feature = "kitty", feature = "iterm2", feature = "sixel")))]
        let cell = None;

        let state = self.state_mut();
        let y = state.cursor.y;
        let line = cur_line_at(&mut state.lines, y);
        let tail_clean = line.tail_clean_for_ascii();
        // A Cells line is a fixed grid: any `x < len` is a clean overwrite.
        let clean_overwrite = (tail_clean || matches!(line, Line::Cells(_))) && x < line.len();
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
            let spilled = line.runs_spilled();
            state
                .scratch
                .set(Flags::NEEDS_FREEZE, state.scratch.contains(Flags::NEEDS_FREEZE) || spilled);
            state.advance_ascii_fast(written, right_limit, cell, x, y);
            return true;
        }
        false
    }

    /// Appends a standalone width-2 run, CJK/emoji.
    #[inline]
    pub(super) fn put_wide_run(&mut self, text: &str, width: u16) -> bool {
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
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        let cell = (!self.buf.images.is_empty()).then(|| self.shared.cell.as_vec2());
        #[cfg(not(any(feature = "kitty", feature = "iterm2", feature = "sixel")))]
        let cell = None;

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
        let spilled = line.runs_spilled();
        state
            .scratch
            .set(Flags::NEEDS_FREEZE, state.scratch.contains(Flags::NEEDS_FREEZE) || spilled);
        state.advance_ascii_fast(written, right_limit, cell, x, y);
        true
    }

    /// Appends pure ASCII in bulk, one cell per byte.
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
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        let cell = (!self.buf.images.is_empty()).then(|| self.shared.cell.as_vec2());
        #[cfg(not(any(feature = "kitty", feature = "iterm2", feature = "sixel")))]
        let cell = None;
        let zwj_open = self.zwj_open();
        let insert_mode = self.buf.flags.contains(TermFlags::INSERT);
        let protected = self.decsdca > 0;
        let autowrap = self.autowrap_at(self.cursor.y);
        let wrap_pending = self.scratch.contains(Flags::WRAP_PENDING);
        let right_limit = self.right_limit(x);
        let avail = right_limit.saturating_sub(x);
        // The line-independent half of the append gate.
        if zwj_open || insert_mode || protected || !autowrap {
            let text = core::str::from_utf8(bytes).expect("ASCII");
            self.put_run(text, bytes.len(), None, true);
            return;
        }
        // On the no-wrap fast path, fetch the line once.
        if !wrap_pending && bytes.len() <= avail {
            let state = self.state_mut();
            let y = state.cursor.y;
            let line = cur_line_at(&mut state.lines, y);
            // One tail-class check serves both the mid-line overwrite and
            // the append gate below, the hot path otherwise calls it twice.
            let tail_clean = line.tail_clean_for_ascii();
            // Clean-tail mid-line overwrite first, the repaint case: no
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
            // open ZWJ.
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
                    bytes,
                    bytes.len() as u16,
                    attrs,
                    hyperlink,
                ) as usize;
                let spilled = line.runs_spilled();
                state.scratch.set(
                    Flags::NEEDS_FREEZE,
                    state.scratch.contains(Flags::NEEDS_FREEZE) || spilled,
                );
                state.advance_ascii_fast(written, right_limit, cell, x, y);
                return;
            }
            // Mid-line overwrite: the run already fits, so write mid-line
            // directly.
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
            let text = core::str::from_utf8(bytes).expect("ASCII");
            self.put_run(text, bytes.len(), None, true);
            return;
        }
        // The wrap path still requires the cursor at/past the line end and no open ZWJ
        // tail, a mid-line overwrite goes through the general writer.
        {
            let line = &self.lines[self.cursor.y];
            if x < line.len() || line.ends_with_zwj(&self.text, self.offset) {
                let text = core::str::from_utf8(bytes).expect("ASCII");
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
            // Recompute the limit per iteration.
            let right_limit = self.right_limit(self.cursor.x);
            let avail = right_limit.saturating_sub(self.cursor.x);
            if rest_width <= avail {
                let written = self.append_ascii_at_cursor(rest, rest_width, attrs, hyperlink);
                self.advance_cursor(written, right_limit);
                return;
            }
            // On overflow, ASCII is one cell per byte, so split on bytes, the general
            // path's `rest.len() == rest_width` branch.
            let n = avail.min(rest.len());
            self.append_ascii_at_cursor(&rest[..n], n, attrs, hyperlink.clone());
            self.wrap_newline();
            rest = &rest[n..];
            rest_width -= n;
        }
    }
}

/// Returns the last single-cell char of an autowrap-off overflow run.
fn overflow_last_cell(overflow: &str) -> Option<String> {
    // Find the last real single-cell char, not a 0-width ZWJ continuation:
    // a `❤` inside `👍 ZWJ ❤ VS16` drops with the `👍`.
    let ow_widths = vtty_width::cell_widths(overflow);
    let mut start: Option<usize> = None;
    for ((i, c), &w) in overflow.char_indices().zip(ow_widths.iter()) {
        // A single-cell base, not a 0-width continuation: a `❤` inside
        // `👍 ZWJ ❤ VS16` drops with the `👍`, while a `❤ VS16` base keeps the
        // `❤`.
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
            if !jetfish_line::is_vs_selector(c) {
                text.push(c);
            }
            // VS16/VS15 widen at the right margin: drop the selector.
        } else if prev_zwj && vtty_width::is_zwj_target(c) {
            // A ZWJ target after the trailing ZWJ is a 0-cell family
            // continuation, not a new width-2 base: keep it.
            text.push(c);
        } else {
            break;
        }
        prev_zwj = c == '\u{200D}';
    }
    Some(text)
}
