// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Parser-raised poll/frame signals, consumed by the engine's poll.

bitflags::bitflags! {
    /// Poll/frame signals funneled into the engine's frame sync. Input bits
    /// reset every poll; `IMPLICIT_FRAME` arms on resize and clears when the
    /// frame settles.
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
