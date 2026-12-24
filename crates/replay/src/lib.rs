// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `VT` conformance and replay.
//!
//! Replays byte streams through `vtty` into a [`jetfish_cell::CellScreen`],
//! draws the reconstructed screen, and generates synthetic PTY streams.
//!
//! # Examples
//!
//! `generate::scenarios` or `generate::random_bytes` produce a byte stream,
//! [`chunkify`] timestamps it and [`replay`] feeds it through [`vtty::Parser`]
//! into a [`jetfish_cell::CellScreen`] that [`draw`] renders for inspection.
//!
//! Fixtures live in `tests/fixtures/{apps,conformance}`. Regenerate a baseline
//! with `UPDATE_SNAPSHOTS=1 cargo test -p jetfish_replay`.
//!
//! ```
//! use jetfish_replay::{chunkify, draw, replay};
//!
//! let chunks = chunkify(b"hello\r\nworld", 5, 10);
//! let screen = replay(&chunks, 80, 24);
//! assert!(!draw(&screen).is_empty());
//! ```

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

pub use chunk::{Chunk, chunkify};
pub use dump::{draw, draw_colored, dump, dump_image, dump_reply};
pub use fixture::{app_dir, conformance_dir, fixtures_root, langs_dir, snapshot_suite};

/// Feeds the chunks through `vtty` into a fresh
/// [`jetfish_cell::CellScreen`] and returns it.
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

/// Returns the bytes with `\n` translated to `\r\n`, except after an explicit
/// `\r`, replicating the PTY's `OPOST / ONLCR` translation.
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
