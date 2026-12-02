// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! VT conformance and replay.
//!
//! Replay a `JETFISH_LOG` file through `vtty` and draw the reconstructed screen, plus
//! generate synthetic PTY streams and logs for debugging.
//!
//! The log format is written by `jetfish_log::log`:
//!
//! ```text
//! [  1234ms] pty.out eng=1 83 bytes: \x1b[?u\x1b[>0q...
//! [  1234ms] poll eng=1 data arrived: text_lines=2 cursor=61
//! [  1234ms] layout eng=1 width=1538 vt=0 glyphs=53 pages=1 text_lines=2
//! ```
//!
//! The debugging loop this crate enables:
//! 1. `generate::scenarios` / `generate::random_bytes` produce a vt byte
//!    stream (a scenario or fuzz bytes).
//! 2. [`chunkify`] turns it into timestamped [`Chunk`]s; [`write_log`] records
//!    those chunks as a `JETFISH_LOG` file (via
//!    `jetfish_log::escape_bytes`).
//! 3. [`parse_log`] reads the log back; [`replay`] feeds it through
//!    [`vtty::Parser`] into a [`jetfish_cell::CellScreen`]; [`draw`]/[`draw_colored`]
//!    render the result for inspection or diffing.
//!
//! - `src/`: replay a `JETFISH_LOG` through `vtty` into a `CellScreen`,
//!   generate synthetic streams/logs, and drive a live PTY.
//! - `tests/`: per-app recorded sessions, the vendored conformance corpora
//!   (`alacritty`, `vt100`, `xterm`), and the consolidated protocol suite.
//! - `examples/`: debugging probes (resize, prompt position, xterm fixtures).
//!
//! The fixtures live in `assets/fixtures/{cell,conformance,apps}`; regenerate
//! a baseline with `UPDATE_SNAPSHOTS=1 cargo test -p jetfish_replay`.

#![forbid(unsafe_code)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "Terminal cell/pixel math truncates widths and coordinates to fixed-size types where the range is known-safe"
)]

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

mod chunk;
mod dump;
mod fixture;
pub mod generate;
pub mod pty;
pub mod tail;

pub use chunk::{Chunk, chunkify, decode_escaped, parse_log, write_log};
pub use dump::{draw, draw_colored, dump, dump_image, dump_reply};
pub use fixture::{fixture_dir, fixtures_root, snapshot_suite};

/// Feeds the chunks through `vtty` into a fresh [`jetfish_cell::CellScreen`] and return it.
#[must_use]
pub fn replay(chunks: &[Chunk], cols: usize, rows: usize) -> CellScreen {
    let mut screen = CellScreen::new(Grid::new(cols, 0));
    screen.set_rows(rows);
    let mut parser = vtty::Parser::new();
    for c in chunks {
        parser.advance(&mut screen, &c.bytes);
    }
    screen.flush();
    screen
}

/// `\n` → `\r\n` (except after an explicit `\r`), replicating the PTY's
/// `OPOST / ONLCR` translation. Shared by every replay fixture.
#[must_use]
pub fn onlcr(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 16);
    let mut prev_cr = false;
    for &b in bytes {
        if b == b'\n' && !prev_cr {
            out.push(b'\r');
        }
        out.push(b);
        prev_cr = b == b'\r';
    }
    out
}

#[cfg(test)]
#[path = "../tests/lib/mod.rs"]
mod tests;
