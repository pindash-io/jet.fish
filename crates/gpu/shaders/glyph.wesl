// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Atlas-backed glyph pipeline (one `texture_2d_array` layer per page).
//
// Mask and outline glyphs sample atlas alpha and blend directly in sRGB space,
// matching traditional terminal blending. Color and bitmap glyphs pass RGBA
// straight through.

import super::common::{GlobalsUniform, ViewUniform, FragmentOutput};
import super::common::{to_uv, local_to_clip, packed_uv, packed_kind, unpack_rgba};
import super::color::{corrected_mask, COMPENSATION_STRENGTH};

@group(0) @binding(0) var<uniform> globals: GlobalsUniform;
@group(0) @binding(1) var<uniform> view: ViewUniform;
@group(1) @binding(0) var atlas: texture_2d_array<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;

struct VertexInput {
    @builtin(vertex_index) vertex_idx: u32,
    @location(0) pos: vec2f,
    @location(1) size: vec2f,
    @location(2) fg: u32,
    @location(3) bg: u32,
    @location(4) uv_packed: u32, // atlas_x | (atlas_y << 14) | (kind << 29)
    @location(5) atlas_size_packed: u32, // atlas_w | (atlas_h << 16)
    @location(6) page: u32, // the atlas array layer
}

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) fg: vec4f,   // per glyph, not per corner
    @location(2) @interpolate(flat) bg: vec4f,
    @location(3) @interpolate(flat) kind: u32,
    @location(4) @interpolate(flat) page: u32,
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var corner = to_uv(in.vertex_idx);
    let position = local_to_clip(in.pos + corner * in.size, view.matrix, view.viewport.zw);
    let uv = packed_uv(
        in.uv_packed,
        in.atlas_size_packed,
        corner,
        vec2f(textureDimensions(atlas).xy),
    );

    return VertexOutput(
        position,
        uv,
        unpack_rgba(in.fg),
        unpack_rgba(in.bg),
        packed_kind(in.uv_packed),
        in.page,
    );
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    // Mask or outline glyph (alpha coverage in `.a`). The `Rgba8Unorm` target
    // blends in sRGB space; `corrected_mask` applies light coverage
    // compensation before the foreground alpha is scaled.
    if in.kind == 0u {
        let coverage = textureSample(atlas, atlas_sampler, in.uv, i32(in.page)).a;
        var mask = coverage;
        if globals.mode == 1u {
            mask = corrected_mask(coverage, in.fg.rgb, in.bg.rgb, COMPENSATION_STRENGTH);
        }
        return FragmentOutput(vec4f(in.fg.rgb, in.fg.a * mask));
    }

    // Color or bitmap glyph: straight-alpha RGBA passthrough.
    let tex = textureSample(atlas, atlas_sampler, in.uv, i32(in.page));
    return FragmentOutput(vec4f(tex.rgb, tex.a));
}
