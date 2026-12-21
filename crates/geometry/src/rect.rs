// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A `Vec4(x, y, w, h)` rectangle as its two `Vec2` halves.

use glam::{Vec2, Vec4, Vec4Swizzles};

/// Extension trait naming the position and size of a `Vec4` rectangle.
///
/// `Vec4(x, y, w, h)` has no meaning per component. This exposes the two
/// semantic halves, `pos`/`size` and their reassembly, on top of glam's raw
/// swizzles.
pub trait RectExt {
    /// The position, `x`, `y`.
    fn pos(self) -> Vec2;
    /// The size, `z`, `w`.
    fn size(self) -> Vec2;
    /// Builds a rectangle from its position and size.
    fn from_parts(pos: Vec2, size: Vec2) -> Vec4;
}

impl RectExt for Vec4 {
    #[inline]
    fn pos(self) -> Vec2 {
        self.xy()
    }

    #[inline]
    fn size(self) -> Vec2 {
        self.zw()
    }

    #[inline]
    fn from_parts(pos: Vec2, size: Vec2) -> Vec4 {
        pos.extend(size.x).extend(size.y)
    }
}
