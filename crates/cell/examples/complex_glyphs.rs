// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Prints Lao/Thai complex glyphs and measures the layout loop, to verify the
//! fallback-run layout settles, no perpetual atlas re-rasterization.
//!
//! Run: `cargo run -p jetfish_cell --example complex_glyphs --release`

use std::time::Instant;

use glam::U16Vec2;
use jetfish_cell::CellScreen;
use jetfish_engine::{Rendering, SpawnConfig};
use jetfish_geometry::Grid;
use jetfish_primitive::Primitive;
use jetfish_term::{CellConfig, CellTerm, TerminalInfo};
use jetfish_text::Raster;
use vtty::CursorStyle;

const CASES: &[(&str, &str)] = &[
    ("lao", "❯ ເຂົ້າ abc ຂອ້ຍກິນແກ້ວ"),
    ("thai", "❯ ทำ abc ทำนา ภาษาไทย"),
    ("khmer", "❯ ខ្ញុំ សួស្តី abc"),
    ("myanmar", "❯ တော် မြန်မာဘာသာ abc"),
    ("sinhala", "❯ කෑ සිංහල භාෂාව abc"),
    ("malayalam", "❯ ക്ക മലയാളം abc"),
    ("tibetan", "❯ བོད་སྐད བོད་ཡིག abc"),
    ("emoji-zwj", "❯ 👨‍👩‍👧‍👦 👍🏽 abc"),
    ("mixed", "❯ ຂ້ອຍ ทำ ภาษา abc 123"),
];

fn main() {
    let mut term = CellTerm::try_new(
        &CellConfig::new(
            U16Vec2::new(80, 4),
            jetfish_geometry::Font { size: 14.0, scale_factor: 2.0, ..Default::default() },
            CursorStyle::Block,
            TerminalInfo::default(),
        ),
        &SpawnConfig::new(None, None),
    )
    .unwrap();

    let cols = term.0.grid().x as usize;
    let rows = term.0.grid().y as usize;
    let cell_size = term.0.cell_size();
    term.0.state = CellScreen::new(Grid::new(cols, 0));
    term.0.state.set_rows(rows);
    term.0.state.set_cell_size(cell_size.x as usize, cell_size.y as usize);

    for (name, text) in CASES {
        // One line per case.
        let mut parser = vtty::Parser::new();
        parser.advance(&mut term.0.state, text.as_bytes());
        parser.advance(&mut term.0.state, b"\r\n");

        let width = cols as f32 * term.0.cell_size().x;

        // Frame 1: layout enqueues the missing glyphs, drain rasterizes.
        let t0 = Instant::now();
        let _ = term.layout(width, 0.0, 1000.0).unwrap();
        let queued_after_first = Raster::shared().pending();
        let _ = Raster::shared().drain(1);
        // Frame 2: must re-probe the warmed atlas and settle, no re-enqueue.
        let glyphs = term.layout(width, 0.0, 1000.0).unwrap().glyphs;
        let queued_after_second = Raster::shared().pending();
        let settle = t0.elapsed();

        let outline: Vec<&Primitive> =
            glyphs.iter().filter(|p| p.glyph().is_some_and(|g| g.is_outline())).collect();
        println!(
            "[{name}] text={text:?} outline={} first_queued={queued_after_first} settled_queued={queued_after_second} warm={settle:?}",
            outline.len(),
        );

        // Steady-state: the cached layout must not re-raster anything.
        let mut steady = std::time::Duration::ZERO;
        for _ in 0..100 {
            let t = Instant::now();
            let _ = term.layout(width, 0.0, 1000.0).unwrap();
            steady += t.elapsed();
        }
        println!("  steady-state 100 layouts = {steady:?} ({:?}/frame)", steady / 100);

        // Print each outline glyph's cell and size.
        for p in &outline {
            let g = p.glyph().unwrap();
            println!(
                "  cell={} cells={} pos=({:.1},{:.1}) size=({:.1},{:.1}) adv={:.1}",
                g.cell_col, g.cells, g.pos.x, g.pos.y, g.size.x, g.size.y, g.advance,
            );
        }
    }
}
