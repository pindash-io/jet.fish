// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `madvise` backends: Linux's `MADV_DONTNEED` and the BSDs'
//! `POSIX_MADV_DONTNEED` both discard the pages, so a later fetch re-faults from
//! the file. `MADV_FREE` would zero-fill and lose the data.

use memmap2::MmapMut;
use rustix::mm::{Advice, madvise};

/// Linux keeps the platform-specific `DontNeed`; the BSDs use the POSIX one.
const ADVICE: Advice = cfg_select! {
    target_os = "linux" => Advice::LinuxDontNeed,
    _ => Advice::DontNeed,
};

pub(super) fn free_pages(map: &MmapMut, offset: usize) {
    if offset > 0 {
        // SAFETY: `offset` is within the mapping and the advice only affects
        // resident pages, which the file backs.
        unsafe {
            let _ = madvise(map.as_ptr().cast_mut().cast(), offset, ADVICE);
        }
    }
}
