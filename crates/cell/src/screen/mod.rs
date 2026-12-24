// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-grid screen. [`CellScreen`] holds a `Vec<Line>` of rows, each a run of
//! [`Cell`]s, a char plus packed attrs. Wide characters take two columns.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use compact_str::CompactString;
use glam::USizeVec2;
use jetfish_command::for_each_effect;
use jetfish_geometry::{Grid, Margins, ScrollRegion, clamp_col, clamp_row};
use jetfish_line::{Cell, Line, Materialized, StyleSet, erase_full};
use jetfish_shell::{Screen, State, TermInput, TerminalInfo};
#[cfg(test)]
use jetfish_style::Attrs;
use log::info;
use vtty::{DEFAULT_BG_ID, TermFlags};

use crate::CellExt;

mod apply;
mod edit;
mod geometry;
mod input;
mod lifecycle;
mod pending;
mod perform;
mod reflow;
mod rendering;
mod selection;
mod state;
mod write;

pub(crate) use pending::PendingRun;
pub use state::CellState;
pub(crate) use state::SavedFlags;

/// The hard cap on cursor-positioned line growth.
const MAX_LINES: usize = 1_000_000;
/// The defensive cap for rectangle growth on the unsized main screen.
const MAX_RECT_ROWS: usize = 4096;

/// The style count past which `bump_content` sweeps the table.
const STYLE_SWEEP_THRESHOLD: usize = 16_384;

/// The arena shrink margin floor in bytes.
const ARENA_SHRINK_MARGIN_MIN: usize = 4096;

bitflags::bitflags! {
    /// The print-path scratch flags in one `u16`.
    ///
    /// Pending wrap, grapheme and ZWJ assembly, freeze, the
    /// reflow prompt marker.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Flags: u16 {
        const WRAP_PENDING = 1 << 0;
        /// Previous print was contiguous.
        const GRAPHEME_OPEN = 1 << 1;
        /// The cache of "the line's text ends with ZWJ".
        const ZWJ_OPEN = 1 << 2;
        const NEEDS_FREEZE = 1 << 3;
        const PROMPT_REFLOWED = 1 << 4;
        /// Shell marked input start, `OSC 133` B or bracketed paste.
        const INPUT_STARTED = 1 << 5;
    }
}

/// A cell-grid screen, a newtype over `Screen<CellState, CellExt>`.
#[derive(Debug)]
pub struct CellScreen(pub Screen<CellState, CellExt>);

impl CellScreen {
    /// Creates a fresh cell screen for `grid`, with one blank
    /// line and default attrs.
    #[must_use]
    pub fn new(grid: Grid) -> Self {
        Self::with_info(grid, TerminalInfo::default())
    }

    /// Creates a fresh cell screen for `grid` with the given identity.
    #[must_use]
    pub fn with_info(grid: Grid, info: TerminalInfo) -> Self {
        Self(Screen::with_info(grid, info))
    }

    /// Returns the 0-based last-column index, the right edge of the grid.
    #[inline]
    pub(crate) fn last_col(&self) -> usize {
        self.shared.grid.x.saturating_sub(1)
    }

    /// Returns the 0-based last-row index, the bottom edge of the grid.
    #[inline]
    pub(crate) fn last_row(&self) -> usize {
        self.shared.grid.y.saturating_sub(1)
    }

    /// Returns the `CSI` decode context.
    pub(crate) fn csi_ctx(&self) -> jetfish_command::CsiCtx {
        jetfish_command::CsiCtx {
            size: self.shared.grid,
            scroll: ScrollRegion::new(self.scroll.x, self.scroll.y),
            margin: Margins::new(self.buf.margin.x, self.buf.margin.y),
            decom: self.buf.flags.contains(TermFlags::ORIGIN),
        }
    }

    /// Returns `true` if `DEC 2048` in-band window resize is
    /// enabled, `CSI ?2048h`.
    #[must_use]
    pub fn in_band_resize(&self) -> bool {
        self.buf.flags.contains(TermFlags::IN_BAND_RESIZE)
    }

    /// Returns the `DEC 2048` in-band resize report,
    /// `CSI 48;lines;cols;px_lines;px_cols t`, or `None` when the mode is off.
    /// The host writes it after a resize.
    #[must_use]
    pub fn in_band_resize_report(&self, pixel_w: u32, pixel_h: u32) -> Option<CompactString> {
        if !self.buf.flags.contains(TermFlags::IN_BAND_RESIZE) {
            return None;
        }
        let rows = self.shared.grid.y.max(1) as u32;
        let cols = self.shared.grid.x.max(1) as u32;
        Some(jetfish_command::in_band_resize_report(rows, cols, pixel_h, pixel_w))
    }

    /// Returns `true` if application-cursor-keys mode, `DECCKM` is on, for
    /// the host's key encoder.
    #[must_use]
    pub fn application_cursor(&self) -> bool {
        self.buf.flags.contains(TermFlags::CURSOR_KEYS)
    }

    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    #[inline]
    pub(crate) fn bump_content(&mut self) {
        // Bumped at every cell-changing edit, see `content_gen`.
        self.content_gen = self.content_gen.wrapping_add(1);
        // The table shrinks at reclamation points, so bound it here.
        if self.styles.len() >= STYLE_SWEEP_THRESHOLD {
            self.state_mut().sweep_styles();
        }
    }

    /// Returns the content generation counter.
    ///
    /// Bumps on cell edits, not on metadata, title.
    #[must_use]
    #[inline]
    pub fn content_gen(&self) -> u64 {
        self.content_gen
    }

    /// Returns the cursor column, 0-based cells, for diagnostics / `DSR`.
    #[must_use]
    pub fn cursor_col(&self) -> usize {
        self.cursor.x
    }

    /// Returns the cursor row, 0-based lines, for diagnostics / `DSR`.
    #[must_use]
    pub fn cursor_row(&self) -> usize {
        self.cursor.y
    }

    /// Returns the line count, scrollback included.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Returns the active buffer's line shapes as `(clustered, coerced)`.
    #[must_use]
    pub fn line_shapes(&self) -> (usize, usize) {
        let (mut clustered, mut coerced) = (0, 0);
        for line in &self.lines {
            match line {
                Line::Clustered(_) => clustered += 1,
                Line::Cells(_) => coerced += 1,
            }
        }
        (clustered, coerced)
    }

    /// Returns the text of line `row`.
    ///
    /// Printable chars plus marks, hiding the arena. Out-of-range
    /// rows read as empty.
    #[must_use]
    pub fn line_text(&self, row: usize) -> String {
        self.lines.get(row).map_or_else(String::new, |l| l.text(&self.text, self.offset))
    }

    /// Returns the scrollable content height.
    #[must_use]
    pub fn content_line_count(&self) -> usize {
        let trailing = self
            .lines
            .iter()
            .rev()
            .take_while(|l| l.text(&self.text, self.offset).trim().is_empty())
            .count();
        self.line_count().saturating_sub(trailing)
    }

    /// Returns a diagnostic breakdown of the active buffer's memory.
    #[must_use]
    pub fn memory_usage(&self) -> String {
        let (clustered, coerced) = self.line_shapes();
        let (mut cells, mut extras) = (0_usize, 0_usize);
        for line in &self.lines {
            match line {
                Line::Clustered(cl) => cells += cl.len as usize,
                Line::Cells(m) => {
                    cells += m.cells.len();
                    extras += m.extras.as_ref().map_or(0, Vec::len);
                }
            }
        }
        format!(
            "text live {}/cap {} (dead {}) | lines {} (clustered {} / coerced {}) | cells {} | extras {} | styles {}",
            self.text.len().saturating_sub(self.offset),
            self.text.capacity(),
            self.offset,
            self.lines.len(),
            clustered,
            coerced,
            cells,
            extras,
            self.styles.len(),
        )
    }

    /// Rebuilds the arena from the live clustered ranges.
    pub fn compact_text_arena(&mut self) {
        // Rebuild only once the dead bytes dominate the live bytes and the
        // arena is worth reclaiming.
        if self.dead_arena_bytes() <= self.live_arena_bytes()
            || self.text.len() < ARENA_SHRINK_MARGIN_MIN
        {
            return;
        }
        self.rebuild_text_arena();
    }

    /// Returns the live clustered byte count.
    fn live_arena_bytes(&self) -> usize {
        self.lines
            .iter()
            .map(|line| match line {
                Line::Clustered(cl) => cl.range_len(),
                Line::Cells(_) => 0,
            })
            .sum()
    }

    /// Returns the bytes in the arena not referenced by any
    /// live clustered range.
    fn dead_arena_bytes(&self) -> usize {
        self.text.len().saturating_sub(self.offset).saturating_sub(self.live_arena_bytes())
    }

    /// Rebuilds the arena so clustered ranges are contiguous in ring order,
    /// required before the trim re-anchors them by a dropped-byte shift.
    fn rebuild_text_arena(&mut self) {
        let live = self.live_arena_bytes();
        let dead = self.dead_arena_bytes();
        let mut rebuilt = Vec::with_capacity(live);
        // `CellScreen` derefs to the state, which hides the field split, so
        // borrow the state directly for the one-walk copy + re-anchor.
        let state = self.0.state_mut();
        let text = &state.text;
        let offset = state.offset;
        // One walk bulk-copies each range (memcpy, not `Iterator::flatten`, which
        // pushed one `&u8` at a time and dominated the per-trim cost) and
        // re-anchors it: live text is appended in line order, so each range is
        // the next slice; grid lines own none.
        let mut pos = 0_usize;
        for line in &mut state.lines {
            match line {
                Line::Clustered(cl) => {
                    let len = cl.range_len();
                    rebuilt
                        .extend_from_slice(&text[offset + cl.range.start..offset + cl.range.end]);
                    cl.range.start = pos;
                    cl.range.end = pos + len;
                    pos += len;
                }
                Line::Cells(m) => m.dead_len = 0,
            }
        }
        info!(target: "arena",
            "compact text arena: {} -> {} bytes (dead {} reclaimed)",
            state.text.capacity(),
            rebuilt.len(),
            dead
        );
        state.text = rebuilt;
        state.offset = 0;
    }

    /// Reserves room for `additional` scrollback lines.
    pub fn reserve_lines(&mut self, additional: usize) {
        self.lines.reserve(additional);
        // The shared arena holds every line's text; reserve a per-line budget.
        let cols = self.shared.grid.x.max(1);
        self.text.reserve(additional.saturating_mul(cols));
    }

    /// Drops the oldest lines so at most `max_lines` remain, returning the
    /// trimmed text.
    #[must_use]
    pub fn trim_scrollback(&mut self, max_lines: usize) -> String {
        let mut out = String::new();
        let mut first = true;
        self.trim_impl(max_lines, true, true, 0, |line| {
            if !first {
                out.push('\n');
            }
            out.push_str(line);
            first = false;
        });
        out
    }

    /// Performs the core trim. With `need_text` `false` the lines are dropped
    /// without building the text or collecting a `Vec` of them.
    pub fn trim_impl(
        &mut self,
        max_lines: usize,
        compact: bool,
        need_text: bool,
        batch: usize,
        mut emit: impl FnMut(&str),
    ) {
        if self.is_alt() {
            return;
        }
        let keep = self.shared.grid.y.max(1).saturating_add(max_lines);
        // `batch` lets the caller amortize the O(n) ring rebuild by
        // overshooting before trimming.
        if self.lines.len() <= keep.saturating_add(batch) {
            return;
        }
        // Dead bytes would misalign the shift, so rebuild when any exist.
        if self.dead_arena_bytes() > 0 {
            self.rebuild_text_arena();
        }
        let drop = self.lines.len() - keep;
        // The dropped lines' byte length, computed before the drain so the
        // `need_text = false` path can drop them without a `Vec`.
        let dropped_bytes: usize = self
            .lines
            .iter()
            .take(drop)
            .map(|l| match l {
                Line::Clustered(cl) => cl.range_len(),
                Line::Cells(m) => m.dead_len as usize,
            })
            .sum();

        if need_text {
            // Gap cells are placeholders: the fast path trims the trailing
            // padding so the archive stores the logical line.
            for line in self.lines.iter().take(drop) {
                let line = line.trimmed_str(&self.text, self.offset);
                emit(line.as_ref());
            }
        }
        self.lines.drain(..drop);
        // Image anchors shift up by `drop` so they stay glued to their content;
        // `db_count` compensates, keeping `db_count + line` absolute.
        #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
        for img in self.buf.images.values_mut() {
            img.anchor.y = img.anchor.y.saturating_sub(drop);
        }
        self.cursor.y = self.cursor.y.saturating_sub(drop);
        self.saved.cursor.y = self.saved.cursor.y.saturating_sub(drop);
        // The prompt/output/input rows shift up by the dropped count; a
        // marker whose row left the buffer is gone.
        self.shift_markers(drop);
        // The trimmed lines may hold the last references to some styles, so
        // compact the table once it is large enough to matter.
        if self.styles.len() >= STYLE_SWEEP_THRESHOLD {
            self.sweep_styles();
        }
        self.offset += dropped_bytes;
        // The surviving logical ranges re-anchor to 0, the remaining content is now at
        // [0, logical_len).
        for line in &mut self.lines {
            if let Line::Clustered(cl) = line {
                cl.range.start = cl.range.start.saturating_sub(dropped_bytes);
                cl.range.end = cl.range.end.saturating_sub(dropped_bytes);
            }
        }
        let offset = self.offset;
        if offset > self.text.len() / 2 {
            self.text.drain(..offset);
            self.offset = 0;
            if compact {
                // The drain keeps the capacity, so a trimmed scrollback still holds
                // its allocation. Reclaim it, keeping a one-screen margin.
                let margin = self
                    .shared
                    .grid
                    .x
                    .saturating_mul(self.shared.grid.y)
                    .saturating_mul(4)
                    .max(ARENA_SHRINK_MARGIN_MIN);
                let len = self.text.len();
                self.text.shrink_to(len.saturating_add(margin));
            }
        }
    }

    /// Returns the `DECSLRM` left margin, 0-based cells.
    #[must_use]
    pub fn left_margin(&self) -> usize {
        self.buf.margin.x
    }

    /// Returns the `DECSLRM` right margin, 0-based cells, inclusive.
    #[must_use]
    pub fn right_margin(&self) -> usize {
        self.buf.margin.y
    }

    /// Applies an `SGR` attribute sequence, `CSI Ps m`, to the pen.
    fn sgr(&mut self, params: &[i32], sep: u16) {
        for_each_effect(self, params, sep);
    }
}

impl core::ops::Deref for CellScreen {
    type Target = Screen<CellState, CellExt>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl core::ops::DerefMut for CellScreen {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl TermInput for CellScreen {
    type State = CellState;

    fn state(&self) -> &CellState {
        self.0.state()
    }

    fn grid(&self) -> USizeVec2 {
        self.0.grid()
    }

    fn cell_px(&self) -> USizeVec2 {
        self.0.cell_px()
    }
}

/// Pads `lines` to row `y` and returns it.
#[inline]
pub(crate) fn cur_line_at(lines: &mut VecDeque<Line>, y: usize) -> &mut Line {
    if y < lines.len() {
        return &mut lines[y];
    }
    while lines.len() <= y {
        lines.push_back(Line::new());
    }
    &mut lines[y]
}

/// Coerces the line at `y` to the cell grid, [`cur_line_at`] then
/// [`Line::coerce_to_cells`].
pub(crate) fn coerce_cells<'a>(
    lines: &'a mut VecDeque<Line>,
    text: &[u8],
    offset: usize,
    y: usize,
) -> &'a mut Materialized {
    let line = cur_line_at(lines, y);
    line.coerce_to_cells(text, offset);
    match line {
        Line::Cells(cells) => cells,
        Line::Clustered(_) => unreachable!("coerce_to_cells materializes"),
    }
}

/// Pushes one logical line as grid rows.
///
/// Trims trailing blanks, splitting at `max`.
fn push_logical(
    out: &mut VecDeque<Line>,
    logical: &mut Materialized,
    arena: &mut Vec<u8>,
    offset: usize,
    styles: &mut StyleSet,
    max: usize,
) {
    while logical.last().is_some_and(|c| c.ch() == ' ' && c.attrs(styles).bg() == DEFAULT_BG_ID) {
        logical.pop();
    }
    if logical.is_empty() {
        out.push_back(Line::new());
    } else {
        push_split(out, logical, arena, offset, styles, max);
    }
    logical.clear();
}

fn push_split(
    out: &mut VecDeque<Line>,
    logical: &Materialized,
    arena: &mut Vec<u8>,
    offset: usize,
    styles: &mut StyleSet,
    max: usize,
) {
    let max = max.max(1);
    // Compute row boundaries as indices into `logical`, then cluster each
    // slice directly: no `Vec<Vec<Cell>>` intermediate clone.
    let mut starts: Vec<usize> = Vec::new();
    starts.push(0);
    let mut cur_width = 0_usize;
    for (i, cell) in logical.iter().enumerate() {
        let w = cell.width() as usize;
        if cur_width + w > max && cur_width > 0 {
            starts.push(i);
            cur_width = 0;
        }
        cur_width += w;
    }
    let n = starts.len();
    for (ri, &start) in starts.iter().enumerate() {
        let end = if ri + 1 < n { starts[ri + 1] } else { logical.len() };
        let mut line = Line::from_visible_cells_clustered(
            &logical.cells[start..end],
            logical.extras.as_deref().unwrap_or(&[]),
            arena,
            offset,
            styles,
        );
        if ri + 1 < n {
            line.set_wrapped(true);
        }
        out.push_back(line);
    }
}

#[cfg(test)]
mod tests;
