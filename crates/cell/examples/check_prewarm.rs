// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Verifies whether `prewarm_ascii_glyphs` adds glyphs to the atlas cache.
//!
//! Run: `cargo run -p jetfish_cell --example check_prewarm`

use jetfish_layout::prewarm_ascii_glyphs;
use jetfish_text::Raster;

fn main() {
    let font = jetfish_geometry::Font {
        family: None,
        size: 14.0,
        scale_factor: 2.0,
        weight: 400.0,
        ..Default::default()
    };
    let bytes = jetfish_text::FontManager::mono_font(None).expect("mono font").blob;

    // Pending before.
    println!("before: pending={}", Raster::shared().pending());
    println!("before: atlas={:?}", atlas_pages());

    prewarm_ascii_glyphs(bytes.as_ref(), font).expect("prewarm");

    // Pending / atlas after prewarm, but before any drain.
    println!("after prewarm: pending={}", Raster::shared().pending());
    println!("after prewarm: atlas={:?}", atlas_pages());

    // Now drain (what the main thread does on first render).
    let _ = Raster::shared().drain(1);
    println!("after drain: pending={}", Raster::shared().pending());
    println!("after drain: atlas={:?}", atlas_pages());
}

fn atlas_pages() -> Option<usize> {
    let res = Raster::shared().resources();
    let res = jetfish_globals::lock(&res);
    res.pixmaps().map(|p| p.len())
}
