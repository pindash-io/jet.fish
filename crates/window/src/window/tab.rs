// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Tab.
//!
//! Surfaces laid out as splits.

use glam::{Vec2, Vec4};
use jetfish_geometry::RectExt;

use crate::TerminalSurface;
use crate::utils::rect::{pixel_rect, rect_contains, union_rect};

/// The axis a split divides a surface along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SplitDirection {
    /// Side-by-side, left/right.
    Horizontal,
    /// Stacked, top/bottom.
    Vertical,
}

/// A tab of surfaces laid out as splits.
pub(crate) struct Tab {
    /// The split panes.
    pub(crate) surfaces: Vec<TerminalSurface>,
    /// The hovered surface, the scroll/wheel target.
    pub(crate) hovered: usize,
    /// The last-clicked surface.
    pub(crate) focused: usize,
}

impl Tab {
    /// Creates a tab with one surface.
    pub(crate) fn new(surface: TerminalSurface) -> Self {
        let mut tab = Self { surfaces: vec![surface], hovered: 0, focused: 0 };
        tab.update_focus_flags();
        tab
    }

    /// Splits the last-clicked, focused surface. `before` inserts the new
    /// surface at the left/top, otherwise at the right/bottom.
    pub(crate) fn split(
        &mut self,
        dir: SplitDirection,
        before: bool,
        mut surface: TerminalSurface,
    ) {
        let Some(focused_rect) = self.surfaces.get(self.focused).map(|s| s.rect) else {
            return;
        };
        let [x, y, w, h] = focused_rect.to_array();
        let (first, second) = match dir {
            SplitDirection::Horizontal => {
                let half = w * 0.5;
                (Vec4::new(x, y, half, h), Vec4::new(x + half, y, half, h))
            }
            SplitDirection::Vertical => {
                let half = h * 0.5;
                (Vec4::new(x, y, w, half), Vec4::new(x, y + half, w, half))
            }
        };
        // `before` puts the new surface at the left/top, so it takes `first`.
        let (focused_rect, new_rect, insert_at) =
            if before { (second, first, self.focused) } else { (first, second, self.focused + 1) };
        if let Some(f) = self.surfaces.get_mut(self.focused) {
            f.rect = focused_rect;
        }
        surface.rect = new_rect;
        self.surfaces.insert(insert_at, surface);
        self.focused = insert_at;
        self.hovered = insert_at;
        self.update_focus_flags();
    }

    /// Returns the surfaces' pixel rects within `win_rect`.
    pub(crate) fn rects(&self, win_rect: Vec4) -> impl Iterator<Item = Vec4> + '_ {
        self.surfaces.iter().map(move |s| pixel_rect(s.rect, win_rect))
    }

    /// Resizes every surface to its pixel rect within `win_rect`.
    pub(crate) fn relayout(&mut self, win_rect: Vec4) {
        for s in &mut self.surfaces {
            if s.rect.size() == win_rect.size() {
                continue;
            }
            let r = pixel_rect(s.rect, win_rect);
            s.handle_resize(r.z as u32, r.w as u32);
        }
    }

    /// Marks the split-base surface focused and blurs the rest.
    pub(crate) fn update_focus_flags(&mut self) {
        for (i, s) in self.surfaces.iter_mut().enumerate() {
            s.set_focused(i == self.focused);
            s.set_hovered(i == self.hovered);
        }
    }

    /// Refreshes the hover flags.
    fn update_hover_flags(&mut self) {
        for (i, s) in self.surfaces.iter_mut().enumerate() {
            s.set_hovered(i == self.hovered);
        }
    }

    /// Blurs every surface.
    pub(crate) fn blur_all(&mut self) {
        for s in &mut self.surfaces {
            s.set_focused(false);
            s.set_hovered(false);
        }
    }

    /// Routes scroll to the surface under the mouse.
    pub(crate) fn hover_at(&mut self, pos: Vec2, win_rect: Vec4) {
        let Some(hit) = self.rects(win_rect).position(|r| rect_contains(r, pos)) else {
            return;
        };
        self.hovered = hit;
        self.update_hover_flags();
    }

    /// Makes the clicked surface both active and the split base.
    pub(crate) fn focus_clicked(&mut self, pos: Vec2, win_rect: Vec4) {
        let Some(hit) = self.rects(win_rect).position(|r| rect_contains(r, pos)) else {
            return;
        };
        self.hovered = hit;
        self.focused = hit;
        self.update_focus_flags();
    }

    /// Removes the focused surface.
    ///
    /// Returns `true` when no surfaces remain.
    pub(crate) fn close_active(&mut self) -> bool {
        if self.surfaces.len() <= 1 {
            return true;
        }
        let Some(closed) = self.surfaces.get(self.focused).map(|s| s.rect) else {
            return true;
        };
        let idx = self.focused;
        self.surfaces.remove(idx);

        // The forward neighbour first, then the backward one: the band that
        // matches the closed surface's cross-axis size is its sibling and
        // absorbs the space.
        let band = sibling_band(&self.surfaces, closed, RECT_EPS, idx..self.surfaces.len())
            .or_else(|| sibling_band(&self.surfaces, closed, RECT_EPS, (0..idx).rev()));

        let next = match band {
            Some(band) => {
                absorb_band(&mut self.surfaces, &band, closed);
                band.first().copied().unwrap_or(0)
            }
            None => {
                let target = idx.min(self.surfaces.len().saturating_sub(1));
                if let Some(t) = self.surfaces.get_mut(target) {
                    t.rect = union_rect(t.rect, closed);
                }
                target
            }
        };
        self.focused = next;
        self.hovered = next;
        self.update_focus_flags();
        false
    }
}

/// Scales the band from its old rect to the new one, `old union closed`.
fn absorb_band(surfaces: &mut [TerminalSurface], band: &[usize], closed: Vec4) {
    let [first, rest @ ..] = band else {
        return;
    };
    let Some(first_rect) = surfaces.get(*first).map(|s| s.rect) else {
        return;
    };
    let mut old_band = first_rect;
    for &i in rest {
        if let Some(r) = surfaces.get(i).map(|s| s.rect) {
            old_band = union_rect(old_band, r);
        }
    }
    let new_band = union_rect(old_band, closed);
    for &i in band {
        if let Some(s) = surfaces.get_mut(i) {
            let r = s.rect;
            let nx = new_band.x + (r.x - old_band.x) / old_band.z * new_band.z;
            let ny = new_band.y + (r.y - old_band.y) / old_band.w * new_band.w;
            let nw = r.z / old_band.z * new_band.z;
            let nh = r.w / old_band.w * new_band.w;
            s.rect = Vec4::new(nx, ny, nw, nh);
        }
    }
}

/// The epsilon for float rect comparisons.
const RECT_EPS: f32 = 0.001;

/// Returns the contiguous sibling band that absorbs `closed`.
fn sibling_band(
    surfaces: &[TerminalSurface],
    closed: Vec4,
    eps: f32,
    candidates: impl Iterator<Item = usize>,
) -> Option<Vec<usize>> {
    let mut candidates = candidates;
    let first = candidates.next()?;
    let rect = surfaces.get(first)?.rect;
    let horizontal = shares_extent(rect, closed, true, eps);
    let vertical = shares_extent(rect, closed, false, eps);
    if !horizontal && !vertical {
        return None;
    }
    let mut band = vec![first];
    band.extend(candidates.take_while(|&i| {
        surfaces.get(i).is_some_and(|s| shares_extent(s.rect, closed, horizontal, eps))
    }));

    let [first, rest @ ..] = band.as_slice() else { return None };
    let mut u = surfaces.get(*first)?.rect;
    for &i in rest {
        u = union_rect(u, surfaces.get(i)?.rect);
    }
    let closed_size = if horizontal { closed.z } else { closed.w };
    let band_size = if horizontal { u.z } else { u.w };
    if (band_size - closed_size).abs() < eps { Some(band) } else { None }
}

/// Returns `true` if `rect` shares `closed`'s cross-axis extent.
///
/// The cross-axis is the y-range for a horizontal band and the x-range for a
/// vertical one.
fn shares_extent(rect: Vec4, closed: Vec4, horizontal: bool, eps: f32) -> bool {
    if horizontal {
        rect.y >= closed.y - eps && rect.y + rect.w <= closed.y + closed.w + eps
    } else {
        rect.x >= closed.x - eps && rect.x + rect.z <= closed.x + closed.z + eps
    }
}
