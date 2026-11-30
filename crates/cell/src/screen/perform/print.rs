// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Printable text + C0 control dispatch (the streaming hot path).

use vtty::TermFlags;

use jetfish_command::Handler;

use crate::line::is_wide_trailer;
use crate::screen::coerce_cells;
use crate::screen::{CellScreen, Flags};

/// Printable text + C0 controls.
pub(crate) struct Print;

impl Print {
    /// Batched non-ASCII print: the parser coalesces consecutive code points
    /// into one call. Width-consuming ones go straight into `pending` (skipping
    /// the per-char `cell_width` lookup); a zero-width mark falls back to
    /// [`Self::print`] for its direct-write/join decision.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    #[inline]
    pub(super) fn print_codepoints(
        &mut self,
        s: &mut CellScreen,
        codepoints: &[u32],
    ) {
        // SS2/SS3 single shift maps only the first char; the per-codepoint
        // `print` consumes it after that char.
        if s.buf.scs.single_shift.is_some() {
            for &cp in codepoints {
                let c =
                    char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER);
                self.print(s, c);
            }
            return;
        }

        // Printable ASCII in the ASCII charset is width 1, identity-mapped, and
        // never a continuation: skip the width lookup, charset map and
        // lookahead. The single-shift case returned above, so `ascii_fast` holds.
        let ascii_charset = s.buf.scs.ascii_fast;
        // The emoji-continuation lookahead computes Properties::get(next);
        // carry it forward so the next iteration reuses it instead of looking
        // the same codepoint up again (the emoji→emoji hot path).
        let mut lookahead: Option<(u32, vtty_width::Properties)> = None;

        let mut i = 0;
        while i < codepoints.len() {
            let cp = codepoints[i];
            if ascii_charset && cp.wrapping_sub(0x20) < 0x5f {
                // The SIMD transcode batches a mixed window into one
                // `print_codepoints` call, so the ASCII run inside a CJK line
                // lands here: bulk-append it, per-char pushes re-check capacity.
                let mut end = i + 1;
                while end < codepoints.len()
                    && codepoints[end].wrapping_sub(0x20) < 0x5f
                {
                    end += 1;
                }
                let run = &codepoints[i..end];
                s.pending.text.extend(run.iter().map(|&cp| cp as u8 as char));
                let old_len = s.pending.widths.len();
                s.pending.widths.resize(old_len + run.len(), 1);
                s.pending.width += run.len();
                s.last_char = Some(run[run.len() - 1] as u8 as char);
                // ASCII never changes the all-ASCII flag (only a non-ASCII
                // char clears it); GRAPHEME_OPEN is a sticky bit.
                s.open_grapheme();
                i = end;
                continue;
            }
            let c = char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER);
            // `single_shift` was checked above (the SS2/SS3 fallback returns),
            // so the locked charset is the active one. The ASCII charset maps
            // every non-ASCII char to itself (DEC/ISO gl charsets only remap
            // 0x20..=0x7e), so skip the charset lookup on the fast path.
            let mapped =
                if ascii_charset { c } else { s.buf.scs.map_locked(c) };
            // CJK/kana/fullwidth: width 2 and standalone, so no composite
            // lookup and no lookahead (the dominant non-ASCII hot path).
            if vtty_width::cjk_fast_width(mapped).is_some() {
                lookahead = None;
                s.pending.text.push(mapped);
                s.pending.widths.push(2);
                s.pending.width += 2;
                s.last_char = Some(mapped);
                s.pending.ascii = false;
                s.open_grapheme();
                i += 1;
                continue;
            }
            // Combining diacritical marks (U+0300..=U+036F): width 0, a plain
            // continuation (never a selector/ZWJ). Checked before the emoji/PUA
            // tables so the accent marks skip both probes.
            if matches!(mapped, '\u{0300}'..='\u{036F}') {
                lookahead = None;
                if s.pending.is_empty() {
                    // No buffered base: the per-char path direct-writes it.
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
            // Emoji-presentation: width 2, an emoji starter, standalone
            // unless a ZWJ/skin-tone/regional-indicator pair continues it.
            // Checked before the PUA ranges (emoji are far more common).
            if vtty_width::emoji_fast_width(mapped).is_some() {
                lookahead = None;
                let standalone = !codepoints.get(i + 1).is_some_and(|cp| {
                    matches!(cp, 0x200D | 0x1F3FB..=0x1F3FF)
                        || (matches!(cp, 0x1F1E6..=0x1F1FF)
                            && matches!(mapped as u32, 0x1F1E6..=0x1F1FF))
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
            // PUA (tofu fallback): width 1 (2 under CJK), standalone: skip
            // the composite lookup + the lookahead too.
            if let Some(w) = vtty_width::pua_fast_width(mapped) {
                lookahead = None;
                s.pending.text.push(mapped);
                s.pending.widths.push(w as u8);
                s.pending.width += w;
                s.last_char = Some(mapped);
                s.pending.ascii = false;
                s.open_grapheme();
                i += 1;
                continue;
            }
            // Emoji/mark/other: reuse the lookahead Properties if the
            // previous iteration cached them for this codepoint.
            let p = match lookahead.take() {
                Some((cached_cp, cached_p)) if cached_cp == cp => cached_p,
                _ => vtty_width::Properties::get(mapped),
            };
            let next = codepoints.get(i + 1).copied();
            let next_info = match next {
                None => None,
                Some(cp2) if cp2 < 0x80 => None,
                Some(cp2) => {
                    let c2 = char::from_u32(cp2)
                        .unwrap_or(char::REPLACEMENT_CHARACTER);
                    // CJK next, never a continuation, no lookup needed.
                    if vtty_width::cjk_fast_width(c2).is_some() {
                        None
                    } else {
                        Some((cp2, vtty_width::Properties::get(c2)))
                    }
                }
            };
            let (w, standalone) =
                vtty_width::width_and_standalone_with(mapped, p, next_info);
            lookahead = next_info;
            if w != Some(0) {
                // Width-consuming char: push + REP last-char memory + flags.
                // The per-char `print` calls `cell_width` twice here (once
                // for the mark test, once for `last_char`); this path does it
                // once and skips the `print` call overhead.
                if !standalone {
                    s.pending.dfa = true;
                }
                s.pending.text.push(mapped);
                s.pending.widths.push(w.unwrap_or(1) as u8);
                s.pending.width += w.unwrap_or(1);
                s.last_char = Some(mapped);
                let ascii = s.pending.ascii && mapped.is_ascii();
                s.pending.ascii = ascii;
                s.open_grapheme();
            } else if s.pending.is_empty() {
                // A mark at the very start (no buffered base): the per-char
                // path direct-writes it to the cell.
                self.print(s, c);
            } else {
                // Zero-width mark joining the buffered run: the width is
                // already known (0), so skip `print`'s `cell_width`
                // re-lookup (the second packed-table hit per mark).
                let prev_space = s.pending.text.ends_with(' ');
                s.pending.text.push(mapped);
                s.pending.widths.push(0);
                if !s.pending.dfa {
                    s.pending.dfa = crate::line::is_vs_selector(mapped)
                        || mapped == '\u{200D}'
                        || prev_space;
                }
                s.pending.ascii = s.pending.ascii && mapped.is_ascii();
                s.open_grapheme();
            }
            i += 1;
        }
    }

    /// The fused line-end body, for a caller that has gated the ASCII fast path
    /// (no single shift, ASCII charset, empty pending): it skips the re-checks
    /// and the `line_end` grapheme computation, which is always closed here.
    #[inline]
    pub(super) fn print_bytes_ascii_line(
        &mut self,
        s: &mut CellScreen,
        bytes: &[u8],
    ) {
        s.bump_content();
        s.put_ascii_run(bytes);
        s.close_grapheme();
    }

    #[inline]
    pub(super) fn print_bytes_impl(
        &mut self,
        s: &mut CellScreen,
        bytes: &[u8],
        line_end: bool,
    ) {
        // `ascii_fast` (single_shift none + gl ASCII) gates the bulk path in
        // one read, skipping the `Option` + the slot lookup per run.
        if s.buf.scs.ascii_fast {
            // `vtty` guarantees this callback receives only printable ASCII
            // when the gl is ASCII, which is always valid UTF-8.
            if !line_end && let Some(&last) = bytes.last() {
                s.last_char = Some(last as char);
            }
            // Fast path: nothing buffered, so the run goes straight to the
            // line. Buffering copies every byte twice, and the streaming `cat`
            // hot path has one run per line.
            if s.pending.is_empty() {
                s.bump_content();
                // The run may fill the rightmost column; the fused line-end
                // knows the grapheme is closed, so skip the width checks. The
                // rare no-autowrap branch is the only one that needs the
                // pre-put cursor column.
                if line_end || s.buf.flags.contains(TermFlags::WRAPAROUND) {
                    s.put_ascii_run(bytes);
                    let grapheme_open =
                        !line_end && !s.scratch.contains(Flags::WRAP_PENDING);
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
            // Buffered: a non-ASCII run is pending. Flush it so this ASCII
            // run takes the direct fast path: an ASCII char is always a new
            // grapheme base (never a ZWJ target), so the split never breaks
            // a grapheme. The pending round-trip would copy every byte twice.
            s.flush();
            s.bump_content();
            if line_end || s.buf.flags.contains(TermFlags::WRAPAROUND) {
                s.put_ascii_run(bytes);
                let grapheme_open =
                    !line_end && !s.scratch.contains(Flags::WRAP_PENDING);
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
        // SS2/SS3 single shift is per-char: fall back to the per-char path
        // (the bulk ASCII path has no way to consume it after one char).
        if s.buf.scs.single_shift.is_some() {
            // The line's `print_ascii` SS3 fallback writes every char via
            // `print_char` (direct), so write the whole run directly here too.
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
        // Charset mapping: DEC Special Graphics remaps 0x60..=0x7e.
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
        // Zero-width combining mark with no buffered base: the base char was
        // written straight to the line by `print_str`'s fast path, so write
        // the mark to that cell (0 cells wide) instead of buffering it into
        // a pending run with no base to attach to.
        if w == Some(0) && s.pending.is_empty() {
            s.print_direct_mark(mapped);
            return;
        }
        let prev_space = s.pending.text.ends_with(' ');
        s.pending.text.push(mapped);
        s.pending.widths.push(w.unwrap_or(1) as u8);
        s.pending.width += w.unwrap_or(1);
        if !s.pending.dfa {
            s.pending.dfa = match w {
                Some(0) => {
                    crate::line::is_vs_selector(mapped)
                        || mapped == '\u{200D}'
                        || prev_space
                }
                _ => true, // width-consuming via the per-char fallback
            };
        }
        let ascii = s.pending.ascii && mapped.is_ascii();
        s.pending.ascii = ascii;
        // REP memory is the last width-consuming char, not a zero-width
        // selector/combining mark.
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
        // `flush` itself checks the pending (the streaming hot path has an
        // empty pending on every control byte, so it returns immediately).
        s.flush();
        // Any control byte clears the REP (CSI b) last-character memory.
        s.last_char = None;
        match b {
            b'\r' => {
                s.carriage_return();
            }
            b'\n' | b'\x0b' | b'\x0c' => {
                // lf/vt/ff: index (keep column), or newline (reset column)
                // when LNM (`CSI 20h`) is set.
                s.index_or_newline();
            }
            // 8-bit C1 forms of the 7-bit ESC D/E/M: IND indexes, NEL is
            // cr+lf, ri reverse-indexes (vt100.net 8-bit controls).
            0x84 => s.index(),
            0x85 => s.newline(),
            0x8d => s.reverse_index(),
            // 8-bit HTS (`\x88`) is the 7-bit ESC H: set a tab stop.
            0x88 => {
                let x = s.cursor.x;
                s.tabs.set(x);
            }
            b'\t' => s.tab(),
            b'\x08' => {
                s.cursor_left(1);
            }
            b'\x7f' => {
                // DEL is the shell's erase char: destructive backspace, left
                // one cell and erase. At column 0 it is a no-op.
                s.scratch.set(Flags::WRAP_PENDING, false);
                if s.cursor.x == 0 {
                    return;
                }
                s.cursor.x -= 1;
                // A wide glyph's continuation cell: step back to its
                // leading cell so the erase clears the whole glyph and the
                // cursor lands on its start.
                let x = s.cursor.x;
                let on_continuation = {
                    let state = s.state_mut();
                    let y = state.cursor.y;
                    let cells = coerce_cells(
                        &mut state.lines,
                        &state.text,
                        state.offset,
                        y,
                    );
                    x < cells.len() && is_wide_trailer(cells, x)
                };
                if on_continuation {
                    s.cursor.x -= 1;
                }
                s.erase_chars(1, false);
            }
            // so / si / SS2 / SS3: the ISO 2022 charset-shift control bytes.
            0x0e..=0x0f | 0x8e..=0x8f => {
                s.buf.scs.apply_shift(b);
            }
            // BEL: ring the terminal bell (the host flashes/beeps).
            0x07 => s.shared.bell_pending = true,
            _ => {}
        }
    }
}

impl CellScreen {
    /// Write a direct width-0 mark (no buffered base) onto the cell before
    /// the cursor, and adjust the cursor for a VS16/VS15 widening/narrowing
    /// retroactively applied to that base.
    pub(crate) fn print_direct_mark(&mut self, mapped: char) {
        let pen = self.pen_attrs();
        // A VS16 widening a base on the rightmost column wraps the
        // grapheme to the next line (matching the buffered `put_run`
        // path) instead of overflowing the grid.
        if mapped == '\u{FE0F}' {
            // The rightmost drop/rewrap applies only when the VS16 attaches at
            // the cursor. With the grapheme open it attaches before, so the
            // rightmost cell is not its base (seed-531 `REP8 VS16`).
            let prefer_before = self.grapheme_open()
                && !self.scratch.contains(Flags::WRAP_PENDING);
            if !prefer_before {
                // A VS16 on the rightmost column: a width-1 VS target
                // with autowrap off is dropped (the base stays width 1);
                // an already-wide base attaches normally; autowrap on
                // rewraps.
                if self.vs16_drops_at_rightmost() {
                    return;
                }
                self.rewrap_vs16_base();
            }
        }
        self.bump_content();
        let before = self.cur_line().len();
        let x = self.cursor.x;
        // A mid-line VS16 widening overwrites the adjacent blank, so the length
        // delta is 0: compare the cell widths at and before the cursor before
        // and after, and the sum's change is the selector delta (the 126 B).
        let mid_line = x < before;
        let sum = |s: &mut Self, x: usize| -> isize {
            let state = s.state_mut();
            let y = state.cursor.y;
            let cells =
                coerce_cells(&mut state.lines, &state.text, state.offset, y);
            let w = |x: usize| cells.get(x).map_or(0, |c| c.width() as isize);
            w(x) + w(x.wrapping_sub(1))
        };
        let sum_before = if mid_line && crate::line::is_vs_selector(mapped) {
            sum(self, x)
        } else {
            0
        };
        let mut buf = [0_u8; 4];
        let mapped_s = mapped.encode_utf8(&mut buf);
        let written =
            self.write_at_cursor(mapped_s, 0, pen, false, None, true);
        // VS16/VS15 widen or narrow the base retroactively, so the line's cell
        // count and the cursor both advance by that delta; a plain mark leaves
        // both unchanged. The gap to the line end is padding already in `x`.
        let gap = x.saturating_sub(before);
        // VS15 narrows: the line shrinks, so the delta is negative and
        // the cursor retreats (a `saturating_sub` clamped it to 0, which
        // left the cursor one cell past the narrowed base).
        let mut widening =
            self.cur_line().len() as isize - (before + gap) as isize;
        if widening == 0 && sum_before != 0 {
            // The overwrite path: the length did not change, but the
            // base widened/narrowed: recover the delta from the width
            // sum change at the cursor.
            widening = sum(self, x) - sum_before;
        }
        // A plain mark that wrote a standalone cell advances the cursor
        // past it (the line-length `widening` is 0 when it overwrote a
        // standalone mark: seed 3's second mark after DECSTBM home).
        if !crate::line::is_vs_selector(mapped) && written > 0 {
            widening = written as isize;
        }
        // Clamp to the grid: a VS16 widening a base on the rightmost column
        // must not push the cursor past the last cell; set pending-wrap so the
        // next char wraps.
        // overwrite the widened base).
        let new_x = (x as isize + widening).max(0) as usize;
        self.cursor.x = new_x.min(self.last_col());
        if new_x > self.last_col()
            && self.buf.flags.contains(TermFlags::WRAPAROUND)
            && crate::line::is_vs_selector(mapped)
        {
            self.scratch.set(Flags::WRAP_PENDING, true);
        }
    }
}
