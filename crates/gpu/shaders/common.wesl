// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Uniforms, fragment output, and quad transforms shared by all three pipelines.

// Per-surface glyph blend mode.
struct GlobalsUniform {
    debug: u32,   // reserved for shader diagnostics; currently unused
    mode: u32,    // 0 = masked, 1 = `corrected_mask`
    _pad: vec2f,  // pads `_pad2` to 16-byte alignment
    _pad2: vec4f, // reserved to preserve the 32-byte uniform layout
}

// Per-surface view transform and viewport bounds.
struct ViewUniform {
    matrix: mat4x4f, // logical-to-physical transform (identity when unscaled)
    viewport: vec4f, // (origin_x, origin_y, width, height) in physical px
}

struct FragmentOutput {
    @location(0) color: vec4f,
}

// Maps quad vertex 0..4 to [0, 1] corners for a triangle strip (shared 1-2 diagonal).
fn to_uv(vertex_index: u32) -> vec2f {
    let v = (vertex_index & 3u) ^ 2u;
    return vec2f(f32(v & 1u), f32(v >> 1u));
}

// Promotes a 2D position to a homogeneous point for `mat4x4f` translation.
fn to_vec4(pos: vec2f) -> vec4f {
    return vec4f(pos, 0.0, 1.0);
}

// Maps top-left-origin UVs in [0, 1] to clip-space NDC (Y flipped).
fn uv_to_ndc(uv: vec2f) -> vec2f {
    return uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
}

// Transforms a quad corner from logical px to clip space via `matrix` and
// normalizes by the surface's physical viewport size.
public fn local_to_clip(position: vec2f, matrix: mat4x4f, viewport_size: vec2f) -> vec4f {
    let local = matrix * to_vec4(position);
    let uv = local.xy / viewport_size;
    return to_vec4(uv_to_ndc(uv));
}

// Computes normalized atlas UVs from `uv_packed` (`x | y << 14 | kind << 29`;
// bit 28 unused) and `size_packed` (`w | h << 16`). Field widths must match
// `pack_uv` in `pipeline.rs`.
public fn packed_uv(uv_packed: u32, size_packed: u32, corner: vec2f, tex_size: vec2f) -> vec2f {
    let origin = vec2f(f32(uv_packed & 0x3FFFu), f32((uv_packed >> 14u) & 0x3FFFu));
    let size = vec2f(f32(size_packed & 0xFFFFu), f32(size_packed >> 16u));
    return (origin + corner * size) / tex_size;
}

// Extracts the 3-bit glyph kind stored in bits 29..=31 of `uv_packed`.
public fn packed_kind(uv_packed: u32) -> u32 {
    return uv_packed >> 29u;
}

// Unpacks `0xRRGGBBAA` (R in the MSB) into `(R, G, B, A)`.
// `unpack4x8unorm` reads LSB-first, so swizzle `.wzyx`.
public fn unpack_rgba(color: u32) -> vec4f {
    return unpack4x8unorm(color).wzyx;
}
