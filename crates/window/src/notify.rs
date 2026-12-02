// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The OSC 9 / OSC 777 desktop-notification throttle.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use jetfish_gpu::config;

/// Notification throttle state: dedupes bursts and consecutive duplicates.
static NOTIFY_THROTTLE: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// The throttle decision.
///
/// True when a notification may fire, recording `now` and `message`.
pub(crate) fn notify_throttled(
    state: &mut Option<(Instant, String)>,
    now: Instant,
    interval: Duration,
    message: &str,
) -> bool {
    if let Some((last, prev)) = state
        && (now.duration_since(*last) < interval || prev.as_str() == message)
    {
        return false;
    }
    *state = Some((now, message.to_owned()));
    true
}

/// Show a desktop notification for an OSC 9 / OSC 777 request (best-effort;
/// failures are silent).
pub fn notify(message: &str) {
    let now = Instant::now();
    let interval = Duration::from_millis(config::NOTIFY_MIN_INTERVAL_MS);
    let mut state = NOTIFY_THROTTLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !notify_throttled(&mut state, now, interval, message) {
        return;
    }
    drop(state);
    crate::platform::notify(message);
}
