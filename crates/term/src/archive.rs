// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Disk-backed overflow scrollback.

/// Disk-backed overflow scrollback.
///
/// The log handle, the global sequence number of archived lines, and the
/// head-retention cap. Once `line_count` reaches `disk_limit`, further
/// overflow is dropped rather than written.
#[allow(
    missing_debug_implementations,
    reason = "owns an open scrollback log; the handle is not Debug"
)]
pub struct ScrollbackArchive {
    /// The lazily-opened disk-backed log handle (`None` until the in-memory
    /// ring first overflows its limit).
    pub db: Option<jetfish_scrollback::ScrollbackLog>,
    /// The global sequence number of archived lines.
    pub line_count: i64,
    /// The head-retention cap; overflow past it is dropped.
    pub disk_limit: i64,
}

impl ScrollbackArchive {
    /// Whether there is still disk headroom to write more overflow.
    pub(super) const fn has_headroom(&self) -> bool {
        self.line_count < self.disk_limit
    }

    /// Reset after an ED-3 erase-scrollback: drop all archived lines.
    pub(super) fn clear(&mut self) {
        self.line_count = 0;
        if let Some(db) = &mut self.db {
            let _ = db.clear();
        }
    }
}
