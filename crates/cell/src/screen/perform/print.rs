// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Printable text + C0 control dispatch, the streaming hot path.

use alloc::string::String;

use jetfish_command::Handler;
use jetfish_line::is_wide_trailer;
use vtty::TermFlags;

use crate::screen::{CellScreen, Flags, coerce_cells};

/// The printable text + C0 controls.
pub(crate) struct Print;

impl Print {
    /// Prints a batch of non-ASCII code points.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    #[inline]
    pub(super) fn print_codepoints(&mut self, s: &mut CellScreen, codepoints: &[u32]) {
        // SS2/SS3 single shift maps only the first char; the per-codepoint
        // `print` consumes it after that char.
        if s.buf.scs.single_shift.is_some() {
            for &cp in codepoints {
                let c = char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER);
                self.print(s, c);
            }
            return;
        }

        // Printable ASCII is width 1 and never a continuation: skip the lookups.
        let ascii_charset = s.buf.scs.ascii_fast;

        let mut i = 0;
        while i < codepoints.len() {
            let cp = codepoints[i];
            if ascii_charset && cp.wrapping_sub(0x20) < 0x5f {
                // The SIMD transcode batches a mixed window; bulk-appending
                // skips the per-char checks.
                let mut end = i + 1;
                while end < codepoints.len() && codepoints[end].wrapping_sub(0x20) < 0x5f {
                    end += 1;
                }
                let run = &codepoints[i..end];
                s.pending.text.reserve(run.len());
                s.pending.text.extend(run.iter().map(|&cp| cp as u8 as char));
                let old_len = s.pending.widths.len();
                s.pending.widths.resize(old_len + run.len(), 1);
                s.pending.width += run.len();
                s.last_char = Some(run[run.len() - 1] as u8 as char);
                // ASCII keeps the all-ASCII flag, only a non-ASCII char clears it; a combining
                // mark can follow any base, so the grapheme stays open.
                s.open_grapheme();
                i = end;
                continue;
            }
            let c = char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER);
            // `single_shift` was checked above, so the locked charset is active.
            // The ASCII charset passes non-ASCII code points through
            // unchanged, so skip the lookup.
            let mapped = if ascii_charset { c } else { s.buf.scs.map_locked(c) };
            // CJK, kana and fullwidth chars are width 2 and standalone, so they skip the
            // composite lookup and the lookahead, the dominant non-ASCII hot path.
            if vtty_width::cjk_fast_width(mapped).is_some() {
                s.pending.text.push(mapped);
                s.pending.widths.push(2);
                s.pending.width += 2;
                s.last_char = Some(mapped);
                s.pending.ascii = false;
                s.open_grapheme();
                i += 1;
                continue;
            }
            // Combining diacritical marks are width 0 and never a selector;
            // checked before emoji/PUA.
            if matches!(mapped, '\u{0300}'..='\u{036F}') {
                if s.pending.is_empty() {
                    // Without a buffered base, the per-char path
                    // direct-writes it.
                    self.print(s, c);
                } else {
                    let prev_space = s.pending.text.ends_with(' ');
                    s.pending.text.push(mapped);
                    s.pending.widths.push(0);
                    if !s.pending.dfa && prev_space {
                        s.pending.dfa = true;
                    }
                    s.pending.ascii = false;
                    s.open_grapheme();
                }
                i += 1;
                continue;
            }
            // Emoji-presentation chars are width 2 and standalone unless
            // continued.
            if vtty_width::emoji_fast_width(mapped).is_some() {
                let standalone = !codepoints.get(i + 1).is_some_and(|cp| {
                    matches!(cp, 0x200d | 0x1f3fb..=0x1f3ff)
                        || (matches!(cp, 0x1f1e6..=0x1f1ff)
                            && matches!(mapped as u32, 0x1f1e6..=0x1f1ff))
                });
                if !standalone {
                    s.pending.dfa = true;
                }
                s.pending.text.push(mapped);
                s.pending.widths.push(2);
                s.pending.width += 2;
                s.last_char = Some(mapped);
                s.pending.ascii = false;
                s.open_grapheme();
                i += 1;
                continue;
            }
            // PUA, tofu fallback is width 1, or 2 under CJK, and standalone, so
            // it skips both the composite lookup and the lookahead.
            if let Some(w) = vtty_width::pua_fast_width(mapped) {
                s.pending.text.push(mapped);
                s.pending.widths.push(w as u8);
                s.pending.width += w;
                s.last_char = Some(mapped);
                s.pending.ascii = false;
                s.open_grapheme();
                i += 1;
                continue;
            }
            // Emoji, marks and the rest.
            let next = codepoints.get(i + 1).copied();
            let (w, standalone) = vtty_width::width_and_standalone(mapped, next);
            if w != Some(0) {
                // A width-consuming char pushes and remembers the last char.
                if !standalone {
                    s.pending.dfa = true;
                }
                s.pending.text.push(mapped);
                let w = w.unwrap_or(1);
                s.pending.widths.push(w as u8);
                s.pending.width += w;
                s.last_char = Some(mapped);
                let ascii = s.pending.ascii && mapped.is_ascii();
                s.pending.ascii = ascii;
                s.open_grapheme();
            } else if s.pending.is_empty() {
                // A mark at the very start, no buffered base: the per-char
                // path direct-writes it to the cell.
                self.print(s, c);
            } else {
                // A zero-width mark's width is already known, 0, so skip the
                // re-lookup.
                let prev_space = s.pending.text.ends_with(' ');
                s.pending.text.push(mapped);
                s.pending.widths.push(0);
                if !s.pending.dfa {
                    s.pending.dfa =
                        jetfish_line::is_vs_selector(mapped) || mapped == '\u{200D}' || prev_space;
                }
                s.pending.ascii = s.pending.ascii && mapped.is_ascii();
                s.open_grapheme();
            }
            i += 1;
        }
    }

    /// Performs the fused line-end body.
    #[inline]
    pub(super) fn print_bytes_ascii_line(&mut self, s: &mut CellScreen, bytes: &[u8]) {
        s.bump_content();
        s.put_ascii_run(bytes);
        s.close_grapheme();
    }

    #[inline]
    pub(super) fn print_bytes_impl(&mut self, s: &mut CellScreen, bytes: &[u8], line_end: bool) {
        // A trailing keycap base must be buffered, so a following FE0F + U+20E3
        // can widen it.
        let trailing_keycap =
            !line_end && bytes.last().is_some_and(|&b| matches!(b, b'#' | b'*' | b'0'..=b'9'));
        // `ascii_fast`, single_shift none + gl ASCII gates the bulk path in
        // one read, skipping the `Option` + the slot lookup per run.
        if s.buf.scs.ascii_fast && !trailing_keycap {
            // `vtty` guarantees this callback receives only printable ASCII
            // when the gl is ASCII, which is always valid UTF-8.
            if !line_end && let Some(&last) = bytes.last() {
                s.last_char = Some(last as char);
            }
            // On the fast path, nothing is buffered, so the run goes straight
            // to the line.
            if s.pending.is_empty() {
                s.bump_content();
                // The run may fill the rightmost column; the fused line-end
                // knows the grapheme is closed, so skip the width checks.
                if line_end || s.buf.flags.contains(TermFlags::WRAPAROUND) {
                    s.put_ascii_run(bytes);
                    let grapheme_open = !line_end && !s.scratch.contains(Flags::WRAP_PENDING);
                    s.scratch.set(Flags::GRAPHEME_OPEN, grapheme_open);
                } else {
                    let start = s.cursor.x;
                    let cells = bytes.len();
                    s.put_ascii_run(bytes);
                    let grapheme_open = start + cells <= s.right_margin();
                    s.scratch.set(Flags::GRAPHEME_OPEN, grapheme_open);
                }
                return;
            }
            // Flush the pending run so this ASCII run takes the direct path.
            s.flush();
            s.bump_content();
            if line_end || s.buf.flags.contains(TermFlags::WRAPAROUND) {
                s.put_ascii_run(bytes);
                let grapheme_open = !line_end && !s.scratch.contains(Flags::WRAP_PENDING);
                s.scratch.set(Flags::GRAPHEME_OPEN, grapheme_open);
            } else {
                let start = s.cursor.x;
                let cells = bytes.len();
                s.put_ascii_run(bytes);
                let grapheme_open = start + cells <= s.right_margin();
                s.scratch.set(Flags::GRAPHEME_OPEN, grapheme_open);
            }
            return;
        }
        // SS2/SS3 single shift is per-char: fall back to the per-char path,
        // the bulk ASCII path has no way to consume it after one char.
        if s.buf.scs.single_shift.is_some() {
            // The line's `print_ascii` SS3 fallback writes every char via
            // `print_char`, direct, so write the whole run directly here too.
            s.flush();
            s.bump_content();
            let mut text = String::with_capacity(bytes.len());
            let mut width = 0_usize;
            for &b in bytes {
                let c = b as char;
                let mapped = s.buf.scs.map(c);
                s.buf.scs.single_shift = None;
                let w = vtty_width::cell_width(mapped).unwrap_or(1);
                text.push(mapped);
                width += w;
                if w > 0 {
                    s.last_char = Some(mapped);
                }
            }
            if !text.is_empty() {
                s.put_run(&text, width, None, true);
            }
            s.open_grapheme();
            return;
        }
        // The charset mapping remaps `0x60`..=`0x7e` for `DEC` Special
        // Graphics.
        for &b in bytes {
            self.print(s, b as char);
        }
    }
}

impl Handler<CellScreen> for Print {
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn print(&mut self, s: &mut CellScreen, c: char) {
        let mapped = s.buf.scs.map(c);
        // SS2/SS3 single shift applies to this char only.
        s.buf.scs.single_shift = None;
        let w = vtty_width::cell_width(mapped);
        // A 0-width mark with no buffered base writes to the cell, 0 cells
        // instead of buffering.
        if w == Some(0) && s.pending.is_empty() {
            s.print_direct_mark(mapped);
            return;
        }
        let prev_space = s.pending.text.ends_with(' ');
        s.pending.text.push(mapped);
        let width = w.unwrap_or(1);
        s.pending.widths.push(width as u8);
        s.pending.width += width;
        if !s.pending.dfa {
            s.pending.dfa = match w {
                Some(0) => {
                    jetfish_line::is_vs_selector(mapped) || mapped == '\u{200D}' || prev_space
                }
                _ => true, // width-consuming via the per-char fallback
            };
        }
        let ascii = s.pending.ascii && mapped.is_ascii();
        s.pending.ascii = ascii;
        // `REP` memory is the last width-consuming char.
        if w != Some(0) {
            s.last_char = Some(mapped);
        }
        s.open_grapheme();
    }

    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn print_bytes(&mut self, s: &mut CellScreen, bytes: &[u8]) {
        self.print_bytes_impl(s, bytes, false);
    }

    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    #[inline]
    fn execute(&mut self, s: &mut CellScreen, b: u8) {
        // `flush` checks the pending; the hot path has an empty pending.
        s.flush();
        // Any control byte clears the `REP`, `CSI b` last-character memory.
        s.last_char = None;
        match b {
            b'\r' => {
                s.carriage_return();
            }
            b'\n' | b'\x0b' | b'\x0c' => {
                // `LF`/`VT`/`FF` index, keep column, or newline, reset column, when LNM, `CSI`
                // 20h` is set.
                s.index_or_newline();
            }
            // 8-bit C1 forms of the 7-bit `ESC D/E/M`: `IND` indexes, `NEL` is
            // `CR`+`LF`, `RI` reverse-indexes, vt100.net 8-bit controls.
            0x84 => s.index(),
            0x85 => s.newline(),
            0x8d => s.reverse_index(),
            // 8-bit `HTS`, `\x88` is the 7-bit `ESC H`: set a tab stop.
            0x88 => {
                let x = s.cursor.x;
                s.tabs.set(x);
            }
            b'\t' => s.tab(),
            b'\x08' => {
                s.cursor_left(1);
            }
            b'\x7f' => {
                // `DEL` is the shell's erase char: destructive backspace, left
                // one cell and erase. At column 0 it is a no-op.
                s.scratch.set(Flags::WRAP_PENDING, false);
                if s.cursor.x == 0 {
                    return;
                }
                s.cursor.x -= 1;
                // On a wide continuation, step back to the lead so the erase
                // clears the whole glyph.
                let x = s.cursor.x;
                let on_continuation = {
                    let state = s.state_mut();
                    let y = state.cursor.y;
                    let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
                    x < cells.len() && is_wide_trailer(cells, x)
                };
                if on_continuation {
                    s.cursor.x -= 1;
                }
                s.erase_chars(1, false);
            }
            // `SO` / `SI` / `SS2` / `SS3` are the `ISO 2022` charset-shift
            // control bytes.
            0x0e..=0x0f | 0x8e..=0x8f => {
                s.buf.scs.apply_shift(b);
            }
            // `BEL` rings the terminal bell, the host flashes/beeps.
            0x07 => s.shared.bell_pending = true,
            _ => {}
        }
    }
}

impl CellScreen {
    /// Writes a direct width-0 mark onto the cell before the cursor.
    pub(crate) fn print_direct_mark(&mut self, mapped: char) {
        let pen = self.pen_attrs();
        // A VS16 widening on the rightmost column wraps the grapheme to the
        // next line.
        if mapped == '\u{FE0F}' {
            // The rightmost drop/rewrap applies only when the VS16 attaches at
            // the cursor; with the grapheme open it attaches before, so the
            // rightmost cell is not its base.
            let prefer_before = self.grapheme_open() && !self.scratch.contains(Flags::WRAP_PENDING);
            if !prefer_before {
                // For a VS16 on the rightmost column, a width-1 target
                // drops with autowrap off, a wide base attaches, and
                // autowrap on rewraps.
                if self.vs16_drops_at_rightmost() {
                    return;
                }
                self.rewrap_vs16_base();
            }
        }
        self.bump_content();
        let before = self.cur_line().len();
        let x = self.cursor.x;
        // A mid-line VS16 widening overwrites the adjacent blank, length delta 0: the
        // selector delta is the width-sum change at and before the cursor.
        let mid_line = x < before;
        let sum = |s: &mut Self, x: usize| -> isize {
            let state = s.state_mut();
            let y = state.cursor.y;
            let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
            let w = |x: usize| cells.get(x).map_or(0, |c| c.width() as isize);
            w(x) + w(x.wrapping_sub(1))
        };
        let sum_before =
            if mid_line && jetfish_line::is_vs_selector(mapped) { sum(self, x) } else { 0 };
        let mut buf = [0_u8; 4];
        let mapped_s = mapped.encode_utf8(&mut buf);
        let written = self.write_at_cursor(mapped_s, 0, pen, false, None, true);
        // VS16/VS15 widen or narrow the base retroactively, so the cell count
        // and cursor advance by that delta; a plain mark leaves both unchanged.
        let gap = x.saturating_sub(before);
        // VS15 narrows: the delta is negative and the cursor retreats.
        let mut widening = self.cur_line().len() as isize - (before + gap) as isize;
        if widening == 0 && sum_before != 0 {
            // On the overwrite path, the length did not change, but the
            // base widened/narrowed, so recover the delta from the width
            // sum change at the cursor.
            widening = sum(self, x) - sum_before;
        }
        // A plain mark that wrote a standalone cell advances the cursor past
        // it, the line-length `widening` is 0 when it overwrote one.
        if !jetfish_line::is_vs_selector(mapped) && written > 0 {
            widening = written as isize;
        }
        // Clamp to the grid: a VS16 widening a base on the rightmost column must
        // not push the cursor past the last cell; set pending-wrap so the next
        // char wraps into the rewritten base.
        let new_x = (x as isize + widening).max(0) as usize;
        self.cursor.x = new_x.min(self.last_col());
        if new_x > self.last_col()
            && self.buf.flags.contains(TermFlags::WRAPAROUND)
            && jetfish_line::is_vs_selector(mapped)
        {
            self.scratch.set(Flags::WRAP_PENDING, true);
        }
    }
}
