// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::io::Write as _;

use super::*;

#[test]
fn tails_partial_lines_and_feeds_complete_ones() {
    let dir = std::env::temp_dir();
    let path = dir.join("replay-tail.log");
    std::fs::write(&path, "").unwrap();

    let mut tail = Tail::open(&path, 80, 24).unwrap();
    assert_eq!(tail.poll().unwrap(), 0);

    // Write a complete line, then a partial line.
    {
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(
            b"[  100ms] pty.out eng=1 5 bytes: hello\n[  200ms] pty.out eng=1 6 bytes: wor",
        )
        .unwrap();
    }
    assert_eq!(tail.poll().unwrap(), 1);
    assert!(tail.screen.text_bytes() >= 5);

    // Complete the partial line.
    {
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        f.write_all(b"ld\n").unwrap();
    }
    assert_eq!(tail.poll().unwrap(), 1);
    assert!(tail.screen.text_bytes() >= 10);

    let _ = std::fs::remove_file(&path);
}
