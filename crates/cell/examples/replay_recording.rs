// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Replay a recording through the cell screen and print the result.
//!
//! Run: `cargo run -p jetfish_cell --example replay_recording`

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;
use vtty::{Event, Perform, Recording};

fn main() {
    let bytes: &[u8] = b"\xe2\x9d\xa4\xef\xb8\x8f\x1b[79G\x1b[b\x1bK\xef\xb8\x8f\x1b[b";
    let mut cell = CellScreen::new(Grid::new(80, 0));
    cell.set_rows(25);
    let mut rec = Recording::new();
    let mut parser = vtty::Parser::new();
    parser.advance(&mut rec, bytes);
    for (i, e) in rec.iter().enumerate() {
        match &e {
            Event::Print(c) => cell.print(*c),
            Event::CsiDispatch {
                params,
                sep,
                intermediates,
                final_byte,
            } => {
                cell.csi_dispatch(params, *sep, intermediates, *final_byte);
            }
            Event::EscDispatch {
                intermediates,
                byte,
            } => {
                cell.esc_dispatch(intermediates, *byte);
            }
            Event::Execute(b) => cell.execute(*b),
            _ => {}
        }
        let row0 = cell
            .lines
            .front()
            .map(|l| l.text(&cell.text, cell.offset))
            .unwrap_or_default();
        println!(
            "[{i}] {e:?} row0={row0:?} cursor=({},{})",
            cell.cursor_row(),
            cell.cursor_col()
        );
    }
}
