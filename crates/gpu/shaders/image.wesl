// Image pipeline (Sixel / kitty / iTerm2)
// Separate pipeline: images sample a dedicated RGBA8 texture and render 1:1
// in device pixels, independent of the glyph atlas.

import super::common::{View, FragmentOutput};
import super::common::{quad_corner, quad_ndc, packed_uv};

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var images: texture_2d<f32>;
@group(1) @binding(1) var images_sampler: sampler;

struct VertexInput {
    @builtin(vertex_index) vertex_idx: u32,
    @location(0) pos: vec2f,
    @location(1) size: vec2f,
    @location(2) uv_packed: u32, // u | (v << 14)
    @location(3) uv_size_packed: u32, // w | (h << 16)
}

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let corner = quad_corner(in.vertex_idx);
    let ndc = quad_ndc(in.pos, in.size, corner, view);
    let uv = packed_uv(
        in.uv_packed,
        in.uv_size_packed,
        corner,
        vec2f(textureDimensions(images)),
    );

    return VertexOutput(vec4f(ndc, 0.0, 1.0), uv);
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    let tex = textureSample(images, images_sampler, in.uv);
    return FragmentOutput(vec4f(tex.rgb, tex.a));
}
