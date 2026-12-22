// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Surface rendering tests.

use glam::U16Vec2;
use jetfish_primitive::{GlyphKind, GlyphPrimitive};

use super::glyphs::counter_shift_ui;
use super::*;

/// A one-glyph row at the given grid y, one full cell, 16 px tall.
fn glyph_at(y: f32) -> Primitive {
    let mut p = Primitive::Glyph(GlyphPrimitive::new(
        Vec2::new(0.0, y),
        Vec2::new(8.0, 16.0),
        0,
        true,
        false,
        0.0,
        8.0,
        U16Vec2::ZERO,
        U16Vec2::ZERO,
        0xffff_ffff,
        GlyphKind::Outline,
        0,
    ));
    if let Some(g) = p.glyph_mut() {
        g.cells = 1;
    }
    p
}

/// A glyph at `y` with the given cell span, 0 for a mark.
fn glyph_cells(y: f32, cells: u8) -> Primitive {
    let mut p = glyph_at(y);
    if let Some(g) = p.glyph_mut() {
        g.cells = cells;
    }
    p
}

/// A 0-cell mark follows its base glyph's boundary, not its own quad: when the
/// base consonant is on-screen, the mark is kept even if it overhangs the
/// viewport edge, the Khmer `ំ` above-vowel and `ុ` below-vowel.
#[test]
fn a_zero_cell_mark_is_clipped_by_its_base_not_its_own_quad() {
    let mut surface = SurfaceRender::create([0.0; 4]);
    let inner = Vec2::new(80.0, 33.0);

    // The base consonant (cells = 1) sits on-screen at y 10..26; the marks
    // (cells = 0) overhang the top and the bottom.
    let base = glyph_cells(10.0, 1);
    let above = glyph_cells(-2.0, 0);
    let below = glyph_cells(34.0, 0);

    let glyphs = vec![base, above, below];
    surface.clip_glyphs(&glyphs, 0.0, Vec2::ZERO, 1.0, inner);

    // All three survive; the marks keep their overhanging y instead of being
    // clipped to y=0 or dropped past the bottom.
    let ys: Vec<f32> = surface.visible_scratch.iter().map(|p| p.pos().y).collect();
    assert_eq!(ys, vec![10.0, -2.0, 34.0]);
}

/// A 0-cell mark whose base is off-screen is dropped with its base, not kept
/// by its own position.
#[test]
fn a_zero_cell_mark_is_dropped_with_an_off_screen_base() {
    let mut surface = SurfaceRender::create([0.0; 4]);
    let inner = Vec2::new(80.0, 33.0);

    // The base sits fully below the viewport; its mark would be on-screen by
    // its own quad but must still be dropped with the base.
    let base = glyph_cells(40.0, 1);
    let mark = glyph_cells(10.0, 0);

    let glyphs = vec![base, mark];
    surface.clip_glyphs(&glyphs, 0.0, Vec2::ZERO, 1.0, inner);

    assert!(surface.visible_scratch.is_empty(), "base and its mark must both drop");
}

/// A sub-cell scroll must invalidate the clip -> build cache even when the
/// glyph content is pointer-identical, nothing reshaped. Without this the
/// cached vertices keep the stale `y_shift`.
#[test]
fn clip_cache_is_invalidated_by_a_sub_cell_scroll() {
    let glyphs = Arc::new(vec![glyph_at(0.0)]);
    let cache = ClipCache {
        glyphs: Arc::clone(&glyphs),
        y_shift: 0.0,
        vscale: 1.0,
        pad: Vec2::ZERO,
        inner: Vec2::new(80.0, 64.0),
        ui: Vec::new(),
    };
    assert!(cache.matches(&glyphs, 0.0, 1.0, Vec2::ZERO, Vec2::new(80.0, 64.0), &[]));
    assert!(!cache.matches(&glyphs, 4.0, 1.0, Vec2::ZERO, Vec2::new(80.0, 64.0), &[]));
}

/// A sub-cell, fractional scroll must re-offset *every* row, not just the
/// rows whose content changed. With the scroll folded into the view matrix,
/// the vertex data stays in grid coords on every row, and the matrix carries
/// the `y_shift`, so no row can keep a stale offset.
#[test]
fn clip_and_build_keep_y_shift_out_of_the_vertices() {
    let mut surface = SurfaceRender::create([0.0; 4]);
    let inner = Vec2::new(80.0, 64.0); // four rows visible, no culling

    // Frame 1: no scroll. Three rows at y = 0, 16, 32.
    let glyphs = vec![glyph_at(0.0), glyph_at(16.0), glyph_at(32.0)];
    surface.clip_glyphs(&glyphs, 0.0, Vec2::ZERO, 1.0, inner);
    build_vertices(&surface.visible_scratch, &mut surface.vertex_scratch);
    let ys: Vec<f32> = surface.vertex_scratch.glyph_vertices.iter().map(|v| v.pos.y).collect();
    assert_eq!(ys, vec![0.0, 16.0, 32.0]);

    // Frame 2: only the bottom row changed, and the viewport scrolled down
    // by a sub-cell amount, y_shift is 4.0. The vertices stay at their grid
    // rows; the 4.0 offset now lives in the view matrix, not the vertices.
    let mut next = glyphs.clone();
    if let Some(last) = next.last_mut() {
        last.set_size(Vec2::new(9.0, 16.0));
    }
    surface.clip_glyphs(&next, 4.0, Vec2::ZERO, 1.0, inner);
    build_vertices(&surface.visible_scratch, &mut surface.vertex_scratch);
    let ys: Vec<f32> = surface.vertex_scratch.glyph_vertices.iter().map(|v| v.pos.y).collect();
    assert_eq!(ys, vec![0.0, 16.0, 32.0]);
}

/// The overlay UI (scrollbar thumb, split lines) must not scroll with the
/// content: the view matrix translates every vertex by `y_shift`, so the UI
/// is counter-shifted by the same amount to stay fixed. This is the fix for
/// the thumb overflowing the viewport's bottom after a resize glued the
/// content down by the sub-cell remainder.
#[test]
fn overlay_ui_is_counter_shifted_out_of_the_content_scroll() {
    let mut ui = vec![Primitive::solid(0.0, 10.0, 6.0, 20.0, 0xffff_ffff)];
    counter_shift_ui(&mut ui, 32.0);
    assert_eq!(ui[0].pos().y, -22.0);

    // A zero shift leaves the UI untouched.
    let mut ui = vec![Primitive::solid(0.0, 10.0, 6.0, 20.0, 0xffff_ffff)];
    counter_shift_ui(&mut ui, 0.0);
    assert_eq!(ui[0].pos().y, 10.0);
}
