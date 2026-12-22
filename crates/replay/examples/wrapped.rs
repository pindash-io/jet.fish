// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: wrapped-line behavior across the two screens.
//!
//! Run: `cargo run -p jetfish_replay --example wrapped`

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn flat(s: &CellScreen) -> String {
    s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect::<Vec<_>>().join("")
}

fn main() {
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_rows(25);
    let mut p = vtty::Parser::new();
    let long = "lrwxr-xr-x@ - user target -> /home/user/.cache/build/targets/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    p.advance(&mut s, long.as_bytes());
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b]133;A\x1b\\");
    p.advance(
        &mut s,
        b"jetfish on HEAD (60c45d5) [!] is a very long starship prompt with lots of text",
    );
    p.advance(&mut s, b"\r\n");
    p.advance(&mut s, b"\x1b]133;B\x1b\\");
    p.advance(&mut s, "λ ".as_bytes());
    s.flush();

    let expected_history = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let expected_prompt = "very long starship prompt with lots of text";

    for cols in [60, 40, 20, 40, 60, 80] {
        s.set_cols(cols);
        p.advance(&mut s, b"\x1b[A\x1b[K\x1b]133;A\x1b\\\x1b[J");
        p.advance(
            &mut s,
            b"jetfish on HEAD (60c45d5) [!] is a very long starship prompt with lots of text",
        );
        p.advance(&mut s, b"\r\n\x1b]133;B\x1b\\");
        p.advance(&mut s, "λ ".as_bytes());
        p.advance(&mut s, b"\x1b[J\r\x1b[2C");
        s.flush();
        let f = flat(&s);
        let history_ok = f.contains(expected_history);
        let prompt_ok = f.contains(expected_prompt);
        let prompt_count = f.matches("jetfish").count();
        let lambda_count = f.matches('λ').count();
        println!(
            "cols={cols}: history_ok={history_ok} prompt_ok={prompt_ok} prompt_count={prompt_count} lambda_count={lambda_count}"
        );
    }
}
