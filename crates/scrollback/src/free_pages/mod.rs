// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Returning mapped pages to the OS once they are unlikely to be read again.

use memmap2::MmapMut;

/// Advises cold pages in `[0, offset)` away.
#[inline]
pub(super) fn free_pages(map: &MmapMut, offset: usize) {
    cfg_select! {
        any(
            target_os = "linux",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly",
            target_vendor = "apple"
        ) => {
            #[path = "madvise.rs"]
            mod madvise;
            madvise::free_pages(map, offset);
        }
        // No equivalent call.
        _ => {
            let _ = (map, offset);
        }
    }
}
