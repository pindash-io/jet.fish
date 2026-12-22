// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell screen's engine extension.
//!
//! Layout caches, the fonts it builds with, and the poll signals it
//! raises.

use jetfish_engine::SelectionState;
use jetfish_geometry::Font;
use jetfish_layout::ShapingState;
use jetfish_text::Raster;

use super::archive::ScrollbackArchive;

/// The disk-backed overflow scrollback archive and its in-memory cap.
#[expect(
    missing_debug_implementations,
    reason = "the archive owns an open log handle, which is not Debug"
)]
pub struct ScrollbackState {
    /// The disk-backed overflow scrollback archive, same backend as the line
    /// screen.
    pub archive: ScrollbackArchive,
    /// The in-memory scrollback cap, the ring keeps this many lines beyond the
    /// viewport. Overflow is archived to disk.
    pub limit: usize,
}

/// The viewport state: the top line and the cursor-activation flag.
#[derive(Debug)]
pub struct ViewState {
    /// The absolute line at the top of the viewport, cached from the last layout
    /// pass.
    pub start: usize,
    /// The activated flag, set when the OS window is focused and this surface
    /// is the active split pane.
    pub activated: bool,
}

/// The hover and text-selection pointer state.
#[derive(Debug)]
pub struct PointerState {
    /// The hyperlink URI to underline, `Option+hover` reveal, if any.
    pub hyperlink: Option<String>,
    /// The hovered cell's absolute line.
    pub abs_line: usize,
    /// The hovered cell's column.
    pub col: usize,
    /// The active text selection.
    pub selection: SelectionState,
}

/// The resize and synchronized-output signals.
#[derive(Debug)]
pub struct ResizeState {
    /// The time when the last SIGWINCH was sent.
    pub last_winsize: Option<std::time::Instant>,
    /// The MAIN-screen winsize waiting to be sent once the resize settles.
    pub pending_winsize: Option<rustix::termios::Winsize>,
    /// The saw-sync flag, set while the app brackets its output with `DEC 2026`
    /// synchronized output.
    pub saw_sync: bool,
    /// The poll/frame signals. `SAW_SYNC` is also persisted
    /// into [`ResizeState::saw_sync`] on data-bearing polls.
    pub signals: PollSignals,
    /// The time when the resize frame-hold was armed.
    pub frame_armed_at: Option<std::time::Instant>,
    /// The post-TUI flag, set when the TUI just exited.
    pub post_tui: bool,
}

/// The cell-grid extension state.
#[expect(missing_debug_implementations, reason = "holds the parley contexts, which are not Debug")]
pub struct CellTermExt {
    /// The font, shaping and per-line layout caches.
    pub shaping: ShapingState,
    /// The scrollback archive and its in-memory cap.
    pub scrollback: ScrollbackState,
    /// The viewport state.
    pub view: ViewState,
    /// The hover and selection pointer state.
    pub pointer: PointerState,
    /// The resize and synchronized-output signals.
    pub resize: ResizeState,
}

impl CellTermExt {
    /// Constructs the extension with bench/test defaults.
    #[doc(hidden)]
    #[must_use]
    pub fn new(font: Font) -> Self {
        let raster = Raster::shared();
        Self {
            shaping: ShapingState::new(
                raster.resources(),
                jetfish_text::FontManager::shared().context(),
                raster.layout_context(),
                font,
            ),
            scrollback: ScrollbackState {
                archive: ScrollbackArchive { db: None, line_count: 0, disk_limit: i64::MAX },
                limit: 5_000,
            },
            view: ViewState { start: 0, activated: true },
            pointer: PointerState {
                hyperlink: None,
                abs_line: 0,
                col: 0,
                selection: SelectionState::default(),
            },
            resize: ResizeState {
                last_winsize: None,
                pending_winsize: None,
                saw_sync: false,
                signals: PollSignals::empty(),
                frame_armed_at: None,
                post_tui: false,
            },
        }
    }
}

impl CellTermExt {
    /// Drops every cached whole-window layout, all cursor and blink slots.
    pub(super) fn clear_layout_cache(&mut self) {
        self.shaping.layout_cache = std::array::from_fn(|_| None);
    }

    /// Clears the per-line assembled-glyph cache.
    pub(super) fn clear_line_glyphs(&mut self) {
        self.shaping.line_glyphs.clear();
    }
}

impl jetfish_runtime::TermExt for CellTermExt {}

bitflags::bitflags! {
    /// The poll/frame signals, funneled into [`CellTerm::sync_frame`]. The
    /// four input bits are reset every poll. [`PollSignals::IMPLICIT_FRAME`]
    /// is persistent, armed on resize, cleared when the frame settles.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PollSignals: u8 {
        /// `?2026` flag was active before this poll's drain.
        const WAS_SYNC = 1;
        /// This poll's data touched `?2026`.
        const SAW_SYNC = 2;
        /// This poll's data touched `?1000l`, the TUI-exit mode restore.
        const SAW_TUI_EXIT = 4;
        /// This poll drained PTY data.
        const HAD_DATA = 8;
        /// Alt screen's implicit post-resize frame is open, htop/btm.
        const IMPLICIT_FRAME = 16;
        /// Data arrived after a quiet gap, the first frame of a burst.
        const QUIET_BEFORE = 32;
    }
}

impl PollSignals {
    /// Returns `true` if the `?2026` flag was active before this poll's drain.
    #[must_use]
    pub const fn was_sync(self) -> bool {
        self.contains(Self::WAS_SYNC)
    }

    /// Returns `true` if this poll's data touched `?2026`.
    #[must_use]
    pub const fn saw_sync(self) -> bool {
        self.contains(Self::SAW_SYNC)
    }

    /// Returns `true` if this poll's data touched `?1000l`, the TUI-exit mode
    /// restore.
    #[must_use]
    pub const fn saw_tui_exit(self) -> bool {
        self.contains(Self::SAW_TUI_EXIT)
    }

    /// Returns `true` if this poll drained PTY data.
    #[must_use]
    pub const fn had_data(self) -> bool {
        self.contains(Self::HAD_DATA)
    }

    /// Returns `true` if the alt screen's implicit post-resize frame is open.
    #[must_use]
    pub const fn implicit_frame(self) -> bool {
        self.contains(Self::IMPLICIT_FRAME)
    }

    /// Returns `true` if data arrived after a quiet gap, the first frame of a
    /// burst.
    #[must_use]
    pub const fn quiet_before(self) -> bool {
        self.contains(Self::QUIET_BEFORE)
    }
}
