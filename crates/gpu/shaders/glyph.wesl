// Glyph pipeline: atlas-backed text (mask/outline + color/bitmap)
// One draw call per atlas page. Mask glyphs sample the atlas alpha channel
// and apply gamma-corrected alpha; color glyphs pass the atlas RGBA through.

import super::common::{View, FragmentOutput};
import super::common::{quad_corner, quad_ndc, packed_uv, packed_kind};
import super::color::{correct_alpha, enhance_alpha};

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

struct VertexInput {
    @builtin(vertex_index) vertex_idx: u32,
    @location(0) pos: vec2f,
    @location(1) size: vec2f,
    @location(2) fg: u32,
    @location(3) bg: u32,
    @location(4) uv_packed: u32, // atlas_x | (atlas_y << 14) | (kind << 29)
    @location(5) atlas_size_packed: u32, // atlas_w | (atlas_h << 16)
}

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) fg: vec4f,
    @location(2) @interpolate(flat) bg: vec4f,
    @location(3) @interpolate(flat) kind: u32,
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let corner = quad_corner(in.vertex_idx);
    let ndc = quad_ndc(in.pos, in.size, corner, view);
    let uv = packed_uv(
        in.uv_packed,
        in.atlas_size_packed,
        corner,
        vec2f(textureDimensions(atlas)),
    );

    return VertexOutput(
        vec4f(ndc, 0.0, 1.0),
        uv,
        unpack4x8unorm(in.fg),
        unpack4x8unorm(in.bg),
        packed_kind(in.uv_packed),
    );
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    // Per-glyph bg for the alpha formula (matches the cell-bg rect).
    let bg = select(view.bg, in.bg, in.bg.a > 0.0);

    // Mask / outline glyph (greyscale atlas)
    if in.kind == 0u {
        let coverage = textureSample(atlas, atlas_sampler, in.uv).a;
        var corrected: f32;
        if view.render_mode == 0u {
            corrected = correct_alpha(coverage, in.fg.rgb, bg.rgb);
        } else {
            corrected = enhance_alpha(coverage, in.fg.rgb, view.gamma.w, view.gamma);
        }
        // Straight alpha: transparent outside the glyph shape.
        return FragmentOutput(vec4f(in.fg.rgb, corrected * in.fg.a));
    }

    // Color / bitmap glyph (RGBA straight alpha)
    let tex = textureSample(atlas, atlas_sampler, in.uv);
    return FragmentOutput(vec4f(tex.rgb, tex.a));
}
