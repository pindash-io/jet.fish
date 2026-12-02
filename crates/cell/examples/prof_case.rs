// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! hotpath-rs profile of any `vtty_vs_libghostty` corpus.
//! Run: `cargo run --release -p jetfish_cell --example prof_case --features hotpath -- <case>`
#![allow(
    clippy::cast_possible_truncation,
    reason = "corpus generators: indices modulo small primes fit u8"
)]

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

const COLS: u16 = 80;
const ROWS: u16 = 24;

fn plain(total: usize) -> Vec<u8> {
    let line =
        "the quick brown fox jumps over the lazy dog 0123456789 lorem ipsum dolor sit amet\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn utf8_mixed(total: usize) -> Vec<u8> {
    let mut line = String::new();
    for i in 0..40 {
        line += &format!("ascii{i} ");
        line += "日本語テキスト ";
        line += "🚀✨🎯 ";
        line += "e\u{301} ";
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn ansi_mixed(total: usize) -> Vec<u8> {
    let mut line = String::new();
    for i in 0..10 {
        line += &format!(
            "\x1b[38;5;{}m\x1b[48;5;{}mword{i}\x1b[0m ",
            (i * 37) % 256,
            (i * 53 + 8) % 256
        );
        line += &format!(
            "\x1b[1;38;2;{};{};{}mbold\x1b[0m ",
            (i * 31) % 256,
            (i * 67) % 256,
            (i * 13) % 256
        );
        line += if i % 2 == 1 {
            "\x1b[3mital\x1b[0m "
        } else {
            "\x1b[4munder\x1b[0m "
        };
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn bracketed_paste(total: usize) -> Vec<u8> {
    let mut line = String::new();
    line += "\x1b[200~";
    for i in 0..20 {
        line += &format!("pasted block {i}: ");
        line += "quoted 'text' and \"double\" quotes\t";
        line += "日本語 🚀 ";
        line += "\x1b[32mstyled\x1b[0m ";
        line += "\r\n";
    }
    line += "\x1b[201~";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn scroll_storm(total: usize) -> Vec<u8> {
    let mut line = String::new();
    for i in 0..100 {
        line += &format!("line {i}\r\n");
    }
    line.repeat(total / line.len() + 1).into_bytes()
}

fn cursor_motion(total: usize) -> Vec<u8> {
    let text = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let mut line = String::new();
    for r in 0..ROWS {
        for c in 0..COLS {
            let ch = text.as_bytes()[(r * COLS + c) as usize % 26] as char;
            line += &format!("\x1b[{r};{c}H{ch}");
        }
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn erase(total: usize) -> Vec<u8> {
    fn ascii_text(salt: usize, len: usize) -> String {
        let mut s = String::with_capacity(len);
        for k in 0..len {
            let b = b'!' + ((salt.wrapping_mul(31) + k * 7) % 0x5e) as u8;
            s.push(b as char);
        }
        s
    }
    let mut line = String::new();
    for i in 0..12 {
        line += "\x1b[2J";
        for j in 0..4 {
            let row = (i * 5 + j * 7) % 24 + 1;
            if j % 2 == 0 {
                line += &format!("\x1b[{row};1H\x1b[2K");
            } else {
                let col = (i * 13 + j * 11) % 80 + 1;
                line += &format!("\x1b[{row};{col}H\x1b[K");
            }
        }
        line += "\x1b[H";
        line += &ascii_text(i, 8);
        let row = (i % 24) + 1;
        let col = (i * 3) % 80 + 1;
        line += &format!("\x1b[{row};{col}H");
        line += &ascii_text(i + 100, 9);
        line += "\x1b[2K";
        line += &format!("\x1b[{row};1H\x1b[31m");
        line += &ascii_text(i + 200, 6);
        line += "\x1b[0m\r\n";
    }
    line.repeat(total / line.len() + 1).into_bytes()
}

fn hyperlink(total: usize) -> Vec<u8> {
    fn ascii_text(salt: usize, len: usize) -> String {
        let mut s = String::with_capacity(len);
        for k in 0..len {
            let b = b'!' + ((salt.wrapping_mul(31) + k * 7) % 0x5e) as u8;
            s.push(b as char);
        }
        s
    }
    let mut line = String::new();
    for i in 0..24 {
        line += &format!("\x1b]8;;https://example.com/{i}\x1b\\");
        line += &ascii_text(i, 64);
        line += "\x1b]8;;\x1b\\\r\n";
    }
    line.repeat(total / line.len() + 1).into_bytes()
}

fn combining(total: usize) -> Vec<u8> {
    let mut line = String::new();
    for i in 0..40 {
        line += "cafe\u{301} re\u{301}sume\u{301} ";
        line += &format!("{i} ");
        line += "n\u{323}a\u{301} ";
        line += "e\u{302}\u{301} ";
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn sgr_churn(total: usize) -> Vec<u8> {
    let text = "the quick brown fox jumps";
    let mut line = String::new();
    let mut color = 0_usize;
    for _ in 0..10 {
        for ch in text.chars() {
            color = (color + 1) % 256;
            line += &format!("\x1b[38;5;{color}m{ch}");
        }
        line += "\x1b[0m";
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn sync_churn(total: usize) -> Vec<u8> {
    let mut line = String::new();
    for _ in 0..5 {
        line += "\x1b[?2026h";
        for i in 0..8 {
            line += &format!("\x1b[38;5;{}mstyled text\x1b[0m ", (i * 31) % 256);
        }
        line += "\x1b[2J\x1b[H";
        line += "\x1b[?2026l";
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn osc_heavy(total: usize) -> Vec<u8> {
    const B64: &str =
        "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVphYmNkZWZnaGlqa2xtbm9wcXJzdHV2d3h5ejAxMjM0NTY3ODk";
    let mut line = String::new();
    for i in 0..20 {
        line += &format!("\x1b]0;window {i}\x07");
        line += &format!("\x1b]52;c;{B64}\x1b\\");
        line += &format!("\x1b]1337;File=name={i};size=8:QUJDREVGR0g=\x07");
        line += "text ";
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn dcs_sixel(total: usize) -> Vec<u8> {
    let mut line = String::new();
    for i in 0..10 {
        line += "\x1bPq";
        line += &format!("#0;2;{i};{i};{i}");
        for row in 0..8 {
            line += &format!("${row}:@ABCDEFGHIJKLMNOP");
        }
        line += "\x1b\\";
        line += "sixel text ";
    }
    line += "\r\n";
    line.repeat(total / line.len() + 1).into_bytes()
}

fn kitty(total: usize) -> Vec<u8> {
    const B64: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(total);
    let mut i = 0_usize;
    while out.len() < total {
        out += &format!("\x1b_Ga=t,f=100,i={i};");
        for _ in 0..64 {
            out += B64;
        }
        out += "\x1b\\";
        i += 1;
    }
    out.into_bytes()
}

#[hotpath::main(functions_limit = 40)]
fn main() {
    let case = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "utf8_mixed".into());
    let raw: Vec<u8> = match case.as_str() {
        "plain" => plain(1 << 20),
        "utf8_mixed" => utf8_mixed(1 << 20),
        "ansi_mixed" => ansi_mixed(1 << 20),
        "bracketed_paste" => bracketed_paste(1 << 20),
        "scroll_storm" => scroll_storm(1 << 20),
        "cursor_motion" => cursor_motion(1 << 20),
        "erase" => erase(1 << 20),
        "hyperlink" => hyperlink(1 << 20),
        "combining" => combining(1 << 20),
        "sgr_churn" => sgr_churn(1 << 20),
        "sync_churn" => sync_churn(1 << 20),
        "osc_heavy" => osc_heavy(1 << 20),
        "dcs_sixel" => dcs_sixel(1 << 20),
        "kitty" => kitty(1 << 20),
        _ => panic!("unknown case {case}"),
    };
    for _ in 0..300 {
        let mut s = CellScreen::new(Grid::new(COLS as usize, 0));
        s.set_rows(ROWS as usize);
        s.reserve_lines(10_000);
        let mut p = vtty::Parser::with_simd();
        p.advance(&mut s, &raw);
        s.flush();
    }
}
