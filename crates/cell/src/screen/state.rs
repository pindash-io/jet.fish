// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The mutable buffer state and its [`State`] impl.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use compact_str::CompactString;
use jetfish_geometry::{CursorPos, Grid, ScrollRegion, TabStops, clamp_row};
use jetfish_line::{Line, Materialized, StyleSet};
use jetfish_shell::{KittyKeyboard, Mouse, State};
use jetfish_style::Attrs;
use vtty::{MouseTracking, Scs, TermFlags, format_seq};

use super::{Flags, PendingRun};

bitflags::bitflags! {
    /// `DECSC`/ANSI saved per-screen boolean state, packed into one byte.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct SavedFlags: u8 {
        /// `saved` was set by `DECSC`, a bare `DECRC` restores to viewport home.
        const CURSOR_SET = 1 << 0;
        /// The saved `DECOM` origin mode.
        const ORIGIN = 1 << 1;
        /// The saved pending-wrap state.
        const WRAP_PENDING = 1 << 2;
    }
}

/// The `DECSC`/ANSI and `XTSAVE` saved state, restored by `DECRC`/`XTRESTORE`.
#[derive(Debug)]
pub(super) struct Saved {
    /// The saved cursor, `.x` column, `.y` absolute row.
    pub(super) cursor: CursorPos,
    /// The saved booleans, cursor set, origin, wrap, in one byte.
    pub(super) flags: SavedFlags,
    /// The `XTSAVE`, `CSI ? Pm s` saved `DEC` mode states.
    pub(super) modes: TermFlags,
    /// The mask of modes that were saved.
    pub(super) mask: TermFlags,
    /// The saved pen attributes.
    pub(super) pen: Attrs,
    /// The saved G0-G3 charset designations + shift state.
    pub(super) scs: Scs,
    /// The saved `DECSCA` selective-erase attribute.
    pub(super) decsdca: u8,
}

impl Saved {
    /// Returns the blank saved state: home cursor, no flags, default pen.
    #[must_use]
    pub(super) const fn new() -> Self {
        Self {
            cursor: CursorPos::new(0, 0),
            flags: SavedFlags::empty(),
            modes: TermFlags::empty(),
            mask: TermFlags::empty(),
            pen: Attrs::DEFAULT,
            scs: Scs::ascii(),
            decsdca: 0,
        }
    }
}

/// A single buffer's mutable state. [`super::CellScreen`] derefs to the active one.
#[derive(Debug)]
pub struct CellState {
    /// The screen's lines, primary grows with scrollback.
    pub lines: VecDeque<Line>,
    /// The shared text arena every clustered range points into.
    pub text: Vec<u8>,
    /// The bytes dropped from the front; logical byte `p` lives at
    /// `text[p + offset]`.
    pub offset: usize,
    /// The screen's `SGR` interner. Cells store a 16-bit id into it, 0 is
    /// blank.
    pub styles: StyleSet,
    /// The print-path scratch flags, [`Flags`]. The `DEC`
    /// modes live in `buf.flags`.
    pub(crate) scratch: Flags,
    pub(crate) cursor: CursorPos,
    /// The `DECSTBM` region, `.x` top, `.y` bottom, 0-based inclusive.
    pub(crate) scroll: ScrollRegion,
    /// The `SGR` pen.
    pub pen: Attrs,
    /// The pending printable run, buffered until a control flushes it.
    pub(crate) pending: PendingRun,
    /// The `DECSC`/ANSI and `XTSAVE` saved state.
    pub(super) saved: Saved,
    /// The `DECSCA`, `CSI Ps " q` attribute.
    ///
    /// - `0` = no protection.
    /// - `1`/`2` = protected.
    pub(super) decsdca: u8,
    /// The `DEC` SCP character path, `CSI Ps sp k`.
    ///
    /// 0 default, 1 ltr, 2 rtl.
    pub(super) char_path: u8,
    /// The last graphic character printed, for `REP`, `CSI Ps b`.
    pub(crate) last_char: Option<char>,
    /// The tab stops, 0-based columns, default every 8 columns.
    pub(super) tabs: TabStops,
    /// The active hyperlink, `OSC 8`.
    pub(super) pen_hyperlink: Option<alloc::sync::Arc<jetfish_protocol::Hyperlink>>,
    /// The reported working directory, `OSC 7`.
    pub(super) cwd: Option<CompactString>,
    /// The 0-based row of the last `OSC 133` `A`, prompt start.
    pub(super) prompt_start_row: Option<usize>,
    /// The 0-based row of the last `OSC 133` `C`, command output start.
    pub(super) output_start_row: Option<usize>,
    /// The 0-based row of the last `OSC 133` `B`, user input / command start.
    pub(super) input_start_row: Option<usize>,
    /// The mouse tracking state, `DEC 1000`/1002/1003/1004/1005/1006/1007.
    pub mouse: Mouse,
    /// The kitty keyboard flags + stack, per-screen per the kitty spec.
    pub keyboard: KittyKeyboard,
    /// The mark-and-sweep scratch.
    pub(super) sweep_live: Vec<bool>,
    pub(super) sweep_remap: Vec<u16>,
    pub(super) sweep_compact: Vec<Attrs>,
    /// The shared per-buffer state, color stack, activity, modifyOtherKeys.
    pub buf: jetfish_shell::BufferState,
    /// The content generation, bumped by every cell-changing edit.
    pub(crate) content_gen: u64,
}

impl CellState {
    /// Returns `true` if the grapheme is open.
    #[inline]
    pub(crate) const fn grapheme_open(&self) -> bool {
        self.scratch.contains(Flags::GRAPHEME_OPEN)
    }

    /// Returns `true` if the line tail ends in an open ZWJ joiner.
    #[inline]
    pub(crate) const fn zwj_open(&self) -> bool {
        self.scratch.contains(Flags::ZWJ_OPEN)
    }

    /// Opens the grapheme after a width-consuming base is written.
    #[inline]
    pub(crate) fn open_grapheme(&mut self) {
        self.scratch.set(Flags::GRAPHEME_OPEN, true);
    }

    /// Closes the grapheme after a control/cursor move.
    #[inline]
    pub(crate) fn close_grapheme(&mut self) {
        self.scratch.set(Flags::GRAPHEME_OPEN, false);
    }

    /// Sets the joiner-open flag, from `text.ends_with('\u{200D}')`.
    #[inline]
    pub(crate) fn set_zwj_open(&mut self, open: bool) {
        self.scratch.set(Flags::ZWJ_OPEN, open);
    }

    /// Returns the last materialized line index, content can be shorter than the
    /// grid.
    #[inline]
    pub(crate) const fn last_line_index(&self) -> usize {
        self.lines.len().saturating_sub(1)
    }

    /// Saves the `DECSC` state, cursor, origin, `SGR`, charset, `DECSCA`, wrap.
    ///
    /// Shared by `DECSC` and the alt-screen switch.
    pub(crate) fn save_decsc(&mut self) {
        self.saved.cursor.x = self.cursor.x;
        self.saved.cursor.y = self.cursor.y;
        self.saved.flags.set(SavedFlags::ORIGIN, self.buf.flags.contains(TermFlags::ORIGIN));
        self.saved.pen = self.pen;
        self.saved.scs = self.buf.scs;
        self.saved.decsdca = self.decsdca;
        self.saved.flags.set(SavedFlags::WRAP_PENDING, self.scratch.contains(Flags::WRAP_PENDING));
    }

    /// Restores the state saved by [`Self::save_decsc`]. The cursor is
    /// the caller's: a bare `DECRC` homes it, `?1049l` clamps the saved row.
    pub(crate) fn restore_decsc(&mut self) {
        self.buf.flags.set(TermFlags::ORIGIN, self.saved.flags.contains(SavedFlags::ORIGIN));
        self.pen = self.saved.pen;
        self.buf.scs = self.saved.scs;
        self.decsdca = self.saved.decsdca;
        self.scratch.set(Flags::WRAP_PENDING, self.saved.flags.contains(SavedFlags::WRAP_PENDING));
    }

    /// Resets the scroll region to the full `rows` grid and clamps the cursor.
    pub(crate) fn reset_scroll_and_clamp(&mut self, rows: usize) {
        self.scroll.x = 0;
        self.scroll.y = rows.saturating_sub(1);
        self.cursor.y = clamp_row(self.cursor.y, self.last_line_index());
    }

    /// Creates fresh state for a `cols`-wide grid, with one blank line.
    #[must_use]
    pub fn new(cols: usize) -> Self {
        // Pre-size `lines`.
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
            saved: Saved::new(),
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

    /// Returns row `row`'s materialized cells, or an empty
    /// grid when out of range.
    #[must_use]
    pub fn visible_cells_at(&self, row: usize) -> Materialized {
        self.lines
            .get(row)
            .map_or_else(Materialized::default, |l| l.visible_cells(&self.text, self.offset))
    }

    /// Drops every style no cell references and remaps the rest into a compact
    /// table, keeping id 0. Idempotent.
    pub(crate) fn sweep_styles(&mut self) {
        // Reuse the sweep scratch.
        let mut live = core::mem::take(&mut self.sweep_live);
        live.clear();
        live.resize(self.styles.len(), false);
        debug_assert!(
            !self.styles.is_empty(),
            "StyleSet must always hold the default style at id 0"
        );
        live[0] = true;
        for line in &self.lines {
            match line {
                Line::Cells(m) => {
                    for c in &m.cells {
                        live[c.style_id() as usize] = true;
                    }
                }
                Line::Clustered(cl) => {
                    for c in &cl.runs {
                        live[c.style as usize] = true;
                    }
                }
            }
        }
        // Build the old-new remap and the compacted table in one pass.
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
                    for c in &mut cl.runs {
                        c.style = remap[c.style as usize];
                    }
                }
            }
        }
        self.sweep_live = live;
        self.sweep_remap = remap;
    }

    /// Shifts an `OSC 133` marker row up by `drop`. A marker that left the
    /// buffer becomes `None`.
    #[inline]
    pub(super) const fn shift_marker(row: &mut Option<usize>, drop: usize) {
        let Some(r) = row.as_mut() else { return };
        if *r < drop {
            *row = None;
        } else {
            *r -= drop;
        }
    }

    /// Runs `f` over all three `OSC 133` markers, the one place the list lives.
    pub(super) fn for_each_marker(&mut self, mut f: impl FnMut(&mut Option<usize>)) {
        f(&mut self.prompt_start_row);
        f(&mut self.output_start_row);
        f(&mut self.input_start_row);
    }

    /// Shifts all three `OSC 133` markers up by `drop`.
    pub(super) fn shift_markers(&mut self, drop: usize) {
        self.for_each_marker(|row| Self::shift_marker(row, drop));
    }

    /// Slides all three `OSC 133` markers down by `shift`, saturating.
    pub(super) fn slide_markers_down(&mut self, shift: usize) {
        self.for_each_marker(|row| Self::slide_marker_down(row, shift));
    }

    pub(super) const fn slide_marker_down(row: &mut Option<usize>, shift: usize) {
        let Some(r) = row.as_mut() else { return };
        *r = r.saturating_add(shift);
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
        // A fresh alternate buffer is a rows-tall fixed grid, the main buffer starts
        // at one line and grows.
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
            // Shrink with the cursor off the bottom: drop blank padding.
            while self.lines.len() > rows {
                let last = self.lines.len() - 1;
                if last <= self.cursor.y {
                    break;
                }
                // Drop only the genuine gap blank, `len == 0`, not a row a `CSI J`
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
                // Slide the `OSC 133` markers up with the dropped row.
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
        // The alt screen is a fixed top-anchored grid.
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
                let bottom =
                    if self.scroll.y > 0 { self.scroll.y + 1 } else { self.lines.len().max(1) };
                (true, format_seq!("", top, ';', bottom, 'r'))
            }
            b"m" => (true, jetfish_command::decrqss_sgr(self.pen.to_style(), palette)),
            b" q" => self.decrqss_cursor_style_value(),
            b"s" => (true, format_seq!("", self.buf.margin.x + 1, ';', self.buf.margin.y + 1, 's')),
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
