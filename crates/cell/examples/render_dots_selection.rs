// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Regression probe for "selected two dots disappear": render `...` with a
//! background-color selection (tmux copy-mode sends `\x1b[48;2;…m`, not SGR 7)
//! and print each glyph's resolved color.
//!
//! Run: `cargo run -p jetfish_cell --example render_dots_selection`. Writes
//! `/tmp/dots_selection.png` and the per-glyph positions on stdout.
#![allow(clippy::cast_possible_truncation, reason = "diagnostic")]

use glam::U16Vec2;
use vello_cpu::color::PremulRgba8;

use vtty::{CursorStyle, TermFlags};

use jetfish_cell::{CellConfig, CellTerm};
use jetfish_engine::{GlyphPrimitive, Primitive, Rendering, SpawnConfig};
use jetfish_text::Raster;

fn main() {
    let mut term = CellTerm::new(
        &CellConfig {
            grid: U16Vec2::new(12, 1),
            font: jetfish_protocol::Font {
                size: 14.0,
                scale_factor: 2.0,
                ..Default::default()
            },
            cursor_style: CursorStyle::Block,
        },
        &SpawnConfig { cwd: None, command: None },
    )
    .unwrap();

    // Alt screen + `...`, then pi's selection redraw: two inverted dots.
    let mut parser = vtty::Parser::new();
    parser.advance(&mut term.0.state, b"\x1b[?1049h...");
    parser.advance(
        &mut term.0.state,
        b"\r\x1b[38;2;26;26;26m\x1b[48;2;184;134;11m..\x1b[m\x1b[91m.",
    );
    term.0.state.buf.flags.set(TermFlags::CURSOR_VISIBLE, false);

    let width = 12.0 * term.0.cell_size().x;
    let _ = term.layout(width, 0.0, 1000.0).unwrap();
    let _ = Raster::shared().drain();
    let (glyphs, atlas_pages) = term.layout(width, 0.0, 1000.0).unwrap();

    let masks: Vec<&Primitive> = glyphs
        .iter()
        .filter(|g| {
            g.glyph().is_some_and(GlyphPrimitive::is_outline)
                && g.size().y > 0.0
        })
        .collect();
    println!("mask glyphs: {}", masks.len());
    for g in &masks {
        let g = g.glyph().unwrap();
        println!(
            "pos=({:.1},{:.1}) bearing={:.1} size=({:.1},{:.1}) color={:?} bg={:?}",
            g.pos.x,
            g.pos.y,
            g.bearing_x,
            g.size.x,
            g.size.y,
            g.color,
            g.bg_color
        );
    }

    let cw = term.0.cell_size().x;
    let ch = term.0.cell_size().y;
    let w = (12.0 * cw).ceil() as u16;
    let h = (1.0 * ch).ceil() as u16;
    let mut px = vello_cpu::Pixmap::new(w, h);
    for p in px.data_mut().iter_mut() {
        *p = PremulRgba8::from_u8_array([12, 12, 16, 255]);
    }
    for prim in glyphs.iter() {
        let Some(g) = prim.glyph().filter(|g| g.is_outline()) else {
            continue;
        };
        if g.size.y <= 0.0 {
            continue;
        }
        let Some(page) = atlas_pages.get(g.page_index as usize) else {
            continue;
        };
        let x0 = g.pos.x.floor().max(0.0) as i32;
        let y0 = g.pos.y.floor().max(0.0) as i32;
        let x1 = (g.pos.x + g.size.x).ceil().min(w as f32) as i32;
        let y1 = (g.pos.y + g.size.y).ceil().min(h as f32) as i32;
        for yy in y0..y1 {
            for xx in x0..x1 {
                let u =
                    ((xx as f32 + 0.5 - g.pos.x) / g.size.x).clamp(0.0, 1.0);
                let v =
                    ((yy as f32 + 0.5 - g.pos.y) / g.size.y).clamp(0.0, 1.0);
                let sx = (g.atlas_pos.x as f32 + u * g.atlas_size.x as f32)
                    .floor()
                    .min(g.atlas_pos.x as f32 + g.atlas_size.x as f32 - 1.0)
                    as u16;
                let sy = (g.atlas_pos.y as f32 + v * g.atlas_size.y as f32)
                    .floor()
                    .min(g.atlas_pos.y as f32 + g.atlas_size.y as f32 - 1.0)
                    as u16;
                if sx >= page.width() || sy >= page.height() {
                    continue;
                }
                let coverage = page.sample(sx, sy).a as f32 / 255.0;
                let idx = (yy as usize) * w as usize + xx as usize;
                blend_over(
                    &mut px.data_mut()[idx],
                    vtty::u32_to_rgba(g.color),
                    coverage,
                );
            }
        }
    }
    if let Ok(png) = px.into_png() {
        std::fs::write("/tmp/dots_selection.png", &png).unwrap();
        println!("wrote /tmp/dots_selection.png");
    }
}

fn blend_over(dst: &mut PremulRgba8, src: [f32; 4], alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let sr = src[0];
    let sg = src[1];
    let sb = src[2];
    let sa = src[3] * a;
    let dr = dst.r as f32 / 255.0;
    let dg = dst.g as f32 / 255.0;
    let db = dst.b as f32 / 255.0;
    let da = dst.a as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        return;
    }
    let out_r = (sr * sa + dr * da * (1.0 - sa)) / out_a;
    let out_g = (sg * sa + dg * da * (1.0 - sa)) / out_a;
    let out_b = (sb * sa + db * da * (1.0 - sa)) / out_a;
    *dst = PremulRgba8::from_u8_array([
        (out_r * 255.0).round() as u8,
        (out_g * 255.0).round() as u8,
        (out_b * 255.0).round() as u8,
        (out_a * 255.0).round() as u8,
    ]);
}
