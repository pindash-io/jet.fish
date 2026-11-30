// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The bold -> bright render flag.

use std::sync::atomic::{AtomicBool, Ordering};

/// SGR 1 maps the 8 normal ANSI fg colors to their bright half (id + 8), the
/// xterm "bold-is-bright". Off by default, as Ghostty's `bold-color` is.
static BOLD_IS_BRIGHT: AtomicBool = AtomicBool::new(false);

/// The bold -> bright flag.
#[derive(Debug)]
pub struct Bold;

impl Bold {
    /// Whether SGR 1 maps the 8 normal ANSI colors to their bright half.
    #[inline]
    pub fn is_bright() -> bool {
        BOLD_IS_BRIGHT.load(Ordering::Relaxed)
    }

    /// Set the mapping (the config's `bold_is_bright`).
    #[inline]
    pub fn set_bright(on: bool) {
        BOLD_IS_BRIGHT.store(on, Ordering::Relaxed);
    }
}
