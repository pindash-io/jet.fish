// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The main thread's handle to a window's PTY reader.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use calloop::ping::Ping;

/// Re-arms a backpressured reader on [`resume`](Self::resume) and tears it
/// down on drop (marks the window closed, then pings the io thread).
#[derive(Debug, Default)]
pub struct PtyResume {
    pub(crate) paused: Arc<AtomicBool>,
    pub(crate) closed: Arc<AtomicBool>,
    pub(crate) ping: Option<Ping>,
}

impl PtyResume {
    /// Pings the io thread to re-arm, but only when the reader actually paused.
    #[inline]
    pub fn resume(&self) {
        if self.paused.swap(false, Ordering::AcqRel)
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
