// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-PTY wake throttling with a one-shot trailing-wake timer.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use calloop::timer::{TimeoutAction, Timer};
use calloop::{LoopHandle, RegistrationToken};

/// The shared slot holding the current reader-thread wake callback.
pub type WakeSlot = std::sync::Arc<std::sync::Mutex<Option<jetfish_protocol::WakeCallback>>>;

/// The minimum gap between PTY data wake notifications.
///
/// The data still flows through the channel on every read. The wake only
/// asks the event loop to drain it, and a busy stream would otherwise turn
/// the winit/macOS loop at the byte rate. Shell exit still wakes immediately,
/// bypassing the throttle.
const WAKE_INTERVAL: Duration = Duration::from_millis(16);

/// Per-PTY wake throttling.
///
/// Throttles wakes to [`WAKE_INTERVAL`] and arms a one-shot trailing wake so
/// the final bytes of a busy stream still flush once the stream goes quiet.
pub(crate) struct WakeThrottle {
    pub(crate) wake: WakeSlot,
    last_wake: Cell<Instant>,
    pending: Cell<bool>,
    timer: Cell<Option<RegistrationToken>>,
}

impl WakeThrottle {
    pub(crate) fn new(wake: WakeSlot) -> Rc<Self> {
        Rc::new(Self {
            wake,
            last_wake: Cell::new(
                Instant::now().checked_sub(WAKE_INTERVAL).unwrap_or_else(Instant::now),
            ),
            pending: Cell::new(false),
            timer: Cell::new(None),
        })
    }

    /// Wakes now when past [`WAKE_INTERVAL`], otherwise arms one trailing wake.
    pub(crate) fn wake(self: &Rc<Self>, handle: &LoopHandle<'_, ()>) {
        let elapsed = self.last_wake.get().elapsed();
        if elapsed >= WAKE_INTERVAL {
            self.disarm(handle);
            self.last_wake.set(Instant::now());
            notify(&self.wake);
        } else if !self.pending.replace(true) {
            self.arm(handle, WAKE_INTERVAL - elapsed);
        }
    }

    /// Removes any armed trailing-wake timer and clears the pending flag.
    pub(crate) fn disarm(&self, handle: &LoopHandle<'_, ()>) {
        self.pending.set(false);
        if let Some(token) = self.timer.take() {
            handle.remove(token);
        }
    }

    /// Arms a one-shot timer that flushes the trailing wake once the current
    /// throttle interval expires.
    fn arm(self: &Rc<Self>, handle: &LoopHandle<'_, ()>, remaining: Duration) {
        let this = Rc::clone(self);
        match handle.insert_source(Timer::from_duration(remaining), move |_, _, ()| {
            this.timer.set(None);
            if this.pending.replace(false) {
                this.last_wake.set(Instant::now());
                notify(&this.wake);
            }
            TimeoutAction::Drop
        }) {
            Ok(token) => self.timer.set(Some(token)),
            Err(e) => {
                log::error!(target: "termio", "failed to arm the trailing-wake timer: {e}");
                self.pending.set(false);
                self.last_wake.set(Instant::now());
                notify(&self.wake);
            }
        }
    }
}

/// Invokes the wake callback if one has been registered.
pub(crate) fn notify(wake: &WakeSlot) {
    let Ok(guard) = wake.lock() else {
        return;
    };
    let Some(w) = guard.as_ref() else {
        return;
    };
    w();
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use calloop::EventLoop;

    use super::{WAKE_INTERVAL, WakeThrottle};
    use crate::WakeSlot;

    fn make_slot() -> (WakeSlot, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let hits = Arc::clone(&count);
        let slot: WakeSlot = Arc::new(Mutex::new(Some(Arc::new(move || {
            hits.fetch_add(1, Ordering::Relaxed);
        }))));
        (slot, count)
    }

    #[test]
    fn wake_fires_immediately_then_coalesces_into_one_trailing_wake() {
        let mut event_loop: EventLoop<'_, ()> = EventLoop::try_new().expect("event loop");
        let handle = event_loop.handle();
        let (slot, count) = make_slot();
        let throttle = WakeThrottle::new(slot);

        // Burst within one interval: first wakes immediately, subsequent calls arm one timer.
        throttle.wake(&handle);
        throttle.wake(&handle);
        throttle.wake(&handle);
        assert_eq!(count.load(Ordering::Relaxed), 1);

        // Drive the loop past `WAKE_INTERVAL` so the single trailing timer fires.
        let mut data = ();
        event_loop
            .dispatch(Some(WAKE_INTERVAL + Duration::from_millis(20)), &mut data)
            .expect("dispatch");
        assert_eq!(count.load(Ordering::Relaxed), 2);

        // No extra timer should remain armed once quiet.
        event_loop
            .dispatch(Some(WAKE_INTERVAL + Duration::from_millis(10)), &mut data)
            .expect("dispatch");
        assert_eq!(count.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn disarm_cancels_pending_timer_and_allows_rearming() {
        let mut event_loop: EventLoop<'_, ()> = EventLoop::try_new().expect("event loop");
        let handle = event_loop.handle();
        let (slot, count) = make_slot();
        let throttle = WakeThrottle::new(slot);

        throttle.wake(&handle);
        throttle.wake(&handle);
        assert_eq!(count.load(Ordering::Relaxed), 1);

        // Cancel before the interval expires (e.g. shell exited and woke immediately).
        throttle.disarm(&handle);
        let mut data = ();
        event_loop
            .dispatch(Some(WAKE_INTERVAL + Duration::from_millis(15)), &mut data)
            .expect("dispatch");
        assert_eq!(count.load(Ordering::Relaxed), 1);

        // Past the interval again, the next wake fires immediately without stale `pending`.
        throttle.wake(&handle);
        assert_eq!(count.load(Ordering::Relaxed), 2);
    }
}
