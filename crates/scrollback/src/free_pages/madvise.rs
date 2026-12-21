// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `madvise` advice per target.
//!
//! `DONTNEED`, never `FREE`, which would zero-fill and lose the file's data.

use memmap2::MmapMut;
use rustix::mm::{Advice, madvise};

/// The platform-specific advice: Linux keeps `DontNeed`, while the
/// BSDs use the POSIX one.
const ADVICE: Advice = cfg_select! {
    target_os = "linux" => Advice::LinuxDontNeed,
    _ => Advice::DontNeed,
};

#[inline]
pub(super) fn free_pages(map: &MmapMut, offset: usize) {
    if offset > 0 {
        // SAFETY: `offset` is within the mapping and the advice only affects
        // resident pages, which the file backs.
        unsafe {
            let _ = madvise(map.as_ptr().cast_mut().cast(), offset, ADVICE);
        }
    }
}
