// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window-title state.

use alloc::vec::Vec;

use compact_str::CompactString;

/// The window-title state, the `OSC 0/1/2` title, the `CSI 22/23` push/pop
/// stack, and the `XTITLEMODES` encoding mode.
#[derive(Debug)]
pub struct WindowTitle {
    /// The current window/icon title, `OSC 0/1/2`, consumed once by the host.
    pub title: Option<CompactString>,
    /// The title stack for `CSI 22/23 t`, push/pop.
    pub stack: Vec<CompactString>,
    /// The encoding mode, `CSI > Ps t`.
    ///
    /// - `0` = hex.
    /// - `1` = UTF-8.
    /// - `2` = unconditional UTF-8.
    pub mode: u8,
}

impl Default for WindowTitle {
    #[inline]
    fn default() -> Self {
        Self { title: None, stack: Vec::new(), mode: 1 }
    }
}
