// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Sixel, kitty, and iTerm2 image decoding and erase.

use vtty::Parser;

use super::*;

#[test]
fn sixel_decodes_simple_image() {
    // `#0;2;100;0;0` defines color 0 as red (100% r), then `~` (0x7e)
    // draws all 6 vertical pixels → a 1×6 red line.
    let (mut s, mut p) = fresh(80);
    p.advance(&mut s, b"\x1bPq#0;2;100;0;0~\x1b\\");
    let Some(img) = s.image() else {
        panic!("sixel not decoded");
    };
    assert_eq!(img.kind, jetfish_image::ImageKind::Sixel);
    assert_eq!(img.size, UVec2::new(1, 6));
    assert_eq!(img.pixels.len(), 24); // 1×6 RGBA
    for px in img.pixels.chunks(4) {
        assert_eq!(px, [255, 0, 0, 255]); // red, opaque
    }
}

#[test]
fn sixel_erased_by_printing_over_it() {
    // Sixel images live in the cell grid: printing over their cells erases
    // them (yazi clears the preview by writing spaces over the old image).
    let (mut s, mut p) = fresh(80);
    p.advance(&mut s, b"\x1bPq#0;2;100;0;0~\x1b\\");
    assert!(s.image().is_some(), "sixel must be placed");
    // A space at the image's anchor cell overwrites it → the image is gone.
    p.advance(&mut s, b" ");
    s.flush();
    assert!(s.image().is_none(), "printing over the sixel must erase it");
}

#[test]
fn kitty_keyboard_push_pop() {
    let s = parse(b"\x1b[>5u\x1b[>7u\x1b[<1u", 80);
    assert_eq!(s.keyboard_flags(), 5);
    // Query reports the current flags.
    let s = parse(b"\x1b[>5u\x1b[?u", 80);
    assert_eq!(s.shared.pending_reply.as_deref(), Some(&b"\x1b[?5u"[..]));
}

#[test]
fn kitty_keyboard_progressive_enhancement_set() {
    // fish sends `CSI =5u` (enable) and `CSI =0u` (disable).
    let s = parse(b"\x1b[=5u", 80);
    assert_eq!(s.keyboard_flags(), 5);
    let s = parse(b"\x1b[=5u\x1b[=0u", 80);
    assert_eq!(s.keyboard_flags(), 0);
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_image_in_alt_screen_anchors_to_cursor() {
    let (mut s, mut p) = fresh(80);
    p.advance(&mut s, b"\x1b[?1049h");
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    let seq = format!("\x1b_Ga=T,f=100,s=2,v=2;{}\x1b\\", b64);
    p.advance(&mut s, seq.as_bytes());
    let img = s.image().expect("kitty image not decoded");
    println!(
        "img=({},{}) cursor=({},{}) viewport_start={}",
        img.anchor.x,
        img.anchor.y,
        s.cursor.x,
        s.cursor.y,
        s.viewport_start()
    );
    assert_eq!(img.anchor.y, s.cursor.y);
    assert_eq!(img.anchor.x, s.cursor.x);
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_upload_cache_survives_erase_display() {
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    // Transmit (a=T, id 1): caches + displays.
    p.advance(
        &mut s,
        format!("\x1b_Ga=T,i=1,f=100,s=2,v=2;{}\x1b\\", b64).as_bytes(),
    );
    assert!(s.image().is_some());
    // ED2 clears the display but must not clear the upload cache.
    p.advance(&mut s, b"\x1b[2J");
    assert!(s.image().is_none(), "ED clears the displayed image");
    // a=p re-places from the surviving cache.
    p.advance(&mut s, b"\x1b_Ga=p,i=1\x1b\\");
    assert!(s.image().is_some(), "upload cache must survive ED");
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_images_cleared_on_alt_exit_cache_survives() {
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    // 1049 clears the alt text on entry but keeps it across exit; the
    // displayed images, however, are dropped on exit.
    p.advance(&mut s, b"\x1b[?1049h");
    for id in 1..=5 {
        p.advance(
            &mut s,
            format!("\x1b_Ga=T,i={id},f=100,s=2,v=2;{b64}\x1b\\").as_bytes(),
        );
    }
    assert_eq!(s.0.alt.buf().images().count(), 5, "alt displays 5 images");

    // Exiting drops the displayed images, but the shared upload cache
    // survives for an `a=p` re-place.
    p.advance(&mut s, b"\x1b[?1049l");
    assert_eq!(
        s.0.alt.buf().images().count(),
        0,
        "alt exit clears displayed images"
    );
    p.advance(&mut s, b"\x1b_Ga=p,i=3\x1b\\");
    assert!(s.image().is_some(), "upload cache survives alt exit");
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_delete_clears_displayed_image() {
    // yazi clears a kitty-graphics preview with an explicit `a=d` (delete),
    // not by printing over it: `d=A` clears all, `d=i` deletes one id.
    let (mut s, mut p) = fresh(80);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    let seq = format!("\x1b_Ga=T,i=1,f=100,s=2,v=2;{}\x1b\\", b64);
    // a=d, d=A clears the displayed image.
    p.advance(&mut s, seq.as_bytes());
    assert!(s.image().is_some(), "a=T must display the image");
    p.advance(&mut s, b"\x1b_Ga=d,d=A\x1b\\");
    assert!(s.image().is_none(), "a=d,d=A must clear the image");
    // a=d, d=i deletes by image id.
    p.advance(&mut s, seq.as_bytes());
    assert!(s.image().is_some());
    p.advance(&mut s, b"\x1b_Ga=d,d=i,i=1\x1b\\");
    assert!(s.image().is_none(), "a=d,d=i must delete the image id");
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_multiple_placements_share_image_id() {
    // KgpOld places a transmitted image cell-by-cell: many `a=p` with the
    // same `i` but different `p`/source rects. Each placement must be stored
    // separately (keyed by `p`), not overwrite the previous one.
    let (mut s, mut p) = fresh(80);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    // Transmit a 2×2 image as id 1 (no display).
    p.advance(
        &mut s,
        format!("\x1b_Ga=t,i=1,f=100,s=2,v=2;{}\x1b\\", b64).as_bytes(),
    );
    assert!(s.image().is_none(), "a=t transmits without displaying");
    // Two placements of the same image id, distinct placement ids.
    p.advance(&mut s, b"\x1b_Ga=p,i=1,p=1,c=1,r=1,C=1\x1b\\");
    p.advance(&mut s, b"\x1b_Ga=p,i=1,p=2,c=1,r=1,C=1\x1b\\");
    assert_eq!(
        s.buf.images.len(),
        2,
        "each a=p placement must be stored separately"
    );
    assert!(s.buf.images.contains_key(&1));
    assert!(s.buf.images.contains_key(&2));
    // Deleting one placement (`a=d,d=i` with `p=`) removes only that cell.
    p.advance(&mut s, b"\x1b_Ga=d,d=i,i=1,p=1\x1b\\");
    assert_eq!(
        s.buf.images.len(),
        1,
        "a=d,d=i,p= must delete only that placement"
    );
    assert!(s.buf.images.contains_key(&2));
    assert!(!s.buf.images.contains_key(&1));
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_graphics_decodes_png() {
    // Modern kitty graphics (APC `_G`, `a=T`) with a real 2×2 RGBA png;
    // the shared ImageParsers decode it straight to RGBA.
    let (mut s, mut p) = fresh(80);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    let seq = format!("\x1b_Ga=T,f=100,s=2,v=2;{}\x1b\\", b64);
    p.advance(&mut s, seq.as_bytes());
    let Some(img) = s.image() else {
        panic!("kitty image not decoded");
    };
    assert_eq!(img.kind, jetfish_image::ImageKind::Kitty);
    assert_eq!(img.size, UVec2::new(2, 2));
    assert_eq!(&img.pixels[0..4], &[255, 0, 0, 255]); // red
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_graphics_reassembles_chunks() {
    // Chunked transmission (kitty `m=` flag): the first chunk carries the
    // header and `m=1`, the final chunk `m=0`; the base64 is concatenated
    // before decoding (jcode chunks at 4096 bytes, any >~3 KB image).
    let (mut s, mut p) = fresh(80);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    let mid = b64.len() / 2;
    let seq = format!(
        "\x1b_Ga=T,f=100,s=2,v=2,m=1;{}\x1b\\\x1b_Gm=0;{}\x1b\\",
        &b64[..mid],
        &b64[mid..],
    );
    p.advance(&mut s, seq.as_bytes());
    let Some(img) = s.image() else {
        panic!("chunked kitty image not decoded");
    };
    assert_eq!(img.size, UVec2::new(2, 2));
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_u1_placeholder_blanks_its_cells() {
    // yazi's KGP driver writes a `U+10EEEE` grid whose fg encodes the image
    // id and underline color the placement id. Materializing the image must
    // consume the placeholder cells: the grid's SGR background and the
    // U+10EEEE tofu glyph must not render as quads behind the image.
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    // Transmit a 2×2 image into virtual placement id 7 (2×1 cell box).
    p.advance(
        &mut s,
        format!(
            "\x1b_Ga=T,C=1,U=1,f=100,s=2,v=2,i=1,p=7,c=2,r=1;{}\x1b\\",
            b64
        )
        .as_bytes(),
    );
    assert!(s.image().is_none(), "U=1 transmits without displaying");
    // The first placeholder cell: fg = image id 1, underline = placement id
    // 7, plus two combining diacritics (the row/column tags).
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\x1b[58;2;0;0;7m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    let Some(img) = s.image() else {
        panic!("placeholder must materialize the image");
    };
    assert_eq!(img.id, 1);
    assert_eq!(img.anchor.x, 0);
    assert_eq!(img.anchor.y, 0);
    assert_eq!(img.cell_size, UVec2::new(2, 1));
    // The consumed cell is a blank space with default attrs (no tofu glyph,
    // no SGR background), not the U+10EEEE placeholder text.
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.cells[0].ch(), ' ');
    assert_eq!(
        cells.cells[0].style_id(),
        0,
        "placeholder cell must be blanked"
    );
    // A second placeholder cell (the image is already placed) is also blanked
    // and still advances the cursor one cell.
    p.advance(&mut s, "\u{10EEEE}\u{30D}\u{30E}".as_bytes());
    s.flush();
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.cells[1].ch(), ' ');
    assert_eq!(
        cells.cells[1].style_id(),
        0,
        "second placeholder cell must be blanked"
    );
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_u1_delete_clears_by_image_id() {
    // snacks.nvim sends `a=d,d=i,p=1,i=<image>` where `p=1` is its internal
    // placement table index, not the `U=1` placement id. `d=i` deletes by
    // image id, so the `U=1` materialized image (keyed by `i=`) must be
    // removed even when the `p=` doesn't match.
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    p.advance(
        &mut s,
        format!(
            "\x1b_Ga=T,C=1,U=1,f=100,s=2,v=2,i=1,p=11,c=2,r=1;{}\x1b\\",
            b64
        )
        .as_bytes(),
    );
    // The placeholder materializes the image (keyed by image id 1).
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\x1b[58;2;0;0;11m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    assert_eq!(s.buf.images.len(), 1);
    assert!(s.buf.images.contains_key(&1), "U=1 is keyed by image id");
    // snacks' delete carries `p=1` (its table index), not `p=11`. `d=i` must
    // still delete the image by its `i=` id.
    p.advance(&mut s, b"\x1b_Ga=d,d=i,i=1,p=1\x1b\\");
    assert!(s.buf.images.is_empty(), "a=d,d=i must delete the U=1 image");
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_u1_replace_rescales_in_place() {
    // A window resize re-sends `a=p,U=1` with a new `c`/`r` box and a new
    // cursor, but the image data is unchanged. The already-placed image must
    // re-anchor and re-scale in place (no pixel re-decode).
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    p.advance(
        &mut s,
        format!(
            "\x1b_Ga=T,C=1,U=1,f=100,s=2,v=2,i=1,p=11,c=2,r=1;{}\x1b\\",
            b64
        )
        .as_bytes(),
    );
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\x1b[58;2;0;0;11m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    assert_eq!(s.buf.images[&1].cell_size, UVec2::new(2, 1));
    assert_eq!(s.buf.images[&1].anchor, USizeVec2::new(0, 0));
    // Move the cursor and re-place with a new box (resize).
    p.advance(&mut s, b"\x1b[4;3H");
    p.advance(&mut s, b"\x1b_Ga=p,U=1,p=22,i=1,c=4,r=2,C=1\x1b\\");
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\x1b[58;2;0;0;22m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    assert_eq!(
        s.buf.images.len(),
        1,
        "the re-place updates the existing image, not a new one"
    );
    assert_eq!(s.buf.images[&1].cell_size, UVec2::new(4, 2));
    assert_eq!(
        s.buf.images[&1].anchor,
        USizeVec2::new(0, 0),
        "the anchor (full-text line) must not move on a re-scale"
    );
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_u1_latest_placement_wins_on_resize() {
    // snacks re-sends `a=p,U=1` with a new placement id and `c`/`r` on every
    // resize frame and never emits SGR 58 (the placement id decodes to 0).
    // The image-id fallback must resolve the latest box, not an older
    // accumulated placement.
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    p.advance(
        &mut s,
        format!(
            "\x1b_Ga=T,C=1,U=1,f=100,s=2,v=2,i=1,p=11,c=2,r=1;{}\x1b\\",
            b64
        )
        .as_bytes(),
    );
    // No SGR 58: the placement id is 0 and resolves by image id.
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    assert_eq!(s.buf.images[&1].cell_size, UVec2::new(2, 1));
    // Two more `a=p` frames accumulate placements p=22 (4x2) then p=33 (3x1)
    // without a delete in between.
    p.advance(&mut s, b"\x1b_Ga=p,U=1,p=22,i=1,c=4,r=2,C=1\x1b\\");
    p.advance(&mut s, b"\x1b_Ga=p,U=1,p=33,i=1,c=3,r=1,C=1\x1b\\");
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    assert_eq!(
        s.buf.images[&1].cell_size,
        UVec2::new(3, 1),
        "the fallback must resolve the LATEST a=p box"
    );
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_u1_di_keeps_cache_for_replace() {
    // snacks re-places an image without re-transmitting `t=f`: `a=d,d=i`
    // (lowercase) must delete the placement but keep the upload cache, so the
    // navigate-back `a=p,U=1` + placeholder grid re-materializes the image.
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    let b64 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEklEQVR4nGP4z8DwHwyBNBgAAEnICff5q7YNAAAAAElFTkSuQmCC";
    // Transmit id 1 and store a U=1 virtual placement (p=11).
    p.advance(
        &mut s,
        format!(
            "\x1b_Ga=T,C=1,U=1,f=100,s=2,v=2,i=1,p=11,c=2,r=1;{}\x1b\\",
            b64
        )
        .as_bytes(),
    );
    // The first placeholder materializes the image (keyed by image id 1).
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\x1b[58;2;0;0;11m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    assert_eq!(s.buf.images.len(), 1);
    // Delete the placement (lowercase `i`): the display clears but the
    // upload cache must stay.
    p.advance(&mut s, b"\x1b_Ga=d,d=i,i=1\x1b\\");
    assert!(s.buf.images.is_empty(), "d=i clears the display");
    // Re-place under a new placement id without re-transmitting: the cache
    // still holds the image, so the grid re-materializes.
    p.advance(&mut s, b"\x1b_Ga=p,U=1,p=34,i=1,c=2,r=1,C=1\x1b\\");
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\x1b[58;2;0;0;34m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    assert_eq!(
        s.buf.images.len(),
        1,
        "d=i (lowercase) must retain the upload cache"
    );
    assert!(s.buf.images.contains_key(&1));
}

#[test]
#[cfg(feature = "kitty")]
fn kitty_u1_placeholder_blanks_without_image() {
    // snacks draws the U=1 placeholder grid even when the image's `t=f`
    // conversion failed (the `# Image Conversion Failed` row). The cell must
    // still be blanked: the U+10EEEE tofu glyph must never render, but the
    // cell's background is kept (a transparent image blends against it).
    let (mut s, mut p) = fresh(80);
    s.set_rows(24);
    // No transmit: the image id 1 is unknown.
    p.advance(
        &mut s,
        "\x1b[38;2;0;0;1m\x1b[48;2;230;228;217m\u{10EEEE}\u{305}\u{30D}".as_bytes(),
    );
    s.flush();
    let cells = s.visible_cells_at(0);
    assert_eq!(cells.cells[0].ch(), ' ', "placeholder cell must be blank");
    assert!(
        cells.cells[0].style_id() != 0,
        "the preview's background must be kept (not reset to default)"
    );
    assert!(s.buf.images.is_empty(), "no image should be placed");
}

#[test]
fn fixture_kitty_keyboard_push_pop() {
    let push =
        include_bytes!("../../../../assets/fixtures/cell/tui-protocols/kitty-keyboard-push.stdout");
    let pop =
        include_bytes!("../../../../assets/fixtures/cell/tui-protocols/kitty-keyboard-pop.stdout");
    let mut s = CellScreen::new(Grid::new(80, 0));
    let mut p = Parser::new();
    p.advance(&mut s, push);
    assert_eq!(s.keyboard_flags(), 1, "kitty keyboard push flag");
    p.advance(&mut s, pop);
    assert_eq!(s.keyboard_flags(), 0, "kitty keyboard pop restores flags");
}

#[test]
#[cfg(feature = "kitty")]
fn fixture_gitoui_kitty_upload_decodes() {
    let bytes =
        include_bytes!("../../../../assets/fixtures/cell/tui-protocols/gitoui-kitty-upload.stdout");
    let (mut s, mut p) = fresh(80);
    p.advance(&mut s, bytes);
    let img = s.image().expect("gitoui kitty upload must decode");
    assert_eq!(img.kind, jetfish_image::ImageKind::Kitty);
    assert_eq!(img.size, UVec2::new(2, 2));
}

#[test]
#[cfg(feature = "kitty")]
fn fixture_gitoui_kitty_crop_decodes() {
    let bytes =
        include_bytes!("../../../../assets/fixtures/cell/tui-protocols/gitoui-kitty-crop.stdout");
    let (mut s, mut p) = fresh(80);
    p.advance(&mut s, bytes);
    let img = s.image().expect("gitoui kitty crop must decode");
    assert_eq!(img.kind, jetfish_image::ImageKind::Kitty);
}
