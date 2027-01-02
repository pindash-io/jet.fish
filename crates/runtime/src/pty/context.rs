// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-PTY state shared by the read and ping sources.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, mpsc};

use calloop::{LoopHandle, RegistrationToken};

use crate::wake_throttle::WakeThrottle;

/// Shared state for one PTY session's read and ping sources.
pub(crate) struct PtyCtx {
    pub(crate) tx: mpsc::Sender<Vec<u8>>,
    pub(crate) throttle: WakeThrottle,
    pub(crate) in_flight: Arc<AtomicUsize>,
    pub(crate) exited: Arc<AtomicBool>,
    pub(crate) paused: Arc<AtomicBool>,
    pub(crate) closed: Arc<AtomicBool>,
    pub(crate) pty_token: Cell<Option<RegistrationToken>>,
    pub(crate) ping_token: Cell<Option<RegistrationToken>>,
    pub(crate) id: Option<u64>,
}

impl PtyCtx {
    /// Removes both window sources and disarms its wake throttle.
    pub(crate) fn teardown(&self, handle: &LoopHandle<'_, ()>) {
        self.throttle.disarm(handle);
        if let Some(tok) = self.pty_token.take() {
            handle.remove(tok);
        }
        if let Some(tok) = self.ping_token.take() {
            handle.remove(tok);
        }
    }
}
