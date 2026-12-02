// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A named monotonic timer for the window shell.
//!
//! Owns a start instant and answers elapsed/finished queries.

use std::time::{Duration, Instant};

/// A point in time: the `Instant` an event started.
#[derive(Clone, Copy, Debug)]
pub struct Timer {
    at: Instant,
}

impl Timer {
    /// A timer started now.
    #[must_use]
    pub fn now() -> Self {
        Self { at: Instant::now() }
    }

    /// A timer started `ago` in the past: `finished` is already true.
    #[must_use]
    pub fn started(ago: Duration) -> Self {
        Self {
            at: Instant::now() - ago,
        }
    }

    /// The time elapsed since the start.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.at.elapsed()
    }

    /// The elapsed time in seconds (for the fade math).
    #[must_use]
    pub fn elapsed_secs_f32(&self) -> f32 {
        self.elapsed().as_secs_f32()
    }

    /// The elapsed time in whole milliseconds (the debounce windows).
    #[must_use]
    pub fn elapsed_millis(&self) -> u128 {
        self.elapsed().as_millis()
    }

    /// Whether `duration` has passed since the start.
    pub fn finished(&self, duration: Duration) -> bool {
        self.elapsed() >= duration
    }

    /// Restart from now (the interval tick).
    pub fn restart(&mut self) {
        self.at = Instant::now();
    }

    /// The raw start instant (for `Option::get_or_insert`-style callers).
    pub const fn as_instant(&self) -> Instant {
        self.at
    }
}
