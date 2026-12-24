// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph fitting tests.

use glam::I16Vec2;

use super::super::fill::{FillScale, GlyphFill, Rect};
use super::super::geom::GlyphGeom;
use super::super::kind::{is_enclosed_alphanumeric, is_nerd_icon};
use super::*;

const CELL_W: f32 = 17.0;
const CELL_H: f32 = 34.0;

/// Returns the uniform scale for a color/bitmap glyph,
/// [`GlyphFit::Contain`] with the emoji inset.
fn emoji_scale(cells: u8, cell: Vec2, slot: U16Vec2) -> f32 {
    GlyphFit::contain(crate::config::EMOJI_CELL_INSET).scale(cells, cell, slot)
}

#[test]
fn nerd_icon_pua_only_excludes_graphics() {
    // Nerd Font icons are private-use: BMP, plane 15, plane 16.
    assert!(is_nerd_icon('\u{F418}')); // git branch
    assert!(is_nerd_icon('\u{E718}')); // nodejs
    assert!(is_nerd_icon('\u{F1E17}')); // rust (supplementary PUA)
    assert!(is_nerd_icon('\u{10FFFD}')); // plane 16 PUA
    // Graphics elements overhang by design and must stay natural.
    assert!(!is_nerd_icon('\u{E0B0}')); // powerline separator
    assert!(!is_nerd_icon('\u{E0D7}')); // powerline range end
    assert!(!is_nerd_icon('\u{2500}')); // box drawing
    assert!(!is_nerd_icon('\u{2588}')); // block element
    // Ordinary text is never an icon.
    assert!(!is_nerd_icon('a'));
    assert!(!is_nerd_icon('\u{1F980}')); // 🦀 emoji (color glyph)
}

#[test]
fn enclosed_alphanumeric_scale_down_boundary() {
    // Only the Enclosed Alphanumerics block is scaled down to fit.
    assert!(is_enclosed_alphanumeric('\u{2460}')); // ①
    assert!(is_enclosed_alphanumeric('\u{2469}')); // ⑩
    assert!(is_enclosed_alphanumeric('\u{24FF}')); // ⓿
    assert!(!is_enclosed_alphanumeric('\u{245F}')); // before the block
    assert!(!is_enclosed_alphanumeric('\u{2500}')); // ─ box drawing
    assert!(!is_enclosed_alphanumeric('a'));
    assert!(!is_enclosed_alphanumeric('\u{3251}')); // ㉑ (Circled Numbers)
}

/// Returns the solid rects of a fill glyph, panics on shade/non-fill.
fn rects(c: char) -> &'static [Rect] {
    match GlyphFill::new(c) {
        GlyphFill::Rects(rects) => rects,
        _ => panic!("{c:?} must be a solid fill"),
    }
}

#[test]
fn fill_glyph_classification_and_rects() {
    // Solid fills, shade dots, and non-fill glyphs.
    core::assert_matches!(GlyphFill::new('\u{2588}'), GlyphFill::Rects(_)); // █ full block
    core::assert_matches!(GlyphFill::new('\u{258C}'), GlyphFill::Rects(_)); // ▌ left half
    core::assert_matches!(GlyphFill::new('\u{2591}'), GlyphFill::Shade); // ░ shade dots
    core::assert_matches!(GlyphFill::new('\u{2592}'), GlyphFill::Shade); // ▒
    core::assert_matches!(GlyphFill::new('\u{2593}'), GlyphFill::Shade); // ▓
    core::assert_matches!(GlyphFill::new('\u{2500}'), GlyphFill::None); // ─ box drawing
    core::assert_matches!(GlyphFill::new('a'), GlyphFill::None);
    // The Geometric Shapes keep their own margins/aspect, not tiling.
    core::assert_matches!(GlyphFill::new('\u{25A0}'), GlyphFill::None); // ■ black square
    core::assert_matches!(GlyphFill::new('\u{25A4}'), GlyphFill::None); // ▤
    core::assert_matches!(GlyphFill::new('\u{25A5}'), GlyphFill::None); // ▥
    core::assert_matches!(GlyphFill::new('\u{25A6}'), GlyphFill::None); // ▦
    core::assert_matches!(GlyphFill::new('\u{25AC}'), GlyphFill::None); // ▬ rectangle
    core::assert_matches!(GlyphFill::new('\u{25AE}'), GlyphFill::None); // ▮ vertical rect
    core::assert_matches!(GlyphFill::new('\u{25A1}'), GlyphFill::None); // □ hollow square

    // Full fills: the whole cell.
    assert_eq!(rects('\u{2588}'), &[(0.0, 0.0, 1.0, 1.0)]);
    // Half fills.
    assert_eq!(rects('\u{258C}'), &[(0.0, 0.0, 0.5, 1.0)]);
}

#[test]
fn block_element_rects_cover_the_full_range() {
    const E: f32 = 0.125;
    const H: f32 = 0.5;
    // The canonical cell-fraction decomposition of every block element,
    // U+2580..U+259F in order; the shades keep their glyph, not rects.
    const RECTS: [&[Rect]; 32] = [
        &[(0.0, 0.0, 1.0, H)],                 // ▀
        &[(0.0, 1.0 - E, 1.0, E)],             // ▁
        &[(0.0, 1.0 - 2.0 * E, 1.0, 2.0 * E)], // ▂
        &[(0.0, 1.0 - 3.0 * E, 1.0, 3.0 * E)], // ▃
        &[(0.0, H, 1.0, H)],                   // ▄
        &[(0.0, 1.0 - 5.0 * E, 1.0, 5.0 * E)], // ▅
        &[(0.0, 1.0 - 6.0 * E, 1.0, 6.0 * E)], // ▆
        &[(0.0, 1.0 - 7.0 * E, 1.0, 7.0 * E)], // ▇
        &[(0.0, 0.0, 1.0, 1.0)],               // █
        &[(0.0, 0.0, 1.0 - E, 1.0)],           // ▉
        &[(0.0, 0.0, 1.0 - 2.0 * E, 1.0)],     // ▊
        &[(0.0, 0.0, 1.0 - 3.0 * E, 1.0)],     // ▋
        &[(0.0, 0.0, H, 1.0)],                 // ▌
        &[(0.0, 0.0, 3.0 * E, 1.0)],           // ▍
        &[(0.0, 0.0, 2.0 * E, 1.0)],           // ▎
        &[(0.0, 0.0, E, 1.0)],                 // ▏
        &[(H, 0.0, H, 1.0)],                   // ▐
        &[],                                   // ░ shade
        &[],                                   // ▒ shade
        &[],                                   // ▓ shade
        &[(0.0, 0.0, 1.0, E)],                 // ▔
        &[(1.0 - E, 0.0, E, 1.0)],             // ▕
        &[(0.0, H, H, H)],                     // ▖
        &[(H, H, H, H)],                       // ▗
        &[(0.0, 0.0, H, H)],                   // ▘
        &[(0.0, 0.0, H, 1.0), (H, H, H, H)],   // ▙
        &[(0.0, 0.0, H, H), (H, H, H, H)],     // ▚
        &[(0.0, 0.0, 1.0, H), (0.0, H, H, H)], // ▛
        &[(0.0, 0.0, 1.0, H), (H, H, H, H)],   // ▜
        &[(H, 0.0, H, H)],                     // ▝
        &[(H, 0.0, H, H), (0.0, H, H, H)],     // ▞
        &[(H, 0.0, H, 1.0), (0.0, H, H, H)],   // ▟
    ];

    for (i, expected) in RECTS.iter().enumerate() {
        let c = char::from_u32(0x2580 + i as u32).expect("valid codepoint");
        if matches!(c, '\u{2591}' | '\u{2592}' | '\u{2593}') {
            core::assert_matches!(GlyphFill::new(c), GlyphFill::Shade, "{c:?}");
        } else {
            assert_eq!(rects(c), *expected, "{c:?}");
        }
    }
    // Outside the block: no fill.
    core::assert_matches!(GlyphFill::new('\u{257F}'), GlyphFill::None);
    core::assert_matches!(GlyphFill::new('\u{25A0}'), GlyphFill::None);
}

#[test]
fn classify_maps_the_class_to_a_mode() {
    let e = GlyphFit::contain(crate::config::EMOJI_CELL_INSET);
    // Emoji: contain + center/center.
    let m = GlyphMode::new(GlyphClass::Emoji, 1);
    assert_eq!(m.fit, e);
    assert_eq!(m.h, HAlign::Center { cells: 1, snap: false });
    assert_eq!(m.v, VAlign::Center);
    // Fill glyph: fill + block/block.
    let m = GlyphMode::new(GlyphClass::Fill, 1);
    assert_eq!(m.fit, GlyphFit::Fill);
    assert_eq!(m.h, HAlign::Block);
    assert_eq!(m.v, VAlign::Block);
    // Icon: scale-down + center/center.
    let m = GlyphMode::new(GlyphClass::Icon, 1);
    assert_eq!(m.fit, GlyphFit::ScaleDown);
    assert_eq!(m.h, HAlign::Center { cells: 1, snap: false });
    assert_eq!(m.v, VAlign::Center);
    // Powerline separator: uniform-height + bearing/center, no skew.
    let m = GlyphMode::new(GlyphClass::Powerline, 1);
    assert_eq!(m.fit, GlyphFit::UniformHeight);
    assert_eq!(m.h, HAlign::Bearing);
    assert_eq!(m.v, VAlign::Center);
    // Combining mark: natural + centered/mark.
    let m = GlyphMode::new(GlyphClass::Mark, 0);
    assert_eq!(m.fit, GlyphFit::None);
    assert_eq!(m.h, HAlign::Center { cells: 1, snap: true });
    assert_eq!(m.v, VAlign::Mark);
    // Shaper-positioned mark: centered + baseline, no manual lift.
    let m = GlyphMode::new(GlyphClass::ShapedMark, 0);
    assert_eq!(m.fit, GlyphFit::None);
    assert_eq!(m.h, HAlign::Center { cells: 1, snap: true });
    assert_eq!(m.v, VAlign::Baseline);
    // Natural narrow glyph: natural + bearing/baseline.
    let m = GlyphMode::new(GlyphClass::Text, 1);
    assert_eq!(m.fit, GlyphFit::None);
    assert_eq!(m.h, HAlign::Bearing);
    assert_eq!(m.v, VAlign::Baseline);
    // Natural wide glyph: natural + bearing/baseline.
    let m = GlyphMode::new(GlyphClass::Wide, 2);
    assert_eq!(m.h, HAlign::Bearing);
    assert_eq!(m.v, VAlign::Baseline);
}

#[test]
fn cjk_punctuation_bears_left_not_centered() {
    // `。`, U+3002 is 2 cells wide, but its ink is a small dot in the
    // bottom-left of the fullwidth em-square: it must keep the font's
    // natural left bearing, not center in the 2-cell span.
    assert_eq!(GlyphClass::new(2, 0, Some('\u{3002}')), GlyphClass::Wide);
    let m = GlyphMode::new(GlyphClass::Wide, 2);
    assert_eq!(m.h, HAlign::Bearing);
    assert_eq!(m.v, VAlign::Baseline);

    // A narrow 8px ink in a 2×17px cell: bearing pins it to the left edge.
    let x = geom(Vec2::ZERO, I16Vec2::ZERO, 1.0, U16Vec2::new(8, 8), None, 0.0)
        .place(HAlign::Bearing, VAlign::Baseline)
        .x;
    assert_eq!(x, 0.0);

    // Contrast: centering the same ink would push it 13px right, into the
    // middle of the two cells.
    let x_center = geom(Vec2::ZERO, I16Vec2::ZERO, 1.0, U16Vec2::new(8, 8), None, 0.0)
        .place(HAlign::Center { cells: 2, snap: false }, VAlign::Baseline)
        .x;
    assert!((x_center - (2.0 * CELL_W - 8.0) / 2.0).abs() < 1e-6, "got {x_center}");
}

#[test]
fn glyph_fit_scale_down_caps_at_one() {
    // `scale-down` = contain capped at 1.0: a narrow icon never upscales,
    // an over-wide one shrinks to the cell width.
    let s = GlyphFit::ScaleDown.scale(1, Vec2::new(CELL_W, CELL_H), U16Vec2::new(10, 10));
    assert_eq!(s, 1.0, "a narrow icon must not upscale");
    let s = GlyphFit::ScaleDown.scale(1, Vec2::new(CELL_W, CELL_H), U16Vec2::new(34, 34));
    assert!((s - CELL_W / 34.0).abs() < 1e-6, "got {s}");
}

#[test]
fn glyph_fit_contain_applies_the_inset() {
    // `contain` shrinks the width fit by the per-side inset so the ink
    // stays off the cell edges, the emoji pad.
    let s = GlyphFit::contain(0.95).scale(1, Vec2::new(CELL_W, CELL_H), U16Vec2::new(32, 32));
    assert!((s - CELL_W * 0.95 / 32.0).abs() < 1e-6, "got {s}");
}

/// Returns the [`GlyphGeom`] with the cell box defaults, used by the origin
/// tests.
fn geom(
    pos: Vec2,
    bearing: I16Vec2,
    scale: f32,
    slot: U16Vec2,
    fill: Option<FillScale>,
    last_base_top: f32,
) -> GlyphGeom {
    GlyphGeom {
        pos,
        baseline: 0.0,
        bearing,
        scale,
        slot,
        cell: Vec2::new(CELL_W, CELL_H),
        fill,
        last_base_top,
    }
}

#[test]
fn glyph_origin_centers_and_bears() {
    // Center in a 1-cell span: the scaled ink gets equal side gaps.
    let x = geom(Vec2::ZERO, I16Vec2::ZERO, 1.0, U16Vec2::new(10, 10), None, 0.0)
        .place(HAlign::Center { cells: 1, snap: false }, VAlign::Baseline)
        .x;
    assert!((x - (CELL_W - 10.0) / 2.0).abs() < 1e-6, "got {x}");
    // Bearing: the natural left bearing.
    let x = geom(Vec2::ZERO, I16Vec2::new(3, 0), 1.0, U16Vec2::new(10, 10), None, 0.0)
        .place(HAlign::Bearing, VAlign::Baseline)
        .x;
    assert_eq!(x, 3.0);
}

#[test]
fn glyph_origin_mark_lifts_above_only() {
    // An above mark, bearing_y < 0 is lifted so its ink bottom sits at
    // the base's top; a below mark stays at its natural bottom.
    let above =
        geom(Vec2::new(0.0, 12.0), I16Vec2::new(0, -8), 1.0, U16Vec2::new(10, 10), None, 4.0)
            .place(HAlign::Center { cells: 1, snap: true }, VAlign::Mark)
            .y;
    // mark_top = 12 - 8 = 4, mark_bottom = 14, lift = 14 - 4 = 10,
    // y = 4 - 10 = -6 -> round(-6) -> max, 0 = 0.
    assert_eq!(above, 0.0);
    let below =
        geom(Vec2::new(0.0, 12.0), I16Vec2::new(0, 2), 1.0, U16Vec2::new(10, 10), None, 4.0)
            .place(HAlign::Center { cells: 1, snap: true }, VAlign::Mark)
            .y;
    // mark_top = 12 + 2 = 14, round, 14 = 14.
    assert_eq!(below, 14.0);
}

#[test]
fn emoji_scale_square_one_cell_fits_width() {
    // A square 1-cell emoji, 32×32 in a 17×34 cell: the width fit wins,
    // so it lands at 0.95× one cell wide.
    let s = emoji_scale(1, Vec2::new(CELL_W, CELL_H), U16Vec2::new(32, 32));
    let w = CELL_W * crate::config::EMOJI_CELL_INSET;
    assert!((s - w / 32.0).abs() < 1e-6, "got {s}");
    assert!((32.0 * s - w).abs() < 1e-4);
    assert!(32.0 * s <= CELL_H);
}

#[test]
fn emoji_scale_wide_two_cell_fits_both_axes() {
    // A wide 2-cell flag, 40×24 in a 34×34 box: the width fit must win,
    // 0.95×34/40, never the old height-fit, 34/24 that would overflow.
    let s = emoji_scale(2, Vec2::new(CELL_W, CELL_H), U16Vec2::new(40, 24));
    let w = 2.0 * CELL_W * crate::config::EMOJI_CELL_INSET;
    assert!((s - w / 40.0).abs() < 1e-6, "got {s}");
    assert!(40.0 * s <= w + 1e-4);
    assert!(24.0 * s <= CELL_H + 1e-4);
}

#[test]
fn emoji_scale_tall_one_cell_fits_height() {
    // A 16×40 glyph in a 17×34 cell: the height fit wins, and a width fit
    // would overflow.
    let s = emoji_scale(1, Vec2::new(CELL_W, CELL_H), U16Vec2::new(16, 40));
    assert!((s - CELL_H / 40.0).abs() < 1e-6, "got {s}");
    assert!(16.0 * s <= CELL_W + 1e-4);
    assert!(40.0 * s <= CELL_H + 1e-4);
}

#[test]
fn emoji_scale_never_upscales_zero_slot() {
    // Degenerate slots must not divide by zero / produce NaN.
    let s = emoji_scale(1, Vec2::new(CELL_W, CELL_H), U16Vec2::ZERO);
    assert!(s.is_finite() && s >= 0.0);
}
