// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Feed a kitty image into the cell screen's ALT buffer and dump `images()`.
//!
//! Run: `cargo run -p jetfish_cell --example image`
#![allow(
    clippy::cast_possible_truncation,
    reason = "grid sizes fit the cell types"
)]

use glam::U16Vec2;

use jetfish_cell::CellScreen;
use jetfish_engine::{Rendering, SpawnConfig};
use jetfish_geometry::Grid;
use jetfish_term::{CellConfig, CellTerm};
use vtty::CursorStyle;

fn main() {
    let mut term = CellTerm::new(
        &CellConfig {
            grid: U16Vec2::new(40, 10),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 1.0,
                ..Default::default()
            },
            cursor_style: CursorStyle::Block,
        },
        &SpawnConfig {
            cwd: None,
            command: None,
        },
    )
    .unwrap();
    let cols = term.0.grid().x as usize;
    let rows = term.0.grid().y as usize;
    let cell_size = term.0.cell_size();
    term.0.state = CellScreen::new(Grid::new(cols, 0));
    term.0.state.set_rows(rows);
    term.0
        .state
        .set_cell_size(cell_size.x as usize, cell_size.y as usize);

    // Switch to the alternate screen (nvim-style fullscreen).
    let mut parser = vtty::Parser::new();
    parser.advance(&mut term.0.state, b"\x1b[?1049h");
    println!("alt_active = {}", term.0.state.is_alt());

    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    let seq = format!("\x1b_Ga=T,f=100,s=2,v=2,i=7,q=2;{}\x1b\\", b64);
    parser.advance(&mut term.0.state, seq.as_bytes());

    let img = term.0.state.image();
    println!(
        "image(): {:?}",
        img.map(|i| (
            i.kind,
            i.size.x,
            i.size.y,
            i.anchor.x,
            i.anchor.y,
            i.cell_size.x,
            i.cell_size.y,
            i.pixels.len()
        ))
    );

    let width = 40.0 * term.0.cell_size().x;
    let _ = term.layout(width, 0.0, 1000.0).unwrap();
    let quads = term.images().unwrap();
    println!("images(): {} quads", quads.len());
    for q in &quads {
        println!(
            "  quad x={} y={} w={} h={} px={}x{} z={}",
            q.x, q.y, q.w, q.h, q.width, q.height, q.z_index
        );
    }
}
