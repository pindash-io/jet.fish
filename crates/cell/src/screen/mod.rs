// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-grid screen ([`CellScreen`]).
//!
//! A `Vec<Line>` of rows, each a run of [`Cell`]s (char plus packed attrs).
//! Wide characters take two columns.
//!
//! [`apply`], [`edit`], [`geometry`], [`input`], [`lifecycle`],
//! [`rendering`], [`selection`], [`write`], [`perform`].

use std::collections::VecDeque;

use compact_str::CompactString;
use compact_str::format_compact;
use glam::USizeVec2;

use jetfish_command::for_each_effect;
use jetfish_geometry::{CursorPos, Grid, Margins, ScrollRegion, TabStops};
use jetfish_geometry::{clamp_col, clamp_row};
use jetfish_line::{Cell, Line, Materialized, StyleSet, blank_cell, erase_full};
use jetfish_shell::{KittyKeyboard, Mouse, Screen, State, TermInput};
use jetfish_style::Attrs;
use log::info;
use vtty::DEFAULT_BG_ID;
use vtty::{MouseTracking, Scs, TermFlags};

use crate::CellExtend;

mod apply;
mod edit;
mod geometry;
mod input;
mod lifecycle;
mod perform;
mod reflow;
mod rendering;
mod selection;
mod write;

/// Hard cap on cursor-positioned line growth, so a saturated CSI param cannot
/// OOM the screen. Scrollback grows unbounded through `line_feed`.
const MAX_LINES: usize = 1_000_000;
/// Defensive cap for rectangle growth on the unsized main screen (`grid.y ==
/// 0`): a huge `bottom` in DECFRA or the DECCARA family must not OOM.
const MAX_RECT_ROWS: usize = 4096;

/// Style count past which `bump_content` sweeps the table. A live alt screen
/// holds at most `cols × rows` styles, so 16 K bounds the dead ones to ~130 KB.
const STYLE_SWEEP_THRESHOLD: usize = 16_384;

/// The arena shrink margin floor in bytes, so a bulk append after the trim does
/// not immediately reallocate.
const ARENA_SHRINK_MARGIN_MIN: usize = 4096;

bitflags::bitflags! {
/// The print-path scratch flags in one `u16`.
///
/// Pending wrap, grapheme and ZWJ assembly, freeze, the reflow prompt marker.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Flags: u16 {
        const WRAP_PENDING = 1 << 0;
    /// The previous print was contiguous, so a selector attaches to the base
    /// before the cursor, not the cell at it.
        const GRAPHEME_OPEN = 1 << 1;
    /// Cache of "the line's text ends with ZWJ". May be stale after a dropped
    /// stray ZWJ or a cursor move; the merge path rechecks the line.
        const ZWJ_OPEN = 1 << 2;
        const NEEDS_FREEZE = 1 << 3;
        const PROMPT_REFLOWED = 1 << 4;
    }
}

/// The deferred printable run.
///
/// Text buffered until a control flushes it, with its per-char widths and the
/// DFA and all-ASCII flags.
#[derive(Debug)]
pub(crate) struct PendingRun {
    /// The buffered text, always valid UTF-8.
    pub(crate) text: String,
    /// Per-char widths in lockstep with `text`.
    ///
    /// 0 for a mark, 1/2 for a base. Valid only while `dfa` is false.
    pub(crate) widths: Vec<u8>,
    /// The cached sum of `widths`, so `flush` skips the O(n) sum.
    pub(crate) width: usize,
    /// True when the run holds a char whose DFA width differs from its
    /// single-char width (a selector, emoji, keycap, ri, tag or Jamo run, or a
    /// space+mark promotion).
    pub(crate) dfa: bool,
    /// True while every buffered char is ASCII (the single-cell fast path).
    pub(crate) ascii: bool,
}

impl PendingRun {
    /// A fresh run with pre-sized buffers.
    pub(crate) fn new() -> Self {
        Self {
            text: String::with_capacity(256),
            widths: Vec::with_capacity(256),
            width: 0,
            dfa: false,
            ascii: true,
        }
    }

    #[inline]
    pub(crate) const fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Debug-only: while `!dfa` the widths are authoritative and in lockstep with
    /// the text. The flag is conservative, so it says nothing about ASCII.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_assert_valid(&self) {
        if !self.dfa {
            debug_assert_eq!(
                self.widths.len(),
                self.text.chars().count(),
                "per-char widths out of lockstep with the text"
            );
            debug_assert_eq!(
                self.width,
                self.widths.iter().map(|&w| w as usize).sum::<usize>(),
                "cached width out of lockstep with the per-char widths"
            );
        }
    }

    /// Take the buffered run for a flush, leaving an empty run in place.
    ///
    /// The caller reassigns it, so its grown buffers are reused.
    pub(crate) fn take(&mut self) -> Self {
        core::mem::take(self)
    }
}

impl Default for PendingRun {
    /// The take path.
    ///
    /// An empty run with no allocation.
    fn default() -> Self {
        Self {
            text: String::new(),
            widths: Vec::new(),
            width: 0,
            dfa: false,
            ascii: true,
        }
    }
}

/// One screen's mutable state; [`CellScreen`] derefs to the active buffer.
#[derive(Debug)]
pub struct CellState {
    /// The screen's lines (primary grows with scrollback).
    pub lines: VecDeque<Line>,
    /// The shared text arena every clustered range points into.
    ///
    /// Append-only, valid UTF-8, with the trim advancing [`Self::offset`]
    /// instead of draining.
    pub text: Vec<u8>,
    /// Bytes dropped from the front (the deferred-drain prefix).
    ///
    /// Logical byte `p` lives at `text[p + offset]`.
    pub offset: usize,
    /// The screen's SGR interner.
    ///
    /// Cells store a 16-bit id into it (0 = blank), shared by every line, so
    /// a row copy never re-interns.
    pub styles: StyleSet,
    /// The print-path scratch flags ([`Flags`]). The DEC modes live in
    /// `buf.flags`.
    pub(crate) scratch: Flags,
    pub(crate) cursor: CursorPos,
    /// DECSTBM region as `USizeVec2` (`.x` top, `.y` bottom), 0-based inclusive,
    /// reset on resize; a degenerate one collapses in [`Self::scroll_bounds`].
    pub(crate) scroll: ScrollRegion,
    /// The SGR pen, interned into the style table on write.
    pub pen: Attrs,
    /// The pending printable run, buffered until a control flushes it.
    pub(crate) pending: PendingRun,
    /// DECSC/ANSI saved cursor (`.x` column, `.y` absolute row), restored by
    /// DECRC. Absolute so a viewport resize does not shift it.
    saved: CursorPos,
    /// DECSC/ANSI saved booleans (cursor set, origin, wrap) in one byte.
    saved_flags: SavedFlags,
    /// XTSAVE (`CSI ? Pm s`) saved DEC mode states, restored by XTRESTORE.
    saved_modes: TermFlags,
    /// Which of those modes were saved at all.
    ///
    /// A restore moves only these, so a mode that was never saved keeps its
    /// current value.
    saved_mask: TermFlags,
    /// DECSC/ANSI saved pen attributes (per-screen).
    saved_pen: Attrs,
    /// DECSC/ANSI saved G0–G3 charset designations + shift state.
    saved_scs: Scs,
    /// DECSC/ANSI saved DECSCA selective-erase attribute.
    saved_decsdca: u8,
    /// DECSCA (`CSI Ps " q`).
    ///
    /// 0 = no protection, 1/2 = protected, which selective erase skips.
    decsdca: u8,
    /// DEC SCP character path (`CSI Ps sp k`).
    ///
    /// 0 default, 1 ltr, 2 rtl.
    char_path: u8,
    /// Last graphic character printed, for REP (`CSI Ps b`).
    pub(crate) last_char: Option<char>,
    /// Tab stops (0-based columns). Default: every 8 columns.
    tabs: TabStops,
    /// Active hyperlink (OSC 8), inherited by cells written while open.
    pen_hyperlink: Option<std::sync::Arc<jetfish_protocol::Hyperlink>>,
    /// Reported working directory (OSC 7).
    cwd: Option<CompactString>,
    /// 0-based row of the last OSC 133 `A` (prompt start), for cutting one
    /// command's output out of the transcript. `None` if unseen or scrolled off.
    prompt_start_row: Option<usize>,
    /// 0-based row of the last OSC 133 `C` (command output start).
    output_start_row: Option<usize>,
    /// 0-based row of the last OSC 133 `B` (user input / command start).
    input_start_row: Option<usize>,
    /// Mouse tracking state (DEC 1000/1002/1003/1004/1005/1006/1007).
    pub mouse: Mouse,
    /// Kitty keyboard flags + stack (per-screen per the kitty spec).
    pub keyboard: KittyKeyboard,
    /// Mark-and-sweep scratch, reused across sweeps so a compaction does not
    /// allocate.
    sweep_live: Vec<bool>,
    sweep_remap: Vec<u16>,
    sweep_compact: Vec<Attrs>,
    /// Shared per-buffer state (color stack, activity, modifyOtherKeys).
    pub buf: jetfish_shell::BufferState,
    /// Bumped by every cell-changing edit. Metadata-only polls (title, clipboard,
    /// bell) leave it alone, so the host can skip the re-layout.
    pub(crate) content_gen: u64,
}

/// Cell-grid screen: a newtype over `Screen<CellState, CellExtend>`, keeping the
/// cell-specific methods here and the generic shell in `jetfish_shell`.
#[derive(Debug)]
pub struct CellScreen(pub Screen<CellState, CellExtend>);

impl CellScreen {
    /// A fresh cell screen for `grid`, with one blank line and default attrs.
    #[must_use]
    pub fn new(grid: Grid) -> Self {
        Self(Screen::new(grid))
    }

    /// The 0-based last-column index (the right edge of the grid).
    #[inline]
    pub(crate) fn last_col(&self) -> usize {
        self.shared.grid.x.saturating_sub(1)
    }

    /// The 0-based last-row index (the bottom edge of the grid).
    #[inline]
    pub(crate) fn last_row(&self) -> usize {
        self.shared.grid.y.saturating_sub(1)
    }

    /// The CSI decode context.
    ///
    /// Grid size, 0-based scroll region, 0-based DECSLRM margins, origin
    /// mode.
    pub(crate) fn csi_ctx(&self) -> jetfish_command::CsiCtx {
        jetfish_command::CsiCtx {
            size: self.shared.grid,
            scroll: ScrollRegion::new(self.scroll.x, self.scroll.y),
            margin: Margins::new(self.buf.margin.x, self.buf.margin.y),
            decom: self.buf.flags.contains(TermFlags::ORIGIN),
        }
    }

    /// Whether DEC 2048 in-band window resize is enabled (`CSI ?2048h`).
    pub fn in_band_resize(&self) -> bool {
        self.buf.flags.contains(TermFlags::IN_BAND_RESIZE)
    }

    /// The DEC 2048 in-band resize report (`CSI 48;lines;cols;px_lines;px_cols
    /// t`), or `None` when the mode is off. The host writes it after a resize.
    #[must_use]
    pub fn in_band_resize_report(&self, pixel_w: u32, pixel_h: u32) -> Option<CompactString> {
        if !self.buf.flags.contains(TermFlags::IN_BAND_RESIZE) {
            return None;
        }
        let rows = self.shared.grid.y.max(1) as u32;
        let cols = self.shared.grid.x.max(1) as u32;
        Some(jetfish_command::in_band_resize_report(
            rows, cols, pixel_h, pixel_w,
        ))
    }

    /// The application-cursor-keys mode (DECCKM), for the host's key encoder.
    pub fn application_cursor(&self) -> bool {
        self.buf.flags.contains(TermFlags::CURSOR_KEYS)
    }

    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    #[inline]
    pub(crate) fn bump_content(&mut self) {
        // Bumped at every cell-changing edit so the host can distinguish a
        // content chunk from a metadata-only one (see `content_gen`).
        self.content_gen = self.content_gen.wrapping_add(1);
        // The table shrinks at the reclamation points (erase-scrollback, trim,
        // reset) and the alt screen has none, so bound it here: one compare per
        // content change.
        if self.styles.len() >= STYLE_SWEEP_THRESHOLD {
            self.state_mut().sweep_styles();
        }
    }

    /// The content generation.
    ///
    /// Bumps on cell edits, not on metadata (title).
    #[inline]
    pub fn content_gen(&self) -> u64 {
        self.content_gen
    }

    /// Cursor column (0-based cells), for diagnostics / DSR.
    #[must_use]
    pub fn cursor_col(&self) -> usize {
        self.cursor.x
    }

    /// Cursor row (0-based lines), for diagnostics / DSR.
    #[must_use]
    pub fn cursor_row(&self) -> usize {
        self.cursor.y
    }

    /// The line count, scrollback included.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// The active buffer's line shapes as `(clustered, coerced)`.
    ///
    /// The append-only storage and the random-access grid, ~15× the memory.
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

    /// The text of line `row`.
    ///
    /// Printable chars plus marks, hiding the arena. Out-of-range rows read
    /// as empty.
    #[must_use]
    pub fn line_text(&self, row: usize) -> String {
        self.lines
            .get(row)
            .map_or_else(String::new, |l| l.text(&self.text, self.offset))
    }

    /// The scrollable content height.
    ///
    /// The line count minus the trailing prefilled blanks.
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

    /// Diagnostic breakdown of the active buffer's memory.
    ///
    /// Arena, line shapes, extras, style table.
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

    /// Rebuild the arena from the live clustered ranges, reclaiming the bytes
    /// left dead by out-of-order appends and coercions.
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

    /// The live clustered byte count (grid lines hold their text in the cells).
    fn live_arena_bytes(&self) -> usize {
        self.lines
            .iter()
            .map(|line| match line {
                Line::Clustered(cl) => cl.range_len(),
                Line::Cells(_) => 0,
            })
            .sum()
    }

    /// Bytes in the arena not referenced by any live clustered range.
    fn dead_arena_bytes(&self) -> usize {
        self.text
            .len()
            .saturating_sub(self.offset)
            .saturating_sub(self.live_arena_bytes())
    }

    /// Rebuild the arena so clustered ranges are contiguous in ring order,
    /// required before the trim re-anchors them by a dropped-byte shift.
    fn rebuild_text_arena(&mut self) {
        let live = self.live_arena_bytes();
        let dead = self.dead_arena_bytes();
        let mut rebuilt = Vec::with_capacity(live);
        // Bulk-copy each range (memcpy), not `Iterator::flatten`, which pushed one
        // `&u8` at a time and dominated the per-trim cost.
        for line in &self.lines {
            if let Line::Clustered(cl) = line {
                rebuilt.extend_from_slice(
                    &self.text[self.offset + cl.range.start..self.offset + cl.range.end],
                );
            }
        }
        // Re-anchor the ranges to the rebuilt arena: live text is appended in
        // line order, so each range is the next slice; grid lines own none.
        let mut pos = 0_usize;
        for line in &mut self.lines {
            match line {
                Line::Clustered(cl) => {
                    let len = cl.range_len();
                    cl.range.start = pos;
                    cl.range.end = pos + len;
                    pos += len;
                }
                Line::Cells(m) => m.dead_len = 0,
            }
        }
        info!(target: "arena",
            "compact text arena: {} -> {} bytes (dead {} reclaimed)",
            self.text.capacity(),
            rebuilt.len(),
            dead
        );
        self.text = rebuilt;
        self.offset = 0;
    }

    /// Reserve room for `additional` scrollback lines beyond the rows, so growth
    /// does not reallocate and memmove the ring.
    pub fn reserve_lines(&mut self, additional: usize) {
        self.lines.reserve(additional);
        // The shared arena holds every line's text; reserve a per-line budget
        // so the streaming append doesn't realloc it once per line.
        let cols = self.shared.grid.x.max(1);
        self.text.reserve(additional.saturating_mul(cols));
    }

    /// Drop the oldest lines so at most `max_lines` remain beyond the visible
    /// grid, returning the trimmed text for the host. The alt grid is untouched.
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

    /// The trim core. With `need_text` false the lines are dropped without
    /// building the text or collecting a `Vec` of them.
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
        // `batch` lets the caller amortize the O(ring) rebuild by overshooting
        // before trimming; an explicit trim passes 0.
        if self.lines.len() <= keep.saturating_add(batch) {
            return;
        }
        // The re-anchor assumes the arena holds exactly the live ranges in ring
        // order; dead bytes from appends, clears or coercions would misalign the
        // shift, so rebuild when any exist.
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
        for img in self.buf.images.values_mut() {
            img.anchor.y = img.anchor.y.saturating_sub(drop);
        }
        self.cursor.y = self.cursor.y.saturating_sub(drop);
        self.saved.y = self.saved.y.saturating_sub(drop);
        // The prompt/output/input rows shift up by the dropped count; a
        // marker whose row left the buffer is gone.
        self.shift_markers(drop);
        // The trimmed lines may hold the last references to some styles, so
        // compact the table once it is large enough to matter.
        if self.styles.len() >= STYLE_SWEEP_THRESHOLD {
            self.sweep_styles();
        }
        self.offset += dropped_bytes;
        // The surviving logical ranges re-anchor to 0 (the remaining content
        // is now at [0, logical_len)).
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

    /// DECSLRM left margin (0-based cells).
    #[must_use]
    pub fn left_margin(&self) -> usize {
        self.buf.margin.x
    }

    /// DECSLRM right margin (0-based cells, inclusive).
    #[must_use]
    pub fn right_margin(&self) -> usize {
        self.buf.margin.y
    }

    /// Applies an SGR attribute sequence (`CSI Ps m`) to the pen.
    fn sgr(&mut self, params: &[i32], sep: u16) {
        for_each_effect(self, params, sep);
    }
}

impl std::ops::Deref for CellScreen {
    type Target = Screen<CellState, CellExtend>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for CellScreen {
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

impl CellState {
    /// Grapheme-assembly transitions (named; see docs/state-machines.md)
    /// The raw flags are [`Flags::GRAPHEME_OPEN`]/[`Flags::ZWJ_OPEN`]; the names
    /// let the write path read as a state machine.
    ///
    /// Whether the grapheme is open, so a selector attaches to the base before
    /// the cursor.
    #[inline]
    pub(crate) const fn grapheme_open(&self) -> bool {
        self.scratch.contains(Flags::GRAPHEME_OPEN)
    }

    /// Whether the line tail ends in an open ZWJ joiner.
    #[inline]
    pub(crate) const fn zwj_open(&self) -> bool {
        self.scratch.contains(Flags::ZWJ_OPEN)
    }

    /// A width-consuming base was written: open the grapheme.
    #[inline]
    pub(crate) fn open_grapheme(&mut self) {
        self.scratch.set(Flags::GRAPHEME_OPEN, true);
    }

    /// A control/cursor move closed the grapheme.
    #[inline]
    pub(crate) fn close_grapheme(&mut self) {
        self.scratch.set(Flags::GRAPHEME_OPEN, false);
    }

    /// Sets the joiner-open flag (from `text.ends_with('\u{200D}')`).
    #[inline]
    pub(crate) fn set_zwj_open(&mut self, open: bool) {
        self.scratch.set(Flags::ZWJ_OPEN, open);
    }

    /// The last materialized line index (content can be shorter than the grid).
    #[inline]
    pub(crate) fn last_line_index(&self) -> usize {
        self.lines.len().saturating_sub(1)
    }

    /// Save the DECSC state (cursor, origin, SGR, charset, DECSCA, wrap).
    ///
    /// Shared by `DECSC` and the alt-screen switch.
    pub(crate) fn save_decsc(&mut self) {
        self.saved.x = self.cursor.x;
        self.saved.y = self.cursor.y;
        self.saved_flags.set(
            SavedFlags::ORIGIN,
            self.buf.flags.contains(TermFlags::ORIGIN),
        );
        self.saved_pen = self.pen;
        self.saved_scs = self.buf.scs;
        self.saved_decsdca = self.decsdca;
        self.saved_flags.set(
            SavedFlags::WRAP_PENDING,
            self.scratch.contains(Flags::WRAP_PENDING),
        );
    }

    /// Restore the state saved by [`Self::save_decsc`]. The cursor is the
    /// caller's: a bare DECRC homes it, `?1049l` clamps the saved row.
    pub(crate) fn restore_decsc(&mut self) {
        self.buf.flags.set(
            TermFlags::ORIGIN,
            self.saved_flags.contains(SavedFlags::ORIGIN),
        );
        self.pen = self.saved_pen;
        self.buf.scs = self.saved_scs;
        self.decsdca = self.saved_decsdca;
        self.scratch.set(
            Flags::WRAP_PENDING,
            self.saved_flags.contains(SavedFlags::WRAP_PENDING),
        );
    }

    /// Resets the scroll region to the full `rows` grid and clamp the cursor.
    pub(crate) fn reset_scroll_and_clamp(&mut self, rows: usize) {
        self.scroll.x = 0;
        self.scroll.y = rows.saturating_sub(1);
        self.cursor.y = clamp_row(self.cursor.y, self.last_line_index());
    }

    /// A fresh state for a `cols`-wide grid, with one blank line.
    #[must_use]
    pub fn new(cols: usize) -> Self {
        // Pre-size `lines`: a `Line` is ~136 B, so starting with a few screens
        // of capacity cuts most streaming growth reallocations.
        let mut lines = VecDeque::with_capacity(256);
        lines.push_back(Line::new());
        Self {
            lines,
            text: Vec::with_capacity(cols.max(1).saturating_mul(256)),
            offset: 0,
            styles: StyleSet::new(),
            scratch: Flags::empty(),
            cursor: CursorPos::new(0, 0),
            scroll: ScrollRegion::new(0, 0),
            pen: Attrs::DEFAULT,
            pending: PendingRun::new(),
            saved: CursorPos::new(0, 0),
            saved_flags: SavedFlags::empty(),
            saved_modes: TermFlags::empty(),
            saved_mask: TermFlags::empty(),
            saved_pen: Attrs::DEFAULT,
            saved_scs: Scs::ascii(),
            saved_decsdca: 0,
            decsdca: 0,
            char_path: 0,
            last_char: None,
            tabs: TabStops::new(1024),
            pen_hyperlink: None,
            cwd: None,
            prompt_start_row: None,
            output_start_row: None,
            input_start_row: None,
            mouse: Mouse::DEFAULT,
            keyboard: KittyKeyboard::default(),
            sweep_live: Vec::new(),
            sweep_remap: Vec::new(),
            sweep_compact: Vec::new(),
            buf: jetfish_shell::BufferState::new(cols),
            content_gen: 0,
        }
    }

    /// Materialize row `row`'s cells, or an empty grid when out of range.
    #[must_use]
    pub fn visible_cells_at(&self, row: usize) -> Materialized {
        self.lines.get(row).map_or_else(Materialized::default, |l| {
            l.visible_cells(&self.text, self.offset)
        })
    }

    /// Drop every style no cell references and remap the rest into a compact
    /// table, keeping id 0. Idempotent.
    pub(crate) fn sweep_styles(&mut self) {
        // Reuse the sweep scratch: the alt screen compacts per write, and a fresh
        // `vec![]` per sweep was its bulk allocation churn.
        let mut live = core::mem::take(&mut self.sweep_live);
        live.clear();
        live.resize(self.styles.len(), false);
        live[0] = true;
        for line in &self.lines {
            match line {
                Line::Cells(m) => {
                    for c in &m.cells {
                        live[c.style_id() as usize] = true;
                    }
                }
                Line::Clustered(cl) => {
                    for c in &cl.clusters {
                        live[c.style as usize] = true;
                    }
                }
            }
        }
        // Build the old→new remap and the compacted table in one pass.
        let mut remap = core::mem::take(&mut self.sweep_remap);
        remap.clear();
        remap.resize(live.len(), 0_u16);
        let mut compact = core::mem::take(&mut self.sweep_compact);
        compact.clear();
        compact.push(Attrs::DEFAULT);
        for (old, &alive) in live.iter().enumerate().skip(1) {
            if alive {
                remap[old] = compact.len() as u16;
                compact.push(self.styles.attrs(old as u16));
            }
        }
        self.styles.rebuild(&compact);
        self.sweep_compact = compact;
        // Rewrite the surviving cells' style ids through the remap.
        for line in &mut self.lines {
            match line {
                Line::Cells(m) => {
                    for c in &mut m.cells {
                        c.set_style_id(remap[c.style_id() as usize]);
                    }
                }
                Line::Clustered(cl) => {
                    for c in &mut cl.clusters {
                        c.style = remap[c.style as usize];
                    }
                }
            }
        }
        self.sweep_live = live;
        self.sweep_remap = remap;
    }

    /// Shift an OSC 133 marker row up by `drop`; a marker that left the buffer
    /// becomes `None`.
    #[inline]
    const fn shift_marker(row: &mut Option<usize>, drop: usize) {
        let Some(r) = row.as_mut() else { return };
        if *r < drop {
            *row = None;
        } else {
            *r -= drop;
        }
    }

    /// Runs `f` over all three OSC 133 markers, the one place the list lives.
    fn for_each_marker(&mut self, mut f: impl FnMut(&mut Option<usize>)) {
        f(&mut self.prompt_start_row);
        f(&mut self.output_start_row);
        f(&mut self.input_start_row);
    }

    /// Shift all three OSC 133 markers up by `drop`.
    fn shift_markers(&mut self, drop: usize) {
        self.for_each_marker(|row| Self::shift_marker(row, drop));
    }

    /// Slide all three OSC 133 markers down by `shift` (saturating).
    fn slide_markers_down(&mut self, shift: usize) {
        self.for_each_marker(|row| Self::slide_marker_down(row, shift));
    }

    const fn slide_marker_down(row: &mut Option<usize>, shift: usize) {
        let Some(r) = row.as_mut() else { return };
        *r = r.saturating_add(shift);
    }
}

/// Pad `lines` to row `y` and return it. A free function so the caller can
/// borrow `state.lines` and `state.styles` as disjoint fields.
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

/// [`cur_line_at`] plus coerce-to-grid.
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

impl State for CellState {
    fn keyboard_flags(&self) -> u8 {
        self.keyboard.flags.bits()
    }

    fn keyboard_reset(&mut self) {
        self.keyboard.reset();
    }

    fn mouse_mode(&self) -> u16 {
        self.mouse.mode
    }

    fn mouse_tracking(&self) -> MouseTracking {
        self.mouse.tracking()
    }

    fn fresh(grid: Grid) -> Self {
        // A fresh alternate buffer is a rows-tall fixed grid (the main buffer
        // starts at one line and grows).
        let mut s = Self::new(grid.x);
        let rows = grid.y.max(1);
        s.lines = VecDeque::from(vec![Line::new(); rows]);
        s.scroll.y = rows.saturating_sub(1);
        s
    }

    fn resize_main(&mut self, rows: usize) {
        let rows = rows.max(1);
        if self.lines.len() < rows {
            self.lines.resize(rows, Line::new());
        } else if self.lines.len() > rows && self.cursor.y != self.last_line_index() {
            // Shrink with the cursor off the bottom: drop blank padding from the
            // bottom, then the top, so content and cursor stay put.
            while self.lines.len() > rows {
                let last = self.lines.len() - 1;
                if last <= self.cursor.y {
                    break;
                }
                // Drop only the genuine gap blank (`len == 0`), not a row a `CSI J`
                // blanked: that row still carries its width and pen attrs.
                if !self.lines[last].is_empty() {
                    break;
                }
                self.lines.pop_back();
            }
            while self.lines.len() > rows {
                if !self.lines[0].is_empty() {
                    break;
                }
                self.lines.pop_front();
                self.cursor.y = self.cursor.y.saturating_sub(1);
                // Slide the OSC 133 markers up with the dropped row.
                self.for_each_marker(|r| {
                    if let Some(v) = r.as_mut() {
                        *v = v.saturating_sub(1);
                    }
                });
            }
        }
        self.reset_scroll_and_clamp(rows);
    }

    fn resize_alt(&mut self, rows: usize) {
        // The alt screen is a fixed top-anchored grid: grow appends blanks at the
        // bottom, shrink truncates them; nvim redraws its own statusline.
        let rows = rows.max(1);
        let width = self.buf.margin.y.saturating_add(1);
        let style = self.styles.intern(self.pen);
        while self.lines.len() < rows {
            self.lines.push_back(Line::blank_with_style(style, width));
        }
        self.lines.truncate(rows);
        self.reset_scroll_and_clamp(rows);
    }

    fn buf(&self) -> &jetfish_shell::BufferState {
        &self.buf
    }

    fn buf_mut(&mut self) -> &mut jetfish_shell::BufferState {
        &mut self.buf
    }

    fn mouse(&self) -> &Mouse {
        &self.mouse
    }

    fn mouse_mut(&mut self) -> &mut Mouse {
        &mut self.mouse
    }

    fn decrqss_value(&self, setting: &[u8], grid: Grid, palette: &[u32]) -> (bool, CompactString) {
        match setting {
            b"r" => {
                let top = self.scroll.x + 1;
                let bottom = if self.scroll.y > 0 {
                    self.scroll.y + 1
                } else {
                    self.lines.len().max(1)
                };
                (true, format_compact!("{top};{bottom}r"))
            }
            b"m" => (
                true,
                jetfish_command::decrqss_sgr(self.pen.to_style(), palette),
            ),
            b" q" => self.decrqss_cursor_style_value(),
            b"s" => (
                true,
                format_compact!("{};{}s", self.buf.margin.x + 1, self.buf.margin.y + 1),
            ),
            b"t" => {
                // Tab stops, 1-based columns within the screen width.
                (
                    true,
                    jetfish_command::decrqss_tab_stops(
                        self.tabs.iter().filter(|&&c| c < grid.x).copied(),
                    ),
                )
            }
            _ => (false, CompactString::default()),
        }
    }
}

bitflags::bitflags! {
    /// DECSC/ANSI saved per-screen boolean state: packed into one byte.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct SavedFlags: u8 {
        /// `saved` was set by DECSC (a bare DECRC restores to viewport home).
        const CURSOR_SET = 1 << 0;
        /// Saved DECOM origin mode.
        const ORIGIN = 1 << 1;
        /// Saved pending-wrap state.
        const WRAP_PENDING = 1 << 2;
    }
}

/// Pushes one logical line as grid rows.
///
/// Trim trailing blanks, split at `max`.
///
fn push_logical(
    out: &mut VecDeque<Line>,
    logical: &mut Materialized,
    arena: &mut Vec<u8>,
    offset: usize,
    styles: &mut StyleSet,
    max: usize,
) {
    while logical
        .last()
        .is_some_and(|c| c.ch() == ' ' && c.attrs(styles).bg() == DEFAULT_BG_ID)
    {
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
        let end = if ri + 1 < n {
            starts[ri + 1]
        } else {
            logical.len()
        };
        let view = Materialized {
            cells: logical.cells[start..end].to_vec(),
            extras: logical.extras.clone(),
            wrapped: false,
            dead_len: 0,
            blank: false,
        };
        let mut line = Line::from_visible_cells_clustered(&view, arena, offset, styles);
        if ri + 1 < n {
            line.set_wrapped(true);
        }
        out.push_back(line);
    }
}

#[cfg(test)]
#[path = "../../tests/screen/mod.rs"]
mod tests;
