// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Vertex pipeline tests.

use super::*;

#[test]
fn build_vertices_splits_paths_into_under_cursor_over() {
    let under = Primitive::solid(0.0, 0.0, 1.0, 1.0, 0x0000_0011);
    let mut cursor = Primitive::solid(0.0, 0.0, 1.0, 1.0, 0x0000_0022);
    cursor.set_page(CURSOR_PAGE);
    let mut over = Primitive::solid(0.0, 0.0, 1.0, 1.0, 0x0000_0033);
    over.set_page(CURSOR_PAGE + 1);

    // Deliberately unsorted: the builder buckets paths by z-order, it no
    // longer relies on the caller pre-sorting by page.
    let prims = [over, cursor, under];

    let mut scratch = VertexScratch::default();
    build_vertices(&prims, &mut scratch);
    assert_eq!(scratch.path_ranges, vec![(0, 1), (1, 1), (2, 1)]);
    let colors: Vec<u32> = scratch.path_vertices.iter().map(|v| v.color).collect();
    assert_eq!(colors, vec![0x0000_0011, 0x0000_0022, 0x0000_0033]);
}

fn glyph(page: u32) -> Primitive {
    Primitive::Glyph(jetfish_primitive::GlyphPrimitive::new(
        Vec2::ZERO,
        Vec2::new(8.0, 16.0),
        0,
        true,
        false,
        0.0,
        8.0,
        glam::U16Vec2::ZERO,
        glam::U16Vec2::ZERO,
        0xffff_ffff,
        jetfish_primitive::GlyphKind::Outline,
        page,
    ))
}

fn solid(page: u32) -> Primitive {
    let mut p = Primitive::solid(0.0, 0.0, 8.0, 16.0, 0xffff_ffff);
    p.set_page(page);
    p
}

fn rounded(page: u32) -> Primitive {
    let mut p = Primitive::rounded(0.0, 0.0, 8.0, 16.0, 0xffff_ffff);
    p.set_page(page);
    p
}

/// Glyphs stay in cell order and carry their atlas layer as `page`, so a
/// single texture-array draw needs no per-page ranges.
#[test]
fn build_vertices_carries_the_atlas_page_as_a_layer() {
    let mut visible = vec![glyph(0), glyph(0), glyph(1), glyph(2)];
    visible.insert(0, solid(0));
    visible.push(rounded(3));

    let mut scratch = VertexScratch::default();
    build_vertices(&visible, &mut scratch);
    assert_eq!(scratch.path_ranges, vec![(0, 1), (1, 0), (1, 1)]);
    assert_eq!(scratch.path_vertices.len(), 2);
    let pages: Vec<u32> = scratch.glyph_vertices.iter().map(|v| v.page).collect();
    assert_eq!(pages, vec![0, 0, 1, 2]);
    assert_eq!(scratch.glyph_vertices.len(), 4);
}

/// Carries the run's color as it is: a green-then-red bar keeps its order
/// without a table or an index to resolve.
#[test]
fn build_vertices_carries_the_color_inline() {
    let green = 0x6666_800a;
    let red = 0x9a2e_2e99;
    let tint = |color: u32| {
        let mut g = glyph(0);
        if let Some(gl) = g.glyph_mut() {
            gl.color = color;
        }
        g
    };

    let mut scratch = VertexScratch::default();
    build_vertices(&[tint(green), tint(red), tint(red)], &mut scratch);
    // Straight `0xRRGGBBAA`; the shader's `unpack_rgba` reverses it.
    let fg: Vec<u32> = scratch.glyph_vertices.iter().map(|v| v.fg).collect();
    assert_eq!(fg, vec![green, red, red]);
    assert_eq!(scratch.glyph_vertices[0].bg, 0);
}

/// Each pipeline's vertex is only as wide as its shader needs.
#[test]
fn vertex_structs_are_pipeline_sized() {
    use super::{GlyphVertex, ImageVertex, PathVertex};
    assert_eq!(size_of::<GlyphVertex>(), 36, "glyph vertex");
    assert_eq!(size_of::<PathVertex>(), 24, "path vertex");
    assert_eq!(size_of::<ImageVertex>(), 24, "image vertex");
}

/// Round-trips the 14-bit texture origin and the 3-bit kind.
#[test]
fn pack_uv_round_trips_origin_and_kind() {
    for (x, y, kind) in [(0, 0, 0), (2048, 1024, 1), (16383, 1, 2)] {
        let packed = pack_uv(x, y, kind);
        assert_eq!(packed & 0x3fff, x, "atlas_x");
        assert_eq!((packed >> 14) & 0x3fff, y, "atlas_y");
        assert_eq!(packed >> 29, kind, "kind");
    }
}

/// Supplies exactly the `@location`s each shader reads, since a missing
/// or extra one only fails at pipeline creation on a real device.
#[test]
fn vertex_layouts_match_the_shader_inputs() {
    fn shader_locations(source: &str) -> Vec<u32> {
        let block = &source[source.find("struct VertexInput").unwrap()..];
        let block = &block[..block.find('}').unwrap()];
        let mut found: Vec<u32> = block
            .split("@location(")
            .skip(1)
            .filter_map(|rest| rest[..rest.find(')').unwrap()].parse().ok())
            .collect();
        found.sort_unstable();
        found
    }

    for (label, source, layout) in [
        ("glyph", include_str!(concat!(env!("OUT_DIR"), "/glyph.wgsl")), glyph_buffer_layout()),
        ("path", include_str!(concat!(env!("OUT_DIR"), "/path.wgsl")), path_buffer_layout()),
        ("image", include_str!(concat!(env!("OUT_DIR"), "/image.wgsl")), image_buffer_layout()),
    ] {
        let mut have: Vec<u32> = layout.attributes.iter().map(|a| a.shader_location).collect();
        have.sort_unstable();
        assert_eq!(
            shader_locations(source),
            have,
            "{label}: shader inputs must match the vertex layout"
        );
    }
}
