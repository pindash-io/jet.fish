// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `replay` CLI.
//!
//! Generates a synthetic vt stream and draws the reconstructed screen.
//!
//! # Usage
//!
//! ```text
//! replay gen <scenario> [--out file] [--cols n] [--rows n] [--colored]
//! replay fuzz <seed> <len> [--out file] [--cols n] [--rows n] [--colored]
//! ```

use std::path::PathBuf;

use compact_str::CompactString;
use jetfish_replay::{chunkify, draw, draw_colored, generate, replay};

const DEFAULT_FG: u32 = 0x100f0f;
const DEFAULT_BG: u32 = 0xfffcf0;

struct Opts {
    cols: usize,
    rows: usize,
    out: Option<PathBuf>,
    colored: bool,
    default_fg: u32,
    default_bg: u32,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            cols: 80,
            rows: 24,
            out: None,
            colored: false,
            default_fg: DEFAULT_FG,
            default_bg: DEFAULT_BG,
        }
    }
}

#[must_use]
fn parse_opts(args: &[String]) -> Opts {
    let mut o = Opts::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cols" => {
                o.cols = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(80);
                i += 1;
            }
            "--rows" => {
                o.rows = args.get(i + 1).and_then(|s| s.parse().ok()).unwrap_or(24);
                i += 1;
            }
            "--out" => {
                o.out = args.get(i + 1).map(PathBuf::from);
                i += 1;
            }
            "--colored" => {
                o.colored = true;
            }
            "--default-fg" => {
                o.default_fg = args.get(i + 1).and_then(|s| parse_hex(s)).unwrap_or(DEFAULT_FG);
                i += 1;
            }
            "--default-bg" => {
                o.default_bg = args.get(i + 1).and_then(|s| parse_hex(s)).unwrap_or(DEFAULT_BG);
                i += 1;
            }
            other => {
                println!("unknown arg: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    o
}

#[must_use]
fn parse_hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim_start_matches('#'), 16).ok()
}

fn emit(screen: &jetfish_cell::CellScreen, o: &Opts, chunks_len: usize) {
    let text = render(screen, o);
    match &o.out {
        Some(path) => {
            std::fs::write(path, text.as_bytes()).unwrap_or_else(|e| {
                println!("replay: cannot write {}: {e}", path.display());
                std::process::exit(1);
            });
            println!("replay: wrote {} ({} chunks)", path.display(), chunks_len);
        }
        None => print!("{text}"),
    }
}

fn run_stream(bytes: Vec<u8>, opts: &Opts) {
    let chunks = chunkify(&bytes, 4096, 10);
    let screen = replay(&chunks, opts.cols, opts.rows);
    emit(&screen, opts, chunks.len());
}

#[must_use]
fn render(screen: &jetfish_cell::CellScreen, o: &Opts) -> CompactString {
    if o.colored { draw_colored(screen, o.default_fg, o.default_bg) } else { draw(screen) }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| usage());

    match cmd.as_str() {
        "gen" => {
            let scenario = args.next().unwrap_or_else(|| usage());
            let opts = parse_opts(&args.collect::<Vec<_>>());
            let bytes =
                generate::scenarios().iter().find(|(name, _)| *name == scenario).map_or_else(
                    || {
                        println!("unknown scenario: {scenario}");
                        let names = generate::scenarios()
                            .iter()
                            .map(|(n, _)| *n)
                            .collect::<Vec<_>>()
                            .join(", ");
                        println!("available: {names}");
                        std::process::exit(2);
                    },
                    |(_, b)| b.to_vec(),
                );
            run_stream(bytes, &opts);
        }
        "fuzz" => {
            let seed = args.next().and_then(|s| s.parse().ok()).unwrap_or_else(|| usage());
            let len = args.next().and_then(|s| s.parse().ok()).unwrap_or_else(|| usage());
            let opts = parse_opts(&args.collect::<Vec<_>>());
            let bytes = generate::random_bytes(seed, len);
            run_stream(bytes, &opts);
        }
        _ => usage(),
    }
}

fn usage() -> ! {
    println!("Usage:");
    println!("  replay gen <scenario> [--out file] [--cols n] [--rows n] [--colored]");
    println!("  replay fuzz <seed> <len> [--out file] [--cols n] [--rows n] [--colored]");
    std::process::exit(2);
}
