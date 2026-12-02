// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: replay a full cell log chronologically: pty.out chunks and the
//! recorded `reflow cols=X->Y` resize events, then dump the screen at each
//! reflow to find where viewport cells are lost.

use std::io::BufRead;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

fn decode_escaped(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'x' => {
                    if i + 3 < b.len()
                        && let Ok(v) = u8::from_str_radix(&s[i + 2..i + 4], 16)
                    {
                        out.push(v);
                        i += 4;
                        continue;
                    }
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                    continue;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                    continue;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                    continue;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

fn main() {
    let path = std::env::args().nth(1).expect("log path");
    let f = std::fs::File::open(&path).unwrap();
    let mut s = CellScreen::new(Grid::new(80, 0));
    s.set_rows(25);
    let mut parser = vtty::Parser::new();

    for line in std::io::BufReader::new(f).lines() {
        let line = line.unwrap();
        if line.contains("pty.out") {
            if let Some(idx) = line.find("bytes: ") {
                let bytes = decode_escaped(&line[idx + "bytes: ".len()..]);
                parser.advance(&mut s, &bytes);
                let joined: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
                let missing: Vec<&str> = ["RESEARCH.md", "rustfmt.toml", "scripts", "target ->"]
                    .iter()
                    .filter(|k| !joined.contains(**k))
                    .copied()
                    .collect();
                if !missing.is_empty() {
                    println!(
                        "pty.out: MISSING {missing:?} bytes={:?}",
                        String::from_utf8_lossy(&bytes)
                    );
                }
            }
        } else if let Some(idx) = line.find("reflow reflow cols=") {
            let rest = &line[idx + "reflow reflow cols=".len()..];
            if let Some((_, rhs)) = rest.split_once("->") {
                let new_cols: usize = rhs
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(80);
                s.flush();
                s.set_cols(new_cols);
                let joined: String = s.lines.iter().map(|l| l.text(&s.text, s.offset)).collect();
                let missing: Vec<&str> = [
                    "RESEARCH.md",
                    "rustfmt.toml",
                    "scripts",
                    "target ->",
                    "GPU_TEXT_RENDERING.md",
                ]
                .iter()
                .filter(|k| !joined.contains(**k))
                .copied()
                .collect();
                if !missing.is_empty() {
                    println!("reflow -> {new_cols}: MISSING {missing:?}");
                }
            }
        }
    }
    s.flush();
    println!(
        "=== final screen ({}) cursor=({},{}) ===",
        s.lines.len(),
        s.cursor_col(),
        s.cursor_row()
    );
    for (i, l) in s.lines.iter().enumerate() {
        let t = l.text(&s.text, s.offset);
        if !t.trim().is_empty() {
            println!("r{i}: {}", t.trim_end());
        }
    }
}
