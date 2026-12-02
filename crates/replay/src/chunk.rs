// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The log chunk model and its encode/decode.

use std::path::Path;

use jetfish_log::escape_bytes;

/// A timestamped PTY-output chunk from (or for) a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// The timestamp (ms since the log start).
    pub ts_ms: u64,
    /// The PTY output bytes.
    pub bytes: Vec<u8>,
}

impl Chunk {
    /// A chunk with the given timestamp and bytes.
    pub const fn new(ts_ms: u64, bytes: Vec<u8>) -> Self {
        Self { ts_ms, bytes }
    }
}

/// Reverse `escape_bytes`: `\xNN` hex bytes and the named escapes.
#[must_use]
pub fn decode_escaped(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'x' => {
                    if i + 3 < b.len() {
                        let h = &s[i + 2..i + 4];
                        if let Ok(v) = u8::from_str_radix(h, 16) {
                            out.push(v);
                            i += 4;
                            continue;
                        }
                    }
                    out.push(b'\\');
                    i += 1;
                }
                b'r' => {
                    out.push(b'\r');
                    i += 2;
                    continue;
                }
                b'n' => {
                    out.push(b'\n');
                    i += 2;
                    continue;
                }
                b't' => {
                    out.push(b'\t');
                    i += 2;
                    continue;
                }
                b'a' => {
                    out.push(0x07);
                    i += 2;
                    continue;
                }
                b'0' => {
                    out.push(0x00);
                    i += 2;
                    continue;
                }
                b'\\' => {
                    out.push(b'\\');
                    i += 2;
                    continue;
                }
                _ => {
                    out.push(b'\\');
                    i += 1;
                }
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// Splits a raw byte stream into timestamped chunks, simulating fixed-size
/// PTY reads spaced `ms_per_chunk` apart.
#[must_use]
pub fn chunkify(bytes: &[u8], chunk_size: usize, ms_per_chunk: u64) -> Vec<Chunk> {
    let size = chunk_size.max(1);
    bytes
        .chunks(size)
        .enumerate()
        .map(|(i, c)| Chunk::new(i as u64 * ms_per_chunk, c.to_vec()))
        .collect()
}

/// Parses a `JETFISH_LOG` file, returning every `pty.out` chunk in order with
/// its timestamp.
pub fn parse_log(path: &Path) -> std::io::Result<Vec<Chunk>> {
    let text = std::fs::read_to_string(path)?;
    let mut chunks = Vec::new();
    let mut cur_ms = 0_u64;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix('[')
            && let Some((ms, _)) = rest.split_once("ms]")
            && let Ok(v) = ms.trim().parse::<u64>()
        {
            cur_ms = v;
        }
        if line.contains("pty.out")
            && let Some(idx) = line.find("bytes: ")
        {
            chunks.push(Chunk {
                ts_ms: cur_ms,
                bytes: decode_escaped(&line[idx + "bytes: ".len()..]),
            });
        }
    }
    Ok(chunks)
}

/// Write timestamped chunks as a `JETFISH_LOG`-format file (`pty.out` lines).
pub fn write_log(path: &Path, chunks: &[Chunk]) -> std::io::Result<()> {
    use std::io::Write;
    let mut w = std::io::BufWriter::new(std::fs::File::create(path)?);
    for c in chunks {
        writeln!(
            w,
            "[{:>8}ms] pty.out eng=1 {} bytes: {}",
            c.ts_ms,
            c.bytes.len(),
            escape_bytes(&c.bytes)
        )?;
    }
    Ok(())
}
