// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The main thread's handle to a window's PTY reader.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use calloop::ping::Ping;

use crate::termio::LOW_WATERMARK;

/// Re-arms a backpressured reader on [`release_and_resume`](Self::release_and_resume)
/// and tears it down on drop (marks the window closed, then pings the io thread).
#[derive(Debug, Default)]
pub struct PtyResume {
    pub(crate) in_flight: Arc<AtomicUsize>,
    pub(crate) paused: Arc<AtomicBool>,
    pub(crate) closed: Arc<AtomicBool>,
    pub(crate) ping: Option<Ping>,
}

impl PtyResume {
    /// Releases `bytes` and re-arms the reader if now at or below the low watermark.
    #[inline]
    pub fn release_and_resume(&self, bytes: usize) {
        let prev = self.in_flight.fetch_sub(bytes, Ordering::AcqRel);
        if prev.saturating_sub(bytes) <= LOW_WATERMARK
            && self.paused.swap(false, Ordering::AcqRel)
            && let Some(ping) = &self.ping
        {
            ping.ping();
        }
    }
}

impl Drop for PtyResume {
    fn drop(&mut self) {
        // Default handles (tests/benches) have no ping to tear down.
        if let Some(ping) = &self.ping {
            self.closed.store(true, Ordering::Release);
            ping.ping();
        }
    }
}
