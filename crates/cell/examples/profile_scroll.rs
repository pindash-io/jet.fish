// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Profile the cell screen against a captured session log.
//!
//! Replay the `pty.out` chunks of a `JETFISH_LOG` capture and time the parse
//! (write) against the layout (render) per batch.
//!
//! Run: `cargo run --release -p jetfish_cell --example profile_scroll -- /tmp/cell_14.log`

use std::time::Instant;

use glam::U16Vec2;

use jetfish_engine::{Rendering, SpawnConfig};
use jetfish_term::{CellConfig, CellTerm};
use jetfish_text::Raster;
use vtty::CursorStyle;

/// Decode the `escape_bytes` output back into bytes.
fn unescape(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('x') => {
                    let mut hex = String::new();
                    while let Some(&h) = chars.peek() {
                        if h.is_ascii_hexdigit() {
                            hex.push(chars.next().unwrap());
                        } else {
                            break;
                        }
                    }
                    out.push(u8::from_str_radix(&hex, 16).unwrap_or(0));
                }
                Some('r') => out.push(b'\r'),
                Some('n') => out.push(b'\n'),
                Some('t') => out.push(b'\t'),
                Some('a') => out.push(0x07),
                Some('0') => out.push(0),
                Some('\\') => out.push(b'\\'),
                _ => {}
            }
        } else {
            let mut buf = [0_u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    out
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/tmp/cell_14.log".to_string());
    let log = std::fs::read_to_string(&path).expect("read log");

    let mut term = CellTerm::new(
        &CellConfig {
            grid: U16Vec2::new(80, 25),
            font: jetfish_geometry::Font {
                size: 14.0,
                scale_factor: 1.0,
                ..Default::default()
            },
            cursor_style: CursorStyle::Block,
        },
        &SpawnConfig {
            cwd: None,
            command: None,
        },
    )
    .unwrap();
    let width = 80.0 * term.0.cell_size().x;

    let mut parser = vtty::Parser::new();
    let mut parse_total = 0_f64;
    let mut layout_total = 0_f64;
    let mut batches = 0_usize;
    let mut layout_batches = 0_usize;
    let mut bytes = 0_usize;

    for line in log.lines() {
        let Some(idx) = line.find(" bytes: ") else {
            continue;
        };
        let payload = &line[idx + " bytes: ".len()..];
        let data = unescape(payload);
        bytes += data.len();

        let t = Instant::now();
        parser.advance(&mut term.0.state, &data);
        parse_total += t.elapsed().as_secs_f64();

        // Layout once per batch (mimics the debounce) + a second time after
        // the raster drain.
        let t = Instant::now();
        let _ = term.layout(width, 0.0, 1000.0).unwrap();
        layout_total += t.elapsed().as_secs_f64();
        layout_batches += 1;

        if Raster::shared().pending().unwrap_or(false) {
            let _ = Raster::shared().drain();
            let t = Instant::now();
            let _ = term.layout(width, 0.0, 1000.0).unwrap();
            layout_total += t.elapsed().as_secs_f64();
            layout_batches += 1;
        }
        batches += 1;
    }

    println!(
        "batches={batches} bytes={bytes} parse_total={parse_total:.3}s \
         layout_total={layout_total:.3}s layout_batches={layout_batches} \
         avg_layout={:.3}ms avg_parse={:.3}ms",
        layout_total * 1000.0 / layout_batches as f64,
        parse_total * 1000.0 / batches as f64,
    );
}
