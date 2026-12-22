// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `OSC` UTF-8 and SIMD transcode edge cases.

use super::*;

fn send_split(screen: &mut CellScreen, input: &[u8], split: usize) {
    let mut parser = Parser::new();
    parser.advance(screen, &input[..split]);
    parser.advance(screen, &input[split..]);
    screen.flush();
}

#[test]
fn osc_utf8_hyperlink_uri_with_multibyte_survives_any_split() {
    let uri = "https://星.com/\u{2500}\u{03c0}\u{1f680}";
    let mut input = b"\x1b]8;;".to_vec();
    input.extend_from_slice(uri.as_bytes());
    input.extend_from_slice(b"\x1b\\");
    for split in 0..=input.len() {
        let mut screen = CellScreen::new(Grid::new(20, 0));
        screen.set_rows(1);
        send_split(&mut screen, &input, split);
        let got = screen.hyperlink();
        assert_eq!(
            got.map(str::to_owned),
            Some(uri.to_string()),
            "hyperlink corrupted at split {split}"
        );
    }
}

#[test]
fn simd_transcode_long_run_of_same_box_char_never_emits_fffd() {
    // The pi TUI's bottom border is a long run of identical `─`, E2 94 80,
    // which exercises the SIMD 3-byte fast path, `0x924` across 52-byte blocks.
    let mut input = Vec::new();
    for _ in 0..200 {
        input.extend_from_slice("\u{2500}".as_bytes());
    }
    for split in 0..=input.len() {
        let mut screen = CellScreen::new(Grid::new(1000, 0));
        screen.set_rows(1);
        let mut parser = Parser::new();
        parser.advance(&mut screen, &input[..split]);
        parser.advance(&mut screen, &input[split..]);
        screen.flush();
        let line = screen.line_text(0);
        assert!(!line.contains('\u{FFFD}'), "U+FFFD at split {split}: {line:?}");
    }
}

#[test]
fn simd_transcode_mixed_box_drawing_never_emits_fffd() {
    // The Pi TUI mixes the light/heavy box borders, `│` `┃` `─` with the block
    // logo, `▀` `█`. Exercise every split across the SIMD 52-byte blocks.
    let unit = "\u{2502}\u{2503}\u{2500}\u{2580}\u{2588}";
    let mut input = Vec::new();
    for _ in 0..40 {
        input.extend_from_slice(unit.as_bytes());
    }
    for split in 0..=input.len() {
        let mut screen = CellScreen::new(Grid::new(500, 0));
        screen.set_rows(1);
        let mut parser = Parser::new();
        parser.advance(&mut screen, &input[..split]);
        parser.advance(&mut screen, &input[split..]);
        screen.flush();
        let line = screen.line_text(0);
        assert!(!line.contains('\u{FFFD}'), "U+FFFD at split {split}: {line:?}");
    }
}
