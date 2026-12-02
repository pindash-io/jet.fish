// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Decoded images in the layout, on the main and ALT screens.

use std::sync::Arc;

use super::*;

/// The cell engine (the default terminal) must emit an image quad for a
/// decoded kitty/Sixel image: `CellTerm::images()` was a stub returning
/// nothing, so images never rendered.
#[test]
fn images_returns_decoded_image_quad() {
    let state = CellScreen::new(Grid::new(40, 0));
    let mut ct = test_term(
        state,
        U16Vec2::new(40, 10),
        glam::Vec2::new(9.0, 18.0),
        false,
    );
    ct.0.extend.view_start = 0;
    ct.0.state.buf.place_image(jetfish_image::Image {
        kind: jetfish_image::ImageKind::Kitty,
        id: 7,
        version: 0,
        anchor: glam::USizeVec2::new(2, 3),
        cell_size: glam::UVec2::new(12, 6),
        size: glam::UVec2::new(200, 66),
        cell_offset: glam::UVec2::ZERO,
        z_index: 0,
        aspect: glam::UVec2::ONE,
        pixels: Arc::from(vec![0; 200 * 66 * 4]),
    });

    let quads = ct.images().unwrap();
    assert_eq!(
        quads.len(),
        1,
        "the cell screen must render the decoded image"
    );
    let q = &quads[0];
    // Both `c` and `r` set: the wide 200×66 image is aspect-fitted into the
    // 12×6 cell box (108×108 px) → width-bound, so 108×35.64 px.
    assert!((q.w - 108.0).abs() < 0.01, "w={}", q.w);
    assert!((q.h - 35.64).abs() < 0.01, "h={}", q.h);
    // col 2 × 9px, line 3 × 18px (view_start 0, no scrollback).
    assert_eq!((q.x, q.y), (18.0, 54.0));
    assert_eq!((q.width, q.height), (200, 66));
    assert_eq!(q.pixels.len(), 200 * 66 * 4);
}

/// End-to-end: a kitty image decoded through the parser on the MAIN screen
/// must reach `images()` at the cursor anchor.
#[test]
fn images_renders_decoded_kitty_image_on_main_screen() {
    let mut state = CellScreen::new(Grid::new(40, 0));
    state.set_rows(10);
    let mut parser = vtty::Parser::new();
    // Place the image at 1-based (3,5) = 0-based (row 2, col 4).
    parser.advance(&mut state, b"\x1b[3;5H");
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    parser.advance(
        &mut state,
        format!("\x1b_Ga=T,f=100,s=2,v=2,i=7,q=2;{b64}\x1b\\").as_bytes(),
    );
    assert!(state.image().is_some(), "kitty image not decoded");

    let mut ct = test_term(
        state,
        U16Vec2::new(40, 10),
        glam::Vec2::new(9.0, 18.0),
        false,
    );
    ct.0.extend.view_start = 0;
    let quads = ct.images().unwrap();
    assert_eq!(quads.len(), 1, "the main screen must render the image");
    let q = &quads[0];
    // 2×2 px at 1:1 device pixels, anchored at col 4 / row 2.
    assert_eq!((q.x, q.y), (36.0, 36.0));
    assert_eq!((q.w, q.h), (2.0, 2.0));
    assert_eq!((q.width, q.height), (2, 2));
    assert_eq!(q.pixels.len(), 16);
}

/// End-to-end: the same kitty image decoded on the alternate screen must
/// also reach `images()`: the alt buffer has its own `last_image` and a
/// top-anchored viewport (`view_start` 0, no scrollback).
#[test]
fn images_renders_decoded_kitty_image_on_alt_screen() {
    let mut state = CellScreen::new(Grid::new(40, 0));
    state.set_rows(10);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    assert!(state.is_alt(), "alt-screen switch failed");
    parser.advance(&mut state, b"\x1b[3;5H");
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    parser.advance(
        &mut state,
        format!("\x1b_Ga=T,f=100,s=2,v=2,i=7,q=2;{b64}\x1b\\").as_bytes(),
    );
    assert!(state.image().is_some(), "kitty image not decoded on alt");

    let mut ct = test_term(
        state,
        U16Vec2::new(40, 10),
        glam::Vec2::new(9.0, 18.0),
        false,
    );
    ct.0.extend.view_start = 0;
    let quads = ct.images().unwrap();
    assert_eq!(quads.len(), 1, "the alt screen must render the image");
    let q = &quads[0];
    assert_eq!((q.x, q.y), (36.0, 36.0));
    assert_eq!((q.w, q.h), (2.0, 2.0));
    assert_eq!((q.width, q.height), (2, 2));
    assert_eq!(q.pixels.len(), 16);
}

/// A `U=1` virtual placement materializes when a `U+10EEEE` placeholder cell
/// is written: the fg color is the image id, the underline color the
/// placement id, and the anchor is the placeholder cell's grid position.
#[test]
fn u1_placeholder_materializes_the_image_at_the_cell() {
    let mut state = CellScreen::new(Grid::new(40, 0));
    state.set_rows(10);
    let mut parser = vtty::Parser::new();
    // Transmit a 2×2 RGBA image id 7.
    parser.advance(
        &mut state,
        "\x1b_Ga=t,f=32,s=2,v=2,i=7,q=2;AAAAAAAAAAAAAAAAAAAAAA==\x1b\\"
            .to_string()
            .as_bytes(),
    );
    // Register a U=1 virtual placement id 42 with a 4×2 cell box.
    parser.advance(&mut state, b"\x1b_Ga=p,U=1,i=7,p=42,c=4,r=2,q=2;\x1b\\");
    // Write the placeholder at 1-based (3,5) = 0-based (row 2, col 4), with
    // fg = image id 7 (RGB 0,0,7) and underline = placement id 42.
    parser.advance(&mut state, b"\x1b[3;5H");
    parser.advance(
        &mut state,
        "\x1b[38;2;0;0;7m\x1b[58;2;0;0;42m\u{10EEEE}\x1b[m".as_bytes(),
    );
    let img = state.image().expect("the placeholder must materialize");
    assert_eq!(img.id, 7);
    assert_eq!(img.anchor, glam::USizeVec2::new(4, 2));
    assert_eq!(img.cell_size, glam::UVec2::new(4, 2));
}

/// Pi's selection redraw (cursor left away from the emoji line) recolors the
/// first emoji with a truecolor fg/bg swap. The color-boundary split must
/// not mis-position/recolor the following emojis (the "emoji jitter").
#[test]
fn selection_redraw_keeps_following_emojis_stable() {
    let _g = ATLAS_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((cw, cell_h)) = test_font() else {
        return;
    };

    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(25);
    state.set_cell_size(cw as usize, cell_h as usize);
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    // Emojis on row 21 (1-indexed 22) at cols 5, 7, 9; cursor then to row 3.
    parser.advance(
        &mut state,
        b"\x1b[22;5H \xf0\x9f\x91\xa8\x1b[22;8H\xf0\x9f\x91\xa9\x1b[22;10H\xf0\x9f\x98\x80\x1b[4;1H",
    );
    state.flush();

    let mut ct = test_term(
        state,
        U16Vec2::new(80, 25),
        glam::Vec2::new(cw, cell_h),
        true,
    );
    let width = 80.0 * cw;
    let _ = layout_glyphs(&mut ct, width);

    // Pi selects the first emoji: redraw it inverse, cursor stays on row 3.
    parser.advance(
        &mut ct.0.state,
        b"\x1b[22;6H\x1b[0;38;2;255;252;240;48;2;16;15;15m\xf0\x9f\x91\xa8\x1b[0m\x1b[4;1H",
    );
    ct.0.state.flush();
    let glyphs = layout_glyphs(&mut ct, width);

    let row_y = 21.0 * cell_h;
    let mut emoji: Vec<_> = glyphs
        .iter()
        .filter(|g| is_color_glyph(g) && (g.pos().y - row_y).abs() < 40.0)
        .map(|g| (g.pos().x, glyph(g).color))
        .collect();
    emoji.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(emoji.len(), 3, "three emojis on the line");
    assert_ne!(
        emoji[0].1, emoji[1].1,
        "the selected man is inverse, the woman is not"
    );
    assert_eq!(
        emoji[1].1, emoji[2].1,
        "the unselected emojis keep the same color (no jitter)"
    );
}
