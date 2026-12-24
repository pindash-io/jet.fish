// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Named monotonic timer for the window shell.
//!
//! Owns a start instant and answers elapsed/finished queries.

use std::time::{Duration, Instant};

/// A point in time, the [`Instant`] an event started at.
#[derive(Clone, Copy, Debug)]
pub struct Timer {
    at: Instant,
}

impl Timer {
    /// Returns a timer started now.
    #[must_use]
    pub fn now() -> Self {
        Self { at: Instant::now() }
    }

    /// A timer that started `ago` in the past.
    #[must_use]
    pub fn started(ago: Duration) -> Self {
        Self { at: Instant::now() - ago }
    }

    /// Returns the time elapsed since the start.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        self.at.elapsed()
    }

    /// Returns the elapsed time in seconds, for the fade math.
    #[must_use]
    pub fn elapsed_secs_f32(&self) -> f32 {
        self.elapsed().as_secs_f32()
    }

    /// Returns the elapsed time in whole milliseconds, the debounce windows.
    #[must_use]
    pub fn elapsed_millis(&self) -> u128 {
        self.elapsed().as_millis()
    }

    /// Returns `true` if `duration` has passed since the start.
    #[must_use]
    pub fn finished(&self, duration: Duration) -> bool {
        self.elapsed() >= duration
    }

    /// Restarts from now, the interval tick.
    pub fn restart(&mut self) {
        self.at = Instant::now();
    }

    /// Returns the raw start instant, for `Option::get_or_insert`-style callers.
    #[must_use]
    pub const fn as_instant(&self) -> Instant {
        self.at
    }
}
