// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `CellScreen::apply`.

//! The screen-mutating helpers behind [`super::Apply`].

use super::*;

impl CellScreen {
    /// Interns a hyperlink, deduplicating repeated `OSC 8` URLs to one `Arc`.
    pub(super) fn intern_hyperlink(&mut self, h: Hyperlink) -> alloc::sync::Arc<Hyperlink> {
        // Look up by reference first: a re-opened link avoids the clone.
        if let Some(existing) = self.shared.extend.hyperlink_arcs.get(&h) {
            return existing.clone();
        }
        let arc = alloc::sync::Arc::new(h);
        self.shared.extend.hyperlink_arcs.insert(arc.as_ref().clone(), arc.clone());
        arc
    }

    /// Applies a [`Move`] command, cursor / line movement.
    pub(super) fn apply_move(&mut self, m: Move) {
        match m {
            Move::To(pos) => self.move_to(pos),
            Move::Up(n) => self.move_vertical(false, n),
            Move::Down(n) => self.move_vertical(true, n),
            Move::Right(n) => {
                // `CUF`/`HPR` stop at the `DECSLRM` right margin when the cursor
                // is inside the region; outside the region they run to the
                // screen edge.
                let limit =
                    jetfish_geometry::high_limit(self.cursor.x, self.buf.margin.y, self.last_col());
                let new_x = (self.cursor.x + n).min(limit);
                // `CUF` pads the gap with blank cells, so a later mark on them
                // drops.
                if new_x > self.cursor.x {
                    self.pad_cursor_line_to(new_x);
                }
                self.cursor.x = new_x;
                self.scratch.set(Flags::WRAP_PENDING, false);
            }
            Move::Left(n) => {
                self.cursor_left(n);
            }
            Move::Col(col) => {
                self.cursor.x = clamp_col(col, self.last_col());
                self.scratch.set(Flags::WRAP_PENDING, false);
            }
            Move::Row(row) => {
                let row = self.viewport_row(row);
                self.ensure_line(row);
                self.cursor.y = row;
                self.scratch.set(Flags::WRAP_PENDING, false);
            }
            Move::NextLine(n) => {
                self.move_vertical(true, n);
                self.carriage_return();
            }
            Move::PrevLine(n) => {
                self.move_vertical(false, n);
                self.carriage_return();
            }
            Move::NewLine => self.newline(),
            Move::Index => self.index(),
            Move::ReverseIndex => self.reverse_index(),
        }
    }

    /// Applies a [`Query`] command, produces a `pending_reply`.
    pub(super) fn apply_query(&mut self, q: Query) {
        // Payload-carrying queries decoded with screen state stay here.
        match q {
            Query::Mode { param, private } => {
                self.reply_decrqm(param, private);
            }
            Query::Setting(setting) => {
                self.reply_decrqss(&setting);
            }
            Query::Termcap(cap) => {
                self.reply_termcap(&cap);
            }
            Query::Clipboard(selector) => {
                self.set_clipboard_query(selector);
            }
            Query::ChecksumRect { id, top, left, bottom, right } => {
                let reply = jetfish_command::decrcra_reply_for(
                    self.shared.grid,
                    id,
                    top,
                    left,
                    bottom,
                    right,
                    |row| {
                        // `viewport_start() + row` is unclamped, so rows past
                        // the screen count as blank.
                        self.lines
                            .get(self.viewport_start() + row)
                            .map(|line| line.text(&self.text, self.offset))
                    },
                );
                self.push_reply(reply.as_bytes());
            }
            q => {
                let ctx =
                    self.query_context(self.cursor_report_position(), self.keyboard.flags.bits());
                if let Some(b) = ctx.query_reply(&q, self.active_palette()) {
                    if matches!(q, Query::Version) {
                        info!(target: "query", "xtversion reply: {}", escape_bytes(b.as_bytes()));
                    }
                    self.push_reply(b.as_bytes());
                }
            }
        }
    }

    /// `ED`, `CSI Ps J`.
    ///
    /// 0 below, 1 above, 2 all, 3 scrollback.
    pub(super) fn apply_erase_display(&mut self, mode: u8, selective: bool) {
        // Any `ED` removes the decoded terminal image.
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        self.clear_image();
        match mode {
            0 => self.erase_to_end_of_display(selective),
            1 => self.erase_to_start_of_display(selective),
            2 if selective => self.clear_screen_selective(),
            2 => self.clear_screen(),
            3 => self.erase_scrollback(),
            // Kitty `CSI 22 J` erases the scrollback and clears the screen.
            22 => {
                self.erase_scrollback();
                self.clear_screen();
            }
            _ => {}
        }
    }

    /// `EL`, `CSI Ps K`.
    ///
    /// 0 right, 1 left, 2 all.
    pub(super) fn apply_erase_line(&mut self, mode: u8, selective: bool) {
        self.commit_pending_wrap();
        match mode {
            0 => self.erase_line_to_end(selective),
            1 => self.erase_line_to_start(selective),
            2 => self.erase_whole_line(selective),
            _ => {}
        }
    }

    /// Scrolls the region `n` lines up or down, preserving the cursor.
    pub(super) fn scroll_region(&mut self, n: usize, up: bool) {
        self.bump_content();
        let sb = self.scroll_bounds();
        // `SU`/`SD` clamp to the region height.
        let n = n.min(sb.y.saturating_sub(sb.x) + 1);
        let old_x = self.cursor.x;
        let old_y = self.cursor.y;
        let old_wrap = self.scratch.contains(Flags::WRAP_PENDING);
        // Hoist the direction branch out of the loop.
        if up {
            for _ in 0..n {
                self.scroll_up_one(sb.x, sb.y, false);
            }
        } else {
            for _ in 0..n {
                self.scroll_down_one(sb.x);
            }
        }
        self.cursor.x = clamp_col(old_x, self.last_col());
        self.cursor.y = clamp_row(old_y, self.last_line_index());
        self.scratch.set(Flags::WRAP_PENDING, old_wrap);
    }

    /// `SU`, `CSI Ps S`.
    ///
    /// Scrolls the region up `n` lines.
    pub(super) fn scroll_up(&mut self, n: usize) {
        self.scroll_region(n, true);
    }

    /// `SD`, `CSI Ps T`.
    ///
    /// Scrolls the region down `n` lines.
    pub(super) fn scroll_down(&mut self, n: usize) {
        self.scroll_region(n, false);
    }

    /// Sets the scroll region, `CSI Ps;Ps r`.
    pub(super) fn set_scroll_region(&mut self, top: usize, bottom: usize) {
        // The scroll region is defined against the screen size, not the
        // current grid height, the main screen grid grows. `DECSTBM` with
        // top >= bottom is a no-op, xterm keeps the previous region.
        let Some(r) = jetfish_geometry::clamp_pair(top, bottom, self.last_row()) else {
            return;
        };
        self.scroll = r;
        // Home the cursor to the region top under origin mode, else the
        // viewport top.
        self.home_cursor(0);
        // The `DECSTBM` home breaks an open-ZWJ grapheme.
        self.set_zwj_open(false);
    }

    /// `DECSLRM`, `CSI Pl;Pr s`.
    ///
    /// Sets the left/right margins, 0-based, gated by `DECLRMM`, `?69h`.
    pub(super) fn set_lr_margins(&mut self, left: usize, right: usize) {
        if !self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN) {
            return;
        }
        // Clamps to the grid and rejects a degenerate region,
        // `left >= right`, keeping the previous margins like vte.
        let Some(m) = jetfish_geometry::clamp_pair(left, right, self.last_col()) else {
            return;
        };
        self.buf.margin = m;
        // Homes the cursor to (1,1), the left margin and region top under
        // `DECOM` and the viewport top-left otherwise.
        self.home_cursor(self.buf.margin.x);
    }

    /// Clears a tab stop, `TBC` / `CSI Ps g`.
    ///
    /// 0 clears the tab at the cursor, 3 clears all.
    pub(super) fn tab_clear(&mut self, mode: u8) {
        let x = self.cursor.x;
        self.tabs.tab_clear(mode, x);
    }

    /// Sets or clears tab stops, `CTC` / `CSI Ps W`.
    ///
    /// 0/1 set, 2/3 clear current, 4 clear right, 5 all.
    pub(super) fn tab_control(&mut self, mode: u8) {
        let x = self.cursor.x;
        self.tabs.tab_control(mode, x);
    }

    /// `CHT`, `CSI Ps I`.
    ///
    /// Cursor forward to the next tab stop.
    pub(super) fn forward_tab(&mut self, n: usize) {
        for _ in 0..n {
            // At or right of the `DECSLRM` right margin, `CHT` does nothing.
            let Some(next) = self.tabs.next_clamped(self.cursor.x, self.buf.margin.y) else {
                break;
            };
            // `CHT` pads the gap: the fixed grid carries those blanks.
            self.pad_cursor_line_to(next);
            self.cursor.x = next;
        }
        // Tab is cursor motion: it clears the `DEC` pending-wrap state.
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// Moves the cursor backward to the previous tab stop, `CSI Ps Z`.
    pub(super) fn backward_tab(&mut self, n: usize) {
        for _ in 0..n {
            let left_limit =
                if self.buf.flags.contains(TermFlags::ORIGIN) { self.buf.margin.x } else { 0 };
            // At or left of the limit, `CBT` does nothing.
            let Some(prev) = self.tabs.prev_clamped(self.cursor.x, left_limit) else {
                break;
            };
            self.cursor.x = prev;
        }
        // Tab is cursor motion: it clears the `DEC` pending-wrap state.
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// `ECH`, `CSI Ps X`.
    ///
    /// Erase `n` chars at the cursor.
    pub(crate) fn erase_chars(&mut self, n: usize, selective: bool) {
        self.bump_content();
        self.commit_pending_wrap();
        let x = self.cursor.x;
        let cols = self.shared.grid.x;
        let pen_attrs = self.pen_attrs();
        let state = self.state_mut();
        let y = state.cursor.y;
        let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
        // `ECH` erasing at the right edge breaks the row's soft-wrap.
        cells.wrapped = false;
        let blank = Cell::blank(&mut state.styles, pen_attrs, true);
        // `ECH` erases against the full line width, not just the materialized
        // content.
        let end = (x + n).min(cols);
        erase_full(cells, x, end, selective, blank);
    }

    /// Commits the pending wrap, no-ops outside the `DECSLRM` margins, and clamps
    /// `n` to the cells left of the right margin, the `ICH`/`DCH` prologue.
    pub(super) fn ich_dch_bounds(&mut self, n: usize) -> Option<(usize, usize, usize, usize)> {
        self.bump_content();
        self.commit_pending_wrap();
        let x = self.cursor.x;
        // Outside the `DECSLRM` horizontal margins, `ICH`/`DCH` do nothing.
        if self.outside_margins(x) {
            return None;
        }
        // Clamp to the remaining cells to the `DECSLRM` right margin.
        let right = self.buf.margin.y;
        let n = n.min(right.saturating_sub(x) + 1);
        Some((x, right, n, self.cursor.y))
    }

    /// `ICH`, `CSI Ps @`.
    ///
    /// Inserts `n` blank chars at the cursor.
    pub(super) fn insert_chars(&mut self, n: usize) {
        let Some((x, right, n, y)) = self.ich_dch_bounds(n) else {
            return;
        };
        // `ICH` fills with the current background only, xterm: the inserted
        // blanks carry the `SGR` bg, not fg/bold/etc.
        let state = self.state_mut();
        let bg = state.pen.bg();
        let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
        let blank = Cell::blank(&mut state.styles, Attrs::DEFAULT.with_bg(bg), true);
        // A cursor past the content materializes the implicit blanks up to it
        // first, so the blank lands at `x`.
        cells.extend_nulls(x);
        // Inserting into a wide char's trailer would split the glyph; blank
        // both halves first.
        if x < cells.len() && is_wide_trailer(cells, x) {
            cells[x - 1] = blank;
            cells[x] = blank;
        }
        // Insert the n blanks in one splice, not n inserts.
        cells.splice(x..x, core::iter::repeat_n(blank, n));
        // Drop the rightmost cells of the margin region, preserving the cells
        // after the right margin.
        let drop = right + 1;
        let end = (drop + n).min(cells.len());
        if end > drop {
            if drop < cells.len() && is_wide_trailer(cells, drop) {
                cells[drop - 1] = blank;
            }
            if end < cells.len() && is_wide_trailer(cells, end) {
                cells[end] = blank;
            }
            cells.drain(drop..end);
        }
    }

    /// `DCH`, `CSI Ps P`.
    ///
    /// Deletes `n` chars at the cursor.
    pub(super) fn delete_chars(&mut self, n: usize) {
        let Some((x, right, n, y)) = self.ich_dch_bounds(n) else {
            return;
        };

        let state = self.state_mut();
        let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
        // A line longer than the margin, autowrap-off overflow shifts its
        // overflow into the margin on delete, so the fill goes after it, not
        // at the margin's last cell, which would orphan it.
        let overflow = cells.len() > right + 1;
        // Drain the n cells in one O(n) shift, not n removes. Blank the
        // wide-char halves straddling the drain boundaries.
        let end = (x + n).min(cells.len());
        if end > x {
            if x < cells.len() && is_wide_trailer(cells, x) {
                cells[x - 1] = Cell::null();
            }
            if end < cells.len() && is_wide_trailer(cells, end) {
                cells[end] = Cell::null();
            }
            cells.drain(x..end);
        }
        // Fill blanks at the right edge of the margin region, preserving the
        // cells after the right margin. One splice, O(n) shift, not n
        // O(cells) inserts: a large `CSI Ps P` was O(n^2), mirroring the
        // `ICH` fix above.
        let at = if overflow { right + 1 } else { right.saturating_sub(n) + 1 };
        if at <= cells.len() {
            cells.splice(at..at, core::iter::repeat_n(Cell::null(), n));
        }
    }

    /// `REP`, `CSI Ps b`.
    ///
    /// Repeat the last graphic character `n` times.
    pub(super) fn repeat_char(&mut self, n: usize) {
        let Some(ch) = self.last_char else {
            return;
        };
        // Flush the pending cluster first: `REP` is a control boundary.
        self.flush();
        for _ in 0..n {
            self.print(ch);
        }
        // `REP` is a print: flush the char so it lands at the cursor, then leave
        // the grapheme open for the next mark.
        self.flush();
        self.open_grapheme();
    }

    /// `DECSC`, `ESC 7`.
    ///
    /// Saves the cursor + `SGR` + charset + `DECSCA` + wrap, per `DEC STD 070`.
    pub(super) fn save_cursor(&mut self) {
        self.save_decsc();
        // Mark the save as `DECSC`, a bare `DECRC` restores to viewport home.
        self.saved.flags.insert(SavedFlags::CURSOR_SET);
    }

    /// Restores the saved state, `ESC 8`.
    pub(super) fn restore_cursor(&mut self) {
        // A bare `DECRC`, no prior `DECSC`, restores to the viewport home: the
        // top-left of the screen, column 0 included.
        self.cursor = if self.saved.flags.contains(SavedFlags::CURSOR_SET) {
            self.saved.cursor
        } else {
            USizeVec2::ZERO.with_y(self.viewport_base())
        };
        self.cursor.y = clamp_row(self.cursor.y, self.last_line_index());
        self.restore_decsc();
        self.ensure_line(self.cursor.y);
    }

    /// Applies a shell-integration marker, `OSC 133`.
    pub(super) fn apply_shell_integration(&mut self, prompt: ShellPrompt) {
        let action = self.buf.apply_shell_prompt(prompt);
        match action {
            b'C' => {
                self.output_start_row = Some(self.cursor.y);
            }
            b'A' => {
                let top = self.prompt_top_row();
                if top < self.cursor.y {
                    let end = self.cursor.y;
                    let drop = end - top;
                    self.lines.drain(top..end);
                    self.cursor.y = top;
                    CellState::shift_marker(&mut self.output_start_row, drop);
                    CellState::shift_marker(&mut self.input_start_row, drop);
                }
                self.scratch.set(Flags::PROMPT_REFLOWED, false);
                self.scratch.set(Flags::INPUT_STARTED, false);
                self.prompt_start_row = Some(self.cursor.y);
            }
            b'B' => {
                self.input_start_row = Some(self.cursor.y);
                self.scratch.set(Flags::INPUT_STARTED, true);
            }
            _ => {}
        }
    }

    /// Returns the prompt's first row.
    pub(super) fn prompt_top_row(&self) -> usize {
        let output = self.output_start_row.unwrap_or(usize::MAX);
        let mut top = self.cursor.y;
        while top > 0 && self.lines[top - 1].wrapped() && (top - 1) < output {
            top -= 1;
        }
        top
    }
}
