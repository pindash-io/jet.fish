// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The clustered line append path, streaming runs, blanks and marks.

use alloc::sync::Arc;
use alloc::vec::Vec;
use core::range::Range;

use jetfish_protocol::Hyperlink;

use super::{ClusteredLine, NO_EXTRA, Run, RunExtra};

impl ClusteredLine {
    /// Allocates a side-table slot for a hyperlink, or [`NO_EXTRA`].
    #[inline]
    fn hyperlink_extra(&mut self, hyperlink: Option<Arc<Hyperlink>>) -> u32 {
        if hyperlink.is_none() {
            return NO_EXTRA;
        }
        self.extras.push(RunExtra { hyperlink, styles: None, widths: None });
        (self.extras.len() - 1) as u32
    }

    /// Pushes a fresh text run with the hyperlink extra resolved, returning it.
    #[inline]
    fn push_text_run(
        &mut self,
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> &mut Run {
        let extra_idx = self.hyperlink_extra(hyperlink);
        self.push_run(Run::text(width, 0, style, extra_idx));
        self.runs.last_mut().expect("just pushed")
    }

    /// Merges `text` into the tail run when it matches the style and hyperlink,
    /// else pushes a fresh run, then appends. `merge_ok` and `extend` are the
    /// run-specific gate and width record; `non_ascii` marks the run non-ASCII.
    #[inline]
    fn merge_or_push(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &[u8],
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
        merge_ok: impl Fn(&Run) -> bool,
        extend: impl Fn(&mut Run, &mut Vec<RunExtra>),
        non_ascii: bool,
    ) -> u16 {
        let merged = match self.runs.last_mut() {
            Some(last)
                if !last.blank
                    && merge_ok(last)
                    && last.style == style
                    && last.hyperlink(&self.extras) == hyperlink.as_ref() =>
            {
                last.cell_width += width;
                if last.has_widths(&self.extras) {
                    extend(last, &mut self.extras);
                } else if non_ascii {
                    last.non_ascii = true;
                }
                true
            }
            _ => false,
        };
        if !merged {
            let run = self.push_text_run(width, style, hyperlink);
            if non_ascii {
                run.non_ascii = true;
            }
        }
        self.append_tail(arena, offset, text, width)
    }

    /// Returns the tail run's text.
    ///
    /// The last `text_len` bytes of the line.
    #[inline]
    fn run_prefix(range: Range<usize>, arena: &[u8], offset: usize, text_len: u32) -> &str {
        let end = range.end;
        let start = end - text_len as usize;
        core::str::from_utf8(&arena[offset + start..offset + end])
            .expect("text arena is always valid UTF-8")
    }

    /// Re-anchors the line's range to the arena tail, re-copying its text when
    /// a later append left it behind.
    #[inline]
    fn ensure_tail(&mut self, arena: &mut Vec<u8>, offset: usize) {
        let tail = arena.len() - offset;
        if self.range.start == 0 && self.range.end == 0 {
            if tail > 0 {
                self.range.start = tail;
                self.range.end = tail;
            }
        } else if self.range.end != tail {
            // The range fell out of the arena: reset to empty at the tail.
            let text = arena
                .get(offset + self.range.start..offset + self.range.end)
                .map_or_default(<[u8]>::to_vec);
            arena.reserve(text.len());
            arena.extend_from_slice(&text);
            self.range.start = tail;
            self.range.end = tail + text.len();
        }
    }

    fn push_text(&mut self, arena: &mut Vec<u8>, offset: usize, text: &str) {
        self.ensure_tail(arena, offset);
        arena.extend_from_slice(text.as_bytes());
        self.range.end += text.len();
        let Some(last) = self.runs.last_mut() else {
            return;
        };
        last.text_len = last.text_len.saturating_add(text.len() as u32);
    }

    /// Appends text like [`Self::push_text`] for a caller that already holds
    /// the tail run. Associated so `runs` and `text` borrow separately.
    #[inline]
    fn push_text_into(buf: &mut Vec<u8>, text: &[u8], last: &mut Run) {
        buf.extend_from_slice(text);
        last.text_len = last.text_len.saturating_add(text.len() as u32);
    }

    /// Appends `text` to the tail run, which the caller just pushed or
    /// merged, accounting the bytes and `width` cells.
    #[inline]
    fn append_tail(&mut self, arena: &mut Vec<u8>, offset: usize, text: &[u8], width: u16) -> u16 {
        self.ensure_tail(arena, offset);
        let last = self.runs.last_mut().expect("tail run");
        Self::push_text_into(arena, text, last);
        self.range.end += text.len();
        self.len += width as u32;
        width
    }

    /// Appends a pure-ASCII run, skipping [`Self::append_run`]'s emoji checks.
    ///
    /// # Panics
    ///
    /// Panics in debug builds if `text` is not ASCII.
    #[inline]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub fn append_ascii_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &[u8],
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> u16 {
        debug_assert!(text.is_ascii(), "run text must be ASCII");
        self.merge_or_push(
            arena,
            offset,
            text,
            width,
            style,
            hyperlink,
            |_| true,
            |last, extras| last.extend_widths(core::iter::repeat_n(1, text.len()), extras),
            false,
        )
    }

    /// Appends a standalone width-2 run, CJK/kana/fullwidth/emoji-presentation,
    /// no ZWJ/VS/combining, skipping [`Self::append_run`]'s mark/ZWJ/selector
    /// machinery.
    ///
    /// # Panics
    ///
    /// Panics in debug builds if `text` is ASCII or `width` is not twice its
    /// char count.
    #[inline]
    pub fn append_wide_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &str,
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
    ) -> u16 {
        debug_assert!(!text.is_ascii(), "wide-run text must be non-ASCII");
        debug_assert_eq!(width as usize, text.chars().count() * 2, "standalone width-2 run");
        self.merge_or_push(
            arena,
            offset,
            text.as_bytes(),
            width,
            style,
            hyperlink,
            |last| !last.dfa,
            |last, extras| {
                last.extend_widths(core::iter::repeat_n(2, text.chars().count()), extras);
            },
            true,
        )
    }

    /// Materializes a run's text as its per-char widths.
    ///
    /// 1 per byte when ASCII, else the whole-text DFA.
    fn materialize_prefix(run: &mut Run, prefix: &str, extras: &mut Vec<RunExtra>) {
        if prefix.is_ascii() {
            run.extend_widths(core::iter::repeat_n(1, prefix.len()), extras);
        } else {
            run.extend_widths(vtty_width::cell_widths(prefix).into_iter().map(|w| w as u8), extras);
        }
    }

    /// Records `text`'s per-char widths; `prefix` is the run's text before
    /// this run. A non-ASCII run with no record skips the store and re-derives
    /// on read.
    pub fn extend_widths(
        run: &mut Run,
        prefix: &str,
        text: &str,
        width: u16,
        widths: Option<&[u8]>,
        dfa: bool,
        extras: &mut Vec<RunExtra>,
    ) {
        if width == 0 {
            if !run.has_widths(extras) {
                Self::materialize_prefix(run, prefix, extras);
            }
            run.non_ascii = true;
            run.extend_widths(core::iter::repeat_n(0, text.chars().count()), extras);
            return;
        }
        if text.is_ascii() {
            if run.has_widths(extras) {
                run.extend_widths(core::iter::repeat_n(1, text.len()), extras);
            }
            return;
        }
        // The non-ASCII run.
        let owned: Vec<u8>;
        let ws: &[u8] = match widths {
            Some(w) => w,
            None => {
                owned = vtty_width::cell_widths(text).into_iter().map(|w| w as u8).collect();
                &owned
            }
        };
        if !run.has_widths(extras) {
            run.non_ascii = true;
            run.dfa |= dfa;
            return;
        }
        run.extend_widths(ws.iter().copied(), extras);
    }

    /// Converts the last gap cell to a space run.
    fn space_base_from_blank(&mut self, arena: &mut Vec<u8>, offset: usize) {
        self.ensure_tail(arena, offset);
        // Pop the last blank cell, from the leading `start_col` count or a blank
        // run, then append a 1-cell space run for the mark.
        let style = if self.runs.is_empty() {
            if self.start_col > 0 {
                self.start_col -= 1;
            }
            0
        } else {
            let last = self.runs.last_mut().expect("non-empty");
            let style = last.style;
            if last.cell_width > 1 {
                last.cell_width -= 1;
            } else {
                self.runs.pop();
            }
            style
        };
        self.push_run(Run::text(1, 1, style, NO_EXTRA));
        arena.push(b' ');
        self.range.end += 1;
    }

    /// Merges `text` into the tail run when the attrs, hyperlink and ZWJ state
    /// allow, else pushes a fresh run. Returns `true` when merged.
    fn merge_or_push_run(
        &mut self,
        arena: &[u8],
        offset: usize,
        text: &str,
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
        widths: Option<&[u8]>,
        dfa: bool,
        cur_width: usize,
        is_target: bool,
        zwj_open: bool,
        trailing_selector: bool,
    ) -> bool {
        // One `last_mut` lookup serves the merge check and the width bump. A text
        // run never merges into a gap run, and a 0-width mark always merges into
        // the last non-blank run.
        let merged = match self.runs.last_mut() {
            Some(last)
                if !last.blank
                    && (cur_width == 0
                        || (last.style == style
                            && last.hyperlink(&self.extras) == hyperlink.as_ref()
                            // A fresh base after a closed trailing ZWJ/VS must not
                            // merge: the DFA would re-join it as a 0-cell
                            // continuation and `to_cells` would drop its cells,
                            // the 58 B `❤ VS16 ZWJ ESC h 👩`.
                            && !(trailing_selector && !(zwj_open && is_target)))) =>
            {
                // The run's text before this run: only a 0-width mark needs it,
                // so compute it lazily and let the merge hot paths skip the arena
                // slice.
                let prefix = if cur_width == 0 {
                    Self::run_prefix(self.range, arena, offset, last.text_len)
                } else {
                    ""
                };
                if cur_width == 0 && last.style != style {
                    let prefix_chars = match (last.has_widths(&self.extras), last.non_ascii) {
                        (true, _) => last.widths(&self.extras).len(),
                        (false, true) => prefix.chars().count(),
                        (false, false) => last.text_len as usize,
                    };
                    last.record_mark_style(prefix_chars, style, &mut self.extras);
                }
                last.cell_width += width;
                Self::extend_widths(last, prefix, text, width, widths, dfa, &mut self.extras);
                true
            }
            _ => false,
        };
        if !merged {
            self.push_text_run(width, style, hyperlink);
            if let Some(last) = self.runs.last_mut() {
                Self::extend_widths(last, "", text, width, widths, dfa, &mut self.extras);
            }
        }
        merged
    }

    /// Appends a whole run, uniform attributes + hyperlink as one run,
    /// merging into the tail when the attrs and hyperlink match.
    #[inline]
    pub fn append_run(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &str,
        width: u16,
        style: u16,
        hyperlink: Option<Arc<Hyperlink>>,
        widths: Option<&[u8]>,
        zwj_open: bool,
        dfa: bool,
    ) -> u16 {
        // A zero-width mark with no visible base is dropped. Gate on the char's own
        // width, not the caller's cell count; autowrap-off writes a lone selector as
        // one cell.
        let first = text.chars().next().unwrap_or(' ');
        let ch_width = vtty_width::cell_width(first).unwrap_or(0);
        let mut promoted = false;
        if ch_width == 0
            && let Some(cells) = self.append_zero_width_mark(
                arena,
                offset,
                text,
                first,
                style,
                &hyperlink,
                &mut promoted,
            )
        {
            return cells;
        }
        // A trailing ZWJ/VS makes the run's first char a 0-cell continuation,
        // UAX #29 GB9: a control does not break, so the naive `width`
        // over-counts. The same scan is the merge guard, so it cannot be gated
        // on `zwj_open`.
        let trailing_selector = self.trailing_zwj(arena, offset);
        let (text, width, widths, rebound) = if let Some((t, w, ws)) =
            self.rebind_zwj_cont(arena, offset, text, width, widths, zwj_open, trailing_selector)
        {
            (t, w, ws, true)
        } else {
            (text, width, widths, false)
        };
        // The merge gate keys off the current first char: a 0-width mark merges,
        // but a width-consuming char after an open ZWJ merges only if it is a ZWJ
        // target. A keycap base `9` breaks it, the 10 B.
        let cur = text.chars().next().unwrap_or(' ');
        // Without a rebind `cur` is the original `first`, whose width is already
        // known: skip the second property lookup on the hot path.
        let cur_width = if rebound { vtty_width::cell_width(cur).unwrap_or(0) } else { ch_width };
        let is_target = vtty_width::is_zwj_target(cur);
        let merged = self.merge_or_push_run(
            arena,
            offset,
            text,
            width,
            style,
            hyperlink,
            widths,
            dfa,
            cur_width,
            is_target,
            zwj_open,
            trailing_selector,
        );
        self.push_text(arena, offset, text);
        // A VS16/VS15 selector changes the base's width retroactively: VS16 widens a
        // text-default emoji and VS15 narrows an emoji-presentation glyph; a ZWJ or
        // combining mark does not.
        let is_selector = crate::is_vs_selector(text.chars().next().unwrap_or('\0'));
        self.account_width(arena, offset, merged, width, is_selector, trailing_selector);
        width.saturating_add(promoted as u16)
    }

    /// Attaches or drops a zero-width mark at the base, handling the gap,
    /// lone-mark and space-then-two-marks promotions. `Some(advance)` means
    /// the run is consumed.
    fn append_zero_width_mark(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &str,
        first: char,
        style: u16,
        hyperlink: &Option<Arc<Hyperlink>>,
        promoted: &mut bool,
    ) -> Option<u16> {
        let is_selector = crate::is_selector(first);
        // A blank gap between cursor and base breaks the grapheme. A selector there is
        // stray; a plain mark converts the last blank to a space base, the `be59b297`
        // fix.
        let last_blank = self.runs.last().is_some_and(|c| c.blank)
            || (self.runs.is_empty() && self.start_col > 0);
        if last_blank && !is_selector {
            self.space_base_from_blank(arena, offset);
        }
        // The nearest visible base, skip 0-width marks: `❤+VS16`'s base is `❤`, not
        // the selector; a mark attaches to it, UAX #29 GB9.
        let last_visible =
            self.as_str(arena, offset).chars().rev().find(|&c| !vtty_width::is_zero_width(c));
        // A plain mark with no cell and no gap, a blank line is a standalone
        // 1-cell glyph. Gate on the DFA width, not `!is_selector`: U+FFA0 stays
        // 0-cell.
        if !is_selector
            && self.len == 0
            && self.start_col == 0
            && !self.blank
            && crate::first_cell_width(text) == Some(1)
        {
            let extra_idx = self.hyperlink_extra(hyperlink.clone());
            self.push_run(Run { non_ascii: true, dfa: true, ..Run::text(1, 0, style, extra_idx) });
            if let Some(last) = self.runs.last_mut() {
                last.extend_widths([1], &mut self.extras);
            }
            self.push_text(arena, offset, text);
            self.len += 1;
            return Some(1);
        }
        // A second plain mark after a space: promote the first to a standalone
        // cell so this one has a visible base, the DFA's whole-text rule.
        if !is_selector && last_visible == Some(' ') {
            let line = self.as_str(arena, offset);
            if let Some(last) = self.runs.last_mut()
                && !last.blank
            {
                let start = line.len().saturating_sub(last.text_len as usize);
                *promoted = last.promote_mark_after_space(&line[start..], &mut self.extras);
            }
            if *promoted {
                self.len += 1;
            }
        }
        let stray_mark = last_visible
            .is_some_and(|b| !vtty_width::Selector::from_char(first).is_attachable_to(b));
        // A plain combining mark attaches to a space base; only selectors treat a
        // trailing space as no base. Only a selector with no base is dropped.
        let space_base = last_visible == Some(' ');
        // No visible base: the empty line, a gap, or a standalone mark,
        // a 0-width mark promoted to its own cell is not a selector base.
        let no_base = last_visible.is_none();
        if stray_mark || (is_selector && (no_base || space_base || last_blank)) {
            // A direct mark dropped on an empty line past the content
            // materializes the leading gap, so a later lone mark drops.
            if self.runs.is_empty() && self.start_col > 0 {
                self.blank = true;
            }
            return Some(0);
        }
        None
    }

    /// Moves a run's 0-cell ZWJ continuation into the previous run, so
    /// the per-flush width cannot split the family into 2-cell glyphs.
    fn rebind_zwj_cont<'a>(
        &mut self,
        arena: &mut Vec<u8>,
        offset: usize,
        text: &'a str,
        width: u16,
        widths: Option<&'a [u8]>,
        zwj_open: bool,
        trailing_selector: bool,
    ) -> Option<(&'a str, u16, Option<&'a [u8]>)> {
        if !zwj_open || !trailing_selector || width == 0 {
            return None;
        }
        let first = text.chars().next()?;
        if !vtty_width::is_zwj_target(first) {
            return None;
        }
        let first_len = first.len_utf8();
        // Use the DFA width of the first char, its trailing selectors fold in, not the
        // native width: a `❤ VS16` continuation drops both cells, the 23 B seed-23
        // over-advance.
        let w = crate::first_cell_width(text).unwrap_or(0).min(width as usize) as u16;
        let mut buf = [0_u8; 4];
        let encoded = first.encode_utf8(&mut buf);
        self.push_text(arena, offset, encoded);
        // The continuation is 0 cells; record it. If the tail skipped its width
        // store, materialize its existing text first, per-char, so widths stay
        // aligned with `text_len`.
        let last_text_len = self.runs.last().map_or(0, |c| c.text_len as usize);
        let prefix = &Self::run_prefix(self.range, arena, offset, last_text_len as u32)
            [..last_text_len - first_len];
        if let Some(last) = self.runs.last_mut() {
            if !last.has_widths(&self.extras) {
                Self::materialize_prefix(last, prefix, &mut self.extras);
            }
            last.extend_widths(core::iter::repeat_n(0, 1), &mut self.extras);
        }
        let rest = text.split_at(first_len).1;
        Some((rest, width.saturating_sub(w), widths.map(|ws| ws.get(1..).unwrap_or_default())))
    }

    /// Finalizes the cell total, recomputing the last run when a selector
    /// or a merged family changed the base's width.
    fn account_width(
        &mut self,
        arena: &[u8],
        offset: usize,
        merged: bool,
        width: u16,
        is_selector: bool,
        trailing_selector: bool,
    ) {
        // Only a VS16/VS15 selector may change the base's width; a combining mark
        // or ZWJ must not re-widen a `REP`-flushed base, the 18 B seed-1. A char
        // merged into a trailing ZWJ still recomputes.
        if (width == 0 && is_selector) || (merged && trailing_selector && width > 0) {
            self.recompute_last_width(arena, offset, merged, width);
        } else {
            self.len += width as u32;
        }
    }

    /// Recomputes the last run's width after a VS16/VS15 selector or a merged
    /// ZWJ family changed it, then fixes `self.len` and the base run's width.
    fn recompute_last_width(&mut self, arena: &[u8], offset: usize, merged: bool, width: u16) {
        // Recompute the last run only: the DFA re-joins a fresh base after a
        // control-closed ZWJ and truncates it, the 37 B seed-37. Gap runs
        // carry no text.
        let (last_cells, last_text_len) = match self.runs.last() {
            Some(c) => (c.cell_width as u32, c.text_len as usize),
            None => (0, 0),
        };
        let last_text_start = self.range_len().saturating_sub(last_text_len);
        let ws = vtty_width::cell_widths(&self.as_str(arena, offset)[last_text_start..]);
        let last_correct: u32 = ws.iter().map(|&w| w as u32).sum();
        let last_widths: Vec<u8> = ws.into_iter().map(|w| w as u8).collect();
        if let Some(last) = self.runs.last_mut() {
            last.set_widths(last_widths, &mut self.extras);
        }
        // `merged` bumped the last run's width but not `self.len`: add the bump
        // back before subtracting, or it saturates to 0, the 78 B `REP`-family case.
        let correct = self
            .len
            .saturating_add(if merged { width as u32 } else { 0 })
            .saturating_sub(last_cells)
            + last_correct;
        let delta = last_correct as isize - last_cells as isize;
        self.len = correct;
        if delta < 0 {
            // VS15 narrowing: the base loses the cell, not the selector run,
            // so walk back past 0-width and blank runs and shrink the base.
            let mut remaining = delta.unsigned_abs() as u16;
            for c in self.runs.iter_mut().rev() {
                if c.blank || c.cell_width == 0 {
                    continue;
                }
                let take = remaining.min(c.cell_width);
                c.cell_width -= take;
                remaining -= take;
                if remaining == 0 {
                    break;
                }
            }
        } else if let Some(last) = self.runs.last_mut() {
            last.cell_width = (last.cell_width as isize + delta).max(0) as u16;
        }
    }

    /// Appends `n` blank cells as one gap run. The raw-`LF` hot path.
    #[inline]
    pub fn append_blanks(&mut self, n: usize) {
        // An all-blank line folds the gap into `start_col`: no run, no spill.
        // Once content exists the gap is mid-line and stays a blank run.
        if self.runs.is_empty() {
            self.start_col += n as u16;
        } else {
            self.append_blank_run(n);
        }
        self.len += n as u32;
    }

    /// Appends `n` materialized blank cells, `CUF`/`CHT` pad, not folded
    /// into `start_col`. A later mark treats them as a pad.
    pub fn append_materialized_blanks(&mut self, n: usize) {
        self.append_blank_run(n);
        self.len += n as u32;
    }

    /// Merges `n` blank cells into the tail gap run, or starts one.
    fn append_blank_run(&mut self, n: usize) {
        match self.runs.last_mut() {
            Some(last) if last.blank => last.cell_width += n as u16,
            _ => self.push_run(Run::blank(n as u16, 0)),
        }
    }
}
