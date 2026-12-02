// Path pipeline: vector shapes (rect / rounded / curly underline)
// No atlas: solid rectangles (cell backgrounds, cursor, selection, split
// lines, underlines/strikethrough), rounded SDF shapes (scrollbar thumb),
// and the curly-underline sine wave are all pure math.
// kind 0 = rect/line, 1 = rounded shape, 2 = curly underline.

import super::common::{View, FragmentOutput};
import super::common::{quad_corner, quad_ndc};

@group(0) @binding(0) var<uniform> view: View;

struct VertexInput {
    @builtin(vertex_index) vertex_idx: u32,
    @location(0) pos: vec2f,
    @location(1) size: vec2f,
    @location(2) color: u32,
    @location(3) kind: u32, // 0 rect, 1 rounded, 2 curly
}

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) color: vec4f,
    @location(1) @interpolate(flat) kind: u32,
    @location(2) local: vec2f,  // unit corner (0..1)
    @location(3) size: vec2f,    // quad size in logical px
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    let corner = quad_corner(in.vertex_idx);
    let ndc = quad_ndc(in.pos, in.size, corner, view);

    return VertexOutput(
        vec4f(ndc, 0.0, 1.0),
        unpack4x8unorm(in.color),
        in.kind,
        corner,
        in.size,
    );
}

@fragment
fn fs_main(in: VertexOutput) -> FragmentOutput {
    // Rect / line (cell background, cursor, split, underline)
    if in.kind == 0u {
        return FragmentOutput(vec4f(in.color.rgb, in.color.a));
    }

    // Rounded shape (scrollbar thumb / track) — SDF
    if in.kind == 1u {
        let p = (in.local - 0.5) * in.size;
        let half = in.size * 0.5;
        let radius = min(half.x, half.y);
        let q = abs(p) - (half - vec2f(radius));
        let sdf = length(max(q, vec2f(0.0))) - radius;
        let aa = fwidth(sdf);
        let coverage = 1.0 - smoothstep(-aa, aa, sdf);
        return FragmentOutput(vec4f(in.color.rgb, in.color.a * coverage));
    }

    // Curly underline — a sine wave, anti-aliased via its SDF
    if in.kind == 2u {
        // One full wave across the quad (the quad is one cell wide).
        let x = in.local.x * in.size.x;
        let y = in.local.y * in.size.y;
        let amp = in.size.y * 0.33;
        let mid = in.size.y * 0.5;
        let thick = max(1.0, in.size.y * 0.28);
        let phase = x / in.size.x * 6.2831853;
        let wave = mid + amp * cos(phase);
        let dist = abs(y - wave) - thick * 0.5;
        let aa = fwidth(dist);
        let coverage = 1.0 - smoothstep(-aa, aa, dist);
        return FragmentOutput(vec4f(in.color.rgb, in.color.a * coverage));
    }

    // Unknown kind — invisible (defensive).
    return FragmentOutput(vec4f(0.0, 0.0, 0.0, 0.0));
}
