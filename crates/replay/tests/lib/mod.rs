// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use jetfish_log::escape_bytes;

use super::*;

#[test]
fn decode_escaped_round_trips_log_format() {
    let s = r"\x1b[?u\x1b[>0q\r\n\t\a\0\xff";
    let bytes = decode_escaped(s);
    assert_eq!(bytes, b"\x1b[?u\x1b[>0q\r\n\t\x07\x00\xff".to_vec());
}

#[test]
fn escape_then_decode_is_identity() {
    let bytes: Vec<u8> = (0_u8..=255).collect();
    assert_eq!(decode_escaped(&escape_bytes(&bytes)), bytes);
}

#[test]
fn escape_round_trips_st_followed_by_csi() {
    // esc \ esc (OSC st terminator immediately followed by a CSI
    // introducer) must survive: a literal backslash (0x5c) between two esc
    // bytes was ambiguous: escape_bytes didn't escape `\` but
    // decode_escaped treated `\\` as an escape, so `esc \ esc [37;30H`
    // decoded as `esc \ "x1b[37;30H"` and the cup showed up as text.
    let bytes = b"\x1b]8;;\x1b\\\x1b[37;30H\x1b[0m\xe2\xa0\xb8".to_vec();
    assert_eq!(decode_escaped(&escape_bytes(&bytes)), bytes);
}

#[test]
fn chunkify_and_write_log_round_trip() {
    let stream = b"\x1b[2Jhello\r\n\x1b[31mred\x1b[0m".to_vec();
    let chunks = chunkify(&stream, 7, 10);
    let dir = std::env::temp_dir();
    let path = dir.join("replay-roundtrip.log");
    write_log(&path, &chunks).unwrap();

    let back = parse_log(&path).unwrap();
    assert_eq!(back, chunks);

    let _ = std::fs::remove_file(&path);
}

#[test]
fn parse_log_extracts_pty_chunks() {
    let dir = std::env::temp_dir();
    let path = dir.join("replay-fixture.log");
    std::fs::write(
        &path,
        "[   100ms] pty.out eng=1 5 bytes: hello\n\
         [   200ms] poll eng=1 data arrived: text_lines=1 cursor=5\n\
         [   300ms] pty.out eng=1 3 bytes: \\x1b[0m\n",
    )
    .unwrap();

    let chunks = parse_log(&path).unwrap();
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].ts_ms, 100);
    assert_eq!(chunks[0].bytes, b"hello");
    assert_eq!(chunks[1].ts_ms, 300);
    assert_eq!(chunks[1].bytes, b"\x1b[0m");

    let _ = std::fs::remove_file(&path);
}

#[test]
fn replay_and_draw_are_deterministic() {
    let chunks = vec![
        Chunk::new(0, b"ab\r\ncd".to_vec()),
        Chunk::new(1, b"\x1b[1;1H".to_vec()),
    ];
    let a = replay(&chunks, 80, 24);
    let b = replay(&chunks, 80, 24);
    assert_eq!(draw(&a), draw(&b), "replay must be deterministic");
}

#[test]
fn gen_scenarios_parse_cleanly() {
    for (name, bytes) in generate::scenarios() {
        let chunks = vec![Chunk::new(0, bytes.to_vec())];
        let screen = replay(&chunks, 80, 24);
        assert!(!draw(&screen).is_empty(), "scenario {name} drew nothing");
    }
}
