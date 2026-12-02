// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Profile target: herdr-style alt screen + `SCP` progress updates
//! (`\r<progress>\x1b[K`), measuring the full parse + flush + layout loop.
//!
//! Run: `samply record ./target/release/examples/profile_scp`

use jetfish_engine::Rendering;

fn main() {
    let (mut ct, _tx) = jetfish_term::bench_term();

    // herdr startup: enter the alternate screen, hide the cursor, enable
    // bracketed paste + mouse + synchronized output.
    let setup = b"\x1b[?1049h\x1b[?25l\x1b[?2004h\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h\x1b[?1016h\x1b[?2026h\x1b[2J\x1b[H\x1b[?2026l";
    ct.0.parser.advance(&mut ct.0.state, setup);
    ct.0.state.flush();

    let mut chunk = Vec::new();
    for i in 0..20_000 {
        // A realistic `SCP` progress line: filename, percentage, size, speed,
        // eta: the percentage/speed/eta change every refresh.
        let text = format!(
            "some-long-file.dat  {:3}%   123MB  45.{:02}MB/s  00:02 ETA  ",
            i % 100,
            i % 100
        );
        chunk.clear();
        chunk.extend_from_slice(b"\r");
        chunk.extend_from_slice(text.as_bytes());
        chunk.extend_from_slice(b"\x1b[K");
        ct.0.parser.advance(&mut ct.0.state, &chunk);
        ct.0.state.flush();
        let _ = ct.layout(800.0, 0.0, 400.0).unwrap();
    }
}
