// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `madvise` advice per target.
//!
//! `DONTNEED`, never `FREE`: on a file-backed `MAP_SHARED` mapping, `DONTNEED`
//! only drops clean cached pages without risking lost writes or zero-filled
//! scrollback records.

use memmap2::MmapMut;
use rustix::mm::{Advice, madvise};

/// Linux needs `LinuxDontNeed`; everything else uses POSIX `DontNeed`.
const ADVICE: Advice = cfg_select! {
    target_os = "linux" => Advice::LinuxDontNeed,
    _ => Advice::DontNeed,
};

/// Advises cold pages in `[0, offset)` away, rounding down to a page boundary
/// so the page holding active tail writes is untouched.
#[inline]
pub(super) fn free_pages(map: &MmapMut, offset: usize) {
    let page = rustix::param::page_size();
    let aligned = (offset & !(page - 1)).min(map.len());
    if aligned > 0 {
        // SAFETY: `aligned` is page-aligned and within `map.len()`; `DONTNEED`
        // only advises the kernel on pages backed by the scrollback file.
        unsafe {
            let _ = madvise(map.as_ptr().cast_mut().cast(), aligned, ADVICE);
        }
    }
}
