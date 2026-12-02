// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: exercise the four resize/scroll scenarios and verify content +
//! cursor stability. The shell's relative redraw is simulated with the exact
//! starship byte sequence (up-1 + erase + OSC 133 A + erase-below).

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn initial_prompt(s: &mut CellScreen, p: &mut vtty::Parser, text: &str) {
    // starship's first draw: no `CSI A` (the cursor is already on the line).
    p.advance(s, b"\x1b]133;A\x1b\\");
    p.advance(s, text.as_bytes());
    p.advance(s, b"\r\n\x1b]133;B\x1b\\");
    p.advance(s, "λ ".as_bytes());
    s.flush();
}

fn redraw_prompt(s: &mut CellScreen, p: &mut vtty::Parser, text: &str) {
    // starship's redraw: up 1, erase line, OSC 133 A, erase below.
    p.advance(s, b"\x1b[A\x1b[K\x1b]133;A\x1b\\\x1b[J");
    p.advance(s, text.as_bytes());
    p.advance(s, b"\r\n\x1b]133;B\x1b\\");
    p.advance(s, "λ ".as_bytes());
    p.advance(s, b"\x1b[J\r\x1b[2C");
    s.flush();
}

fn joined(s: &CellScreen) -> String {
    s.lines
        .iter()
        .map(|l| l.text(&s.text, s.offset))
        .collect::<Vec<_>>()
        .join("\n")
}

fn main() {
    // 1. resize width only
    {
        let mut s = CellScreen::new(Grid::new(80, 0));
        s.set_rows(25);
        let mut p = vtty::Parser::new();
        initial_prompt(
            &mut s,
            &mut p,
            "jetfish on HEAD (60c45d5) is a long starship prompt",
        );
        s.set_cols(40);
        redraw_prompt(
            &mut s,
            &mut p,
            "jetfish on HEAD (60c45d5) is a long starship prompt",
        );
        s.set_cols(80);
        redraw_prompt(
            &mut s,
            &mut p,
            "jetfish on HEAD (60c45d5) is a long starship prompt",
        );
        let j = joined(&s);
        println!(
            "1. width-only: {}",
            if j.matches("jetfish").count() == 1 && j.matches('λ').count() == 1 {
                "OK"
            } else {
                "FAIL"
            }
        );
    }

    // 2. resize height only
    {
        let mut s = CellScreen::new(Grid::new(80, 0));
        s.set_rows(25);
        let mut p = vtty::Parser::new();
        initial_prompt(&mut s, &mut p, "jetfish on HEAD (60c45d5)");
        s.set_rows(45);
        redraw_prompt(&mut s, &mut p, "jetfish on HEAD (60c45d5)");
        s.set_rows(25);
        redraw_prompt(&mut s, &mut p, "jetfish on HEAD (60c45d5)");
        let j = joined(&s);
        let ok = j.matches("jetfish").count() == 1 && j.matches('λ').count() == 1;
        println!(
            "2. height-only: {} (cursor row={})",
            if ok { "OK" } else { "FAIL" },
            s.cursor_row()
        );
    }

    // 3. resize width and height
    {
        let mut s = CellScreen::new(Grid::new(80, 0));
        s.set_rows(25);
        let mut p = vtty::Parser::new();
        for i in 0..20 {
            p.advance(&mut s, format!("line {i}\r\n").as_bytes());
        }
        initial_prompt(&mut s, &mut p, "jetfish on HEAD (60c45d5)");
        s.set_cols(50);
        s.set_rows(30);
        redraw_prompt(&mut s, &mut p, "jetfish on HEAD (60c45d5)");
        s.set_cols(80);
        s.set_rows(25);
        redraw_prompt(&mut s, &mut p, "jetfish on HEAD (60c45d5)");
        let j = joined(&s);
        let ok = j.matches("jetfish").count() == 1
            && j.matches('λ').count() == 1
            && j.contains("line 19");
        println!("3. width+height: {}", if ok { "OK" } else { "FAIL" });
    }

    // 4. scroll (scrollback growth via lf)
    {
        let mut s = CellScreen::new(Grid::new(80, 0));
        s.set_rows(5);
        let mut p = vtty::Parser::new();
        for i in 0..30 {
            p.advance(&mut s, format!("scroll line {i}\r\n").as_bytes());
        }
        s.flush();
        let j = joined(&s);
        let ok = j.contains("scroll line 0") && j.contains("scroll line 29");
        println!(
            "4. scroll: {} (lines={}, has first+last)",
            if ok { "OK" } else { "FAIL" },
            s.lines.len()
        );
    }
}
