// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::time::{Duration, Instant};

use super::notify::notify_throttled;

#[test]
fn notify_throttle_collapses_bursts_and_duplicates() {
    let t0 = Instant::now();
    let interval = Duration::from_millis(1_000);
    let mut state: Option<(Instant, String)> = None;

    // First notification is allowed and recorded.
    assert!(notify_throttled(&mut state, t0, interval, "hi"));
    // An immediate repeat (same message) is deduped.
    assert!(!notify_throttled(&mut state, t0, interval, "hi"));
    // A different message inside the interval is also collapsed.
    assert!(!notify_throttled(
        &mut state,
        t0 + Duration::from_millis(10),
        interval,
        "yo"
    ));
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
