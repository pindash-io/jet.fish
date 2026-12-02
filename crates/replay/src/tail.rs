// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Tail a live `JETFISH_LOG` file and replay it incrementally, so a running
//! terminal's PTY stream can be watched as it happens.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use jetfish_cell::CellScreen;
use jetfish_geometry::Grid;

use crate::decode_escaped;

/// Incrementally reads a `JETFISH_LOG` file and feeds new `pty.out` chunks
/// through `vtty` into a `CellScreen`.
#[derive(Debug)]
pub struct Tail {
    file: std::fs::File,
    cols: usize,
    rows: usize,
    read_pos: u64,
    partial: String,
    /// The screen being replayed into.
    pub screen: CellScreen,
    parser: vtty::Parser,
}

impl Tail {
    /// Opens the log at `path` and initializes the replay screen.
    pub fn open(path: &Path, cols: usize, rows: usize) -> std::io::Result<Self> {
        let mut screen = CellScreen::new(Grid::new(cols, 0));
        screen.set_rows(rows);
        let file = std::fs::File::open(path)?;
        Ok(Self {
            file,
            cols,
            rows,
            read_pos: 0,
            partial: String::new(),
            screen,
            parser: vtty::Parser::new(),
        })
    }

    /// Read any new bytes since the last poll and feed complete `pty.out`
    /// lines. Returns the number of new chunks fed. A `pty.out` line that is
    /// still being written stays buffered in `partial` until its newline
    /// arrives.
    pub fn poll(&mut self) -> std::io::Result<usize> {
        // The jetfish log is truncated on each run; rewind and reset the screen
        // if the file shrank since our last read.
        if self.file.metadata()?.len() < self.read_pos {
            self.reset();
        }

        let mut buf = [0_u8; 8192];
        loop {
            let n = self.file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            self.read_pos += n as u64;
            self.partial.push_str(&String::from_utf8_lossy(&buf[..n]));
        }

        let mut fed = 0;
        while let Some(nl) = self.partial.find('\n') {
            let line: String = self.partial.drain(..=nl).collect();
            if line.contains("pty.out")
                && let Some(idx) = line.find("bytes: ")
            {
                let bytes = decode_escaped(line[idx + "bytes: ".len()..].trim_end());
                self.parser.advance(&mut self.screen, &bytes);
                fed += 1;
            }
        }
        Ok(fed)
    }

    /// Rewind the file and drop all replayed state (a fresh terminal session).
    fn reset(&mut self) {
        self.read_pos = 0;
        self.partial.clear();
        self.screen = CellScreen::new(Grid::new(self.cols, 0));
        self.screen.set_rows(self.rows);
        self.parser = vtty::Parser::new();
        let _ = self.file.seek(SeekFrom::Start(0));
    }
}

#[cfg(test)]
#[path = "../tests/tail/mod.rs"]
mod tests;
