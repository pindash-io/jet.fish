// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `CellScreen::apply`: execute a decoded [`Command`] against the cell grid.

use glam::{IVec2, USizeVec2};

use jetfish_color::Palette;
use jetfish_command::{
    Apply, Command, CsiCtx, Move, Osc52, OscCommand, Query, ShellPrompt, WindowCommand,
    resolve_color,
};
use jetfish_geometry::{CursorPos, TabStops};
use jetfish_line::is_wide_trailer;
use jetfish_log::escape_bytes;
use jetfish_style::{Attrs, Style};
use log::info;
use vtty::Perform as _;
use vtty::{ColorId, ColorSpec, CursorStyle, Effects, SgrEffect, TermFlags};
use vtty::{DEFAULT_BG_ID, DEFAULT_FG_ID};

use super::edit::Rect;
use super::{Cell, CellScreen, CellState, Flags, SavedFlags};
use crate::screen::{blank_cell, clamp_col, clamp_row, coerce_cells, erase_full};

impl CellScreen {
    /// Applies a [`Move`] command (cursor / line movement).
    fn apply_move(&mut self, m: Move) {
        match m {
            Move::To(pos) => self.move_to(pos),
            Move::Up(n) => self.move_vertical(IVec2::NEG_Y, n),
            Move::Down(n) => self.move_vertical(IVec2::Y, n),
            Move::Right(n) => {
                // CUF/HPR stop at the DECSLRM right margin when the cursor
                // is inside the region; outside the region they run to the
                // screen edge.
                let limit =
                    jetfish_geometry::high_limit(self.cursor.x, self.buf.margin.y, self.last_col());
                let new_x = (self.cursor.x + n).min(limit);
                // CUF pads the gap with blank cells: the cell grid's fixed
                // rows carry those blanks, so a later mark on them drops.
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
                self.move_vertical(IVec2::Y, n);
                self.carriage_return();
            }
            Move::PrevLine(n) => {
                self.move_vertical(IVec2::NEG_Y, n);
                self.carriage_return();
            }
            Move::NewLine => self.newline(),
            Move::Index => self.index(),
            Move::ReverseIndex => self.reverse_index(),
        }
    }

    /// Applies a [`Query`] command (produces a `pending_reply`).
    fn apply_query(&mut self, q: Query) {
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
            Query::ChecksumRect {
                id,
                top,
                left,
                bottom,
                right,
            } => {
                let reply = jetfish_command::decrcra_reply_for(
                    self.shared.grid,
                    id,
                    top,
                    left,
                    bottom,
                    right,
                    |row| {
                        // `viewport_start() + row` (no clamp): rows past the
                        // screen count as blank.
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

    /// ED (`CSI Ps J`).
    ///
    /// 0 below, 1 above, 2 all, 3 scrollback.
    fn apply_erase_display(&mut self, mode: u8, selective: bool) {
        // Any ED removes the decoded terminal image (Sixel / kitty / iTerm2)
        // so a subsequent redraw repaints a clean background.
        self.clear_image();
        match mode {
            0 => self.erase_to_end_of_display(selective),
            1 => self.erase_to_start_of_display(selective),
            2 if selective => self.clear_screen_selective(),
            2 => self.clear_screen(),
            3 => self.erase_scrollback(),
            // Kitty `CSI 22 J`: erase the scrollback and clear the screen.
            22 => {
                self.erase_scrollback();
                self.clear_screen();
            }
            _ => {}
        }
    }

    /// EL (`CSI Ps K`).
    ///
    /// 0 right, 1 left, 2 all.
    fn apply_erase_line(&mut self, mode: u8, selective: bool) {
        self.commit_pending_wrap();
        match mode {
            0 => self.erase_line_to_end(selective),
            1 => self.erase_line_to_start(selective),
            2 => self.erase_whole_line(selective),
            _ => {}
        }
    }

    /// Scroll the region `n` lines up (`up = true`) or down, preserving the
    /// cursor + pending-wrap (the content scrolls, the cursor stays). The
    /// common su/sd body.
    fn scroll_region(&mut self, n: usize, up: bool) {
        self.bump_content();
        let sb = self.scroll_bounds();
        // su/sd clamp to the region height.
        let n = n.min(sb.y.saturating_sub(sb.x) + 1);
        let old_x = self.cursor.x;
        let old_y = self.cursor.y;
        let old_wrap = self.scratch.contains(Flags::WRAP_PENDING);
        // Hoist the direction branch out of the loop: `up` is constant, so
        // each iteration is a branch-free single-line shift.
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

    /// SU (`CSI Ps S`).
    ///
    /// Scroll the region up `n` lines.
    fn scroll_up(&mut self, n: usize) {
        self.scroll_region(n, true);
    }

    /// SD (`CSI Ps T`).
    ///
    /// Scroll the region down `n` lines.
    fn scroll_down(&mut self, n: usize) {
        self.scroll_region(n, false);
    }

    /// DECSTBM (`CSI Ps;Ps r`): set the scroll region.
    fn set_scroll_region(&mut self, top: usize, bottom: usize) {
        // The scroll region is defined against the screen size, not the
        // current grid height (the main screen grid grows). DECSTBM with
        // top >= bottom is a no-op (xterm keeps the previous region).
        let Some(r) = jetfish_geometry::clamp_pair(top, bottom, self.last_row()) else {
            return;
        };
        self.scroll = r;
        // Home the cursor to the region top under origin mode, else the
        // viewport top (xterm `_setCursor`): the main screen keeps scrollback
        // above the grid. DECSTBM also zeroes the column and clears the wrap.
        self.home_cursor(0);
        // The DECSTBM home is a cursor move: it breaks an open-ZWJ grapheme,
        // matching `move_to`. `csi_dispatch` treats `r` as non-breaking, so
        // this home clears the flag itself (the 32 B).
        self.set_zwj_open(false);
    }

    /// DECSLRM (`CSI Pl;Pr s`).
    ///
    /// Sets the left/right margins (0-based), gated by DECLRMM (`?69h`).
    fn set_lr_margins(&mut self, left: usize, right: usize) {
        if !self
            .buf
            .flags
            .contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN)
        {
            return;
        }
        // Clamp to the last column and reject a degenerate region
        // (left >= right): vte keeps the previous margins.
        let Some(m) = jetfish_geometry::clamp_pair(left, right, self.last_col()) else {
            return;
        };
        self.buf.margin = m;
        // Home to (1,1): under DECOM that is the left margin / region top,
        // otherwise the viewport top-left.
        self.home_cursor(self.buf.margin.x);
    }

    /// TBC (`CSI Ps g`).
    ///
    /// 0 clears the tab at the cursor, 3 clears all.
    fn tab_clear(&mut self, mode: u8) {
        let x = self.cursor.x;
        self.tabs.tab_clear(mode, x);
    }

    /// CTC (`CSI Ps W`).
    ///
    /// 0/1 set, 2/3 clear current, 4 clear right, 5 all.
    fn tab_control(&mut self, mode: u8) {
        let x = self.cursor.x;
        self.tabs.tab_control(mode, x);
    }

    /// CHT (`CSI Ps I`).
    ///
    /// Cursor forward to the next tab stop.
    fn forward_tab(&mut self, n: usize) {
        for _ in 0..n {
            // At or right of the DECSLRM right margin, CHT does nothing.
            let Some(next) = self.tabs.next_clamped(self.cursor.x, self.buf.margin.y) else {
                break;
            };
            // CHT pads the gap: the fixed grid carries those blanks.
            self.pad_cursor_line_to(next);
            self.cursor.x = next;
        }
        // Tab is cursor motion: it clears the DEC pending-wrap state.
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// CBT (`CSI Ps Z`).
    ///
    /// Cursor backward to the previous tab stop. The leftmost limit is the
    /// DECSLRM left margin under origin mode, else column 0.
    fn backward_tab(&mut self, n: usize) {
        for _ in 0..n {
            let left_limit = if self.buf.flags.contains(TermFlags::ORIGIN) {
                self.buf.margin.x
            } else {
                0
            };
            // At or left of the limit, CBT does nothing.
            let Some(prev) = self.tabs.prev_clamped(self.cursor.x, left_limit) else {
                break;
            };
            self.cursor.x = prev;
        }
        // Tab is cursor motion: it clears the DEC pending-wrap state.
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// ECH (`CSI Ps X`).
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
        // ECH erasing at the right edge breaks the row's soft-wrap.
        cells.wrapped = false;
        let blank = blank_cell(&mut state.styles, pen_attrs, true);
        // ECH erases against the full line width, not just the
        // materialized content (like EL/ED): an empty line's implicit
        // trailing blanks must still take the erase pen.
        let end = (x + n).min(cols);
        erase_full(cells, x, end, selective, &blank);
    }

    /// The common ICH/DCH prologue.
    ///
    /// Commit the pending wrap, no-op outside the DECSLRM margins, clamp `n`
    /// to the cells left of the right margin, and return `(x, right, n, y)`
    /// for the caller's per-cell edit.
    fn ich_dch_bounds(&mut self, n: usize) -> Option<(usize, usize, usize, usize)> {
        self.bump_content();
        self.commit_pending_wrap();
        let x = self.cursor.x;
        // Outside the DECSLRM horizontal margins, ICH/DCH do nothing.
        if self.outside_margins(x) {
            return None;
        }
        // Clamp to the remaining cells to the DECSLRM right margin.
        let right = self.buf.margin.y;
        let n = n.min(right.saturating_sub(x) + 1);
        Some((x, right, n, self.cursor.y))
    }

    /// ICH (`CSI Ps @`).
    ///
    /// Insert `n` blank chars at the cursor.
    fn insert_chars(&mut self, n: usize) {
        let Some((x, right, n, y)) = self.ich_dch_bounds(n) else {
            return;
        };
        // ICH fills with the current background only (xterm): the inserted
        // blanks carry the SGR bg, not fg/bold/etc.
        let state = self.state_mut();
        let bg = state.pen.bg();
        let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
        let blank = blank_cell(&mut state.styles, Attrs::DEFAULT.with_bg(bg), true);
        // A cursor past the content materializes the implicit blanks up to it
        // first, then inserts at the cursor column: the blank must land at `x`,
        // not collapse to the line length (the 36 B seed-3 case).
        cells.extend_nulls(x);
        // Inserting into a wide char's trailer would split the glyph
        // (its lead keeps `width: 2` while the trailer is pushed away):
        // blank both halves first (the pen's background).
        if x < cells.len() && is_wide_trailer(cells, x) {
            cells[x - 1] = blank;
            cells[x] = blank;
        }
        // Insert the n blanks in one splice (O(n) shift), not n O(cells)
        // inserts: a large `CSI n @` was O(n^2).
        cells.splice(x..x, std::iter::repeat_n(blank, n));
        // Drop the rightmost cells of the margin region, preserving the
        // cells after the right margin. A wide char straddling the drop
        // boundary is dropped whole, not split.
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

    /// DCH (`CSI Ps P`).
    ///
    /// Delete `n` chars at the cursor.
    fn delete_chars(&mut self, n: usize) {
        let Some((x, right, n, y)) = self.ich_dch_bounds(n) else {
            return;
        };

        let state = self.state_mut();
        let cells = coerce_cells(&mut state.lines, &state.text, state.offset, y);
        // A line longer than the margin (autowrap-off overflow) shifts its
        // overflow into the margin on delete, so the fill goes after it, not at
        // the margin's last cell, which would orphan it (the `…104 9` case).
        let overflow = cells.len() > right + 1;
        // Drain the n cells in one shift (O(n)), not n O(cells) removes; a
        // large `CSI n P` was O(n^2). Blank the wide-char halves straddling
        // the drain boundaries (the per-cell loop did this per cell).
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
        // cells after the right margin.
        for _ in 0..n {
            let at = if overflow {
                right + 1
            } else {
                right.saturating_sub(n) + 1
            };
            if at <= cells.len() {
                cells.insert(at, Cell::null());
            }
        }
    }

    /// REP (`CSI Ps b`).
    ///
    /// Repeat the last graphic character `n` times.
    fn repeat_char(&mut self, n: usize) {
        let Some(ch) = self.last_char else {
            return;
        };
        // Flush the pending cluster first: REP is a control boundary, so the
        // buffered base (`❤ VS16`) is written and the repeat is a fresh `❤` at
        // native width, not merged into the VS16 cluster.
        self.flush();
        for _ in 0..n {
            self.print(ch);
        }
        // REP is a print: flush the repeated char immediately so it lands at
        // the cursor, and leave the
        // grapheme open: the next mark attaches to it, matching the line
        // screen's direct REP write.
        self.flush();
        self.open_grapheme();
    }

    /// DECSC (`ESC 7`).
    ///
    /// Save the cursor + SGR + charset + DECSCA + wrap, per DEC STD 070.
    fn save_cursor(&mut self) {
        self.save_decsc();
        // Mark the save as DECSC (a bare DECRC restores to viewport home).
        self.saved_flags.insert(SavedFlags::CURSOR_SET);
    }

    /// DECRC (`ESC 8`): restore the saved state.
    fn restore_cursor(&mut self) {
        // A bare DECRC (no prior DECSC) restores to the viewport home: the
        // top-left of the screen, column 0 included.
        self.cursor = if self.saved_flags.contains(SavedFlags::CURSOR_SET) {
            self.saved
        } else {
            USizeVec2::ZERO.with_y(self.viewport_base())
        };
        self.cursor.y = clamp_row(self.cursor.y, self.last_line_index());
        self.restore_decsc();
        self.ensure_line(self.cursor.y);
    }

    /// OSC 133: apply a shell-integration marker.
    fn apply_shell_integration(&mut self, prompt: ShellPrompt) {
        let action = self.buf.apply_shell_prompt(prompt);
        match action {
            b'C' => {
                self.output_start_row = Some(self.cursor.y);
            }
            b'A' => {
                // Collapse the wrapped prompt rows directly above the new prompt:
                // the shell redraws a single-line prompt, so only its own
                // continuation rows are stale. Walking while `wrapped` stops at
                // the prompt's first row, so history above is never touched.
                let mut top = self.cursor.y;
                while top > 0 && self.lines[top - 1].wrapped() {
                    top -= 1;
                }
                if top < self.cursor.y {
                    let end = self.cursor.y;
                    let drop = end - top;
                    self.lines.drain(top..end);
                    self.cursor.y = top;
                    CellState::shift_marker(&mut self.output_start_row, drop);
                    CellState::shift_marker(&mut self.input_start_row, drop);
                }
                self.scratch.set(Flags::PROMPT_REFLOWED, false);
                self.prompt_start_row = Some(self.cursor.y);
            }
            b'B' => {
                self.input_start_row = Some(self.cursor.y);
            }
            _ => {}
        }
    }
}

impl Apply for CellScreen {
    fn flush(&mut self) {
        // Delegate to the inherent `flush` (batched text run → grid writes).
        Self::flush(self);
    }

    fn decode_ctx(&self) -> CsiCtx {
        self.csi_ctx()
    }

    fn osc_policy(&self) -> Osc52 {
        self.shared.clipboard.policy
    }

    fn apply_sgr(&mut self, params: &[i32], sep: u16) {
        // A reset (`\x1b[m` / `\x1b[0m`) is just `pen = default`: apply it
        // directly, skipping the effect decode (the reset-before-every-word
        // corpus shape pays it 30× per line for nothing).
        if matches!(params, [] | [0]) {
            self.pen = Attrs::DEFAULT;
            return;
        }
        // The pen stays in a register for the whole sequence: one store to the
        // screen, instead of one per effect.
        let mut pen = self.pen;
        for e in Effects::new(params, sep) {
            pen = pen_after(self, pen, e);
        }
        self.pen = pen;
    }

    fn apply_effect(&mut self, e: SgrEffect) {
        self.pen = pen_after(self, self.pen, e);
    }

    fn dispatch_move(&mut self, m: Move) {
        self.apply_move(m);
    }

    fn dispatch_erase(&mut self, mode: u8, line: bool, selective: bool) {
        if line {
            self.apply_erase_line(mode, selective);
        } else {
            self.apply_erase_display(mode, selective);
        }
    }

    fn dispatch_mode(&mut self, code: i32, private: bool, on: bool) {
        let mode = TermFlags::from_mode_code(code, private);
        if !mode.is_empty() {
            self.set_mode(mode, on);
        }
    }

    fn move_to(&mut self, pos: CursorPos) {
        let row = self.viewport_row(pos.y);
        self.set_cursor(pos.x, row);
    }

    /// Reads and writes the screen's [`Attrs`] pen through the raw [`Style`]
    /// projection: a lossless `Copy` round-trip with no per-effect allocation.
    fn style(&self) -> Style {
        self.pen.to_style()
    }

    fn set_style(&mut self, style: Style) {
        self.pen = Attrs::from_style(style);
    }

    fn palette_mut(&mut self) -> &mut Palette {
        self.active_palette_mut()
    }

    fn color_stack_mut(&mut self) -> &mut Vec<(ColorId, ColorId)> {
        &mut self.buf.color_stack
    }

    fn apply(&mut self, cmd: Command) {
        match cmd {
            Command::Move(m) => self.apply_move(m),
            Command::EraseDisplay(mode) => {
                self.apply_erase_display(mode, false);
            }
            Command::EraseLine(mode) => self.apply_erase_line(mode, false),
            Command::SelectiveEraseDisplay(mode) => {
                self.apply_erase_display(mode, true);
            }
            Command::SelectiveEraseLine(mode) => {
                self.apply_erase_line(mode, true);
            }
            Command::Decsca(mode) => self.decsdca = mode.clamp(0, 2),
            Command::Sgr(sgr) => self.sgr(&sgr.params, sgr.sep),
            Command::SetMode { mode, on } => self.set_mode(mode, on),
            Command::SetModes { modes, on } => {
                for mode in modes {
                    self.set_mode(mode, on);
                }
            }
            Command::SaveModes(codes) => {
                for code in codes {
                    let mode = TermFlags::from_any_mode_code(code);
                    if mode == TermFlags::NONE {
                        continue;
                    }
                    let on = self.mode_state(mode);
                    self.saved_modes.set(mode, on);
                    self.saved_mask.insert(mode);
                }
            }
            Command::RestoreModes(codes) => {
                for code in codes {
                    let mode = TermFlags::from_any_mode_code(code);
                    if mode == TermFlags::NONE {
                        continue;
                    }
                    if !self.saved_mask.contains(mode) {
                        continue;
                    }
                    let on = self.saved_modes.contains(mode);
                    self.set_mode(mode, on);
                }
            }
            Command::ScrollUp(n) => self.scroll_up(n),
            Command::ScrollDown(n) => self.scroll_down(n),
            Command::SetScrollRegion { top, bottom } => {
                self.set_scroll_region(top, bottom);
            }
            Command::SetLeftRightMargins { left, right } => {
                self.set_lr_margins(
                    left.unwrap_or(self.buf.margin.x),
                    right.unwrap_or(self.buf.margin.y),
                );
            }
            Command::TabSet => {
                let x = self.cursor.x;
                self.tabs.set(x);
            }
            Command::TabEvery8 => {
                // DECST8C: reset tabs every 8 columns, first stop at 8
                // (never 0).
                self.tabs = TabStops::new(self.shared.grid.x);
            }
            Command::TabClear(mode) => self.tab_clear(mode),
            Command::TabControl(mode) => self.tab_control(mode),
            Command::ForwardTab(n) => self.forward_tab(n),
            Command::BackwardTab(n) => self.backward_tab(n),
            Command::AlignmentTest => self.alignment_test(),
            Command::EraseChars(n) => self.erase_chars(n, false),
            Command::SelectiveEraseChars(n) => self.erase_chars(n, true),
            Command::InsertChars(n) => self.insert_chars(n),
            Command::DeleteChars(n) => self.delete_chars(n),
            Command::InsertLines(n) => self.insert_lines(n),
            Command::DeleteLines(n) => self.delete_lines(n),
            Command::ScrollRight(_) => {
                // SR (`CSI Ps sp A`) is unimplemented.
            }
            Command::ScrollLeft(_) => {
                // SL (`CSI Ps sp @`) is unimplemented.
            }
            Command::InsertColumns(_) => {
                // DECIC (`CSI Ps ' }`) is unimplemented.
            }
            Command::DeleteColumns(_) => {
                // DECDC (`CSI Ps ' ~`) is unimplemented.
            }
            // Rectangular ops (DECSERA / DECFRA). CopyRect stays a no-op
            // (single-page copy).
            Command::EraseRect {
                top,
                left,
                bottom,
                right,
            } => {
                self.fill_rect(
                    ' ',
                    Rect {
                        top,
                        left,
                        bottom,
                        right,
                    },
                );
            }
            Command::FillRect {
                ch,
                top,
                left,
                bottom,
                right,
            } => {
                self.fill_rect(
                    ch,
                    Rect {
                        top,
                        left,
                        bottom,
                        right,
                    },
                );
            }
            Command::CopyRect { .. } => {}
            Command::ChangeRectAttrs {
                top,
                left,
                bottom,
                right,
                set,
                mask,
                value,
            } => {
                self.apply_rect_attrs(
                    Rect {
                        top,
                        left,
                        bottom,
                        right,
                    },
                    set,
                    mask,
                    value,
                );
            }
            Command::Repeat(n) => self.repeat_char(n),
            Command::SaveCursor => self.save_cursor(),
            // `CSI s` (0 params): scosc when DECLRMM is off, DECSLRM with
            // default (full-width) margins when on.
            Command::AnsiSaveCursor => {
                if self
                    .buf
                    .flags
                    .contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN)
                {
                    self.buf.margin =
                        USizeVec2::ZERO.with_y(self.shared.grid.x.max(1).saturating_sub(1));
                    self.home_cursor(0);
                } else {
                    self.save_cursor();
                }
            }
            Command::RestoreCursor => self.restore_cursor(),
            Command::PushColors => self.push_colors(),
            Command::PopColors => self.pop_colors(),
            Command::ReportColors => {
                self.reply_color_stack_report();
            }
            Command::SetKeypad(on) => {
                self.buf.flags.set(TermFlags::KEYPAD_KEYS, on);
            }
            Command::CharsetDesignate { g, charset } => {
                self.buf.scs.designate(g, charset);
            }
            Command::LockingShift(g) => {
                self.buf.scs.shift(g);
            }
            Command::Reset => self.reset(),
            Command::SoftReset => self.soft_reset(),
            Command::Query(q) => self.apply_query(q),
            Command::CursorShape(param) => {
                self.apply_cursor_shape(param);
            }
            Command::Osc(OscCommand::CursorShape(param)) => {
                self.buf.cursor_shape = CursorStyle::from_osc(param);
            }
            Command::Osc(OscCommand::MouseCursor(name)) => {
                self.set_mouse_cursor(name);
            }
            Command::Scp(path) => self.char_path = path,
            Command::ModifyOtherKeys(mode) => {
                self.buf.modify_other_keys = mode;
            }
            Command::SetTitleMode(mode) => self.set_title_mode(mode),
            Command::Window(WindowCommand::ResizeTextArea { rows, cols }) => {
                self.request_resize(rows, cols);
            }
            Command::Osc(OscCommand::SetTitle(t)) => self.set_title(t),
            Command::Window(WindowCommand::PushTitle) => self.push_title(),
            Command::Window(WindowCommand::PopTitle) => self.pop_title(),
            Command::Osc(OscCommand::Notify(msg)) => self.notify(msg),
            Command::Osc(OscCommand::Notification(n)) => {
                self.notify_full(n.title, n.body);
            }
            Command::Osc(OscCommand::SetClipboard(c)) => {
                self.set_clipboard(c.as_bytes());
            }
            Command::Osc(OscCommand::SetHyperlink(link)) => {
                self.pen_hyperlink = link.map(|h| {
                    self.shared
                        .extend
                        .hyperlink_arcs
                        .entry(h.clone())
                        .or_insert_with(|| std::sync::Arc::new(h))
                        .clone()
                });
            }
            Command::Osc(OscCommand::SetCwd(cwd)) => self.cwd = Some(cwd),
            Command::Osc(OscCommand::ShellIntegration(prompt)) => {
                self.apply_shell_integration(prompt);
            }
            Command::Osc(OscCommand::Progress(progress)) => {
                self.buf.apply_progress(progress);
            }
            Command::Osc(OscCommand::SetTabTitle(_)) => {
                // ConEmu tab title: parsed but not wired to the window shell
                // (multi-tab titles are a `jetfish_window` concern).
            }
            Command::Osc(OscCommand::Color(color)) => self.apply_color(color),
            Command::Osc(OscCommand::KittyColor(ops)) => {
                self.apply_kitty_color(&ops);
            }
            Command::KittyKeyboardPush(flags) => {
                self.keyboard.push(flags);
            }
            Command::KittyKeyboardSet { flags, mode } => {
                self.keyboard.set(flags, mode);
            }
            Command::KittyKeyboardPop(n) => {
                for _ in 0..n {
                    self.keyboard.pop();
                }
            }
            #[cfg(feature = "kitty")]
            Command::KittyImage(img) => self.place_kitty_image(&img),
            #[cfg(feature = "iterm2")]
            Command::Iterm2Image(img) => self.place_iterm2_image(&img),
        }
    }
}

/// The pen after applying `e`.
///
/// The packed `Attrs` carries the style, so no `Style` round-trip is needed.
/// Colours resolve against `s`'s palette.
#[inline]
fn pen_after(s: &mut CellScreen, pen: Attrs, e: SgrEffect) -> Attrs {
    match e {
        SgrEffect::Reset => Attrs::DEFAULT,
        SgrEffect::Set(f) => pen.apply_flags(f, true),
        SgrEffect::Clear(f) => pen.apply_flags(f, false),
        SgrEffect::Underline(u) => pen.with_underline_style(u),
        SgrEffect::Fg(spec) => {
            let color = resolve_pen_color(s, spec, DEFAULT_FG_ID);
            pen.with_fg(color)
        }
        SgrEffect::Bg(spec) => {
            let color = resolve_pen_color(s, spec, DEFAULT_BG_ID);
            pen.with_bg(color)
        }
        SgrEffect::UnderlineColor(spec) => {
            let color = resolve_pen_color(s, spec, pen.fg());
            pen.with_underline_color(Some(color))
        }
        SgrEffect::ClearUnderlineColor => pen.with_underline_color(None),
    }
}

/// Resolves a color spec for the pen.
///
/// ANSI/256-color never touch the palette (skip the `palette_mut()`
/// materialize + `Arc` clone); only truecolor mutates it.
fn resolve_pen_color(s: &mut CellScreen, spec: ColorSpec, default: ColorId) -> ColorId {
    match spec {
        ColorSpec::Rgb(rgb) => s.palette_mut().insert_rgb(rgb),
        _ => resolve_color(spec, default),
    }
}
