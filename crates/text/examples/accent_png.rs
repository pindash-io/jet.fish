// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Crop the rasterized accent from the atlas to a PNG.
//!
//! A lone combining mark and `❤` + accent rasterize into the same slot when
//! the mark attaches, and into two slots when it does not. The crops make the
//! difference visible: `/tmp/accent_lone.png` and `/tmp/accent_heart.png`.
//!
//! Run: `cargo run -p jetfish_text --example accent_png`

mod common;

use jetfish_text::{GlyphPrimitive, Raster};

fn main() {
    let res = Raster::shared().resources();
    for (label, text) in [("lone", " \u{301}"), ("heart", "❤\u{301}")] {
        let primitives = common::render(text, &common::Line::DEFAULT);
        let Some(glyph) = primitives
            .iter()
            .filter_map(|p| p.glyph())
            .find(|g| g.is_outline())
        else {
            println!("{label}: no outline glyph, nothing to crop");
            continue;
        };
        // The resource guard is held for the atlas read only; `render` already
        // dropped its own.
        let res = res.lock().unwrap();
        let pixmaps = res.pixmaps().unwrap_or_default();
        let Some(page) = pixmaps.get(glyph.page_index as usize) else {
            println!("{label}: atlas page {} missing", glyph.page_index);
            continue;
        };
        write_png(label, page, glyph);
    }
}

/// Write one atlas slot, `glyph`'s, to `/tmp/accent_<label>.png`.
fn write_png(label: &str, page: &vello_cpu::Pixmap, glyph: &GlyphPrimitive) {
    let (x, y) = (u32::from(glyph.atlas_pos.x), u32::from(glyph.atlas_pos.y));
    let (w, h) =
        (u32::from(glyph.atlas_size.x), u32::from(glyph.atlas_size.y));
    if w == 0 || h == 0 {
        println!("{label}: slot is {w}x{h}, no ink to crop");
        return;
    }
    let mut rgba = vec![0_u8; (w * h * 4) as usize];
    let stride = page.width() as u32;
    for row in 0..h {
        for col in 0..w {
            let px = page.data()[((y + row) * stride + (x + col)) as usize];
            let dst = ((row * w + col) * 4) as usize;
            rgba[dst..dst + 4].copy_from_slice(&[px.r, px.g, px.b, px.a]);
        }
    }
    let path = format!("/tmp/accent_{label}.png");
    let Ok(file) = std::fs::File::create(&path) else {
        println!("{label}: cannot write {path}");
        return;
    };
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let Ok(mut writer) = encoder.write_header() else {
        println!("{label}: cannot encode {path}");
        return;
    };
    let _ = writer.write_image_data(&rgba);
    println!("{label}: {path} {w}x{h} from atlas ({x},{y})");
}
