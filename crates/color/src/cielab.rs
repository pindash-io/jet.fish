// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! CIELAB with a D65 reference white.
//!
//! The white point uses the standard 2-degree observer.

use color::{Chromaticity, ColorSpace, ColorSpaceLayout, OpaqueColor, Srgb, XyzD65};
use vtty::{rgba_to_u32, u32_to_array};

/// The X tristimulus of the CIE D65 white point.
const XN: f32 = 0.95047;
/// The Z tristimulus of the CIE D65 white point.
const ZN: f32 = 1.08883;

/// The cube of the CIELAB knee, `(6/29)^3`. Above it the companding is cubic.
const DELTA3: f32 = 216.0 / 24389.0;
/// The CIELAB knee, `6/29`.
const DELTA: f32 = 6.0 / 29.0;
/// Three times the knee squared, `3*(6/29)^2`, the linear segment's
/// denominator.
const THREE_DELTA2: f32 = 3.0 * DELTA * DELTA;
/// The linear segment's offset, `4/29`.
const LINEAR_OFFSET: f32 = 4.0 / 29.0;

/// The CIELAB color space, L\*a\*b\*.
#[derive(Clone, Copy, Debug)]
pub struct Cielab;

impl ColorSpace for Cielab {
    const LAYOUT: ColorSpaceLayout = ColorSpaceLayout::Rectangular;

    /// CIELAB is referenced against D65, like sRGB.
    ///
    /// Explicit rather than the trait default, so `_absolute` conversions
    /// stay consistent.
    const WHITE_POINT: Chromaticity = Chromaticity::D65;

    /// The Lab white point, `L = 100`, `a = b = 0`.
    const WHITE_COMPONENTS: [f32; 3] = [100.0, 0.0, 0.0];

    fn to_linear_srgb([l, a, b]: [f32; 3]) -> [f32; 3] {
        let fy = (l + 16.0) / 116.0;
        let fx = a / 500.0 + fy;
        let fz = fy - b / 200.0;
        let xyz = [lab_f_inv(fx) * XN, lab_f_inv(fy), lab_f_inv(fz) * ZN];
        XyzD65::to_linear_srgb(xyz)
    }

    fn from_linear_srgb(src: [f32; 3]) -> [f32; 3] {
        let xyz = XyzD65::from_linear_srgb(src);
        let fx = lab_f(xyz[0] / XN);
        let fy = lab_f(xyz[1]);
        let fz = lab_f(xyz[2] / ZN);
        [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
    }

    fn clip([l, a, b]: [f32; 3]) -> [f32; 3] {
        [l.clamp(0.0, 100.0), a, b]
    }

    fn scale_chroma([l, a, b]: [f32; 3], scale: f32) -> [f32; 3] {
        [l, a * scale, b * scale]
    }
}

/// Converts sRGB `0xRRGGBB` to CIELAB D65 `[L, a, b]`.
#[inline]
pub(crate) fn rgb_to_lab(rgb: u32) -> [f32; 3] {
    let [r, g, b] = u32_to_array(rgb);
    OpaqueColor::<Srgb>::from_rgb8(r, g, b).convert::<Cielab>().components
}

/// Converts CIELAB D65 `[L, a, b]` to sRGB `0xRRGGBBAA`.
#[inline]
pub(crate) fn lab_to_rgb(lab: [f32; 3]) -> u32 {
    let [r, g, b] = OpaqueColor::<Cielab>::new(lab).convert::<Srgb>().components;
    rgba_to_u32([r, g, b, 1.0])
}

/// Interpolates linearly in CIELAB D65.
#[inline]
pub(crate) fn lerp_lab(t: f32, a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    OpaqueColor::<Cielab>::new(a).lerp_rect(OpaqueColor::<Cielab>::new(b), t).components
}

/// Applies forward companding.
///
/// `t^(1/3)` above the knee and linear below it. Not `const`, because
/// [`f32::cbrt`] is not const-stable.
#[inline]
fn lab_f(t: f32) -> f32 {
    if t > DELTA3 { t.cbrt() } else { t / THREE_DELTA2 + LINEAR_OFFSET }
}

/// Applies the inverse CIELAB companding.
#[inline]
const fn lab_f_inv(t: f32) -> f32 {
    if t > DELTA { t * t * t } else { THREE_DELTA2 * (t - LINEAR_OFFSET) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(got: u32, want: u32) {
        for shift in (8..32).step_by(8) {
            let d = (i32::from(((got >> shift) & 0xff) as u8)
                - i32::from(((want >> shift) & 0xff) as u8))
            .abs();
            assert!(d <= 2, "got {got:06x} want {want:06x}");
        }
    }

    #[test]
    fn lab_roundtrip_is_accurate() {
        for c in [
            0x000000ff, 0xffffffff, 0x100f0fff, 0xfffcf0ff, 0xaf3029ff, 0x205ea6ff, 0x879a39ff,
            0x3aa99fff,
        ] {
            assert_close(lab_to_rgb(rgb_to_lab(c)), c);
        }
    }

    #[test]
    fn cielab_is_a_color_space() {
        // The crate machinery should round-trip through the trait.
        let lab = OpaqueColor::<Srgb>::new([1.0, 0.0, 0.0]).convert::<Cielab>();
        let back = lab.convert::<Srgb>();
        assert!(back.difference(OpaqueColor::<Srgb>::new([1.0, 0.0, 0.0])) < 1e-3);
    }
}
