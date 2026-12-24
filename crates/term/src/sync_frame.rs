// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `DEC 2026` synchronized-output frame classification.

bitflags::bitflags! {
    /// The per-poll `DEC 2026` synchronized-output frame classification, computed
    /// in one funnel by [`CellTerm::sync_frame`].
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct SyncFrame: u8 {
        /// `?2026 l` completed a frame this poll.
        const ENDED = 1;
        /// This burst is, or was inside a sync frame.
        const FRAMED = 2;
        /// Sync-framed streaming chunk is the complete draw: bump now.
        const DRAW = 4;
        /// MAIN-screen self-contained sync restoring modes is the TUI
        /// exit frame, bump now.
        const EXIT = 8;
    }
}
