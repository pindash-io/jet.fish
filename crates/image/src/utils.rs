// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared image helpers.

/// Returns the aspect-preserving downscale for a `width x height` image to
/// fit `max_w x max_h`, `(w, h, nw, nh)`. `None` when the source already
/// fits.
#[must_use]
pub(crate) fn scale_fit(
    width: u32,
    height: u32,
    max_w: u32,
    max_h: u32,
) -> Option<(u32, u32, u32, u32)> {
    let w = width.max(1);
    let h = height.max(1);
    let scale = (max_w as f32 / w as f32).min(max_h as f32 / h as f32).min(1.0);
    if scale >= 1.0 {
        return None;
    }
    let nw = (w as f32 * scale).floor().max(1.0) as u32;
    let nh = (h as f32 * scale).floor().max(1.0) as u32;
    Some((w, h, nw, nh))
}
