// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-PTY wake throttling with a one-shot trailing-wake timer.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use calloop::timer::{TimeoutAction, Timer};
use calloop::{LoopHandle, RegistrationToken};
use jetfish_protocol::WakeCallback;

/// The shared slot holding the current reader-thread wake callback.
pub type WakeSlot = Arc<Mutex<Option<WakeCallback>>>;

/// The minimum gap between PTY data wake notifications.
const WAKE_INTERVAL: Duration = Duration::from_millis(16);

/// Per-PTY wake throttling.
pub(crate) struct WakeThrottle {
    pub(crate) wake: WakeSlot,
    inner: Rc<ThrottleInner>,
}

/// The mutable throttling state shared with the trailing-wake timer.
struct ThrottleInner {
    last_wake: Cell<Instant>,
    pending: Cell<bool>,
    timer: Cell<Option<RegistrationToken>>,
}

impl WakeThrottle {
    pub(crate) fn new(wake: WakeSlot) -> Self {
        Self {
            wake,
            inner: Rc::new(ThrottleInner {
                last_wake: Cell::new(
                    Instant::now().checked_sub(WAKE_INTERVAL).unwrap_or_else(Instant::now),
                ),
                pending: Cell::new(false),
                timer: Cell::new(None),
            }),
        }
    }

    /// Wakes now when past [`WAKE_INTERVAL`], otherwise arms one trailing wake.
    pub(crate) fn wake(&self, handle: &LoopHandle<'_, ()>) {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.inner.last_wake.get());
        if elapsed >= WAKE_INTERVAL {
            self.disarm(handle);
            self.inner.last_wake.set(now);
            notify(&self.wake);
        } else if !self.inner.pending.replace(true) {
            self.arm(handle, WAKE_INTERVAL - elapsed);
        }
    }

    /// Removes any armed trailing-wake timer and clears the pending flag.
    pub(crate) fn disarm(&self, handle: &LoopHandle<'_, ()>) {
        self.inner.pending.set(false);
        if let Some(token) = self.inner.timer.take() {
            handle.remove(token);
        }
    }

    /// Arms a one-shot timer that flushes the trailing wake once the current
    /// throttle interval expires.
    fn arm(&self, handle: &LoopHandle<'_, ()>, remaining: Duration) {
        let inner = Rc::clone(&self.inner);
        let wake = Arc::clone(&self.wake);
        match handle.insert_source(Timer::from_duration(remaining), move |_, _, ()| {
            inner.timer.set(None);
            if inner.pending.replace(false) {
                inner.last_wake.set(Instant::now());
                notify(&wake);
            }
            TimeoutAction::Drop
        }) {
            Ok(token) => self.inner.timer.set(Some(token)),
            Err(e) => {
                log::error!(target: "termio", "failed to arm the trailing-wake timer: {e}");
                self.inner.pending.set(false);
                self.inner.last_wake.set(Instant::now());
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

        // Burst within an interval: first wakes now, the rest arm one timer.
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

        // Cancel before the interval expires.
        throttle.disarm(&handle);
        let mut data = ();
        event_loop
            .dispatch(Some(WAKE_INTERVAL + Duration::from_millis(15)), &mut data)
            .expect("dispatch");
        assert_eq!(count.load(Ordering::Relaxed), 1);

        // Past the interval, the next wake fires immediately.
        throttle.wake(&handle);
        assert_eq!(count.load(Ordering::Relaxed), 2);
    }
}
