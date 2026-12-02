// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Synthetic vt byte-stream generation for debugging.

/// A deterministic lcg (Numerical Recipes constants) for reproducible fuzz
/// bytes: same generator shape as the cell screen fuzz suite.
#[derive(Debug)]
pub struct Rng(u64);

impl Rng {
    /// A generator seeded with `seed`.
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next `u64` in the lcg sequence.
    pub const fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    /// A uniformly-distributed byte in 0..=255.
    pub const fn byte(&mut self) -> u8 {
        (self.next_u64() >> 32) as u8
    }
}

/// A catalog of deterministic vt scenarios: `(name, raw bytes)`.
pub const fn scenarios() -> &'static [(&'static str, &'static [u8])] {
    &[
        ("basic-text", b"hello\r\nworld\r\n"),
        ("sgr-colors", b"\x1b[31mred\x1b[0m \x1b[1mbold\x1b[0m\r\n"),
        ("cursor-move", b"abc\x1b[H\x1b[2C"),
        ("erase-line-display", b"abcdef\x1b[2K\x1b[2J"),
        (
            "wide-cjk",
            b"\xe4\xb8\xad\xe6\x96\x87\xe6\xb5\x8b\xe8\xaf\x95",
        ), // 中文测试
        (
            "emoji",
            b"\xf0\x9f\x91\x8d\xf0\x9f\x8f\xbd \xe2\x80\x8dfamily",
        ), // 👍🏽 ZWJ family
        ("alt-screen", b"\x1b[?1049h\x1b[2Jfoo\x1b[?1049l"),
        (
            "scroll-region",
            b"\x1b[2;5rline1\r\nline2\r\nline3\r\nline4\r\nline5\r\n",
        ),
        ("tabs", b"\tone\t two\r\n"),
        (
            "mouse-tracking",
            b"\x1b[?1002h\x1b[?1006h\x1b[?1002l\x1b[?1006l",
        ),
        ("insert-mode", b"\x1b[4habc\x1b[4l"),
        ("bracketed-paste", b"\x1b[?2004hpaste\x1b[?2004l"),
        ("dec-special-graphics", b"\x1b(0lqk\x1b(B"),
        (
            "underline-styles",
            b"\x1b[4:1mone\x1b[0m \x1b[4:2mtwo\x1b[0m \x1b[4:3mthree\x1b[0m\r\n",
        ),
        ("truecolor", b"\x1b[38;2;64;160;43mcolor\x1b[0m\r\n"),
    ]
}

/// Generate a deterministic pseudo-random byte stream (full 0..=255 range).
#[must_use]
pub fn random_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    (0..len).map(|_| rng.byte()).collect()
}

/// A hostile-but-valid stream (truncated/oversized sequences, invalid UTF-8).
#[must_use]
pub fn hostile_bytes() -> Vec<u8> {
    let mut out = Vec::new();
    let cases: &[&[u8]] = &[
        b"\x1b",
        b"\x1b[",
        b"\x1b[1;2;3",
        b"\x1b]0;",
        b"\x1bP",
        b"\x9b",
        b"\x9d",
        b"\x90",
        &[0xff, 0xfe, 0xfd],
        &[0x80, 0x81, 0x82],
        b"\xc3",
        b"\xe2\x82",
        b"\xf0\x9f\x92",
        &[0xff; 32],
        &[b'\x1b'; 16],
        b"\x1b[99999999999999999999m",
        b"\x1b[99999999999999999999;99999999999999999999H",
        b"\x1b[38;2;999;999;999m",
        b"\x1b[?9999h",
        b"\x1b[9999;9999r",
    ];
    for (i, case) in cases.iter().enumerate() {
        if i > 0 {
            out.push(b'\r');
        }
        out.extend_from_slice(case);
    }
    out
}

#[cfg(test)]
#[path = "../tests/generate/mod.rs"]
mod tests;
