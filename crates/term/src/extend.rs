// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The cell screen's engine extension.
//!
//! The layout caches, the fonts it builds with, and the poll signals it
//! raises.

use std::sync::{Arc, Mutex};

use parley::{FontContext, LayoutContext};
use vello_cpu::Resources;

use jetfish_geometry::Font;
use jetfish_protocol::HashMap;
use jetfish_text::{ColorBrush, Raster};

use super::archive::ScrollbackArchive;
use super::cache::{LayoutCache, LineGlyphs, LineShape};
use super::selection::SelectionState;

/// The cell screen's engine extension: cell-grid layout caches + defaults.
#[allow(
    missing_debug_implementations,
    reason = "holds the parley contexts, which are not Debug"
)]
pub struct CellTermExtend {
    /// parley shaping context (shared across lines; not `Send`).
    pub font_context: FontContext,
    /// parley layout scratch (shared, mutex-guarded).
    pub layout_cx: Arc<Mutex<LayoutContext<ColorBrush>>>,
    /// CPU rasterizer resources (glyph/pixmap atlas).
    pub resources: Arc<Mutex<Resources>>,
    /// The configured font (size/scale are mutated by the font-size path).
    pub font: Font,
    /// Layout generation counter (bumped on content/layout changes).
    pub layout_gen: u64,
    /// True on the first layout (drains the empty-glyph raster queue).
    pub first_call: bool,
    /// True when the last layout enqueued missing glyph runs for rasterization.
    pub pending_raster: bool,
    /// Last shared-atlas generation seen.
    pub last_atlas_gen: u64,
    /// Time of the last throttled relayout during continuous streaming.
    pub last_relayout: std::time::Instant,
    /// Layout cache, one slot per cursor/blink state.
    ///
    /// The only per-state differences are the cursor (solid/hollow/visible)
    /// and SGR-5 blink visibility, so the ~500 ms blink flip and focus
    /// toggles switch slots instead of re-laying out the whole window.
    pub layout_cache: [LayoutCache; 8],
    /// Content-addressed per-line shaped layouts.
    ///
    /// `content_hash → LineShape`. A line whose content didn't change reuses
    /// its shaped layout (the expensive parley call) and only re-probes the
    /// atlas (fresh coordinates + LRU refresh). Streaming redraws re-shape
    /// only the changed lines.
    pub line_layouts: HashMap<usize, LineShape>,
    /// Content-addressed per-line assembled glyphs (y-relative).
    ///
    /// An unchanged line reuses its glyph, bg and decoration quads and only
    /// re-applies the y offset. Keyed by `line_content_hash`, which is cheap,
    /// not by `shape_hash`, which needs the materialized cells to compute.
    pub line_glyphs: HashMap<u64, LineGlyphs>,
    /// Disk-backed overflow scrollback archive (same backend as the line
    /// screen).
    pub archive: ScrollbackArchive,
    /// In-memory scrollback cap (the ring keeps this many lines beyond the
    /// viewport; overflow is archived to disk).
    pub scrollback_limit: usize,
    /// Absolute line at the top of the viewport, cached from the last layout
    /// pass so `images()` can place decoded images in viewport coordinates.
    pub view_start: usize,
    /// The cursor renders as active (solid + blinking) only when this is
    /// true.
    ///
    /// The os window is focused and this surface is the active split pane.
    /// The window layer folds both inputs into this one flag.
    pub activated: bool,
    /// The hyperlink URI to underline (Option+hover reveal), if any.
    pub hover_hyperlink: Option<String>,
    /// The hovered cell's absolute line and column.
    ///
    /// The underline is positional so identical URLs elsewhere on the screen
    /// stay untouched.
    pub hover_abs_line: usize,
    /// The hovered cell's column.
    pub hover_col: usize,
    /// The active text selection (breaks multi-cell ligatures at the
    /// selection edges so the highlight maps onto individual glyphs).
    pub selection: SelectionState,
    /// Glyph count from the previous layout, used to pre-reserve the output
    /// Vecs so a full-frame relayout doesn't grow them from zero every frame.
    pub prev_glyph_count: usize,
    /// When the last SIGWINCH was sent, used to coalesce the per-row-boundary
    /// signals during a resize drag (each one makes the shell re-print the
    /// prompt, which shifts the visible content: the resize jump).
    pub last_winsize: Option<std::time::Instant>,
    /// A MAIN-screen winsize waiting to be sent once the resize settles.
    pub pending_winsize: Option<rustix::termios::Winsize>,
    /// The app brackets its output with DEC 2026 synchronized output (fzf/zi's
    /// inline overlay). While set, a MAIN-screen resize must not autowrap-reflow:
    /// the TUI redraws on SIGWINCH, and reflow would shift the cursor out from
    /// under its relative moves.
    pub saw_sync: bool,
    /// The poll/frame signals. `SAW_SYNC` is also persisted into
    /// [`CellTermExtend::saw_sync`] on data-bearing polls.
    pub signals: PollSignals,
    /// When the resize frame-hold was armed (an alt-screen grid change).
    ///
    /// The hold closes on a quiet gap from this instant, not from the last
    /// PTY data (a metadata-only `?2026` clear must not reset it).
    pub frame_armed_at: Option<std::time::Instant>,
    /// A TUI just exited; the anchor is held so the shell's prompt redraw
    /// doesn't re-anchor the content down (ghostty keeps the position).
    pub post_tui: bool,
}

impl CellTermExtend {
    /// Construct the extension with bench/test defaults.
    #[doc(hidden)]
    #[must_use]
    pub fn new(font: Font) -> Self {
        let raster = Raster::shared();
        Self {
            font_context: jetfish_text::FontManager::shared().context(),
            layout_cx: raster.layout_context(),
            resources: raster.resources(),
            font,
            layout_gen: 0,
            first_call: false,
            pending_raster: false,
            last_atlas_gen: raster.generation(),
            last_relayout: std::time::Instant::now(),
            layout_cache: std::array::from_fn(|_| None),
            line_layouts: HashMap::default(),
            line_glyphs: HashMap::default(),
            archive: ScrollbackArchive {
                db: None,
                line_count: 0,
                disk_limit: i64::MAX,
            },
            scrollback_limit: 5_000,
            view_start: 0,
            activated: true,
            hover_hyperlink: None,
            hover_abs_line: 0,
            hover_col: 0,
            selection: SelectionState::default(),
            prev_glyph_count: 0,
            last_winsize: None,
            pending_winsize: None,
            saw_sync: false,
            signals: PollSignals::empty(),
            frame_armed_at: None,
            post_tui: false,
        }
    }
}

impl CellTermExtend {
    /// Drop every cached whole-window layout (all cursor/blink slots). The
    /// per-line `line_layouts` are content-addressed and survive; this only
    /// invalidates the assembled-glyph cache.
    pub(super) fn clear_layout_cache(&mut self) {
        self.layout_cache = std::array::from_fn(|_| None);
    }

    /// Clear the per-line assembled-glyph cache (on the events that change a
    /// line's geometry, glyph atlas, or resolved colors: resize, font/scale,
    /// atlas generation, scrollback erase, theme/palette change).
    pub(super) fn clear_line_glyphs(&mut self) {
        self.line_glyphs.clear();
    }
}

impl jetfish_runtime::TermExt for CellTermExtend {}

bitflags::bitflags! {
    /// Poll/frame signals, funneled into [`CellTerm::sync_frame`]. The four
    /// input bits are reset every poll; [`PollSignals::IMPLICIT_FRAME`] is
    /// persistent (armed on resize, cleared when the frame settles).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PollSignals: u8 {
        /// The `?2026` flag was active before this poll's drain.
        const WAS_SYNC = 1;
        /// This poll's data touched `?2026`.
        const SAW_SYNC = 2;
        /// This poll's data touched `?1000l` (the TUI-exit mode restore).
        const SAW_TUI_EXIT = 4;
        /// This poll drained PTY data.
        const HAD_DATA = 8;
        /// The alt screen's implicit post-resize frame is open (htop/btm).
        const IMPLICIT_FRAME = 16;
        /// The data arrived after a quiet gap (the first frame of a burst).
        const QUIET_BEFORE = 32;
    }
}

impl PollSignals {
    /// The `?2026` flag was active before this poll's drain.
    pub const fn was_sync(self) -> bool {
        self.contains(Self::WAS_SYNC)
    }

    /// This poll's data touched `?2026`.
    pub const fn saw_sync(self) -> bool {
        self.contains(Self::SAW_SYNC)
    }

    /// This poll's data touched `?1000l` (the TUI-exit mode restore).
    pub const fn saw_tui_exit(self) -> bool {
        self.contains(Self::SAW_TUI_EXIT)
    }

    /// This poll drained PTY data.
    pub const fn had_data(self) -> bool {
        self.contains(Self::HAD_DATA)
    }

    /// The alt screen's implicit post-resize frame is open.
    pub const fn implicit_frame(self) -> bool {
        self.contains(Self::IMPLICIT_FRAME)
    }

    /// The data arrived after a quiet gap (the first frame of a burst).
    pub const fn quiet_before(self) -> bool {
        self.contains(Self::QUIET_BEFORE)
    }
}
