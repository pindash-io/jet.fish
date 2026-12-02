// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: replay a cell-engine log and dump row 1's cells + cursor at every
//! chunk that moves the cursor, to check the cell screen state is intact.

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use jetfish_replay::parse_log;

fn main() {
    let path = std::env::args().nth(1).expect("log path");
    let chunks = parse_log(std::path::Path::new(&path)).unwrap();
    println!("chunks={}", chunks.len());
    for c in chunks.iter().take(5) {
        println!(
            "ts={} bytes={:?}",
            c.ts_ms,
            String::from_utf8_lossy(&c.bytes)
        );
    }

    let mut screen = CellScreen::new(Grid::new(80, 0));
    screen.set_rows(25);
    let mut parser = vtty::Parser::new();

    let default_fg = 0x100f0f_u32;
    let default_bg = 0xfffcf0_u32;

    for c in &chunks {
        parser.advance(&mut screen, &c.bytes);
        // Only dump when this chunk is a cursor-move echo (\r + CSI n C/D).
        let s = String::from_utf8_lossy(&c.bytes);
        if !(s.contains('\r') && s.contains("\u{1b}[")) {
            continue;
        }
        screen.flush();
        println!(
            "ts={} cursor=({},{}) bytes={:?}",
            c.ts_ms,
            screen.cursor_col(),
            screen.cursor_row(),
            s
        );
        for (li, line) in screen.lines.iter().enumerate().take(2) {
            let cells = line.visible_cells(&screen.text, screen.offset);
            let mut row = String::new();
            for (ci, cell) in cells.cells.iter().enumerate() {
                let attrs = cell.attrs(screen.styles.slice());
                let fg = screen.resolve_fg(&attrs, default_fg, default_bg);
                let bg = screen.resolve_bg(&attrs, default_fg, default_bg);
                let ch = if ci == screen.cursor_col() && li == screen.cursor_row() {
                    '█'
                } else {
                    char::from_u32(cell.ch() as u32).unwrap_or(' ')
                };
                row.push_str(&format!("[{ci}:{ch} fg={fg:06x} bg={bg:06x}] "));
            }
            println!("  r{li}: {row}");
        }
    }
}
