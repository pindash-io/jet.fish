// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::is_dummy_atlas_page;

#[test]
fn dummy_atlas_page_is_detected_by_size() {
    // The empty-atlas stand-in is 1×1; a real page is 512×512 (or any
    // non-1×1 size). The dummy must be replaced, not kept, when real
    // glyph content arrives (it lacks COPY_DST).
    assert!(is_dummy_atlas_page(1, 1));
    assert!(!is_dummy_atlas_page(512, 512));
    assert!(!is_dummy_atlas_page(1, 512));
    assert!(!is_dummy_atlas_page(512, 1));
}
