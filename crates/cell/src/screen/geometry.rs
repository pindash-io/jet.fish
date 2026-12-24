// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Grid geometry.
//!
//! Cursor motion, scroll, and viewport mapping.

use glam::USizeVec2;
use jetfish_geometry::{CursorPos, ScrollRegion};
use jetfish_line::Line;
use vtty::TermFlags;

use super::{CellScreen, Flags, MAX_LINES, clamp_col, clamp_row};

impl CellScreen {
    /// Sets the grid height, for the alternate screen.
    pub fn set_rows(&mut self, rows: usize) {
        let old_rows = self.shared.grid.y;
        let rows = rows.max(1);
        // `remaining` = blank rows below the cursor, the reflow's `remaining_rows`;
        // `content_lines` = the content up to the cursor.
        let remaining =
            (old_rows > 0).then(|| self.last_line_index().saturating_sub(self.cursor.y));
        let content_lines = self.cursor.y.saturating_add(1);
        self.shared.grid.y = rows;
        self.resize(rows);
        // Bottom-anchor the blank padding when content fills the viewport.
        let bottom_fill = !self.0.is_alt() && content_lines >= rows;
        let reflow_grow = bottom_fill
            && rows > old_rows
            && self.scratch.contains(Flags::PROMPT_REFLOWED)
            && remaining.is_some_and(|r| r > 0);
        if reflow_grow || bottom_fill {
            let rem = if reflow_grow { remaining.unwrap_or(0) } else { 0 };
            let target = self.lines.len().saturating_sub(rem + 1);
            let shift = target.saturating_sub(self.cursor.y);
            // Rotate only blank padding: non-blank rows below the cursor would
            // wrap onto the scrollback top.
            let below_blank = self
                .lines
                .iter()
                .skip(self.cursor.y.saturating_add(1))
                .all(|l| l.text(&self.text, self.offset).trim().is_empty());
            if reflow_grow || below_blank {
                self.lines.rotate_right(shift);
                self.cursor.y = clamp_row(target, self.last_line_index());
                // The content slid down by `shift`: slide the `OSC 133` markers
                // down with it so `prompt_start_row` stays on the prompt.
                self.slide_markers_down(shift);
            }
        }
    }

    /// Updates the grid height for a MAIN-screen TUI.
    pub fn set_rows_clip(&mut self, rows: usize) {
        self.shared.grid.y = rows.max(1);
        self.reset_scroll_and_clamp(rows);
    }

    /// Returns the absolute `[top, bottom]` bounds of the scroll region.
    #[inline]
    pub(crate) fn scroll_bounds(&self) -> ScrollRegion {
        jetfish_geometry::scroll_bounds(
            self.lines.len(),
            self.shared.grid.y,
            self.is_alt(),
            self.scroll,
        )
    }

    /// Maps a viewport row to an absolute line index.
    pub(crate) fn viewport_row(&self, row: usize) -> usize {
        jetfish_geometry::viewport_row(self.lines.len(), self.shared.grid.y, self.is_alt(), row)
    }

    /// Returns the absolute index of the first visible line, 0 for the alt screen
    /// or the unbounded main screen before `set_rows`.
    pub(crate) fn viewport_start(&self) -> usize {
        jetfish_geometry::viewport_start(self.lines.len(), self.shared.grid.y, self.is_alt())
    }

    /// Returns the absolute index of the first visible line, `0` for the alt
    /// screen, else the last `rows` lines, clamped to at least one.
    #[inline]
    pub(crate) fn viewport_base(&self) -> usize {
        if self.is_alt() {
            return 0;
        }
        self.lines.len().saturating_sub(self.shared.grid.y.max(1))
    }

    /// Returns the absolute index of the scroll region's bottom.
    ///
    /// Viewport base plus the 0-based region bottom row.
    #[inline]
    pub(crate) fn region_bottom(&self) -> usize {
        self.viewport_base() + self.scroll.y
    }

    /// Breaks the soft-wrap from the line above when scrolling or editing at
    /// `idx`.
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

    /// Returns `true` if column `x` is outside the `DECSLRM` horizontal
    /// margins.
    #[inline]
    pub(crate) fn outside_margins(&self, x: usize) -> bool {
        !jetfish_geometry::inside_margins(
            self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN),
            x,
            self.buf.margin,
        )
    }

    /// Homes the cursor to `(margin_x, region top)` under origin mode, else
    /// `(0, viewport top)`.
    pub(crate) fn home_cursor(&mut self, margin_x: usize) {
        self.cursor = jetfish_geometry::origin_home(
            self.scroll.x,
            margin_x,
            self.buf.flags.contains(TermFlags::ORIGIN),
            self.viewport_start(),
        );
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// Pads the cursor's line with blank cells out to column `col`.
    pub(crate) fn pad_cursor_line_to(&mut self, col: usize) {
        let y = self.cursor.y;
        if let Some(line) = self.lines.get_mut(y) {
            // `CUF`/`CHT` materialize the gap, so a later mark on them drops.
            line.pad_materialized_to(col);
        }
    }

    /// Returns the 1-based (row, col) for `DSR` `CSI 6n`.
    pub(crate) fn cursor_report_position(&self) -> USizeVec2 {
        let viewport_y = self.cursor.y.saturating_sub(self.viewport_start());
        let cursor_pos = CursorPos::new(self.cursor.x + 1, viewport_y + 1);
        let pos = if self.buf.flags.contains(TermFlags::ORIGIN) {
            jetfish_geometry::origin_offset(cursor_pos, self.scroll.x, self.buf.margin.x)
        } else {
            cursor_pos
        };
        // `DSR` order is `.x` = row, `.y` = col, matches `QueryContext::cursor`.
        USizeVec2::new(pos.y, pos.x)
    }

    /// Scrolls the region `[top, bottom]` up one line.
    pub(crate) fn scroll_up_one(
        &mut self,
        top: usize,
        bottom: usize,
        grow_scrollback: bool,
    ) -> bool {
        let full_viewport =
            !self.is_alt() && jetfish_geometry::is_full_viewport(self.scroll, self.shared.grid.y);
        if full_viewport && grow_scrollback {
            // At the bottom, `LF` keeps the old top line and shifts the
            // viewport, scrollback growth. The cursor adjustment is the
            // caller's, `line_feed` clamps to the region bottom.
            self.compact_vp_top_line();
            self.lines.push_back(Line::new());
        } else {
            // `SU` over a partial region drops the top line, a fixed-grid scroll.
            self.lines.remove(top);
            self.lines.insert(bottom, Line::new());
            // Scrolling the region breaks the wrap into/out of it.
            self.clear_wrap_above(top);
        }
        full_viewport
    }

    /// Grows the main-screen scrollback by one line at the viewport bottom.
    fn scroll_grow_one(&mut self) -> bool {
        self.compact_vp_top_line();
        self.lines.push_back(Line::new());
        true
    }

    /// Compacts the viewport's top line back to the clustered shape.
    fn compact_vp_top_line(&mut self) {
        if self.shared.grid.y == 0 {
            return;
        }
        let vp_start = self.viewport_base();
        if !self.lines.get(vp_start).is_some_and(Line::is_cells) {
            return;
        }
        let state = self.state_mut();
        if let Some(line) = state.lines.get_mut(vp_start) {
            line.recluster(&mut state.text, state.offset, &mut state.styles);
        }
    }

    /// Scrolls the region down by one line.
    pub(crate) fn scroll_down_one(&mut self, top: usize) {
        // The line removed is the bottom of the scroll region.
        let unclamped_bottom = self.region_bottom();
        self.lines.insert(top, Line::new());
        let remove_at = unclamped_bottom + 1;
        if remove_at < self.lines.len() {
            self.lines.remove(remove_at);
        }
        // Scrolling the region down breaks the wrap from the line above it.
        self.clear_wrap_above(top);
    }

    /// Returns `true` if the cursor sits in the shell's live prompt.
    #[inline]
    fn at_prompt(&self) -> bool {
        self.prompt_start_row.is_some_and(|p| self.cursor.y <= p.saturating_add(2))
    }

    /// Clears the prompt after a resize.
    fn clear_prompt_for_redraw(&mut self) {
        // Only blank when a shell prompt marker exists; plain reflow tests
        // and TUIs without `OSC 133` must not have their bottom rows blanked.
        if self.prompt_start_row.is_none() {
            return;
        }
        // Only the idle prompt redraws on SIGWINCH; while a pager streams the
        // wrapped rows are content, so walking up would blank the diff.
        if !self.at_prompt() {
            return;
        }
        // Walk up wrapped continuations to find the prompt's top, not the
        // possibly-stale `prompt_start_row`.
        let mut top = self.cursor.y.saturating_sub(1);
        while top > 0 && self.lines[top - 1].wrapped() {
            top -= 1;
        }
        // A single-line prompt redraws through the shell's own erase, so only
        // a wrapped prompt needs the pre-blank.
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

    /// Updates the wrap column, e.g. on a window resize.
    pub fn set_cols(&mut self, cols: usize) {
        let cols = cols.max(1);
        if cols != self.shared.grid.x {
            if self.prompt_start_row.is_some() {
                if self.at_prompt() {
                    // When idle at the prompt, re-wrap only the scrollback and
                    // leave the prompt clipped for the shell's own SIGWINCH
                    // redraw, so it never jumps down.
                    self.reflow_clip_from(cols, self.cursor.y.saturating_sub(1));
                } else {
                    // While streaming, the visible rows are terminal-owned
                    // wrapped content, so re-wrap the whole buffer instead of
                    // clipping the diff.
                    self.reflow(cols);
                }
            } else {
                self.reflow(cols);
            }
        }
        self.shared.grid.x = cols;
        // Reset the scroll region and `DECSLRM` margins on resize; a stale
        // `margin.y` leaks into `ICH`/`DCH`/autowrap and the `LF`/`RI` gate.
        self.reset_h_margins();
        self.clear_prompt_for_redraw();
    }

    /// Updates the grid width for a MAIN-screen sync TUI. The scrollback
    /// is re-wrapped but the viewport is clipped.
    pub fn set_cols_clip(&mut self, cols: usize) {
        let cols = cols.max(1);
        if cols != self.shared.grid.x {
            self.reflow_clip_viewport(cols);
        }
        self.shared.grid.x = cols;
        self.reset_h_margins();
        // No `clear_prompt_for_redraw` is called, because the TUI's query
        // line is not the shell's `OSC 133` prompt and blanking it would eat
        // the overlay.
    }

    /// Updates the ALT grid's width without reflow.
    pub fn set_cols_alt(&mut self, cols: usize) {
        self.shared.grid.x = cols.max(1);
        // Clamp the cursor to the new width. The TUI redraws after SIGWINCH, but
        // output arriving before then must not land out of bounds, a shrink could
        // leave cursor.x past the last column.
        self.cursor.x = clamp_col(self.cursor.x, self.last_col());
        // Same horizontal-margin reset as `set_cols`.
        self.reset_h_margins();
    }

    /// Resets the `DECSLRM` horizontal margins to the full grid width.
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
        // Newline, `CR`+`LF` lands on the `DECSLRM` left margin, not always
        // column 0.
        self.cursor.x = self.buf.margin.x;
        self.scratch.set(Flags::WRAP_PENDING, false);
        self.line_feed_grow();
    }

    /// Moves to the next line, `LF` / autowrap.
    #[inline]
    pub(crate) fn newline(&mut self) {
        self.bump_content();
        // Newline, `CR`+`LF` lands on the `DECSLRM` left margin, not always
        // column 0.
        self.cursor.x = self.buf.margin.x;
        self.scratch.set(Flags::WRAP_PENDING, false);
        self.line_feed();
    }

    /// Commits a pending wrap before a cursor-relative command, xterm
    /// `_restrictCursor`: the cursor stays on the last column of the current row.
    /// It only advances on the next printable character.
    pub(crate) fn commit_pending_wrap(&mut self) {
        self.scratch.set(Flags::WRAP_PENDING, false);
    }

    /// Advances to the next line.
    ///
    /// `index()`, keep column normally, `newline()`, reset column under LNM,
    /// `CSI 20h`: the `LF`/`VT`/`FF` line end.
    #[inline]
    pub(crate) fn index_or_newline(&mut self) {
        if self.buf.flags.contains(TermFlags::LINEFEED) {
            self.newline();
        } else {
            self.index();
        }
    }

    /// Moves down one line keeping the column, `LF`/`VT`/`FF`, scrolling
    /// the region up when the cursor is at the region bottom. Raw `\n` is index,
    /// not "next line": the `CR` in a PTY's `\r\n` resets the column.
    #[inline]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn index(&mut self) {
        self.bump_content();
        self.scratch.set(Flags::WRAP_PENDING, false);
        self.line_feed();
    }

    /// Performs the fused line-end `LF`.
    ///
    /// Print path already bumped the content, so clears the wrap-pending
    /// flag and moves straight to the scroll.
    pub(crate) fn index_line(&mut self) {
        self.scratch.set(Flags::WRAP_PENDING, false);
        self.line_feed();
    }

    pub(crate) fn line_feed(&mut self) {
        // The cursor line is now complete: shrink its cluster slack. Bulk runs
        // push exact, slack 0 so the hot path is a no-op, and `needs_freeze`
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

    /// Grows/scrolls half of [`Self::line_feed`], without the freeze. The
    /// autowrap path already froze the line while setting its `wrapped` flag,
    /// one `lines` index instead of two.
    fn line_feed_grow(&mut self) {
        // Unbounded scrollback, `grid.y == 0`, before `set_rows`: grow.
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
        // The fast path covers the power-on default, a full-viewport region with
        // `DECLRMM` off, where `inside_margins` is always `true`, the `cat`/wrap hot
        // path.
        if !self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN)
            && jetfish_geometry::is_full_viewport(self.scroll, self.shared.grid.y)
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
                    // `LF` at the bottom does one grow-scroll, with no
                    // re-checks.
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
        // The `LF` disposition; `inside_margins` adds the `DEC STD 070` guard,
        // scroll at the region bottom only inside the `DECSLRM` rectangle.
        match jetfish_geometry::line_feed(
            self.cursor.y == region_bottom,
            jetfish_geometry::inside_margins(
                self.buf.flags.contains(TermFlags::ENABLE_LEFT_AND_RIGHT_MARGIN),
                self.cursor.x,
                self.buf.margin,
            ),
            jetfish_geometry::is_full_viewport(self.scroll, self.shared.grid.y) && !self.is_alt(),
        ) {
            jetfish_geometry::VerticalMotion::Grow | jetfish_geometry::VerticalMotion::Scroll => {
                // Scroll up; the cursor stays at the bottom. `region_bottom +
                // full` avoids a second `scroll_bounds()`.
                let full = self.scroll_up_one(region_top, region_bottom, true);
                self.cursor.y = region_bottom + full as usize;
            }
            jetfish_geometry::VerticalMotion::Move => {
                // When not at the region bottom, move down, clamped to the
                // screen's last line when the cursor is below the region.
                let bottom = if self.is_alt() { self.last_row() } else { self.last_line_index() };
                self.cursor.y = self.cursor.y.saturating_add(1).min(bottom);
            }
            jetfish_geometry::VerticalMotion::Noop => {}
        }
    }

    /// Moves up one line keeping the column, `RI`, scrolling the region
    /// down at the region top, `DEC STD 070`'s rectangle rule. Outside the
    /// horizontal margins at the top it's a no-op.
    pub(crate) fn reverse_index(&mut self) {
        self.bump_content();
        self.scratch.set(Flags::WRAP_PENDING, false);
        // Unbounded scrollback, `grid.y == 0`, before `set_rows`: just move up.
        if !self.is_alt() && self.shared.grid.y == 0 {
            self.cursor.y = self.cursor.y.saturating_sub(1);
            return;
        }
        let sb = self.scroll_bounds();
        let region_top = sb.x;
        let region_bottom = sb.y;
        // Same `DECSLRM` horizontal-margin gate as `line_feed`, applied to the
        // region top: `RI` scrolls down only while the cursor column is inside
        // the left/right margins, `DEC STD 070` / xterm / vte.
        if self.cursor.y == region_top {
            if self.outside_margins(self.cursor.x) {
                return;
            }
            // When inside the margins at the region top, scroll the region
            // down one line; the cursor stays at the region top.
            self.scroll_down_one(region_top);
            return;
        }
        // When below the region top, move up one line. Inside the region this clamps
        // to the region top; outside it, above or below the region, it clamps to the
        // viewport top. Never scrolls.
        let in_region = self.cursor.y > region_top && self.cursor.y <= region_bottom;
        let top = if in_region { region_top } else { self.viewport_base() };
        self.cursor.y = self.cursor.y.saturating_sub(1).max(top);
    }

    /// Ensures line `y` exists, padding with empty lines.
    pub(crate) fn ensure_line(&mut self, y: usize) {
        // This defensive bound keeps a saturated cursor param from allocating
        // unbounded. Scrollback growth uses `line_feed`, not `ensure_line`.
        let y = y.min(MAX_LINES);
        while self.lines.len() <= y {
            self.lines.push_back(Line::new());
        }
    }

    pub(crate) fn set_cursor(&mut self, x: usize, y: usize) {
        let y = y.min(MAX_LINES);
        let x = clamp_col(x, self.last_col());
        // `CUP` clears the `DEC` pending-wrap even when the position is
        // unchanged, a cursor move, so do that before the no-op return.
        self.scratch.set(Flags::WRAP_PENDING, false);
        if self.cursor == USizeVec2::new(x, y) {
            return;
        }
        self.ensure_line(y);
        self.cursor.x = x;
        self.cursor.y = y;
    }

    /// Moves the cursor vertically by `n` lines, `down` = true moves down, xterm
    /// `CUD`/`CUU` semantics. Stops at the scroll-region edge while inside it, else
    /// moves freely to the screen edge.
    pub(crate) fn move_vertical(&mut self, down: bool, n: usize) {
        let step: i32 = if down { n as i32 } else { -(n as i32) };
        self.scratch.set(Flags::WRAP_PENDING, false);
        if !self.is_alt() && self.shared.grid.y == 0 {
            // With unbounded scrollback, before `set_rows`, grow/shrink
            // freely.
            let new_y = (self.cursor.y as i32 + step).max(0) as usize;
            self.cursor.y = new_y;
            if step > 0 {
                self.ensure_line(self.cursor.y);
            }
            return;
        }
        let sb = self.scroll_bounds();
        let screen_top = self.viewport_start();
        let screen_bottom = self.last_line_index();
        let new_y = self.cursor.y as i32 + step;
        self.cursor.y = if step > 0 {
            let bottom = jetfish_geometry::high_limit(self.cursor.y, sb.y, screen_bottom);
            new_y.clamp(0, bottom as i32) as usize
        } else {
            // Let `CUU` into the scrollback above a full-viewport region, so
            // the shell's `CSI A` redraw reaches a prompt a shrink pushed up.
            let full = !self.is_alt()
                && jetfish_geometry::is_full_viewport(self.scroll, self.shared.grid.y);
            let top = if full && screen_top > 0 {
                0
            } else {
                jetfish_geometry::low_limit(self.cursor.y, sb.x, screen_top)
            };
            new_y.max(top as i32).max(0) as usize
        };
    }

    /// Moves the cursor left `n` cells, bs / cub, with reverse wrap, `DEC 45` and
    /// extended reverse wrap, `DEC 1045`: the first step consumes a pending wrap,
    /// then the cursor wraps to the previous row's right margin inside
    /// the region. `DEC 45` stops at a non-wrapped row, `DEC 1045` crosses it.
    pub(crate) fn cursor_left(&mut self, n: usize) {
        let extended = self.buf.flags.contains(TermFlags::WRAPAROUND)
            && self.buf.flags.contains(TermFlags::REVERSE_WRAP_EXTENDED);
        let reverse = self.buf.flags.contains(TermFlags::WRAPAROUND)
            && (self.buf.flags.contains(TermFlags::REVERSE_WRAP) || extended);
        if !reverse {
            // `CUB`/`BS` stop at the `DECSLRM` left margin when the cursor starts
            // at or inside it, else at the screen edge, `low_limit`, matching
            // xterm; `saturating_sub` alone would run past the margin.
            let left = jetfish_geometry::low_limit(self.cursor.x, self.buf.margin.x, 0);
            self.cursor.x = self.cursor.x.saturating_sub(n.max(1)).max(left);
            self.scratch.set(Flags::WRAP_PENDING, false);
            return;
        }
        let mut count = n.max(1);
        // xterm: the first `BS`/`CUB` in a reverse-wrap mode consumes the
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
            // With unbounded scrollback, before `set_rows`, use the whole
            // screen.
            ScrollRegion::new(0, self.last_line_index())
        } else {
            self.scroll_bounds()
        };
        let (top, bottom) = (sb.x, sb.y);
        let right = self.buf.margin.y;
        loop {
            // A cursor left of the `DECSLRM` margin moves to the screen edge,
            // not to the margin.
            let left = jetfish_geometry::low_limit(self.cursor.x, self.buf.margin.x, 0);
            let amount = (self.cursor.x - left).min(count);
            self.cursor.x -= amount;
            count -= amount;
            if count == 0 {
                break;
            }
            // At the left margin. The region top only wraps around in
            // extended mode; `DEC 45` stops there.
            if self.cursor.y == top {
                if !extended {
                    break;
                }
                self.cursor.y = bottom;
                self.cursor.x = right;
                count = count.saturating_sub(1);
                continue;
            }
            // Above the whole screen, outside the region: stop.
            if self.cursor.y == 0 {
                break;
            }
            // `DEC 45` only crosses a soft-wrapped row boundary; `DEC 1045`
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

    /// Moves to the `DECSLRM` left margin in origin mode, `CR`, or when the
    /// cursor is at or right of it. Outside the region, left of the margin
    /// move to the screen edge.
    #[inline]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn carriage_return(&mut self) {
        let left = self.buf.margin.x;
        self.cursor.x = if self.buf.flags.contains(TermFlags::ORIGIN) || self.cursor.x >= left {
            left
        } else {
            0
        };
        self.scratch.set(Flags::WRAP_PENDING, false);
    }
}
