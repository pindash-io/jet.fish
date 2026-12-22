// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Pure `Vec4(x, y, w, h)` rectangle math for the split layout.
//!
//! A rect is a position plus a size. [`RectExt`] names the two halves.

use glam::{Vec2, Vec4};
use jetfish_geometry::RectExt;

/// Returns `true` if `pos` is inside `rect`, half-open `[min, max)`.
#[inline]
pub(crate) fn rect_contains(rect: Vec4, pos: Vec2) -> bool {
    let min = rect.pos();
    let max = min + rect.size();
    pos.cmpge(min).all() && pos.cmplt(max).all()
}

/// Returns the union of two normalized rects.
pub(crate) fn union_rect(a: Vec4, b: Vec4) -> Vec4 {
    let min = a.pos().min(b.pos());
    let size = (a.pos() + a.size()).max(b.pos() + b.size()) - min;
    Vec4::from_parts(min, size)
}

/// Scales a normalized rect `(x, y, w, h)` into window pixels.
#[inline]
pub(crate) fn pixel_rect(n: Vec4, win_rect: Vec4) -> Vec4 {
    let pos = win_rect.pos() + n.pos() * win_rect.size();
    let size = n.size() * win_rect.size();
    Vec4::from_parts(pos, size)
}
