// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: dump the resolved background of each line after the starship
//! prompt redraw: the erase-below (`CSI J`) fills the blank padding with
//! default-bg space cells (the source of the resize-glyph inflation).

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn main() {
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_rows(25);
    let mut p = vtty::Parser::new();
    // starship prompt redraw (2 lines)
    p.advance(&mut s, b"\x1b[K\x1b]133;A;click_events=1\x1b\\\x1b[J");
    p.advance(&mut s, b"\x1b[1;36mjetfish\x1b[0m on \x1b[1;35mHEAD\x1b[0m");
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b[1;38;2;64;160;43m\xce\xbb\x1b[0m ");
    p.advance(&mut s, b"\x1b]133;B\x1b\\\x1b[J\r\x1b[2C");
    s.flush();
    let default_bg = 0xfffcf0_u32;
    println!(
        "lines={} cursor=({},{})",
        s.lines.len(),
        s.cursor_col(),
        s.cursor_row()
    );
    for (i, l) in s.lines.iter().enumerate() {
        let cells = l.visible_cells(&s.text, s.offset);
        let first_attrs = cells.cells.first().map(|c| c.attrs(s.styles.slice()));
        let (_fg, bg) = first_attrs.map_or((0, 0), |a| s.resolve_pair(&a, 0x100f0f, default_bg));
        println!(
            "r{i}: len={} bg={bg:06x} (default={default_bg:06x}) text={:?}",
            l.len(),
            l.text(&s.text, s.offset).trim_end()
        );
    }
}
