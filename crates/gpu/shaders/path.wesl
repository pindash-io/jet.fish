// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Procedural vector pipeline (no atlas sampling).
//
// Dispatches by `kind` across solid rectangles (cell backgrounds, cursor,
// selection, split dividers, underlines, and strikethroughs), rounded SDF
// shapes (scrollbars), and sine-wave curly underlines.

import super::common::{GlobalsUniform, ViewUniform, FragmentOutput};
import super::common::{to_uv, local_to_clip, unpack_rgba};

@group(0) @binding(0) var<uniform> globals: GlobalsUniform;
@group(0) @binding(1) var<uniform> view: ViewUniform;

struct VertexInput {
    @builtin(vertex_index) vertex_idx: u32,
    @location(0) pos: vec2f,
    @location(1) size: vec2f,
    @location(2) color: u32,
    @location(3) kind: u32, // 0 = rect, 1 = rounded, 2 = curly underline
}

struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) color: vec4f,
    @location(1) @interpolate(flat) kind: u32,
    @location(2) local: vec2f, // unit corner (0..1), before scaling
    @location(3) size: vec2f,  // quad size in logical px
}

const TAU: f32 = 6.283185307179586;

// 0.72px Hermite ramp; avoids `fwidth` in non-uniform control flow.
fn coverage_from_px_sdf(dist_px: f32) -> f32 {
    let t = clamp(0.5 - dist_px / 0.72, 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// Signed pixel distance to a centered rounded box.
fn sdf_rounded_box(p: vec2f, size: vec2f, radius: f32) -> f32 {
    let half = size * 0.5;
    let r = clamp(radius, 0.0, min(half.x, half.y));
    let q = abs(p) - (half - vec2f(r));
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Signed pixel distance to `y = amp * cos(k * x)` via 2 Newton steps.
// Unclamped `x` keeps adjacent cell quads seamless.
fn sdf_cosine_wave(p: vec2f, period_px: f32, amp_px: f32, stroke_px: f32) -> f32 {
    let k = TAU / max(period_px, 1e-4);
    var x = p.x;
    for (var i = 0u; i < 2u; i = i + 1u) {
        let phase = k * x;
        let c = cos(phase);
        let s = sin(phase);
        let fx = amp_px * c;
        let dfx = -amp_px * k * s;
        let d2fx = -amp_px * k * k * c;
        let g = (x - p.x) + (fx - p.y) * dfx;
        let dg = 1.0 + dfx * dfx + (fx - p.y) * d2fx;
        x = x - g / max(dg, 0.25);
    }
    return length(p - vec2f(x, amp_px * cos(k * x))) - stroke_px * 0.5;
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var corner = to_uv(in.vertex_idx);
    let position = local_to_clip(in.pos + corner * in.size, view.matrix, view.viewport.zw);

    return VertexOutput(
        position,
        unpack_rgba(in.color),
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

    // Rounded capsule (scrollbar thumb and track).
    if in.kind == 1u {
        let p = (in.local - 0.5) * in.size;
        let radius = min(in.size.x, in.size.y) * 0.5;
        let dist = sdf_rounded_box(p, in.size, radius);
        return FragmentOutput(vec4f(in.color.rgb, in.color.a * coverage_from_px_sdf(dist)));
    }

    // Curly underline: one cosine period per cell quad.
    if in.kind == 2u {
        let w = max(in.size.x, 1e-4);
        let h = in.size.y;
        let p = vec2f(in.local.x * w, (in.local.y - 0.5) * h);
        let stroke = max(1.20, h * 0.30);
        // Keep crests inside the quad and |amp * k| <= 1.15 for Newton convergence.
        let max_amp = max(0.0, h * 0.5 - stroke * 0.5 - 0.40);
        let amp = min(h * 0.28, min(max_amp, 1.15 * w / TAU));
        let dist = sdf_cosine_wave(p, w, amp, stroke);
        return FragmentOutput(vec4f(in.color.rgb, in.color.a * coverage_from_px_sdf(dist)));
    }

    // Unknown kind — invisible (defensive).
    return FragmentOutput(vec4f(0.0, 0.0, 0.0, 0.0));
}
