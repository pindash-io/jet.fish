// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Image placement pipeline (Sixel, Kitty, and iTerm2 protocols).
//
// Kept separate from the glyph pipeline: placements sample standalone
// RGBA8 textures at 1:1 device-pixel scale.

import super::common::{GlobalsUniform, ViewUniform, FragmentOutput};
import super::common::{to_uv, local_to_clip, packed_uv};

@group(0) @binding(0) var<uniform> globals: GlobalsUniform;
@group(0) @binding(1) var<uniform> view: ViewUniform;
@group(1) @binding(0) var images: texture_2d<f32>;
@group(1) @binding(1) var images_sampler: sampler;

struct VertexInput {
    @builtin(vertex_index) vertex_idx: u32,
    @location(0) pos: vec2f,
    @location(1) size: vec2f,
    @location(2) uv_packed: u32,      // source x | (y << 14) in texels
    @location(3) uv_size_packed: u32, // source w | (h << 16) in texels
}

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var corner = to_uv(in.vertex_idx);
    let position = local_to_clip(in.pos + corner * in.size, view.matrix, view.viewport.zw);
    let uv = packed_uv(
        in.uv_packed,
        in.uv_size_packed,
        corner,
        vec2f(textureDimensions(images)),
    );

    return VertexOutput(position, uv);
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    let tex = textureSample(images, images_sampler, in.uv);
    return FragmentOutput(vec4f(tex.rgb, tex.a));
}
