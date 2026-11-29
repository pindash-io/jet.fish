// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Returning mapped pages to the OS once they are unlikely to be read again.

use memmap2::MmapMut;

/// Advisory-free the resident pages of `[0, offset)`. The file is the backing
/// store, so a later fetch re-faults from disk.
///
/// Darwin has the same call, but its `MADV_DONTNEED` is advisory: it marks the
/// range for reclaim instead of dropping it, and the flush of a dirty file
/// mapping happens on the calling thread. The page daemon gets the same result
/// for a file-backed mapping without paying that on the trim path.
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
