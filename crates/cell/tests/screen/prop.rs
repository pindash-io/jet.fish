// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Deterministic pseudo-random streams over the real screen.
//!
//! The targeted tests each pin one behavior; this one walks the state space
//! they share: scroll regions, left/right margins, the alternate screen,
//! wide glyphs, erase and the queries, interleaved at random but from a fixed
//! seed, so a failure reproduces exactly.

use super::*;

/// xorshift64*, so the stream is identical on every machine and run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let i = self.below(items.len());
        &items[i]
    }
}

/// One random construct.
///
/// A complete sequence, never a fragment (the parser's chunk handling is
/// covered elsewhere).
fn construct(r: &mut Rng, cols: usize) -> Vec<u8> {
    let row = 1 + r.below(8);
    let col = 1 + r.below(cols);
    let text = [
        &b"abc"[..],
        b"  ",
        b"\xe4\xb8\xad\xe6\x96\x87", // two wide glyphs
        b"e\xcc\x81",                // combining acute
        b"\xf0\x9f\x98\x80",         // emoji
        b"\x1b(0lqk\x1b(B",          // line drawing
    ];
    let seq = [
        format!("\x1b[{row};{col}H"),
        format!("\x1b[{row};{row}H"),
        "\x1b[0J".into(),
        "\x1b[1J".into(),
        "\x1b[2J".into(),
        "\x1b[0K".into(),
        "\x1b[1K".into(),
        "\x1b[2K".into(),
        format!("\x1b[{row}A"),
        format!("\x1b[{col}C"),
        format!("\x1b[{}P", 1 + r.below(3)),
        format!("\x1b[{}@", 1 + r.below(3)),
        format!("\x1b[{}L", 1 + r.below(3)),
        format!("\x1b[{}M", 1 + r.below(3)),
        format!("\x1b[{};{}r", row.min(6), 6 + r.below(2)),
        "\x1b[r".into(),
        format!("\x1b[{};2;3m", 30 + r.below(8)),
        "\x1b[0m".into(),
        "\x1b7".into(),
        "\x1b8".into(),
        "\x1bH".into(),   // HTS
        "\x1b[0g".into(), // TBC
        "\x1b[?7h".into(),
        "\x1b[?7l".into(),
        "\x1b[?6h".into(),
        "\x1b[?6l".into(),
        "\x1b[?69h".into(),
        "\x1b[?69l".into(),
        "\x1b[?1049h".into(),
        "\x1b[?1049l".into(),
        "\x1b[?25l".into(),
        "\x1b[?25h".into(),
        "\x1b[6n".into(),
        "\x1b[?6$p".into(),
        "\x1bP$qm\x1b\\".into(),
        "\x1b[!p".into(), // DECSTR
        "\t".into(),
        "\r\n".into(),
        "\x08".into(),
    ];

    let mut out = Vec::new();
    match r.below(3) {
        0 => out.extend_from_slice(r.pick(&text)),
        1 => out.extend_from_slice(r.pick(&seq).as_bytes()),
        _ => {
            out.extend_from_slice(r.pick(&seq).as_bytes());
            out.extend_from_slice(r.pick(&text));
        }
    }
    out
}

/// Invariants that hold whatever the byte stream did.
fn check(s: &mut CellScreen, cols: usize, rows: usize, step: usize) {
    assert!(
        s.cursor_row() < s.line_count().max(rows),
        "step {step}: cursor row {} outside the buffer",
        s.cursor_row()
    );
    assert!(
        s.cursor_col() <= cols,
        "step {step}: cursor col {} past the margin",
        s.cursor_col()
    );
    for row in 0..s.line_count() {
        let text = s.line_text(row);
        assert!(
            !text.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f),
            "step {step}: row {row} holds a control character: {text:?}"
        );
        // A row is a fixed number of cells wide: a wide glyph may not hang
        // over the margin.
        let width = vtty_width::cell_width_sum(&text);
        assert!(
            width <= cols,
            "step {step}: row {row} is {width} cells wide, not {cols}: {text:?}"
        );
    }
}

#[test]
fn random_streams_keep_the_screen_consistent() {
    const COLS: usize = 20;
    const ROWS: usize = 8;
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    for stream in 0..64 {
        let mut s = screen(COLS, ROWS);
        for step in 0..48 {
            let bytes = construct(&mut r, COLS);
            send(&mut s, &bytes);
            check(&mut s, COLS, ROWS, stream * 48 + step);
        }
        // The screen must still render and answer a query at the end.
        assert!(!s.lines.is_empty());
        send(&mut s, b"\x1b[6n");
        assert!(s.take_pending_reply().is_some(), "CPR after the storm");
    }
}
