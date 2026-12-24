// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `OSC 9` / `OSC 777` desktop-notification throttle.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use jetfish_gpu::config;

/// The notification throttle state.
static NOTIFY_THROTTLE: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// Returns whether a notification may fire, recording `now` and `message`.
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

/// Shows a desktop notification for an `OSC 9` / `OSC 777` request.
/// Best-effort: a failure is silent.
pub fn notify(message: &str) {
    let now = Instant::now();
    let interval = Duration::from_millis(config::NOTIFY_MIN_INTERVAL_MS);
    let mut state = jetfish_globals::lock(&NOTIFY_THROTTLE);
    if !notify_throttled(&mut state, now, interval, message) {
        return;
    }
    drop(state);
    crate::platform::notify(message);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::notify_throttled;

    #[test]
    fn notify_throttle_collapses_bursts_and_duplicates() {
        let t0 = Instant::now();
        let interval = Duration::from_millis(1_000);
        let mut state: Option<(Instant, String)> = None;

        // First notification is allowed and recorded.
        assert!(notify_throttled(&mut state, t0, interval, "hi"));
        // An immediate repeat, same message is deduped.
        assert!(!notify_throttled(&mut state, t0, interval, "hi"));
        // A different message inside the interval is also collapsed.
        assert!(!notify_throttled(&mut state, t0 + Duration::from_millis(10), interval, "yo"));
        // After the interval, a new message is allowed.
        assert!(notify_throttled(
            &mut state,
            t0 + interval + Duration::from_millis(1),
            interval,
            "yo"
        ));
        // And the state now records the newest message/time.
        let (last, msg) = state.unwrap();
        assert_eq!(msg, "yo");
        assert!(last > t0);
    }
}
