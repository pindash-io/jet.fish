// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Grid geometry: cursor motion, scroll, and viewport mapping.

use glam::USizeVec2;

use vtty::TermFlags;

use jetfish_protocol::{CursorPos, ScrollRegion};

use super::MAX_LINES;
use super::{CellScreen, Flags};
use super::{clamp_col, clamp_row};
use crate::line::Line;

impl CellScreen {
    /// Set the grid height (for the alternate screen).
    pub fn set_rows(&mut self, rows: usize) {
        let old_rows = self.shared.grid.y;
        let rows = rows.max(1);
        // `remaining` = blank rows below the cursor (the reflow's
        // `remaining_rows`); `content_lines` = the content up to the cursor.
        let remaining = (old_rows > 0)
            .then(|| self.last_line_index().saturating_sub(self.cursor.y));
        let content_lines = self.cursor.y.saturating_add(1);
        self.shared.grid.y = rows;
        self.resize(rows);
        // Bottom-anchor (rotate the blank padding below the cursor above the
        // content) when the content fills the viewport; a PROMPT_REFLOWED grow
        // keeps the reflow's `remaining` rows. Content < rows stays top-
        // anchored. MAIN-screen only: the ALT screen is top-anchored.
        let bottom_fill = !self.0.is_alt() && content_lines >= rows;
        let reflow_grow = bottom_fill
            && rows > old_rows
            && self.scratch.contains(Flags::PROMPT_REFLOWED)
            && remaining.is_some_and(|r| r > 0);
        if reflow_grow || bottom_fill {
            let rem = if reflow_grow { remaining.unwrap_or(0) } else { 0 };
            let target = self.lines.len().saturating_sub(rem + 1);
            let shift = target.saturating_sub(self.cursor.y);
            // Only rotate blank padding: a TUI keeps non-blank rows below its
            // cursor (the box's bottom border), and rotating those wraps the
            // border onto the scrollback top: the 'zi output overlaps' bug.
            let below_blank =
                self.lines.iter().skip(self.cursor.y.saturating_add(1)).all(
                    |l| l.text(&self.text, self.offset).trim().is_empty(),
                );
            if reflow_grow || below_blank {
                self.lines.rotate_right(shift);
                self.cursor.y = clamp_row(target, self.last_line_index());
                // The content slid down by `shift`: slide the OSC 133 markers
                // down with it so `prompt_start_row` stays on the prompt.
                self.slide_markers_down(shift);
            }
        }
    }

    /// Update the grid height for a MAIN-screen TUI (fzf/zi) without dropping
    /// the blank rows below its cursor: those are the TUI's own redraw margin,
    /// and rotating them here would invert its box, since the TUI re-anchors on
    /// SIGWINCH itself.
    pub fn set_rows_clip(&mut self, rows: usize) {
        self.shared.grid.y = rows.max(1);
        self.reset_scroll_and_clamp(rows);
    }

    /// Absolute `[top, bottom]` bounds of the scroll region. DECSTBM sets it in
    /// viewport coordinates and the main screen grows with scrollback, so offset
    /// by the scrollback; the alt screen is a fixed grid (offset 0).
    #[inline]
    pub(crate) fn scroll_bounds(&self) -> ScrollRegion {
        jetfish_protocol::scroll_bounds(
            self.lines.len(),
            self.shared.grid.y,
            self.is_alt(),
            self.scroll,
        )
    }

    /// Map a viewport row (0-based, cup/VPA coordinates) to an absolute line
    /// index. The main screen's viewport is the last `rows` lines, so the
    /// row is offset by the scrollback; the alt screen is a fixed grid.
    pub(crate) fn viewport_row(&self, row: usize) -> usize {
        jetfish_protocol::viewport_row(
            self.lines.len(),
            self.shared.grid.y,
            self.is_alt(),
            row,
        )
    }

    /// The absolute index of the first visible line (0 for the alt screen or
    /// the unbounded main screen before `set_rows`).
    pub(crate) fn viewport_start(&self) -> usize {
        jetfish_protocol::viewport_start(
            self.lines.len(),
            self.shared.grid.y,
            self.is_alt(),
        )
    }

    /// The absolute index of the first visible line: 0 for the alt screen,
    /// else the last `rows` lines (clamped to at least one row, so the
    /// unsized main screen still reports its last line as the base, unlike
    /// [`Self::viewport_start`] which stays at 0 there).
    #[inline]
    pub(crate) fn viewport_base(&self) -> usize {
        if self.is_alt() {
            return 0;
        }
        self.lines.len().saturating_sub(self.shared.grid.y.max(1))
    }

    /// The absolute index of the scroll region's bottom: the viewport base
    /// plus the 0-based region bottom row.
    #[inline]
    pub(crate) fn region_bottom(&self) -> usize {
        self.viewport_base() + self.scroll.y
    }

    /// Scrolling/insert/delete at `idx` breaks the soft-wrap from the line
    /// above it (that line no longer continues into the shifted region).
    #[inline]
    pub(crate) fn clear_wrap_above(&mut self, idx: usize) {
        if idx == 0 {
            return;
        }
        let Some(line) = self.lines.get_mut(idx - 1) else {
            return;
        };
        line.set_wrapped(false);
    }

    /// Whether column `x` is outside the DECSLRM horizontal margins (when
    /// DECLRMM is off the margins are full-width, so nothing is outside).
    #[inline]
    pub(crate) fn outside_margins(&self, x: usize) -> bool {
        !jetfish_protocol::inside_margins(
            self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN),
            x,
            self.buf.margin,
        )
    }

    /// Home the cursor: to `(margin_x, region top)` under origin mode, else
    /// to `(0, viewport top)`, and clear the pending-wrap (a cursor move).
    pub(crate) fn home_cursor(&mut self, margin_x: usize) {
        self.cursor = jetfish_protocol::origin_home(
            self.scroll.x,
            margin_x,
            self.buf.flags.contains(TermFlags::ORIGIN),
            self.viewport_start(),
        );
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// Pad the cursor's line with blank cells out to column `col`, so a
    /// cursor motion that stops past the content carries the gap as blanks
    /// in the fixed grid (a mark landing on those blanks must drop). A no-op
    /// when the line already reaches `col`.
    pub(crate) fn pad_cursor_line_to(&mut self, col: usize) {
        let y = self.cursor.y;
        if let Some(line) = self.lines.get_mut(y) {
            // cuf/CHT materialize the gap, so the blanks are a real blank
            // cluster, not the implicit `start_col` gap: a later mark on
            // them drops.
            line.pad_materialized_to(col);
        }
    }

    /// 1-based (row, col) for DSR `CSI 6n` / DECXCPR `CSI ?6n`. The row is
    /// viewport-relative, not the absolute scrollback line, and under origin
    /// mode (DECOM) it is relative to the scroll region's top-left.
    pub(crate) fn cursor_report_position(&self) -> USizeVec2 {
        let viewport_y = self.cursor.y.saturating_sub(self.viewport_start());
        let cursor_pos = CursorPos::new(self.cursor.x + 1, viewport_y + 1);
        let pos = if self.buf.flags.contains(TermFlags::ORIGIN) {
            jetfish_protocol::origin_offset(
                cursor_pos,
                self.scroll.x,
                self.buf.margin.x,
            )
        } else {
            cursor_pos
        };
        // DSR order: `.x` = row, `.y` = col (matches `QueryContext::cursor`).
        USizeVec2::new(pos.y, pos.x)
    }

    /// Scroll the region `[top, bottom]` up one line; returns whether the
    /// full-viewport scrollback path was taken, which advances the region
    /// bottom by one.
    pub(crate) fn scroll_up_one(
        &mut self,
        top: usize,
        bottom: usize,
        grow_scrollback: bool,
    ) -> bool {
        let full_viewport = !self.is_alt()
            && jetfish_protocol::is_full_viewport(
                self.scroll,
                self.shared.grid.y,
            );
        if full_viewport && grow_scrollback {
            // lf at the bottom: keep the old top line, shift the viewport
            // (scrollback growth). The cursor adjustment is the caller's
            // (`line_feed` clamps to the region bottom).
            self.compact_vp_top_line();
            self.lines.push_back(Line::new());
        } else {
            // SU over a partial region: a fixed-grid scroll drops the top line.
            self.lines.remove(top);
            self.lines.insert(bottom, Line::new());
            // Scrolling the region breaks the wrap into/out of it: the line
            // above no longer continues into the region.
            self.clear_wrap_above(top);
        }
        full_viewport
    }

    /// The main-screen full-viewport grow-scrollback scroll (lf at the viewport
    /// bottom). The caller has verified the fast path and `!alt_active`, so the
    /// re-checks in [`Self::scroll_up_one`] are skipped.
    fn scroll_grow_one(&mut self) -> bool {
        self.compact_vp_top_line();
        self.lines.push_back(Line::new());
        true
    }

    /// Compact the viewport's top line (about to become scrollback) back to
    /// the clustered shape, so the read-only history stays small (Cells is
    /// ~15× Clustered). Clustered lines need no compaction: skip the state
    /// borrow.
    fn compact_vp_top_line(&mut self) {
        if self.shared.grid.y == 0 {
            return;
        }
        let vp_start = self.lines.len().saturating_sub(self.shared.grid.y);
        if !self.lines.get(vp_start).is_some_and(Line::is_cells) {
            return;
        }
        let state = self.state_mut();
        if let Some(line) = state.lines.get_mut(vp_start) {
            line.recluster(&mut state.text, state.offset, &mut state.styles);
        }
    }

    /// Scroll the region down by one line (content moves down, a blank line
    /// appears at `top`). The removed line is the scroll region's bottom
    /// (unclamped, so the main screen's auto mode grows instead of dropping).
    pub(crate) fn scroll_down_one(&mut self, top: usize) {
        // The line removed is the bottom of the scroll region. In the main
        // screen's auto mode (content shorter than `rows`) that lies past
        // the content, so nothing is dropped and the screen grows.
        let unclamped_bottom = self.region_bottom();
        self.lines.insert(top, Line::new());
        let remove_at = unclamped_bottom + 1;
        if remove_at < self.lines.len() {
            self.lines.remove(remove_at);
        }
        // Scrolling the region down breaks the wrap from the line above it.
        self.clear_wrap_above(top);
    }

    /// Whether the cursor sits in the shell's live prompt: the OSC 133 `A`
    /// row plus the two rows below it (fish's title and input rows).
    #[inline]
    fn at_prompt(&self) -> bool {
        self.prompt_start_row
            .is_some_and(|p| self.cursor.y <= p.saturating_add(2))
    }

    /// Clear the prompt after a resize so the shell redraws it at the new
    /// width: blank the rows from the last OSC 133 `A` marker down to the
    /// cursor. A no-op when no prompt row is known or the cursor is above it.
    fn clear_prompt_for_redraw(&mut self) {
        // Only when a shell prompt marker exists: plain reflow tests and
        // TUIs without OSC 133 must not have their bottom rows blanked.
        if self.prompt_start_row.is_none() {
            return;
        }
        // Only the idle shell prompt redraws on SIGWINCH. While a pager
        // streams (less / git diff) the cursor has run past the prompt and
        // the wrapped rows below it are the streamed content: walking up
        // them here would blank the diff.
        if !self.at_prompt() {
            return;
        }
        // Find the prompt's top row by walking up the wrapped continuations:
        // a row continues iff the row above it is `wrapped` (check
        // `lines[top - 1]`, not `lines[top]`). Deliberately does not trust the
        // possibly-stale `prompt_start_row`.
        let mut top = self.cursor.y.saturating_sub(1);
        while top > 0 && self.lines[top - 1].wrapped() {
            top -= 1;
        }
        // A single-line prompt redraws through the shell's own `CSI A` and
        // erase-below, so blanking it here only makes it flicker between
        // redraws. Only a wrapped prompt needs the pre-blank.
        if top == self.cursor.y.saturating_sub(1) {
            return;
        }
        let cols = self.shared.grid.x;
        let attrs = self.pen_attrs();
        let end = self.cursor.y + 1;
        let state = self.state_mut();
        let style = state.styles.intern(attrs);
        for line in state.lines.iter_mut().skip(top).take(end - top) {
            let wrapped = line.wrapped();
            *line = Line::blank_with_style(style, cols);
            line.set_wrapped(wrapped);
        }
        self.bump_content();
    }

    /// Update the wrap column (e.g. on a window resize).
    pub fn set_cols(&mut self, cols: usize) {
        let cols = cols.max(1);
        if cols != self.shared.grid.x {
            if self.prompt_start_row.is_some() {
                if self.at_prompt() {
                    // Idle at the prompt: re-wrap the scrollback only and leave
                    // the prompt rows clipped for the shell's own SIGWINCH
                    // redraw, so its second line and the cursor never jump down.
                    self.reflow_clip_from(
                        cols,
                        self.cursor.y.saturating_sub(1),
                    );
                } else {
                    // Streaming (less / git diff): the visible rows are
                    // soft-wrapped content the terminal owns, so re-wrap the
                    // whole buffer: clipping them to the old width truncates
                    // the diff until the pager redraws.
                    self.reflow(cols);
                }
            } else {
                self.reflow(cols);
            }
        }
        self.shared.grid.x = cols;
        // Reset the whole scroll region on resize, including the DECSLRM
        // horizontal margins. Without this the stale `margin.y`
        // from the old width leaks into ICH/DCH/autowrap/cr and the lf/ri
        // gate.
        self.reset_h_margins();
        self.clear_prompt_for_redraw();
    }

    /// Update the grid width for a MAIN-screen sync TUI (fzf/zi): re-wrap the
    /// scrollback (the history above the viewport) but clip the viewport: the
    /// TUI redraws its own overlay on SIGWINCH, so re-wrapping it would break
    /// its explicitly-positioned rows.
    pub fn set_cols_clip(&mut self, cols: usize) {
        let cols = cols.max(1);
        if cols != self.shared.grid.x {
            self.reflow_clip_viewport(cols);
        }
        self.shared.grid.x = cols;
        self.reset_h_margins();
        // No `clear_prompt_for_redraw`: the TUI's query line is not the
        // shell's OSC 133 prompt, so blanking it would eat the overlay.
    }

    /// Update the ALT grid's width without reflow: the TUI owns its fixed
    /// grid and redraws after SIGWINCH, so the extra cells are clipped, not
    /// re-split.
    pub fn set_cols_alt(&mut self, cols: usize) {
        self.shared.grid.x = cols.max(1);
        // Clamp the cursor to the new width. The TUI redraws after SIGWINCH,
        // but output arriving before then must not land out of bounds (a
        // shrink could leave cursor.x past the last column).
        self.cursor.x = clamp_col(self.cursor.x, self.last_col());
        // Same horizontal-margin reset as `set_cols`.
        self.reset_h_margins();
    }

    /// Reset the DECSLRM horizontal margins to the full grid width.
    fn reset_h_margins(&mut self) {
        self.main.buf.margin.x = 0;
        self.main.buf.margin.y = self.last_col();
        let last_col = self.last_col();
        let alt = &mut self.alt;
        alt.buf.margin.x = 0;
        alt.buf.margin.y = last_col;
    }

    pub(crate) fn wrap_newline(&mut self) {
        let y = self.cursor.y;
        let needs_freeze = self.scratch.contains(Flags::NEEDS_FREEZE);
        if let Some(line) = self.lines.get_mut(y) {
            line.set_wrapped(true);
            if needs_freeze {
                line.freeze();
            }
        }
        if needs_freeze {
            self.scratch.set(Flags::NEEDS_FREEZE, false);
        }
        self.bump_content();
        // Newline (cr+lf) lands on the DECSLRM left margin, not always
        // column 0.
        self.cursor.x = self.buf.margin.x;
        self.scratch.set(Flags::WRAP_PENDING, false);
        self.line_feed_grow();
    }

    /// Move to the next line (lf / autowrap), reusing an existing line when
    /// the cursor has been moved above the bottom. In the alternate screen's
    /// fixed grid, lf at the scroll region's bottom scrolls the region up.
    #[inline]
    pub(crate) fn newline(&mut self) {
        self.bump_content();
        // Newline (cr+lf) lands on the DECSLRM left margin, not always
        // column 0.
        self.cursor.x = self.buf.margin.x;
        self.scratch.set(Flags::WRAP_PENDING, false);
        self.line_feed();
    }

    /// Commit a pending wrap before a cursor-relative command (xterm
    /// `_restrictCursor`): the cursor stays on the last column of the current
    /// row; it only advances on the next printable character.
    pub(crate) fn commit_pending_wrap(&mut self) {
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// Advance to the next line: `index()` (keep column) normally, `newline()`
    /// (reset column) under LNM (`CSI 20h`): the lf/vt/ff line end.
    #[inline]
    pub(crate) fn index_or_newline(&mut self) {
        if self.buf.flags.contains(TermFlags::LINEFEED) {
            self.newline();
        } else {
            self.index();
        }
    }

    /// Index (lf/vt/ff): move down one line keeping the column, scrolling the
    /// region up when the cursor is at the region bottom. Raw `\n` is index,
    /// not "next line": the cr in a PTY's `\r\n` resets the column.
    #[inline]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn index(&mut self) {
        self.bump_content();
        self.scratch.set(Flags::WRAP_PENDING, false);
        self.line_feed();
    }

    /// The fused line-end lf: the print path already bumped the content, so
    /// clear the wrap-pending flag and move straight to the scroll.
    pub(crate) fn index_line(&mut self) {
        self.scratch.set(Flags::WRAP_PENDING, false);
        self.line_feed();
    }

    pub(crate) fn line_feed(&mut self) {
        // The cursor line is now complete: shrink its cluster slack. Bulk runs
        // push exact (slack 0) so the hot path is a no-op, and `needs_freeze`
        // avoids indexing `lines` there.
        if self.scratch.contains(Flags::NEEDS_FREEZE) {
            let cursor_y = self.cursor.y;
            if let Some(line) = self.lines.get_mut(cursor_y) {
                line.freeze();
            }
            self.scratch.set(Flags::NEEDS_FREEZE, false);
        }
        self.line_feed_grow();
    }

    /// The grow/scroll half of [`Self::line_feed`], without the freeze: the
    /// autowrap path already froze the line while setting its `wrapped` flag
    /// (one `lines` index instead of two).
    fn line_feed_grow(&mut self) {
        // Unbounded scrollback (rows == 0, before `set_rows`): grow.
        if !self.is_alt() && self.shared.grid.y == 0 {
            let len = self.lines.len();
            if self.cursor.y + 1 < len {
                self.cursor.y += 1;
            } else {
                self.lines.push_back(Line::new());
                self.cursor.y = len;
            }
            return;
        }
        // Fast path: the power-on default, a full-viewport region with DECLRMM
        // off, where `inside_margins` is always true. The `cat`/wrap hot path.
        if !self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN)
            && jetfish_protocol::is_full_viewport(
                self.scroll,
                self.shared.grid.y,
            )
        {
            let (top, bottom) = if self.is_alt() {
                (0, self.last_row())
            } else {
                (self.viewport_base(), self.last_line_index())
            };
            let in_region = self.cursor.y >= top && self.cursor.y <= bottom;
            self.cursor.y = self.cursor.y.saturating_add(1);
            if in_region && self.cursor.y > bottom {
                let steps = self.cursor.y - bottom;
                let full = if !self.is_alt() && steps == 1 {
                    // lf at the bottom: one grow-scroll, no re-checks.
                    self.scroll_grow_one()
                } else {
                    let mut full = false;
                    for _ in 0..steps {
                        full = self.scroll_up_one(top, bottom, true);
                    }
                    full
                };
                self.cursor.y = bottom + full as usize;
            } else if !in_region {
                self.cursor.y = self.cursor.y.min(bottom);
            }
            return;
        }
        let sb = self.scroll_bounds();
        let region_top = sb.x;
        let region_bottom = sb.y;
        // The lf decision (Grow/Scroll/Move/Noop) is the shared disposition.
        // `inside_margins` folds in the `lrm_mode` guard (DEC STD 070: at the
        // region bottom, scroll only while the cursor column is inside the
        // DECSLRM rectangle).
        match jetfish_protocol::line_feed(
            self.cursor.y == region_bottom,
            jetfish_protocol::inside_margins(
                self.buf
                    .flags
                    .contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN),
                self.cursor.x,
                self.buf.margin,
            ),
            jetfish_protocol::is_full_viewport(
                self.scroll,
                self.shared.grid.y,
            ) && !self.is_alt(),
        ) {
            jetfish_protocol::VerticalMotion::Grow
            | jetfish_protocol::VerticalMotion::Scroll => {
                // Scroll the region up; the cursor stays at the region
                // bottom. The full-viewport push advances the bottom by one;
                // the fixed-grid shift keeps it. `region_bottom + full`
                // avoids a second `scroll_bounds()` glam resolution.
                let full = self.scroll_up_one(region_top, region_bottom, true);
                self.cursor.y = region_bottom + full as usize;
            }
            jetfish_protocol::VerticalMotion::Move => {
                // Not at the region bottom: move down, clamped to the
                // screen's last line when the cursor is below the region.
                let bottom = if self.is_alt() {
                    self.last_row()
                } else {
                    self.last_line_index()
                };
                self.cursor.y = self.cursor.y.saturating_add(1).min(bottom);
            }
            jetfish_protocol::VerticalMotion::Noop => {}
        }
    }

    /// RI: reverse index, up one line keeping the column; scroll the
    /// region down at the region top (DEC STD 070's rectangle rule). Outside
    /// the horizontal margins at the top it's a no-op.
    pub(crate) fn reverse_index(&mut self) {
        self.bump_content();
        self.scratch.set(Flags::WRAP_PENDING, false);
        // Unbounded scrollback (rows == 0, before `set_rows`): just move up.
        if !self.is_alt() && self.shared.grid.y == 0 {
            self.cursor.y = self.cursor.y.saturating_sub(1);
            return;
        }
        let sb = self.scroll_bounds();
        let region_top = sb.x;
        let region_bottom = sb.y;
        // Same DECSLRM horizontal-margin gate as `line_feed`, applied to the
        // region top: ri scrolls down only while the cursor column is inside
        // the left/right margins (DEC STD 070 / xterm / vte).
        // `inside_margins` folds in the `lrm_mode` guard (see `line_feed`).
        if self.cursor.y == region_top && self.outside_margins(self.cursor.x) {
            return;
        }
        let viewport_top = self.viewport_base();
        let in_region =
            self.cursor.y >= region_top && self.cursor.y <= region_bottom;
        let top = if in_region { region_top } else { viewport_top };
        let extra = 1_usize.saturating_sub(self.cursor.y);
        self.cursor.y = self.cursor.y.saturating_sub(1);
        let clamp = top.saturating_sub(self.cursor.y);
        self.cursor.y = self.cursor.y.max(top);
        let total = extra + clamp;
        if total > 0 {
            for _ in 0..total {
                self.scroll_down_one(region_top);
            }
        }
    }

    /// Ensure line `y` exists, padding with empty lines.
    pub(crate) fn ensure_line(&mut self, y: usize) {
        // Defensive bound: a saturated (i64::max) cursor-position param must
        // not drive an unbounded allocation. No real screen positions its
        // cursor beyond this; scrollback growth goes through `line_feed`,
        // which pushes directly rather than through `ensure_line`.
        let y = y.min(MAX_LINES);
        while self.lines.len() <= y {
            self.lines.push_back(Line::new());
        }
    }

    pub(crate) fn set_cursor(&mut self, x: usize, y: usize) {
        let y = y.min(MAX_LINES);
        let x = clamp_col(x, self.last_col());
        // cup clears the DEC pending-wrap even when the position is
        // unchanged (a cursor move), so do that before the no-op return.
        self.scratch.set(Flags::WRAP_PENDING, false);
        if self.cursor.x == x && self.cursor.y == y {
            return;
        }
        self.ensure_line(y);
        self.cursor.x = x;
        self.cursor.y = y;
    }

    /// Move the cursor vertically by `n` lines along `dir` (`IVec2::Y` = down,
    /// `IVec2::NEG_Y` = up). The step is the direction vector scaled by `n`
    /// (`dir * n`). xterm cud/cuu semantics: stop at the scroll-region edge
    /// while inside it, else move freely to the screen edge.
    pub(crate) fn move_vertical(&mut self, dir: glam::IVec2, n: usize) {
        let step = dir * n as i32; // (0, ±n)
        self.scratch.set(Flags::WRAP_PENDING, false);
        if !self.is_alt() && self.shared.grid.y == 0 {
            // Unbounded scrollback (before `set_rows`): grow/shrink freely.
            let new_y = (self.cursor.y as i32 + step.y).max(0) as usize;
            self.cursor.y = new_y;
            if step.y > 0 {
                self.ensure_line(self.cursor.y);
            }
            return;
        }
        let sb = self.scroll_bounds();
        let screen_top = self.viewport_start();
        let screen_bottom = self.last_line_index();
        let new_y = self.cursor.y as i32 + step.y;
        self.cursor.y = if step.y > 0 {
            let bottom = jetfish_protocol::high_limit(
                self.cursor.y,
                sb.y,
                screen_bottom,
            );
            new_y.min(bottom as i32).max(0) as usize
        } else {
            // CUU (and CNL/CPL upward) clamps to the scroll-region top. With a
            // full-viewport region and scrollback above, let it into that
            // scrollback so the shell's `CSI A` redraw reaches a prompt a shrink
            // pushed above the viewport.
            let full = !self.is_alt()
                && jetfish_protocol::is_full_viewport(
                    self.scroll,
                    self.shared.grid.y,
                );
            let top = if full && screen_top > 0 {
                0
            } else {
                jetfish_protocol::low_limit(self.cursor.y, sb.x, screen_top)
            };
            new_y.max(top as i32).max(0) as usize
        };
    }

    /// Move the cursor left `n` cells (bs / cub), with reverse wrap (DEC 45) and
    /// extended reverse wrap (DEC 1045): the first step consumes a pending wrap,
    /// then the cursor wraps to the previous row's right margin inside the
    /// region. DEC 45 stops at a non-wrapped row, DEC 1045 crosses it.
    pub(crate) fn cursor_left(&mut self, n: usize) {
        let extended = self.buf.flags.contains(TermFlags::WRAPAROUND)
            && self.buf.flags.contains(TermFlags::REVERSE_WRAP_EXTENDED);
        let reverse = self.buf.flags.contains(TermFlags::WRAPAROUND)
            && (self.buf.flags.contains(TermFlags::REVERSE_WRAP) || extended);
        if !reverse {
            self.cursor.x = self.cursor.x.saturating_sub(n.max(1));
            self.scratch.set(Flags::WRAP_PENDING, false);
            return;
        }
        let mut count = n.max(1);
        // xterm: the first bs/cub in a reverse-wrap mode consumes the
        // pending wrap without moving the cursor.
        if self.scratch.contains(Flags::WRAP_PENDING) {
            self.scratch.set(Flags::WRAP_PENDING, false);
            count = count.saturating_sub(1);
            if count == 0 {
                return;
            }
        }
        self.scratch.set(Flags::WRAP_PENDING, false);
        let sb = if !self.is_alt() && self.shared.grid.y == 0 {
            // Unbounded scrollback (before `set_rows`): the whole screen.
            ScrollRegion::new(0, self.last_line_index())
        } else {
            self.scroll_bounds()
        };
        let (top, bottom) = (sb.x, sb.y);
        let right = self.buf.margin.y;
        loop {
            // A cursor left of the DECSLRM margin moves to the screen edge,
            // not to the margin.
            let left = jetfish_protocol::low_limit(
                self.cursor.x,
                self.buf.margin.x,
                0,
            );
            let amount = (self.cursor.x - left).min(count);
            self.cursor.x -= amount;
            count -= amount;
            if count == 0 {
                break;
            }
            // At the left margin. The region top only wraps around in
            // extended mode; DEC 45 stops there.
            if self.cursor.y == top {
                if !extended {
                    break;
                }
                self.cursor.y = bottom;
                self.cursor.x = right;
                count = count.saturating_sub(1);
                continue;
            }
            // Above the whole screen (outside the region): stop.
            if self.cursor.y == 0 {
                break;
            }
            // DEC 45 only crosses a soft-wrapped row boundary; DEC 1045
            // crosses any row.
            if !extended
                && !self
                    .lines
                    .get(self.cursor.y.saturating_sub(1))
                    .is_some_and(|line| line.wrapped())
            {
                break;
            }
            self.cursor.y -= 1;
            self.cursor.x = right;
            count = count.saturating_sub(1);
        }
    }

    /// cr: move to the DECSLRM left margin in origin mode, or when the
    /// cursor is at/right of it; outside the region (left of the margin) move
    /// to the screen edge.
    #[inline]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn carriage_return(&mut self) {
        let left = self.buf.margin.x;
        self.cursor.x = if self.buf.flags.contains(TermFlags::ORIGIN)
            || self.cursor.x >= left
        {
            left
        } else {
            0
        };
        self.scratch.set(Flags::WRAP_PENDING, false);
    }
}
