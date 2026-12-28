// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Disk-backed overflow scrollback.

/// The log handle, the archived-line sequence number, and the head-retention
/// cap.
#[expect(
    missing_debug_implementations,
    reason = "owns an open scrollback log; the handle is not Debug"
)]
pub struct ScrollbackArchive {
    /// The lazily-opened disk-backed log handle, `None` until the in-memory ring
    /// first overflows its limit.
    pub db: Option<jetfish_scrollback::ScrollbackLog>,
    /// The global sequence number of archived lines.
    pub line_count: i64,
    /// The head-retention cap. Overflow past it is dropped.
    pub disk_limit: i64,
}

impl ScrollbackArchive {
    /// Creates an unopened archive with the given head-retention cap.
    #[must_use]
    pub const fn new(disk_limit: i64) -> Self {
        Self { db: None, line_count: 0, disk_limit }
    }

    /// Returns `true` if there is still disk headroom to write more overflow.
    pub(super) const fn has_headroom(&self) -> bool {
        self.line_count < self.disk_limit
    }

    /// Resets after an `ED`-3 erase-scrollback, dropping all archived lines.
    pub(super) fn clear(&mut self) {
        self.line_count = 0;
        if let Some(db) = &mut self.db {
            let _ = db.clear();
        }
    }
}
