// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Returning mapped pages to the OS once they are unlikely to be read again.

use memmap2::MmapMut;

/// Advises the resident pages of `[0, offset)` away, so the file re-faults
/// them. Darwin's call only marks the range and flushes on the calling thread,
/// which is why the trim path skips it there.
#[inline]
pub(super) fn free_pages(map: &MmapMut, offset: usize) {
    cfg_select! {
        any(
            target_os = "linux",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly"
        ) => {
            #[path = "madvise.rs"]
            mod madvise;
            madvise::free_pages(map, offset)
        }
        // Apple: the advice exists but is only a hint, so skip the syscall.
        // Everywhere else there is no equivalent call.
        _ => {
            let _ = (map, offset);
        }
    }
}
