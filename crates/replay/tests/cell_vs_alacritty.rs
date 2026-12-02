// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Diffs the cell screen against alacritty on the pending divergence seeds.

#![allow(
    clippy::cast_possible_truncation,
    reason = "grid sizes fit the cell types"
)]
//! Cell-screen vs alacritty differential.
//!
//! Feed each pending divergence fixture to the jetfish cell screen and
//! `alacritty_terminal::Term` (a modern reference terminal model), and report
//! where they agree/differ.
//!
//! This is the "cell vs reference" disambiguation for the line-vs-cell fuzz
//! backlog: alacritty handles wide/emoji/ZWJ/VS16 width the way a real
//! terminal does, unlike the simpler `vt100` model (whose wrap behavior
//! differs from both jetfish screens and produced noise).
//!
//! Run: `cargo test -p jetfish_replay --test cell_vs_alacritty -- --nocapture`.
#![allow(missing_docs, reason = "diagnostic differential, not public API")]

use alacritty_terminal::Term;
use alacritty_terminal::event::VoidListener;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::Config;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::vte::ansi::Processor;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

const COLS: usize = 80;
const ROWS: usize = 25;

fn trim(s: &str) -> String {
    s.trim_end_matches([' ', '\0']).to_string()
}

/// The cell screen's viewport row text (trailing blanks trimmed).
fn cell_row_text(cell: &CellScreen, row: usize) -> String {
    cell.lines
        .get(row)
        .map(|l| trim(&l.text(&cell.text, cell.offset)))
        .unwrap_or_default()
}

/// alacritty's visible row text (trailing blanks trimmed), combining
/// zerowidth marks into the base cell.
fn alacritty_row_text(term: &Term<VoidListener>, visible_row: usize) -> String {
    let grid = term.grid();
    let offset = grid.display_offset();
    let Ok(line_no) = i32::try_from(offset + visible_row) else {
        panic!("line index out of range: {offset} + {visible_row}");
    };
    let line = Line(line_no);
    let row = &grid[line];
    let mut out = String::new();
    for col in 0..COLS {
        let cell = &row[Column(col)];
        let c = cell.c;
        if c == '\u{0}' {
            break;
        }
        // A wide char's continuation cell is a space with WIDE_CHAR_SPACER:
        // skip it (the cell screen's `text()` also omits the continuation).
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        out.push(c);
        if let Some(zw) = cell.zerowidth() {
            out.extend(zw);
        }
    }
    trim(&out)
}

fn classify(bytes: &[u8]) -> (bool, String) {
    let mut cell = CellScreen::new(Grid::new(COLS, 0));
    cell.set_rows(ROWS);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut cell, bytes);
    cell.flush();

    let mut term = Term::new(Config::default(), &TermSize::new(COLS, ROWS), VoidListener);
    let mut ap = Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new();
    ap.advance(&mut term, bytes);

    let mut notes = Vec::new();
    for row in 0..ROWS {
        let ct = cell_row_text(&cell, row);
        let at = alacritty_row_text(&term, row);
        if ct != at {
            notes.push(format!("row{row}: cell={ct:?} alacritty={at:?}"));
            if notes.len() >= 4 {
                break;
            }
        }
    }
    (notes.is_empty(), notes.join(" | "))
}

#[test]
fn cell_vs_alacritty() {
    let dir = jetfish_replay::fixture_dir("apps", "divergence");
    let mut pending: Vec<String> = std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("pending_seed"))
        .collect();
    pending.sort();
    for name in &pending {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let (agree, notes) = classify(&bytes);
        println!(
            "{name} ({}B): {}",
            bytes.len(),
            if agree {
                "cell MATCHES alacritty".into()
            } else {
                format!("cell DIFFERS: {notes}")
            }
        );
    }
}
