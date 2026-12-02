// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Pure `Vec4(x, y, w, h)` rectangle math for the split layout.

use glam::{Vec2, Vec4};

/// Pixel-rect containment (half-open `[min, max)`).
///
/// A point exactly on the right/bottom edge belongs to the next split, not
/// this one.
#[inline]
pub(crate) fn rect_contains(rect: Vec4, pos: Vec2) -> bool {
    let min = Vec2::new(rect.x, rect.y);
    let max = min + Vec2::new(rect.z, rect.w);
    pos.cmpge(min).all() && pos.cmplt(max).all()
}

/// Union of two normalized rects `Vec4(x, y, w, h)` (the smallest rect
/// covering both).
pub(crate) fn union_rect(a: Vec4, b: Vec4) -> Vec4 {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let r = (a.x + a.z).max(b.x + b.z);
    let btm = (a.y + a.w).max(b.y + b.w);
    Vec4::new(x, y, r - x, btm - y)
}

/// Scale a normalized rect `(x, y, w, h)` into window pixels.
#[inline]
pub(crate) fn pixel_rect(n: Vec4, win_rect: Vec4) -> Vec4 {
    Vec4::new(
        win_rect.x + n.x * win_rect.z,
        win_rect.y + n.y * win_rect.w,
        n.z * win_rect.z,
        n.w * win_rect.w,
    )
}
