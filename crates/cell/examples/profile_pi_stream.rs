// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Mock of Pi's "streaming print mode" (`TuiMainScreen`): reproduces the shape
//! of every content type the real Pi TUI streams — messages, markdown, headings,
//! emphasis, links, code blocks, quotes, lists, tables, wide/CJK/emoji, and the
//! braille spinner — with the differential update where the last message grows
//! in place. Theme colors aren't reproduced (they are Oklch/truecolor anyway);
//! the ANSI structure that exercises the parser is.
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_pi_stream`

use std::time::Instant;

use jetfish_engine::Rendering;
use jetfish_text::Raster;

const RESET: &str = "\x1b[0m";
const SEGMENT_RESET: &str = "\x1b[0m\x1b]8;;\x07";

fn bold(s: &str) -> String {
    format!("\x1b[1m{s}\x1b[22m")
}
fn italic(s: &str) -> String {
    format!("\x1b[3m{s}\x1b[23m")
}
fn underline(s: &str) -> String {
    format!("\x1b[4m{s}\x1b[24m")
}
fn strike(s: &str) -> String {
    format!("\x1b[9m{s}\x1b[29m")
}
fn fg(n: u8, s: &str) -> String {
    format!("\x1b[38;5;{n}m{s}\x1b[39m")
}
fn rgb(r: u8, g: u8, b: u8, s: &str) -> String {
    format!("\x1b[38;2;{r};{g};{b}m{s}\x1b[39m")
}
fn link(url: &str, text: &str) -> String {
    format!("\x1b]8;;{url}\x1b\\{text}\x1b]8;;\x1b\\")
}
fn code_span(s: &str) -> String {
    fg(203, &format!("`{s}`"))
}

/// One full "assistant" markdown block exercising every content type.
fn assistant_block(i: usize) -> String {
    let mut s = String::new();
    s.push_str(&rgb(255, 200, 100, &bold(&format!("## Analysis {i}"))));
    s.push_str(RESET);
    s.push('\n');
    s.push_str("This response has ");
    s.push_str(&bold("bold"));
    s.push_str(", ");
    s.push_str(&italic("italic"));
    s.push_str(", ");
    s.push_str(&underline("underline"));
    s.push_str(", ");
    s.push_str(&strike("strikethrough"));
    s.push_str(", a ");
    s.push_str(&link("https://example.com", "hyperlink"));
    s.push_str(", and inline ");
    s.push_str(&code_span("code"));
    s.push_str(".\n");
    s.push_str("Wide and emoji text: 中文測試 日本語テスト 한글테스트 Привет мир → 👍🏽👨‍👩‍👧‍👦 🟢🔵\n");
    s.push_str(&fg(
        90,
        "│ Block quote with explanatory text that wraps across the terminal width.",
    ));
    s.push_str(RESET);
    s.push('\n');
    s.push_str("1. First ordered item with an example.\n");
    s.push_str("2. Second ordered item with another example.\n");
    s.push_str(&format!("{} bullet item one\n", fg(203, "•")));
    s.push_str(&format!("{} bullet item two\n", fg(203, "•")));
    s.push_str("```ts\nfunction render(width: number): string[] {\n  const lines: string[] = [];\n  for (const child of children) lines.push(...child.render(width));\n  return lines;\n}\n```\n");
    s.push_str("┌────────┬──────────┐\n│ name   │ value    │\n├────────┼──────────┤\n│ alpha  │ 1        │\n│ beta   │ 2        │\n└────────┴──────────┘\n");
    // LaTeX, rendered as Unicode math and a Kitty image, terminal graphics.
    s.push_str("Math: α β γ Δ Σ ± × ÷ ≈ ∞ ∑ ∫ √ π φ ψ ω\n");
    s.push_str("\x1b_Ga=T,f=100,q=2;AAAA\x1b\\\n");
    s.push_str(&fg(90, &"─".repeat(60)));
    s.push_str(RESET);
    s.push('\n');
    s.push_str(&format!("final paragraph {i}\n"));
    s
}

fn user_block(i: usize) -> String {
    format!("\x1b[1m\x1b[36mUser request {i}\x1b[0m{RESET} please inspect and report.\n")
}

fn main() {
    jetfish_log::init();
    let (mut ct, _tx) = jetfish_term::bench_term();
    let fs = 14.0_f32 * 2.0;
    let cw = jetfish_text::FontManager::measure_monospace_advance(None, fs).max(1.0);
    let ch = jetfish_text::FontManager::measure_natural_line_height(None, fs).max(1.0);
    ct.0.state.set_cell_size(cw.ceil() as usize, ch.ceil() as usize);
    // MAIN screen, scrollback `—` Pi's print mode, not the alt screen.
    let setup = b"\x1b[?25l\x1b[2J\x1b[H";
    ct.0.parser.advance(&mut ct.0.state, setup);
    ct.0.state.flush();

    let cell_w = ct.0.cell_size().x;
    let cell_h = ct.0.cell_size().y;
    let width = 80.0 * cell_w;
    let height = 24.0 * cell_h;

    // Pre-fill a transcript alternating every content type, like a long Pi
    // session's scrollback.
    let pairs = 300;
    for i in 0..pairs {
        let mut chunk = String::new();
        chunk.push_str(&format!("\x1b[2K{}{SEGMENT_RESET}\r\n", user_block(i).trim_end()));
        for line in assistant_block(i).lines() {
            chunk.push_str(&format!("\x1b[2K{line}{SEGMENT_RESET}\r\n"));
        }
        ct.0.parser.advance(&mut ct.0.state, chunk.as_bytes());
        ct.0.state.flush();
    }
    let _ = ct.layout(width, 0.0, height).unwrap();
    let _ = Raster::shared().drain(1);

    let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

    let frames = 20_000;
    let mut t_parse = 0_u128;
    let mut t_layout = 0_u128;
    let mut t_drain = 0_u128;
    // The streaming answer grows word by word; the differential render only
    // re-writes the current, last row, and wraps to a fresh `\r\n` when the
    // row would exceed the terminal width, which scrolls the buffer.
    let mut line = String::new();
    for i in 0..frames {
        let token = format!("word{i} more text");
        let mut frame = String::from("\x1b[?2026h\r");
        if !line.is_empty() && line.chars().count() + 1 + token.chars().count() > 80 {
            frame.push_str(&format!("\x1b[2K{line}{SEGMENT_RESET}\r\n"));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&token);
        let status = spinner[i % spinner.len()];
        frame.push_str(&format!(
            "\x1b[2K{status} Working...{SEGMENT_RESET}\r\n\x1b[2K{line}{SEGMENT_RESET}\x1b[?2026l"
        ));

        let t0 = Instant::now();
        ct.0.parser.advance(&mut ct.0.state, frame.as_bytes());
        ct.0.state.flush();
        t_parse += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        let _ = ct.layout(width, 0.0, height).unwrap();
        t_layout += t0.elapsed().as_nanos();

        let t0 = Instant::now();
        let _ = Raster::shared().drain(1);
        t_drain += t0.elapsed().as_nanos();
    }

    let us = |t: u128| t as f64 / frames as f64 / 1e3;
    log::info!(
        "frames={frames}  per-frame: parse+flush={:.2}us  layout={:.2}us  drain={:.2}us",
        us(t_parse),
        us(t_layout),
        us(t_drain),
    );
}
