// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: replay a cell log including the SIGWINCH resize events, and trace
//! `lines/rows/cursor/content_lines` at each resize boundary.

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use jetfish_replay::decode_escaped;

fn main() {
    let path = std::env::args().nth(1).expect("log path");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_rows(25);
    let mut p = vtty::Parser::new();
    let mut cur_ms = 0_u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix('[')
            && let Some((ms, _)) = rest.split_once("ms]")
            && let Ok(v) = ms.trim().parse::<u64>()
        {
            cur_ms = v;
        }
        if line.contains("SIGWINCH") {
            // cols=80 rows=25
            let cols = line
                .split("cols=")
                .nth(1)
                .and_then(|x| x.split(' ').next())
                .and_then(|x| x.parse::<usize>().ok())
                .unwrap();
            let rows = line
                .split("rows=")
                .nth(1)
                .and_then(|x| x.split(' ').next())
                .and_then(|x| x.parse::<usize>().ok())
                .unwrap();
            s.set_cols(cols);
            let old_rows = s.shared.grid.y;
            s.set_rows(rows);
            let lines = s.lines.len();
            let content_lines = s.cursor_row().saturating_add(1);
            let rule = if content_lines >= rows {
                "BOTTOM"
            } else {
                "TOP"
            };
            println!(
                "t={cur_ms} resize cols={cols} rows={old_rows}->{rows} lines={lines} cursor=({},{}) content_lines={content_lines} rule={rule}",
                s.cursor_col(),
                s.cursor_row()
            );
        } else if line.contains("pty.out")
            && let Some(idx) = line.find("bytes: ")
        {
            let b = decode_escaped(&line[idx + "bytes: ".len()..]);
            p.advance(&mut s, &b);
        }
    }
    s.flush();
    println!(
        "final lines={} rows={} cursor=({},{})",
        s.lines.len(),
        s.shared.grid.y,
        s.cursor_col(),
        s.cursor_row()
    );
}
