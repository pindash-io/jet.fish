// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The render-facing terminal, which drives the [`CellScreen`] and lays out
//! glyphs directly from its cells.
//!
//! # Features
//!
//! The following crate [feature flags](https://doc.rust-lang.org/cargo/reference/features.html#dependency-features) are available:
//!
//! - `hotpath`: per-call hotpath instrumentation.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Layout converts cell coordinates, pixel sizes and glyph counts to the fixed-size fields the render pipeline uses; every value comes from a bounded grid or a font metric"
)]
#![expect(
    clippy::cast_possible_wrap,
    reason = "Fixed-size coordinate and index casts are bounded by the grid or buffer they address"
)]

use core::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use compact_str::CompactString;
use glam::{U16Vec2, USizeVec2, UVec2, Vec2};

use jetfish_engine::tuning::{SCROLLBACK_BURST_TRIM_MIN, scrollback_disk_limit, scrollback_lines};
use jetfish_engine::{CellPoint, Geometry, Input, Lifecycle, Selection, SpawnConfig};
use jetfish_geometry::ScrollAnchor;
use jetfish_geometry::{Font, Grid};
use jetfish_layout::{cells_for_extent, visible_range_for};
use jetfish_log::{TraceFrame, escape_bytes};
use jetfish_protocol::Activity;
use jetfish_protocol::Result;
use jetfish_protocol::new_hasher;
use jetfish_shell::TermInput;
use log::info;

use jetfish_cell::CellScreen;
use jetfish_line::Materialized;

pub(crate) mod layout;

mod archive;
mod backend;
mod url;

pub use url::url_at;

mod cache;
mod extend;
mod selection;

pub use archive::ScrollbackArchive;
pub use backend::{CellBackend, CellConfig};
pub use cache::{LayoutCache, LayoutKey, LineGlyphs, LineShape};
pub use extend::{CellTermExtend, PollSignals};
pub use layout::helpers::{
    BgRun, CellSpansBuilder, block_cursor_outline, cell_at_col, cell_bg_rect,
    cell_decoration_quads, cell_spans, color_at, dashed_underline, flush_bg_run, shape_hash,
};
pub use layout::take_shape_misses;
pub use selection::SelectionState;

bitflags::bitflags! {
    /// Per-poll DEC 2026 synchronized-output frame classification, computed
    /// in one funnel by [`CellTerm::sync_frame`]. Three flags are immediate
    /// bump events; `framed` gates the settle/throttle cadence so a
    /// sync-framed burst never renders its erase half-frame.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct SyncFrame: u8 {
        /// `?2026 l` completed a frame this poll.
        const ENDED = 1;
        /// This burst is (or was) inside a sync frame.
        const FRAMED = 2;
        /// A sync-framed streaming chunk is the complete draw: bump now.
        const DRAW = 4;
        /// A MAIN-screen self-contained sync restoring modes is the TUI
        /// exit frame: bump now.
        const EXIT = 8;
    }
}

/// Whether a resize should SIGWINCH the child.
///
/// Only a grid change. A pixel-only resize keeps rows/cols intact, and
/// signaling it makes nvim re-layout its whole ui per drag event (the
/// flicker).
const fn should_send_winsize(grid_changed: bool) -> bool {
    grid_changed
}

/// Quiet gap that closes the implicit alt frame (htop/btm's clear+redraw).
/// Short enough to fire between resize drag events (~16ms apart), long
/// enough to swallow a multi-chunk redraw.
const IMPLICIT_FRAME_SETTLE: std::time::Duration = std::time::Duration::from_millis(4);

/// Quiet gap that closes a `?2026` alt TUI's resize frame (nvim).
///
/// Long enough to span a live drag's inter-resize events and brief pauses, so
/// the reflowed-but-stale grid never presents mid-drag, then releases once
/// the drag settles.
const RESIZE_FRAME_SETTLE: std::time::Duration = std::time::Duration::from_millis(200);

/// Gap before a burst that marks its first sync frame as `QUIET_BEFORE`.
///
/// The leading clear half of a split pair (yazi) must settle instead of
/// bumping.
const SYNC_QUIET_GAP: std::time::Duration = std::time::Duration::from_millis(50);

/// The render-facing terminal.
///
/// A `Term` over the cell grid and its layout cache.
#[allow(
    missing_debug_implementations,
    reason = "the runtime Term and the parley contexts are not Debug"
)]
pub struct CellTerm(pub jetfish_runtime::Term<CellScreen, CellTermExtend>);

impl CellTerm {
    /// Spawn a shell on a PTY and drive the grid.
    pub fn new(config: &CellConfig, spawn: &SpawnConfig<'_>) -> Result<Self> {
        // The cell height is the font's natural line height (ascent + descent),
        // matching Ghostty.
        let cell = jetfish_text::FontManager::cell_size(&config.font)?;

        let mut state = CellScreen::new(Grid::new(config.grid.x as usize, 0));
        state.set_rows(config.grid.y as usize);
        // Reserve the scrollback ring once so streaming output never pays
        // reallocation memmoves as scrollback fills.
        let scrollback_limit = scrollback_lines();
        // Reserve for the burst peak: the ring grows to 2× before the
        // incremental trim kicks in, so sizing for steady state forces an
        // arena doubling mid-`cat`.
        state.reserve_lines(scrollback_limit.saturating_mul(2));
        state.set_cell_size(cell.x as usize, cell.y as usize);
        // Honor the configured initial cursor style; DECSCUSR/OSC 50 can
        // still override it later.
        state.buf.cursor_shape = config.cursor_style;

        let extend = CellTermExtend {
            archive: ScrollbackArchive {
                // Lazily opened: no file is created until the ring overflows.
                db: None,
                line_count: 0,
                disk_limit: scrollback_disk_limit() as i64,
            },
            scrollback_limit,
            ..CellTermExtend::new(config.font.clone())
        };
        let pty_config = jetfish_runtime::pty::PtyConfig {
            winsize: rustix::termios::Winsize {
                ws_row: config.grid.y,
                ws_col: config.grid.x,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
            cwd: spawn.cwd,
            command: spawn.command,
        };
        let term = Self(jetfish_runtime::Term::spawn(&pty_config, state, extend)?);
        Ok(term)
    }

    /// Trims the ring to the scrollback limit after the final drain and
    /// incrementally inside a large burst, so it never grows to the whole
    /// burst first. `compact` reclaims the arena; the incremental path defers
    /// it so the next append does not re-grow it.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn trim_and_archive(&mut self, compact: bool) {
        if self.0.state.shared.scrollback_erased {
            self.0.state.shared.scrollback_erased = false;
            self.0.extend.archive.clear();
            self.0.extend.clear_layout_cache();
            self.0.extend.clear_line_glyphs();
        }
        let scrollback_limit = self.0.extend.scrollback_limit;
        let grid = self.0.grid();
        // Batch the trim by at most one screenful: the O(ring) re-anchor +
        // arena rebuild run once per viewport of scrolled lines, not per
        // line. Cap at SCROLLBACK_TRIM_BATCH for very tall viewports.
        let batch = (grid.y as usize).min(jetfish_engine::tuning::SCROLLBACK_TRIM_BATCH);
        // Don't touch the disk (or create the db file) unless the ring
        // actually overflows the in-memory limit.
        let keep = (grid.y as usize).max(1).saturating_add(scrollback_limit);
        if self.0.state.lines.len() <= keep.saturating_add(batch) {
            return;
        }
        let need_text = self.0.extend.archive.has_headroom();
        let limit = self.0.extend.archive.disk_limit;
        // Lazily open the archive on first overflow.
        if self.0.extend.archive.db.is_none() {
            self.0.extend.archive.db = jetfish_scrollback::ScrollbackLog::open_unique().ok();
        }
        let Some(db) = self.0.extend.archive.db.as_mut() else {
            // Can't archive: still trim, dropping the overflow lines.
            self.0
                .state
                .trim_impl(scrollback_limit, compact, false, batch, |_| {});
            return;
        };
        // Stream the trimmed lines straight into the archive: no intermediate
        // `String` buffer (the archive writer grows the mmap incrementally).
        let appended =
            db.append_lines_stream(&mut self.0.extend.archive.line_count, limit, |emit| {
                self.0
                    .state
                    .trim_impl(scrollback_limit, compact, need_text, batch, emit);
            });
        if appended.is_ok_and(|n| n > 0) {
            self.0.extend.clear_layout_cache();
        }
    }

    /// Number of disk-archived scrollback lines ahead of the in-memory lines
    /// (0 in the alternate screen, which never archives).
    fn db_count(&self) -> usize {
        if self.0.state.is_alt() {
            0
        } else {
            self.0.extend.archive.line_count.max(0) as usize
        }
    }

    /// The scrollable line count used by layout, scrollbar, and selection
    /// hit-testing. The shell normally trims trailing blank rows, but the
    /// cursor may sit on one of those blanks while a command starts (ping's
    /// first output line): keep that row so the cursor stays visible. A
    /// cursor on a content row keeps one blank below it too: that blank is
    /// the wrapped line Ctrl+U just cleared, so dropping it would scroll the
    /// view back a row as the line clears.
    pub(crate) fn scroll_line_count(&self) -> usize {
        if self.0.state.is_alt() || self.0.extend.saw_sync || self.0.extend.post_tui {
            self.0.state.line_count()
        } else {
            let content = self.0.state.content_line_count();
            let cursor = self.0.state.cursor_row();
            let keep = if cursor < content {
                (cursor + 2).min(self.0.state.line_count())
            } else {
                (cursor + 1).min(self.0.state.line_count())
            };
            content.max(keep)
        }
    }

    /// Snapshot the shared atlas pixmaps (Arc-cloned) for the window upload.
    fn atlas_pixmaps(&self) -> Result<Vec<Arc<vello_cpu::Pixmap>>> {
        Ok(self
            .0
            .extend
            .resources
            .lock()?
            .pixmaps()
            .unwrap_or_default())
    }

    /// The in-memory line for an absolute line index, or `None` when the
    /// line is older than the ring and lives in the disk archive.
    fn line_at(&self, abs: usize) -> Option<&jetfish_line::Line> {
        let db = self.db_count();
        self.0.state.lines.get(abs.checked_sub(db)?)
    }

    /// Visible cells for an absolute line index.
    ///
    /// Fetched from the disk archive when the line is older than the
    /// in-memory ring, else from the grid.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn line_cells_at(&self, abs: usize) -> Materialized {
        match self.line_at(abs) {
            Some(l) => l.visible_cells(&self.0.state.text, self.0.state.offset),
            None => {
                let text = archived_text(self.0.extend.archive.db.as_ref(), abs);
                jetfish_line::visible_cells_from_text(&text)
            }
        }
    }

    /// [`Self::line_cells_at`] reusing the caller's scratch `out` buffers.
    fn line_cells_into(&self, abs: usize, out: &mut Materialized) {
        match self.line_at(abs) {
            Some(l) => {
                l.visible_cells_into(&self.0.state.text, self.0.state.offset, out);
            }
            None => {
                let text = archived_text(self.0.extend.archive.db.as_ref(), abs);
                *out = jetfish_line::visible_cells_from_text(&text);
            }
        }
    }

    /// Joins the cell text of the logical line containing `abs`, returning the
    /// group's start line and each physical line's char range in that string:
    /// plain-URL detection needs a wrap-split URL as one token.
    #[must_use]
    pub fn logical_cells_text(&self, abs: usize) -> (usize, String, Vec<(usize, usize, usize)>) {
        let mut start = abs;
        while start > 0 && self.wrapped_before(start) {
            start -= 1;
        }
        let mut text = String::new();
        let mut offsets = Vec::new();
        let mut line = start;
        while let Some(l) = self.line_at(line) {
            let cells = l.visible_cells(&self.0.state.text, self.0.state.offset);
            let start = text.chars().count();
            text.extend(cells.cells.iter().map(|cell| cell.ch()));
            let end = text.chars().count();
            offsets.push((line, start, end));
            if !l.wrapped() {
                break;
            }
            line += 1;
        }
        (start, text, offsets)
    }

    /// Content hash of an absolute line (for the viewport cache key).
    fn line_content_hash(&self, abs: usize) -> u64 {
        match self.line_at(abs) {
            Some(l) => l.content_hash(
                &self.0.state.text,
                self.0.state.offset,
                &self.0.state.styles,
            ),
            None => {
                let text = archived_text(self.0.extend.archive.db.as_ref(), abs);
                let mut h = new_hasher();
                text.as_bytes().hash(&mut h);
                h.finish()
            }
        }
    }

    /// Whether the line before absolute line `abs` soft-wraps into it
    /// (archived lines are never soft-wrapped: they were trimmed whole).
    fn wrapped_before(&self, abs: usize) -> bool {
        abs.checked_sub(1)
            .and_then(|prev| self.line_at(prev))
            .is_some_and(|l| l.wrapped())
    }
}

impl CellTerm {
    /// DEC 2048: nvim/Textual enable in-band resize and expect the size
    /// report instead of SIGWINCH. Pass the just-written `ws` (the kernel
    /// already holds its `u16`-truncated pixel size) rather than re-reading
    /// it via `tcgetwinsize`: the readback is redundant.
    fn in_band_resize_report(&mut self, ws: rustix::termios::Winsize) {
        let Some(report) = self
            .0
            .state
            .in_band_resize_report(ws.ws_xpixel as u32, ws.ws_ypixel as u32)
        else {
            return;
        };
        self.0.write_pty(report.as_bytes());
    }

    /// Flushes a coalesced MAIN-screen winsize once its one-shot timer has
    /// elapsed (the child gets the latest size, not every intermediate).
    fn flush_pending_winsize(&mut self) {
        let Some(ws) = self.0.extend.pending_winsize else {
            return;
        };
        let due = self.0.extend.last_winsize.is_some_and(|t| {
            t.elapsed().as_millis() >= jetfish_engine::tuning::SIGWINCH_COALESCE_MS as u128
        });
        if !due {
            return;
        }
        self.0.extend.pending_winsize = None;
        self.0.extend.last_winsize = None;
        if let Err(e) = rustix::termios::tcsetwinsize(&self.0.pty, ws) {
            info!(target: "resize", "eng={} tcsetwinsize failed: {e}", self.0.id);
        }
        self.in_band_resize_report(ws);
    }

    /// Classifies this poll's DEC 2026 synchronized-output semantics into one
    /// [`SyncFrame`]: the funnel for the erase/draw/exit predicates that
    /// drive the relayout bump.
    fn sync_frame(&self) -> SyncFrame {
        let signals = self.0.extend.signals;
        let active = self.0.state.synchronized_output_active();
        let alt = self.0.state.is_alt();
        let streaming = self.0.debounce == jetfish_runtime::Cadence::Streaming;
        let framed =
            signals.saw_sync() || self.0.extend.saw_sync || active || signals.implicit_frame();
        let mut sync = SyncFrame::empty();
        // `?2026l` closes the frame. A self-contained `?2026h…?2026l` on the
        // ALT screen closes too (nvim's wheel-scroll redraws), so a scroll
        // burst bumps per frame: except the first frame after a quiet gap,
        // which settles so yazi's clear+draw pair coalesces.
        sync.set(
            SyncFrame::ENDED,
            (signals.was_sync() || (alt && signals.saw_sync() && !signals.quiet_before()))
                && !active,
        );
        sync.set(SyncFrame::FRAMED, framed);
        sync.set(
            SyncFrame::DRAW,
            signals.had_data() && framed && !alt && streaming,
        );
        sync.set(
            SyncFrame::EXIT,
            signals.had_data() && !alt && signals.saw_sync() && !active && signals.saw_tui_exit(),
        );
        sync
    }

    /// Whether this poll advances the layout generation, in precedence.
    ///
    /// A sync frame boundary, a complete sync draw, a TUI exit, the quiet
    /// settle gap, or the streaming throttle. `framed` gates the two cadence
    /// paths, so a sync-framed burst never renders its erase half-frame.
    fn should_bump(
        &self,
        sync: SyncFrame,
        settle: std::time::Duration,
        throttle: std::time::Duration,
    ) -> bool {
        // A resize-hold frame closes only on the quiet gap from when it was
        // armed, never on the child's `?2026l`: nvim's redraw is a burst of
        // sub-frames, and ending on the first `?2026l` (or a metadata-only
        // clear that doesn't advance `last_data`) presents the half-drawn
        // grid (the flash).
        if self.0.extend.signals.implicit_frame() && self.0.state.is_alt() {
            return self.0.debounce != jetfish_runtime::Cadence::Idle
                && self
                    .0
                    .extend
                    .frame_armed_at
                    .is_some_and(|t| t.elapsed() >= settle);
        }
        match self.0.debounce {
            jetfish_runtime::Cadence::Idle => false,
            // Interactive input coalesces on the quiet gap only: the throttle
            // (frame-rate bound) must not fire while a burst is still
            // settling, or a shell echo + autosuggestion pair (3ms apart)
            // renders as two full frames (the input flash).
            jetfish_runtime::Cadence::Interactive => {
                sync.contains(SyncFrame::ENDED)
                    || sync.contains(SyncFrame::DRAW)
                    || sync.contains(SyncFrame::EXIT)
                    || ((!sync.contains(SyncFrame::FRAMED) || self.0.state.is_alt())
                        && self.0.last_data.elapsed() >= settle)
            }
            jetfish_runtime::Cadence::Streaming => {
                sync.contains(SyncFrame::ENDED)
                    || sync.contains(SyncFrame::DRAW)
                    || sync.contains(SyncFrame::EXIT)
                    || ((!sync.contains(SyncFrame::FRAMED) || self.0.state.is_alt())
                        && self.0.last_data.elapsed() >= settle)
                    || (!sync.contains(SyncFrame::FRAMED)
                        && self.0.extend.last_relayout.elapsed() >= throttle)
            }
        }
    }

    /// The relayout windows for the current cadence, `(settle, throttle)`.
    ///
    /// The quiet gap after a one-shot burst, and the coalescing cadence while
    /// data keeps arriving (one frame when interactive, ~150 ms for a main
    /// stream).
    fn relayout_windows(&self) -> (std::time::Duration, std::time::Duration) {
        let tuning = jetfish_engine::tuning::debounce();
        let streaming = if self.0.state.is_alt() {
            std::time::Duration::from_millis(tuning.alt_relayout_ms)
        } else {
            std::time::Duration::from_millis(tuning.stream_relayout_ms)
        };
        match self.0.debounce {
            jetfish_runtime::Cadence::Idle => {
                (std::time::Duration::ZERO, std::time::Duration::ZERO)
            }
            jetfish_runtime::Cadence::Interactive => (
                std::time::Duration::from_millis(jetfish_engine::tuning::INTERACTIVE_SETTLE_MS),
                std::time::Duration::from_millis(tuning.alt_relayout_ms),
            ),
            jetfish_runtime::Cadence::Streaming => (streaming, streaming),
        }
    }

    /// Advances the cadence from this burst and persist the sync detector.
    ///
    /// Interactive input repaints next frame, a stream coalesces, and a sync
    /// frame repaints at its own end (`?2026h`…`?2026l` in one write).
    fn advance_cadence(&mut self, drained: usize) {
        let signals = self.0.extend.signals;
        let was_sync = signals.was_sync();
        let saw_sync = signals.saw_sync();
        let debounce = jetfish_engine::tuning::debounce();
        let interactive = debounce.is_interactive(self.0.last_data.elapsed(), drained)
            || was_sync
            || self.0.state.synchronized_output_active()
            || (self.0.state.is_alt() && saw_sync);
        self.0.last_data = std::time::Instant::now();
        self.0.debounce = if interactive {
            jetfish_runtime::Cadence::Interactive
        } else {
            jetfish_runtime::Cadence::Streaming
        };
        // An ALT-screen TUI keeps its sync status until it exits the alt
        // buffer (btop's "too small" banner is non-sync but must not
        // reclassify it as sync-less); a MAIN-screen TUI's next non-sync
        // chunk (the shell resuming) clears it.
        self.0.extend.saw_sync = saw_sync || (self.0.state.is_alt() && self.0.extend.saw_sync);
    }
}

impl Input for CellTerm {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;

    fn handle_key(&mut self, key: &Self::Event, mods: Self::Keyboard) {
        self.0.write_encoded_key(key, mods);
    }

    /// Full key event. When kitty keyboard is active, encode the complete
    /// event (press/repeat/release) so `report_events` (flag 2) and
    /// `report_text` (flag 16) work; otherwise fall back to the press-only
    /// `handle_key`.
    fn handle_key_event(&mut self, key: &Self::Event, mods: Self::Keyboard, text: Option<&str>) {
        let Some(b) = self
            .0
            .encode_input_key_event(key, mods, vtty::KeyEventKind::Press, text)
        else {
            return;
        };
        self.0.write_key(key, mods, b.as_bytes());
    }

    /// kitty `report_all_keys` (flag 8): forward raw modifier-key events.
    fn wants_modifier_keys(&self) -> bool {
        self.0.kitty_report_all_keys()
    }

    fn handle_paste(&mut self, text: &str) {
        let bytes = jetfish_runtime::paste_bytes(text, self.0.state.bracketed_paste());
        info!(target: "pty.in",
            "eng={} paste={} bytes: {}",
            self.0.id,
            text.len(),
            escape_bytes(bytes.as_slice())
        );
        self.0.write_pty(&bytes);
    }

    fn handle_mouse(&mut self, button: vtty::MouseButton, x: u16, y: u16, pressed: bool) {
        let Some(bytes) = self.0.encode_input_mouse(button, x, y, pressed) else {
            return;
        };
        info!(target: "pty.in",
            "eng={} mouse={:?} x={} y={} pressed={} bytes: {}",
            self.0.id,
            button,
            x,
            y,
            pressed,
            escape_bytes(&bytes)
        );
        self.0.write_pty(&bytes);
    }

    fn mouse_mode(&self) -> u16 {
        self.0.state.mouse_mode()
    }

    fn synchronized_output_active(&self) -> bool {
        self.0.state.synchronized_output_active()
    }

    fn framed_output_active(&self) -> bool {
        self.synchronized_output_active()
            || (self.is_alt() && self.0.extend.signals.implicit_frame())
    }

    fn report_focus(&mut self, focused: bool) {
        // DEC 1004 focus reporting to the child (visual cursor activation is
        // driven separately by `set_activated`, so the window and split-pane
        // inputs fold into that one flag upstream).
        let Some(bytes) = self.0.state.report_focus(focused) else {
            return;
        };
        self.0.write_pty(&bytes);
    }

    fn set_activated(&mut self, activated: bool) {
        // Visual-only: the active pane's cursor is solid/blinking, siblings
        // hollow. The two-slot cache holds both: just bump the layout
        // generation, no DEC 1004.
        if self.0.extend.activated != activated {
            self.0.extend.activated = activated;
            self.0.extend.layout_gen = self.0.extend.layout_gen.wrapping_add(1);
        }
    }

    fn reset_cursor_blink(&mut self) {
        // Typing shows the cursor: reset the blink phase to on and bump the
        // layout generation so the next redraw re-renders it visible.
        self.0.extend.layout_gen = self.0.extend.layout_gen.wrapping_add(1);
        jetfish_globals::Phase::reset_cursor_blink();
    }
}

impl Geometry for CellTerm {
    fn cursor_cell(&self) -> U16Vec2 {
        let total = self.db_count() + self.0.state.line_count();
        let rows = self.0.grid().y.max(1) as usize;
        // Bottom-anchored viewport at scroll=0 (the alt screen is
        // top-anchored). The cursor's absolute line minus the viewport
        // start is its 0-based row within the viewport.
        let view_start = if self.0.state.is_alt() {
            0
        } else {
            total.saturating_sub(rows)
        };
        let abs_cursor = self.db_count() + self.0.state.cursor_row();
        let row = abs_cursor
            .saturating_sub(view_start)
            .min(rows.saturating_sub(1));
        U16Vec2::new(self.0.state.cursor_col() as u16, row as u16)
    }

    fn cursor_width(&self) -> u16 {
        let col = self.0.state.cursor_col();
        let row = self.0.state.cursor_row();
        self.0
            .state
            .lines
            .get(row)
            .and_then(|l| l.cell_width_at(&self.0.state.text, self.0.state.offset, col))
            .map_or(1, u16::from)
    }

    fn full_height(&self) -> f32 {
        // fzf/zi's erase blanks its box, so the trimmed count shrinks and
        // `content_overflows` drops below the viewport: the history jump. A
        // sync TUI keeps the raw count; the shell keeps the trimmed count
        // but must not trim the cursor's line.
        ((self.db_count() + self.scroll_line_count()) as f32) * self.0.cell_size().y
    }

    fn raw_full_height(&self) -> f32 {
        ((self.db_count() + self.0.state.line_count()) as f32) * self.0.cell_size().y
    }

    fn is_alt(&self) -> bool {
        self.0.state.is_alt()
    }

    fn is_main_tui(&self) -> bool {
        self.0.extend.saw_sync && !self.0.state.is_alt()
    }

    fn post_tui(&self) -> bool {
        self.0.extend.post_tui
    }

    fn cursor_abs_row(&self) -> f32 {
        (self.db_count() + self.0.state.cursor_row()) as f32
    }

    fn preferred_size(&self) -> UVec2 {
        self.0.preferred_size()
    }

    fn resize(&mut self, size: Vec2) {
        let cell_size = self.0.cell_size();
        let grid = self.0.grid();
        let cells = cells_for_extent(size, cell_size).as_u16vec2();
        let nc = cells.x;
        let nr = cells.y;
        let width_changed = nc != grid.x;
        let rows_changed = nr != grid.y;
        let grid_changed = width_changed || rows_changed;
        if grid_changed {
            if width_changed {
                if self.0.state.is_alt() {
                    // Fixed TUI grid: update the width, but never autowrap-reflow
                    // (nvim/herdr redraw after SIGWINCH).
                    self.0.state.set_cols_alt(nc as usize);
                } else if self.0.extend.saw_sync {
                    // A MAIN-screen TUI drawn with DEC 2026 (fzf/zi) redraws
                    // itself on SIGWINCH. Re-wrap the scrollback (the shell
                    // history), but clip the TUI's own viewport rows.
                    self.0.state.set_cols_clip(nc as usize);
                } else {
                    self.0.state.set_cols(nc as usize);
                }
            }
            if rows_changed {
                // fzf/zi redraws on SIGWINCH, so its blank rows are its own
                // margin: clip rows (`set_rows_clip`), don't drop them.
                if self.0.state.is_alt() {
                    self.0.state.set_rows(nr as usize);
                } else if self.0.extend.saw_sync || self.0.extend.post_tui {
                    self.0.state.set_rows_clip(nr as usize);
                } else {
                    self.0.state.set_rows(nr as usize);
                }
            }
            // Only a width change re-wraps the content, so only it invalidates
            // the caches. A height-only clear re-layouts between fzf's `CSI J`
            // erase and its draw: the flicker of only the box borders.
            if width_changed {
                self.0.extend.clear_layout_cache();
                self.0.extend.clear_line_glyphs();
            }
        }
        // A main-screen TUI (fzf/zi) redraws on SIGWINCH, so signal on grid
        // changes; the shell's prompt re-print is a no-op while the cursor
        // stays anchored.
        let send_winsize = should_send_winsize(grid_changed);
        let now = std::time::Instant::now();
        // DEC 2048 pixel dims are the whole-cell grid, not the padded inner
        // extent (which includes the sub-cell remainder).
        let cell = cell_size;
        let ws = rustix::termios::Winsize {
            ws_row: nr,
            ws_col: nc,
            ws_xpixel: (nc as f32 * cell.x).min(u16::MAX as f32) as u16,
            ws_ypixel: (nr as f32 * cell.y).min(u16::MAX as f32) as u16,
        };
        if send_winsize {
            if self.0.state.is_alt() {
                // Alt screen (nvim/herdr): send immediately. nvim's `?2026l`
                // redraw lands on its next loop turn; delaying the signal
                // widens the reflow-vs-settled gap (the A/B flicker).
                self.0.extend.pending_winsize = None;
                // Hold the frame for every alt TUI until its redraw lands: a
                // sync-less TUI (htop/btm) needs its clear+redraw burst as one
                // frame, and a `?2026` TUI (nvim) needs the resize gap held so
                // the reflowed-but-not-redrawn grid isn't presented. The frame
                // clears on `?2026l` (nvim's `tui_flush`, which always
                // arrives) or the short quiet gap.
                self.0.extend.signals |= PollSignals::IMPLICIT_FRAME;
                self.0.extend.frame_armed_at = Some(now);
                // Always update the kernel winsize: `TIOCGWINSZ` must stay
                // current, or a re-entered alt app (nvim/tmux) reads the stale
                // size it was launched with. The DEC 2048 in-band report is an
                // extra pixel-precise notification, not a replacement.
                if let Err(e) = rustix::termios::tcsetwinsize(&self.0.pty, ws) {
                    info!(target: "resize", "eng={} tcsetwinsize failed: {e}", self.0.id);
                }
                self.in_band_resize_report(ws);
            } else {
                // Main screen: coalesce (ghostty-style). Keep the latest
                // winsize and arm a one-shot timer on the first resize.
                self.0.extend.pending_winsize = Some(ws);
                if self.0.extend.last_winsize.is_none() {
                    self.0.extend.last_winsize = Some(now);
                }
            }
        }
        // Extend the resize frame-hold on every alt-screen resize (pixel-only
        // included): the hold must span the whole drag, including brief pauses
        // between grid changes, not expire while the drag is still live.
        if self.0.state.is_alt() && self.0.extend.signals.implicit_frame() {
            self.0.extend.frame_armed_at = Some(now);
        }
        info!(target: "resize",
            "eng={} SIGWINCH cols={nc} rows={nr} width={} height={} fg={:?} changed={grid_changed} send={send_winsize}",
            self.0.id,
            size.x,
            size.y,
            rustix::termios::tcgetpgrp(&self.0.pty).ok()
        );
        // Layouts key on the line content hash, so a resize re-wraps rows but
        // unchanged lines keep their cached shape: re-shaping all on every
        // resize is pure overhead.
    }

    fn resize_anchor(&self) -> ScrollAnchor {
        if self.0.state.is_alt() {
            // The visible range already clips the top on shrink; the render
            // stays top-anchored (no glue) so the content doesn't shift.
            ScrollAnchor::Top
        } else {
            ScrollAnchor::Auto
        }
    }
}

impl Lifecycle for CellTerm {
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    fn poll(&mut self) -> Result<bool, jetfish_protocol::Error> {
        let _frame = TraceFrame::new("cell_poll");
        let mut drained = 0_usize;
        // Flush a debounced resize winsize once the drag has been quiet.
        self.flush_pending_winsize();
        // Snapshot the synchronized-output flag before the drain so a
        // `CSI ?2026 l` in this chunk is seen as the frame-complete signal.
        let was_sync = self.0.state.synchronized_output_active();
        let pre_lines = self.0.state.line_count();
        // Keep only the persistent `IMPLICIT_FRAME` bit; the per-poll bits are
        // rebuilt below. `SAW_SYNC` starts set while sync is active: the flag
        // snapshot misses a self-contained `?2026 h ... ?2026 l` frame.
        let mut signals = self.0.extend.signals & PollSignals::IMPLICIT_FRAME;
        if self.0.last_data.elapsed() >= SYNC_QUIET_GAP {
            signals |= PollSignals::QUIET_BEFORE;
        }
        if was_sync {
            signals |= PollSignals::WAS_SYNC | PollSignals::SAW_SYNC;
        }
        // A metadata-only chunk (OSC 0/2 title, clipboard, bell) changes
        // neither the cells, the cursor, nor the buffer switch; snapshot all
        // three so the drain can drop it instead of re-laying out the stale
        // frame.
        let pre_gen = self.0.state.content_gen();
        let pre_cursor = (self.0.state.cursor_col(), self.0.state.cursor_row());
        let pre_alt = self.0.state.is_alt();
        // Trim incrementally once the ring doubles the scrollback limit: a
        // post-drain trim would let it grow to the whole burst first.
        let burst_trim_threshold = self
            .0
            .extend
            .scrollback_limit
            .saturating_mul(2)
            .max(SCROLLBACK_BURST_TRIM_MIN);
        while let Ok(data) = self.0.pty_rx.try_recv() {
            drained += data.len();
            // fzf/zi's last frame restores the terminal modes (`?1000l`
            // disables mouse) inside its final self-contained sync: that is
            // the TUI exit (see `sync_exit`).
            signals |= PollSignals::HAD_DATA;
            if data.windows(7).any(|w| w == b"\x1b[?2026") {
                signals |= PollSignals::SAW_SYNC;
            }
            if data.windows(8).any(|w| w == b"\x1b[?1000l") {
                signals |= PollSignals::SAW_TUI_EXIT;
            }
            self.0.parser.advance(&mut self.0.state, &data);
            if self.0.state.lines.len() > burst_trim_threshold {
                self.trim_and_archive(false);
            }
        }
        // Flush query replies (DECRQSS/XTGETTCAP/…) to the PTY.
        if let Some(reply) = self.0.state.take_pending_reply() {
            self.0.write_pty(&reply);
        }
        if signals.had_data()
            && self.0.state.content_gen() == pre_gen
            && (self.0.state.cursor_col(), self.0.state.cursor_row()) == pre_cursor
            && self.0.state.is_alt() == pre_alt
        {
            // Title/clipboard/notification only: nothing rendered changed, so
            // do not arm the debounce (a re-layout here re-presents the stale
            // frame: the flicker).
            signals.remove(PollSignals::HAD_DATA);
        }
        self.0.extend.signals = signals;
        if signals.had_data() {
            info!(target: "poll",
                "eng={} (cell) data arrived: lines={} cursor=({},{})",
                self.0.id,
                self.0.state.line_count(),
                self.0.state.cursor_col(),
                self.0.state.cursor_row(),
            );
            self.trim_and_archive(true);
            // The alt screen is a fixed grid that never trims, so reclaim the
            // arena's dead bytes here: a TUI (herdr/nvim) rewriting cells in
            // place would otherwise grow the arena unboundedly.
            if self.0.state.is_alt() {
                self.0.state.compact_text_arena();
            }
            let text_cap = self.0.state.text.capacity();
            let styles = self.0.state.styles.len();
            if text_cap > 32 * 1024 * 1024 || styles > 4096 {
                info!(target: "mem",
                    "eng={} text_cap={} styles={} lines={} alt={}",
                    self.0.id,
                    text_cap,
                    styles,
                    self.0.state.line_count(),
                    self.0.state.is_alt(),
                );
            }
            // Advance the cadence (interactive vs streaming) from this burst
            // and persist the sync detector.
            self.advance_cadence(drained);
        }
        let (mut settle, throttle) = self.relayout_windows();
        // The implicit alt frame closes on a quiet gap: short for a sync-less
        // TUI (htop/btm) so its clear+redraw burst follows the drag, but long
        // for a `?2026` TUI (nvim) so the gap spans the drag's inter-resize
        // events and the reflowed-but-stale grid never presents mid-drag.
        if signals.implicit_frame() {
            settle = if self.0.extend.saw_sync {
                RESIZE_FRAME_SETTLE
            } else {
                IMPLICIT_FRAME_SETTLE
            };
        }
        let sync = self.sync_frame();
        // Hold the raw overflow count across the TUI exit so the anchor
        // doesn't flip when the trimmed content drops; the hold ends only when
        // the shell scrolls (line growth). A prompt/spinner re-render in place
        // keeps the makeSpace blanks so the view doesn't scroll back down.
        if sync.contains(SyncFrame::EXIT) {
            self.0.extend.post_tui = true;
        }
        if self.0.extend.post_tui && self.0.state.line_count() > pre_lines {
            self.0.extend.post_tui = false;
        }
        let bump = self.should_bump(sync, settle, throttle);
        if bump {
            self.0.extend.layout_gen = self.0.extend.layout_gen.wrapping_add(1);
            self.0.debounce = jetfish_runtime::Cadence::Idle;
            self.0.extend.last_relayout = std::time::Instant::now();
            // The redraw burst settled into a frame: close the implicit
            // alt-screen frame so the layout stops being deferred.
            self.0.extend.signals.remove(PollSignals::IMPLICIT_FRAME);
            self.0.extend.frame_armed_at = None;
        }
        Ok(signals.had_data() || self.0.debounce.is_pending())
    }

    fn set_color_scheme(&mut self, scheme: u8) {
        let Some(report) = self.0.state.set_color_scheme(scheme) else {
            return;
        };
        self.0.write_pty(report.as_bytes());
    }

    fn regenerate_palette(&mut self, harmonious: bool) {
        self.0.state.regenerate_palette(harmonious);
        self.0.extend.clear_layout_cache();
        self.0.extend.clear_line_glyphs();
    }

    fn set_theme(&mut self, theme: &jetfish_color::Theme) {
        let state = &mut self.0.state;
        state.shared.theme = theme.clone();
        // A theme swap resets the per-buffer OSC 4/10-19 overrides; both
        // buffers re-derive from the new shared default on next use.
        state.main.buf.palette = None;
        state.alt.buf.palette = None;
        self.0.extend.clear_layout_cache();
        self.0.extend.clear_line_glyphs();
    }

    fn highlight_bg(&self) -> Option<[f32; 4]> {
        // The selection overlay is translucent (the text shows through); the
        // OSC 19 override supplies the RGB, the alpha stays the default 0.35.
        self.0.state.highlight_bg().map(|rgb| {
            let [r, g, b, _] = vtty::u32_to_rgba(rgb);
            [r, g, b, 0.35]
        })
    }

    fn default_bg(&self) -> [f32; 4] {
        // The effective background = the OSC 11 themed override when set,
        // else the engine default. The rendered cells resolve the same way
        // (`Palette::resolve` → `default_bg().unwrap_or(defaults.bg)`).
        vtty::u32_to_rgba(
            self.0
                .state
                .active_palette()
                .default_bg()
                .unwrap_or(self.0.state.shared.theme.defaults.bg),
        )
    }

    fn default_fg(&self) -> [f32; 4] {
        vtty::u32_to_rgba(
            self.0
                .state
                .active_palette()
                .default_fg()
                .unwrap_or(self.0.state.shared.theme.defaults.fg),
        )
    }

    fn layout_generation(&self) -> u64 {
        self.0.extend.layout_gen
    }

    fn exited(&self) -> bool {
        self.0.exited.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn set_wake(&mut self, wake: Option<jetfish_protocol::WakeCallback>) {
        *self
            .0
            .wake
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = wake;
    }

    fn take_title(&mut self) -> Option<CompactString> {
        self.0.state.take_title()
    }

    fn title(&self) -> Option<CompactString> {
        self.0.state.title().map(Into::into)
    }

    fn activity(&self) -> Activity {
        self.0.state.activity()
    }

    fn shell_exit_code(&self) -> Option<i32> {
        self.0.state.shell_exit_code()
    }

    fn shell_cmdline(&self) -> Option<&str> {
        self.0.state.shell_cmdline()
    }

    fn cwd(&self) -> Option<std::path::PathBuf> {
        jetfish_command::cwd_path(self.0.state.cwd()?)
    }

    fn take_clipboard(&mut self) -> Option<Vec<u8>> {
        self.0.state.take_clipboard()
    }

    fn take_notification(&mut self) -> Option<CompactString> {
        self.0.state.take_notification()
    }

    fn take_mouse_cursor(&mut self) -> Option<CompactString> {
        self.0.state.take_mouse_cursor()
    }

    fn take_bell(&mut self) -> bool {
        self.0.state.take_bell()
    }

    fn take_requested_resize(&mut self) -> Option<USizeVec2> {
        self.0.state.take_requested_resize()
    }
}

impl Selection for CellTerm {
    fn semantic_word_bounds(&self, col: u16, abs_line: usize) -> Option<(u16, u16)> {
        let db = self.db_count();
        if abs_line < db {
            let text = archived_text(self.0.extend.archive.db.as_ref(), abs_line);
            let (l, r) = jetfish_protocol::semantic_word_bounds(&text, col as usize);
            return Some((l as u16, r as u16));
        }
        let (l, r) = self
            .0
            .state
            .semantic_word_bounds(col as usize, abs_line - db);
        Some((l as u16, r as u16))
    }

    /// Triple-click logical-line bounds, including soft-wrapped continuations.
    /// Archived lines are trimmed whole and never soft-wrapped, so each is a
    /// single-row logical line at its absolute index.
    fn semantic_line_bounds(&self, abs_line: usize) -> (usize, usize) {
        let db = self.db_count();
        if abs_line < db {
            return (abs_line, abs_line + 1);
        }
        let (start, end) = self.0.state.semantic_line_bounds(abs_line - db);
        (db + start, db + end)
    }

    /// Physical → reflow-invariant logical. The `u16::max` column (triple-
    /// click "full line" sentinel) maps to `u32::max`; the byte offset is
    /// measured across the joined logical line, so a width reflow keeps the
    /// selection on the same text.
    fn logical_anchor(&self, cell: CellPoint) -> (u32, usize) {
        let col = cell.col;
        let abs_line = cell.line;
        let db = self.db_count();
        let sentinel = col == u16::MAX;
        if abs_line < db {
            // Archived lines are trimmed whole and never re-wrapped: identity.
            return (if sentinel { u32::MAX } else { col as u32 }, abs_line);
        }
        let mem_line = abs_line - db;
        let logical_line = db + self.0.state.logical_line_index(mem_line);
        if sentinel {
            return (u32::MAX, logical_line);
        }
        let byte = self.0.state.byte_offset_at_col(mem_line, col as usize);
        (byte as u32, logical_line)
    }

    /// Logical → physical. The `u32::max` sentinel resolves to the last row
    /// of the logical line (the triple-click `end - 1`), so the highlight
    /// still spans the whole line after a reflow.
    fn physical_anchor(&self, logical: (u32, usize)) -> CellPoint {
        let (byte, logical_line) = logical;
        let db = self.db_count();
        if logical_line < db {
            return CellPoint {
                col: if byte == u32::MAX {
                    u16::MAX
                } else {
                    byte as u16
                },
                line: logical_line,
            };
        }
        let mem_line = logical_line - db;
        let start = self.0.state.physical_row_for_logical(mem_line);
        if byte == u32::MAX {
            let (_, end) = self.0.state.semantic_line_bounds(start);
            return CellPoint {
                col: u16::MAX,
                line: db + end.saturating_sub(1),
            };
        }
        let (row, col) = self.0.state.col_at_byte_offset(start, byte as usize);
        CellPoint {
            col: col as u16,
            line: db + row,
        }
    }

    /// The absolute line at the top of the viewport for `scroll_px`.
    ///
    /// Anchors a drag selection to content so the highlight follows the text
    /// on scroll.
    fn viewport_start_line(&self, scroll_px: f32) -> usize {
        let cell_size = self.0.cell_size();
        let grid = self.0.grid();
        let cell_h = cell_size.y.max(1.0);
        let scroll_lines = (scroll_px / cell_h).floor().max(0.0) as i64;
        // Mirror the layout's total-line count so the selection viewport is
        // the same viewport the glyphs were laid out in: the shell trims
        // trailing blank rows (`content_line_count`), while the alt screen
        // and a MAIN-screen sync TUI/post-TUI hold keep the raw row count.
        let total_lines = self.db_count() + self.scroll_line_count();
        let rows = grid.y.max(1) as usize;
        let anchor = if self.0.state.is_alt() {
            ScrollAnchor::Top
        } else {
            ScrollAnchor::Bottom
        };
        visible_range_for(anchor, total_lines, rows, scroll_lines).start
    }

    /// Copy-on-select text between two absolute cells. Coordinates are in the
    /// combined line space (in-memory + disk archive); `line_cells_at` pulls
    /// archived lines from the db.
    fn selection_text(&self, anchor: CellPoint, active: CellPoint) -> String {
        let (s, e) = if anchor.line < active.line
            || (anchor.line == active.line && anchor.col <= active.col)
        {
            (anchor, active)
        } else {
            (active, anchor)
        };
        let mut out = String::new();
        for abs in s.line..=e.line {
            if abs != s.line && !self.wrapped_before(abs) {
                out.push('\n');
            }
            let cells = self.line_cells_at(abs);
            let c0 = if abs == s.line { s.col as usize } else { 0 };
            let c1 = if abs == e.line {
                e.col as usize + 1
            } else {
                usize::MAX
            };
            let mut col = 0_usize;
            for (i, cell) in cells.cells.iter().enumerate() {
                let w = cell.width() as usize;
                let end = col + w;
                if col < c1 && end > c0 {
                    out.push(cell.ch());
                    if let Some(cm) = cells.combining(i) {
                        out.push_str(cm);
                    }
                }
                col = end;
                if col >= c1 {
                    break;
                }
            }
            // Diagnostic: dump the selection inputs + materialized cells + the
            // extracted text, so a mojibake copy can be traced to either a
            // wrong column range or a wrong cluster byte range.
            info!(target: "selection",
                "eng={} anchor={:?} active={:?} db={} abs={} c0={} c1={} cells={:?} text={:?}",
                self.0.id,
                anchor,
                active,
                self.db_count(),
                abs,
                c0,
                c1,
                cells
                    .cells
                    .iter()
                    .map(|c| (c.ch(), c.width()))
                    .collect::<Vec<_>>(),
                out,
            );
        }
        out
    }

    /// Rectangular (Alt+drag) copy between two absolute cells, combined space.
    fn selection_text_rectangle(&self, anchor: CellPoint, active: CellPoint) -> String {
        let top = anchor.line.min(active.line);
        let bottom = anchor.line.max(active.line);
        let left = anchor.col.min(active.col) as usize;
        let right = anchor.col.max(active.col) as usize;
        let mut out = String::new();
        for abs in top..=bottom {
            if abs != top {
                out.push('\n');
            }
            let cells = self.line_cells_at(abs);
            let mut col = 0_usize;
            for (i, cell) in cells.cells.iter().enumerate() {
                let w = cell.width() as usize;
                let end = col + w;
                if col <= right && end > left {
                    out.push(cell.ch());
                    if let Some(cm) = cells.combining(i) {
                        out.push_str(cm);
                    }
                }
                col = end;
                if col > right {
                    break;
                }
            }
        }
        out
    }

    /// The most recent command's output (OSC 133 `C` → `A`).
    fn command_output_text(&self) -> Option<String> {
        self.0.state.command_output_text()
    }

    /// The most recent command the user typed (OSC 133 `B` → `C`).
    fn command_text(&self) -> Option<String> {
        self.0.state.command_text()
    }

    /// The OSC 8 hyperlink under a surface-local coordinate.
    fn hyperlink_at(
        &self,
        local_x: f32,
        local_y: f32,
        scroll_px: f32,
    ) -> Option<(String, Option<String>)> {
        let cell_size = self.0.cell_size();
        let cw = cell_size.x.max(1.0);
        let ch = cell_size.y.max(1.0);
        // The sub-cell scroll shifts the glyphs down by `scroll_px % ch`, so
        // the click row must shift back (same rule as `cell_at_viewport`).
        let frac = scroll_px.rem_euclid(ch);
        let col = (local_x / cw).floor().max(0.0) as usize;
        let row = ((local_y - frac) / ch).floor().max(0.0) as usize;
        self.hyperlink_cell_at(self.viewport_start_line(scroll_px) + row, col)
    }

    /// The OSC 8 hyperlink at an absolute line and cell column.
    ///
    /// The hover underline's hit test, so the pointer's cell is computed
    /// once.
    fn hyperlink_cell_at(&self, abs_line: usize, col: usize) -> Option<(String, Option<String>)> {
        // `viewport_start_line` returns a combined-space index (disk archive +
        // in-memory ring); `CellScreen::hyperlink_at` indexes the in-memory
        // `lines` deque directly, so archived rows must map to `None` here
        // (links are trimmed with the archived text).
        let line = self.line_at(abs_line)?;
        if let Some(h) = line.hyperlink_at(&self.0.state.text, self.0.state.offset, col) {
            return Some((h.uri.to_string(), h.id.as_deref().map(str::to_string)));
        }
        // Fall back to plain-text URL detection (bare `https://…` / `www.…`
        // printed without OSC 8). The logical line is joined across the
        // hard-wrap so a URL split by the right margin stays one token.
        let (_, text, offsets) = self.logical_cells_text(abs_line);
        let line_start = offsets
            .iter()
            .find(|(a, _, _)| *a == abs_line)
            .map_or(0, |(_, s, _)| *s);
        // `col` is the cell column the caller hit; `url_at` wants the char
        // index in the joined logical line.
        let (_, _, url) = url_at(&text, line_start + col)?;
        Some((url.to_string(), None))
    }
}

/// A headless term over an 80×24 screen with an mpsc feed, for tests and
/// benches that drive `poll` directly.
#[doc(hidden)]
#[must_use]
pub fn bench_term() -> (CellTerm, std::sync::mpsc::Sender<Vec<u8>>) {
    let state = CellScreen::new(Grid::new(80, 24));
    let (tx, rx) = std::sync::mpsc::channel();
    let term = jetfish_runtime::Term::<_, CellTermExtend> {
        id: 0,
        state,
        parser: vtty::Parser::new(),
        pty_rx: rx,
        pty: std::fs::File::open("/dev/null").unwrap().into(),
        child: 0,
        debounce: jetfish_runtime::Cadence::Idle,
        last_data: std::time::Instant::now(),
        wake: Arc::new(Mutex::new(None)),
        exited: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        extend: CellTermExtend::new(Font {
            size: 14.0,
            scale_factor: 2.0,
            ..Default::default()
        }),
    };
    (CellTerm(term), tx)
}

/// Fetch an archived scrollback line (older than the in-memory ring) as text.
fn archived_text(db: Option<&jetfish_scrollback::ScrollbackLog>, abs: usize) -> String {
    db.and_then(|db| db.fetch_line(abs as i64))
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "../tests/term/mod.rs"]
mod tests;
