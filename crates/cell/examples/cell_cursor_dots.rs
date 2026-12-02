// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Diagnostic: a fish-style `.` typed three times, then the red autosuggestion
//! `...` over it. Lilex shapes `...` as one ligature glyph plus two zero-width
//! spacers, so the shaping run must break at the cursor cell, or the block
//! cursor inverts no dot.
//!
//! Run: `cargo run -p jetfish_cell --example cell_cursor_dots`
#![allow(clippy::cast_possible_truncation, reason = "probe: pixel math casts")]

use glam::U16Vec2;

use jetfish_cell::CellScreen;
use jetfish_engine::{Rendering, SpawnConfig};
use jetfish_geometry::Grid;
use jetfish_primitive::PathShape;
use jetfish_primitive::Primitive;
use jetfish_term::{CellConfig, CellTerm};
use jetfish_text::Raster;
use vtty::CursorStyle;

fn cursor_rect(glyphs: &[Primitive], cell_w: f32, cell_h: f32) -> Option<(f32, f32, f32, f32)> {
    glyphs
        .iter()
        .find_map(|g| {
            if g.path().is_some_and(|p| p.shape == PathShape::Solid)
                && g.size().y > cell_w
                && g.size().x < cell_w * 1.5
            {
                Some((g.pos().x, g.pos().y, g.size().x, g.size().y))
            } else {
                None
            }
        })
        .or_else(|| {
            // Fallback for a narrow diagnostic grid: block cursor is cell-sized.
            glyphs.iter().find_map(|g| {
                if g.path().is_some_and(|p| p.shape == PathShape::Solid)
                    && (g.size().y - cell_h).abs() < 1.0
                    && (g.size().x - cell_w).abs() < 1.0
                {
                    Some((g.pos().x, g.pos().y, g.size().x, g.size().y))
                } else {
                    None
                }
            })
        })
}

fn dump(term: &CellTerm, glyphs: &[Primitive], label: &str) {
    let cw = term.0.cell_size().x;
    let ch = term.0.cell_size().y;
    let cy = term.0.state.cursor_row() as f32 * ch;
    println!(
        "[{label}] cursor=({},{}) cursor_rect={:?}",
        term.0.state.cursor_col(),
        term.0.state.cursor_row(),
        cursor_rect(glyphs, cw, ch),
    );
    // Every mask glyph on the cursor row: the ligature repro shows two
    // zero-size spacers + one 32px glyph, while the fix shows three 6px dots.
    for prim in glyphs {
        let Some(g) = prim.glyph().filter(|g| g.is_outline()) else {
            continue;
        };
        if g.pos.y >= cy && g.pos.y < cy + ch {
            println!(
                "  mask pos=({:.1},{:.1}) size=({:.1},{:.1}) atlas=({},{},{},{}) color={:?} bg={:?}",
                g.pos.x,
                g.pos.y,
                g.size.x,
                g.size.y,
                g.atlas_pos.x,
                g.atlas_pos.y,
                g.atlas_size.x,
                g.atlas_size.y,
                g.color,
                g.bg_color
            );
        }
    }
}

fn main() {
    let mut term = CellTerm::new(
        &CellConfig {
            grid: U16Vec2::new(80, 6),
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

    // Clean slate: replace the spawned shell's state with a fresh grid.
    let cols = term.0.grid().x as usize;
    let rows = term.0.grid().y as usize;
    let cell_size = term.0.cell_size();
    term.0.state = CellScreen::new(Grid::new(cols, 0));
    term.0.state.set_rows(rows);
    term.0
        .state
        .set_cell_size(cell_size.x as usize, cell_size.y as usize);

    let mut parser = vtty::Parser::new();
    let width = 80.0 * term.0.cell_size().x;
    let layout = |term: &mut CellTerm| -> std::sync::Arc<Vec<Primitive>> {
        let _ = term.layout(width, 0.0, 1000.0).unwrap();
        let _ = Raster::shared().drain();
        term.layout(width, 0.0, 1000.0).unwrap().0
    };

    // Feed the exact pty.out stream the real fish session emitted (see the
    // log: ts=1512/1980/2798/2799).
    parser.advance(&mut term.0.state, "starship prompt\n".as_bytes());
    parser.advance(&mut term.0.state, "λ ".as_bytes());
    parser.advance(
        &mut term.0.state,
        b".\r\x1b[3C\x08\x1b[34m.\x1b[39m\r\x1b[3C",
    );
    parser.advance(&mut term.0.state, b"\x1b[34m.\x1b[39m\x1b[K\r\x1b[4C");
    parser.advance(&mut term.0.state, b"\x1b[2D\x1b[34m..\x1b[39m\r\x1b[4C");
    parser.advance(&mut term.0.state, b"\x1b[34m.\x1b[39m\r\x1b[5C");
    parser.advance(&mut term.0.state, b"\x1b[3D\x1b[91m...\x1b[39m\r\x1b[5C");
    let glyphs = layout(&mut term);
    dump(&term, &glyphs, "cursor past dots (col 5)");

    // Move the cursor from right to left onto each dot, exactly like the
    // real session's ArrowLeft + `\r\x1b[nc` echo.
    for (bytes, label) in [
        (b"\r\x1b[4C".as_slice(), "on third dot (col 4)"),
        (b"\r\x1b[3C".as_slice(), "on middle dot (col 3)"),
        (b"\r\x1b[2C".as_slice(), "on first dot (col 2)"),
    ] {
        parser.advance(&mut term.0.state, bytes);
        let glyphs = layout(&mut term);
        dump(&term, &glyphs, label);
    }
}
