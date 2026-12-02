// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: replay a cell log and report the prompt rows' text + cursor across
//! resizes, to see whether the 2-line prompt moves or duplicates.

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use jetfish_replay::parse_log;

fn main() {
    let path = std::env::args().nth(1).expect("log path");
    let chunks = parse_log(std::path::Path::new(&path)).unwrap();
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_rows(25);
    let mut parser = vtty::Parser::new();
    let mut prev = String::new();
    for c in &chunks {
        parser.advance(&mut s, &c.bytes);
        s.flush();
        let rows = s.shared.grid.y;
        let l0 = s
            .lines
            .front()
            .map(|l| l.text(&s.text, s.offset).trim_end().to_string())
            .unwrap_or_default();
        let l1 = s
            .lines
            .get(1)
            .map(|l| l.text(&s.text, s.offset).trim_end().to_string())
            .unwrap_or_default();
        let cur = format!(
            "t={}ms rows={} cur=({},{}) l0={l0:?} l1={l1:?}",
            c.ts_ms,
            rows,
            s.cursor_col(),
            s.cursor_row()
        );
        if cur != prev {
            println!("{cur}");
            prev = cur;
        }
    }
}
