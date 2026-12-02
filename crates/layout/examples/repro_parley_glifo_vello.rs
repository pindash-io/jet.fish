// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A ligature rasterized with parley, glifo, and `vello_cpu` alone, to isolate
//! an atlas bug from the screen. Writes `/tmp/repro_*.png`.
//!
//! Run: `cargo run -p jetfish_layout --example repro_parley_glifo_vello -- 14 2`
#![allow(clippy::cast_possible_truncation, reason = "diagnostic")]

use parley::layout::PositionedLayoutItem;
use parley::{FontFamily, FontFamilyName, LayoutContext, StyleProperty};
use vello_cpu::color::AlphaColor;
use vello_cpu::color::palette::css::BLACK;
use vello_cpu::{Glyph, Level, Pixmap, RenderContext, RenderMode, RenderSettings, Resources};

use jetfish_text::FontManager;

/// A premultiplied sRGB brush (parley requires Default).
#[derive(Clone, Copy, Debug, PartialEq)]
struct ColorBrush(AlphaColor<vello_cpu::color::Srgb>);
impl Default for ColorBrush {
    fn default() -> Self {
        Self(BLACK)
    }
}

type Brush = ColorBrush;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let font_size: f32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(14.0);
    let scale: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(2.0);

    // Fonts (default: Nerd Fonts; JETFISH_FONT_DIR overrides the base font dir)
    let dir = std::env::var("JETFISH_FONT_DIR").unwrap_or_else(|_| {
        let home = std::env::home_dir().unwrap_or_default();
        home.join("Library/Fonts").display().to_string()
    });
    let (reg_name, bold_name) = if std::env::var("JETFISH_FONT_DIR").is_ok() {
        ("Lilex-Regular.ttf", "Lilex-Bold.ttf")
    } else {
        ("LilexNerdFont-Regular.ttf", "LilexNerdFont-Bold.ttf")
    };
    let reg = std::fs::read(format!("{dir}/{reg_name}")).unwrap();
    let bold = std::fs::read(format!("{dir}/{bold_name}")).unwrap();
    let font_manager = FontManager::shared();
    let mut font_context = font_manager.context();
    font_context.collection.register_fonts(reg.into(), None);
    font_context.collection.register_fonts(bold.into(), None);

    let mut lcx = LayoutContext::new();

    for (label, text, bold) in [
        ("normal_eq_gt", "=>", false),
        ("bold_eq_gt", "=>", true),
        ("normal_lt_eq_slash", "<=/", false),
        ("bold_lt_eq_slash", "<=/", true),
        ("normal_slash_eq_gt", "/=>", false),
        ("bold_slash_eq_gt", "/=>", true),
    ] {
        let mut layout = parley::Layout::<Brush>::new();
        {
            let mut b = lcx.ranged_builder(&mut font_context, text, scale, true);
            let families = [FontFamilyName::Named("Lilex Nerd Font".into())];
            b.push_default(FontFamily::from(families.as_slice()));
            b.push_default(StyleProperty::FontWeight(parley::FontWeight::new(
                if bold { 700.0 } else { 400.0 },
            )));
            b.push_default(StyleProperty::FontSize(font_size));
            b.push_default(StyleProperty::Brush(ColorBrush(BLACK)));
            b.build_into(&mut layout, text);
            layout.break_all_lines(Some(1000.0));
        }

        println!("   lines={}", layout.lines().count());
        // Line metrics (the single line).
        let line = layout.lines().next().expect("line");
        let metrics = line.metrics();
        let baseline = metrics.baseline;
        let advance = metrics.advance;
        let height = metrics.line_height;

        let w = (advance + 8.0).ceil() as u16;
        let h = (height + 8.0).ceil() as u16;
        let mut resources = Resources::new();
        let mut ctx = RenderContext::new_with(
            w,
            h,
            RenderSettings {
                level: Level::new(),
                num_threads: 0,
            },
        );

        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(gr) = item else {
                continue;
            };
            let run = gr.run();
            let font = run.font();
            let fsz = run.font_size();
            let coords: Vec<i16> = run
                .normalized_coords()
                .iter()
                .map(|c| c.to_bits())
                .collect();
            let glyphs: Vec<Glyph> = gr
                .positioned_glyphs()
                .map(|pg| Glyph {
                    id: pg.id,
                    x: pg.x,
                    y: pg.y,
                })
                .collect();
            let _ = ctx
                .glyph_run(&mut resources, font)
                .hint(true)
                .atlas_cache(true)
                .font_size(fsz)
                .normalized_coords(bytemuck::cast_slice(&coords))
                .fill_glyphs(glyphs.into_iter());
        }

        ctx.flush();
        resources.prepare_glyph_cache(RenderMode::OptimizeSpeed);

        let mut pixmap = Pixmap::new(w, h);
        ctx.render(&mut pixmap, &mut resources);

        println!(
            "==== {label} (fs={font_size} scale={scale}) baseline={baseline:.2} line=({advance:.1} x {height:.1}) ===="
        );
        for yy in 0..h as usize {
            let mut s = String::new();
            for xx in 0..w as usize {
                let a = pixmap.data()[yy * w as usize + xx].a as f32 / 255.0;
                s.push(if a > 0.7 {
                    '#'
                } else if a > 0.3 {
                    '+'
                } else if a > 0.05 {
                    '.'
                } else {
                    ' '
                });
            }
            println!("   {s}");
        }
        let name = format!("/tmp/repro_{label}_{font_size}_{scale}.png");
        if let Ok(png) = pixmap.into_png() {
            std::fs::write(&name, &png).unwrap();
            println!("   wrote {name}");
        }
    }
}
