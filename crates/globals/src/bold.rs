// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The bold-is-bright render flag.

use core::sync::atomic::{AtomicBool, Ordering};

/// `SGR 1` maps the 8 normal ANSI fg colors to their bright half, id + 8.
///
/// The xterm "bold-is-bright" convention. Disabled by default.
static BOLD_IS_BRIGHT: AtomicBool = AtomicBool::new(false);

/// The bold-to-bright flag.
#[derive(Debug)]
pub struct Bold;

impl Bold {
    /// Returns `true` if `SGR 1` maps the 8 normal ANSI colors to their bright half.
    #[must_use]
    #[inline]
    pub fn is_bright() -> bool {
        BOLD_IS_BRIGHT.load(Ordering::Relaxed)
    }

    /// Sets the mapping, the config's `bold_is_bright`.
    #[inline]
    pub fn set_bright(on: bool) {
        BOLD_IS_BRIGHT.store(on, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// A process-wide lock, so the tests serialize.
    static LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn the_mapping_round_trips() {
        let _g = crate::lock(&LOCK);
        let before = Bold::is_bright();
        // Restore the process-wide flag on drop so a failing assertion can't
        // leak a flipped `Bold` into the other tests.
        let _restore = std::mem::DropGuard::new(before, Bold::set_bright);
        Bold::set_bright(!before);
        assert_eq!(Bold::is_bright(), !before);
    }
}
