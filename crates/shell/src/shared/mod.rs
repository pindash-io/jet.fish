// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! State the buffers share.
//!
//! Theme, dimensions, title, clipboard and images.

use alloc::vec::Vec;

use compact_str::CompactString;
use glam::USizeVec2;
use jetfish_color::Theme;
use jetfish_geometry::Grid;
use vtty::ProgramStatus;

use super::PollSignals;

mod clipboard;
mod identity;
#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
mod image;
mod title;

pub use clipboard::Clipboard;
pub use identity::TerminalInfo;
#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
pub use image::ImageState;
pub use title::WindowTitle;

/// The shared per-screen terminal state, not per-buffer.
#[derive(Debug)]
pub struct ScreenShared<T = ()> {
    /// The terminal theme, palette + defaults + highlight + detected scheme.
    pub theme: Theme,
    /// The terminal grid size in cells.
    ///
    /// `.x` = columns, `.y` = rows.
    pub grid: Grid,
    /// The terminal cell size in whole pixels, for `CSI 14/16/18`
    /// replies and `DEC 1016`.
    pub cell: USizeVec2,
    /// The window title, text + `CSI 22/23` stack + `XTITLEMODES` mode.
    pub window_title: WindowTitle,
    /// The `OSC 52` clipboard, payload + policy + pending read query.
    pub clipboard: Clipboard,
    /// The queued `OSC 22` mouse cursor icon name.
    pub mouse_cursor: Option<CompactString>,
    /// The queued `OSC 9` / `OSC 777` desktop notification, consumed once.
    pub notification: Option<CompactString>,
    /// The `BEL`, `0x07`, seen since the last consume.
    pub bell_pending: bool,
    /// The latest `OSC 7501` program-status report, if any.
    pub program_status: Option<ProgramStatus>,
    /// The pending `CSI 8;rows;cols t` resize request for the host.
    pub pending_resize: Option<Grid>,
    /// The host reply queued for the PTY.
    pub pending_reply: Option<Vec<u8>>,
    /// The terminal image infrastructure, decode buffers, cell size, parsers.
    #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
    pub image: ImageState,
    /// The terminal name, version, and OS for query replies.
    pub info: TerminalInfo,
    /// The screen-specific extension, cell metrics, reply queues, `OSC` overrides.
    pub extend: T,
    /// The scrollback-erased flag, set by `ED`-3, `CSI 3J`.
    ///
    /// The engine drops the archived overflow. Consumed by `poll`.
    pub scrollback_erased: bool,
    /// Parser-raised poll/frame signals (`SAW_SYNC`/`SAW_TUI_EXIT`), consumed
    /// once per drain.
    pub poll_signals: PollSignals,
}

impl<T: Default> ScreenShared<T> {
    /// Returns fresh shared state for a `grid.x`x`grid.y` terminal.
    #[must_use]
    pub fn new(grid: Grid) -> Self {
        Self {
            theme: Theme::default(),
            grid: Grid::new(grid.x.max(1), grid.y),
            cell: USizeVec2::new(1, 1),
            window_title: WindowTitle::default(),
            clipboard: Clipboard::default(),
            mouse_cursor: None,
            notification: None,
            bell_pending: false,
            program_status: None,
            pending_resize: None,
            pending_reply: None,
            #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
            image: ImageState::default(),
            info: TerminalInfo::default(),
            extend: T::default(),
            scrollback_erased: false,
            poll_signals: PollSignals::empty(),
        }
    }

    /// Returns fresh shared state with the given terminal identity.
    #[must_use]
    pub fn with_info(grid: Grid, info: TerminalInfo) -> Self {
        let mut this = Self::new(grid);
        this.info = info;
        this
    }
}

/// Routes the screen-specific extension fields straight
/// to the extension type.
impl<T> core::ops::Deref for ScreenShared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.extend
    }
}

impl<T> core::ops::DerefMut for ScreenShared<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.extend
    }
}
