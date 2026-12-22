// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

// Text coverage compensation for `Rgba8Unorm | Bgra8Unorm` with
// `wgpu::BlendState::ALPHA_BLENDING` and straight sRGB inputs. Light-on-dark
// glyphs (`denom > 0.0`) mirror Ghostty's linear-blending coverage;
// dark-on-light is unchanged.
//
// Upstream luminance-matched coverage adapted from Ghostty's
// `src/renderer/shaders/glsl/cell_text.f.glsl`:
//   Copyright (c) 2024 Mitchell Hashimoto, Ghostty contributors.
//   Licensed under the MIT License (SPDX: MIT).

const LUMA_W: vec3f = vec3f(0.2126, 0.7152, 0.0722);
public const COMPENSATION_STRENGTH: f32 = 0.25;

fn srgb_to_linear(c: vec3f) -> vec3f {
    let lo = c / 12.92;
    let hi = pow(max((c + vec3f(0.055)) / 1.055, vec3f(0.0)), vec3f(2.4));
    return select(hi, lo, c <= vec3f(0.04045));
}

public fn corrected_mask(raw_mask: f32, fg_srgb: vec3f, bg_srgb: vec3f, strength: f32) -> f32 {
    let a = clamp(raw_mask, 0.0, 1.0);
    if (a <= 0.0 || a >= 1.0 || strength <= 0.0) {
        return a;
    }

    let fg_l = dot(srgb_to_linear(fg_srgb), LUMA_W);
    let bg_l = dot(srgb_to_linear(bg_srgb), LUMA_W);
    let denom = fg_l - bg_l;
    if (abs(denom) <= 1e-4) {
        return a;
    }

    let target_l = dot(srgb_to_linear(mix(bg_srgb, fg_srgb, a)), LUMA_W);
    let corrected = clamp((target_l - bg_l) / denom, 0.0, 1.0);
    let srgb_compensated = clamp(2.0 * a - corrected, 0.0, 1.0);
    let weight = select(0.0, strength, denom > 0.0);
    return mix(a, srgb_compensated, weight);
}
