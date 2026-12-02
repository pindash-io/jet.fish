// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Probe: trace the cursor after every pty.out chunk around the first resize,
//! to find what moves the cursor off the prompt's λ line.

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
    let mut count = 0;

    for line in std::io::BufReader::new(f).lines() {
        let line = line.unwrap();
        if line.contains("pty.out") {
            if let Some(idx) = line.find("bytes: ") {
                let bytes = decode_escaped(&line[idx + "bytes: ".len()..]);
                parser.advance(&mut s, &bytes);
                count += 1;
                if count <= 20 || bytes.windows(5).any(|w| w == b"133;A") {
                    s.flush();
                    let mut text = String::new();
                    for (i, l) in s.lines.iter().enumerate().take(6) {
                        text.push_str(&format!(
                            "\n    r{i}: {:?}",
                            l.text(&s.text, s.offset).trim_end()
                        ));
                    }
                    println!(
                        "[{}] chunk={} cursor=({},{}) prompt={:?}{}",
                        count,
                        bytes.len(),
                        s.cursor_col(),
                        s.cursor_row(),
                        s.prompt_start_row(),
                        text
                    );
                }
            }
        } else if line.contains("SIGWINCH") {
            let cols = line
                .split("cols=")
                .nth(1)
                .and_then(|r| r.split_whitespace().next())
                .and_then(|v| v.parse::<usize>().ok());
            let rows = line
                .split("rows=")
                .nth(1)
                .and_then(|r| r.split_whitespace().next())
                .and_then(|v| v.parse::<usize>().ok());
            if let (Some(c), Some(r)) = (cols, rows) {
                s.set_cols(c);
                s.set_rows(r);
                s.flush();
                println!(
                    "[SIGWINCH] cols={c} rows={r} cursor=({},{}) prompt={:?} lines={}",
                    s.cursor_col(),
                    s.cursor_row(),
                    s.prompt_start_row(),
                    s.lines.len()
                );
            }
        }
    }
}
