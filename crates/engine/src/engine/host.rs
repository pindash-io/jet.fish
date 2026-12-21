// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Host facet.
//!
//! Queued `OSC` events the host consumes.

use alloc::vec::Vec;

use compact_str::CompactString;

/// A facet that exposes the queued `OSC` events to the host.
pub trait Host {
    /// Returns the queued notification, consumed once.
    fn take_notification(&mut self) -> Option<CompactString> {
        None
    }

    /// Returns the queued cursor icon name, consumed once.
    fn take_mouse_cursor(&mut self) -> Option<CompactString> {
        None
    }

    /// Returns `true` if a `BEL` arrived, and clear it.
    fn take_bell(&mut self) -> bool {
        false
    }

    /// Returns the queued window title, consumed once.
    fn take_title(&mut self) -> Option<CompactString> {
        None
    }

    /// Returns the current window title, `OSC 0/1/2`, without consuming it.
    fn title(&self) -> Option<CompactString> {
        None
    }

    /// Returns the reported working directory, `OSC 7`.
    ///
    /// Resolved from its `file://` URI. Not validated. The spawn layer falls
    /// back to `$HOME` if it is gone.
    #[cfg(feature = "std")]
    fn cwd(&self) -> Option<std::path::PathBuf> {
        None
    }

    /// Returns the queued clipboard payload, consumed once.
    fn take_clipboard(&mut self) -> Option<Vec<u8>> {
        None
    }
}
