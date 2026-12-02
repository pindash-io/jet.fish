// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A tab.
//!
//! Surfaces laid out as splits.

use glam::{Vec2, Vec4};

use crate::TerminalSurface;
use crate::utils::rect::{pixel_rect, rect_contains, union_rect};

/// The axis a split divides a surface along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SplitDirection {
    /// Side-by-side (left/right).
    Horizontal,
    /// Stacked (top/bottom).
    Vertical,
}

/// A tab of surfaces laid out as splits.
pub(crate) struct Tab {
    /// The split panes.
    pub(crate) surfaces: Vec<TerminalSurface>,
    /// The hovered surface (the scroll/wheel target).
    pub(crate) hovered: usize,
    /// The last-clicked surface.
    ///
    /// The base for split and close.
    pub(crate) focused: usize,
}

impl Tab {
    /// A tab with one surface.
    pub(crate) fn new(surface: TerminalSurface) -> Self {
        let mut tab = Self {
            surfaces: vec![surface],
            hovered: 0,
            focused: 0,
        };
        tab.update_focus_flags();
        tab
    }

    /// Splits the last-clicked (focused) surface. `before` inserts the new
    /// surface at the left/top, otherwise at the right/bottom.
    pub(crate) fn split(
        &mut self,
        dir: SplitDirection,
        before: bool,
        mut surface: TerminalSurface,
    ) {
        let [x, y, w, h] = self.surfaces[self.focused].rect.to_array();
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
        let (focused_rect, new_rect, insert_at) = if before {
            (second, first, self.focused)
        } else {
            (first, second, self.focused + 1)
        };
        self.surfaces[self.focused].rect = focused_rect;
        surface.rect = new_rect;
        self.surfaces.insert(insert_at, surface);
        self.focused = insert_at;
        self.hovered = insert_at;
        self.update_focus_flags();
    }

    /// The surfaces' pixel rects within `win_rect`.
    pub(crate) fn rects(&self, win_rect: Vec4) -> impl Iterator<Item = Vec4> + '_ {
        self.surfaces
            .iter()
            .map(move |s| pixel_rect(s.rect, win_rect))
    }

    /// Resize every surface to its pixel rect within `win_rect`.
    pub(crate) fn relayout(&mut self, win_rect: Vec4) {
        for s in &mut self.surfaces {
            let r = pixel_rect(s.rect, win_rect);
            s.handle_resize(r.z as u32, r.w as u32);
        }
    }

    /// Mark the split-base surface focused; blur the rest (hides their
    /// scrollbars). The cursor follows the split base, not the hovered
    /// surface: moving the mouse across panes must not switch the cursor.
    pub(crate) fn update_focus_flags(&mut self) {
        for (i, s) in self.surfaces.iter_mut().enumerate() {
            s.set_focused(i == self.focused);
            s.set_hovered(i == self.hovered);
        }
    }

    /// Refresh the hover flags without touching cursor focus.
    fn update_hover_flags(&mut self) {
        for (i, s) in self.surfaces.iter_mut().enumerate() {
            s.set_hovered(i == self.hovered);
        }
    }

    /// Blur every surface (the OS window lost focus).
    pub(crate) fn blur_all(&mut self) {
        for s in &mut self.surfaces {
            s.set_focused(false);
            s.set_hovered(false);
        }
    }

    /// Route scroll to the surface under the mouse; cursor focus is
    /// unchanged.
    pub(crate) fn hover_at(&mut self, pos: Vec2, win_rect: Vec4) {
        let Some(hit) = self.rects(win_rect).position(|r| rect_contains(r, pos)) else {
            return;
        };
        self.hovered = hit;
        self.update_hover_flags();
    }

    /// Click focus: make the clicked surface both active and the split base.
    pub(crate) fn focus_clicked(&mut self, pos: Vec2, win_rect: Vec4) {
        let Some(hit) = self.rects(win_rect).position(|r| rect_contains(r, pos)) else {
            return;
        };
        self.hovered = hit;
        self.focused = hit;
        self.update_focus_flags();
    }

    /// Remove the focused surface; its sibling band absorbs the space.
    /// Returns true when no surfaces remain (the tab should close).
    pub(crate) fn close_active(&mut self) -> bool {
        if self.surfaces.len() <= 1 {
            return true;
        }
        let closed = self.surfaces[self.focused].rect;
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
                band[0]
            }
            None => {
                let target = idx.min(self.surfaces.len() - 1);
                self.surfaces[target].rect = union_rect(self.surfaces[target].rect, closed);
                target
            }
        };
        self.focused = next;
        self.hovered = next;
        self.update_focus_flags();
        false
    }
}

/// Uniformly scale the band from its old rect to the new one (`old ∪ closed`),
/// handling nested splits of either axis.
fn absorb_band(surfaces: &mut [TerminalSurface], band: &[usize], closed: Vec4) {
    let mut old_band = surfaces[band[0]].rect;
    for &i in &band[1..] {
        old_band = union_rect(old_band, surfaces[i].rect);
    }
    let new_band = union_rect(old_band, closed);
    for &i in band {
        let r = surfaces[i].rect;
        let nx = new_band.x + (r.x - old_band.x) / old_band.z * new_band.z;
        let ny = new_band.y + (r.y - old_band.y) / old_band.w * new_band.w;
        let nw = r.z / old_band.z * new_band.z;
        let nh = r.w / old_band.w * new_band.w;
        surfaces[i].rect = Vec4::new(nx, ny, nw, nh);
    }
}

/// Epsilon for float rect comparisons.
const RECT_EPS: f32 = 0.001;

/// The contiguous sibling band that absorbs `closed`. Candidates yield
/// surfaces outward from the neighbour; the band extends while each shares
/// the cross-axis extent, and is returned only when its main-axis size
/// matches `closed`'s.
fn sibling_band(
    surfaces: &[TerminalSurface],
    closed: Vec4,
    eps: f32,
    candidates: impl Iterator<Item = usize>,
) -> Option<Vec<usize>> {
    let mut candidates = candidates;
    let first = candidates.next()?;
    let rect = surfaces[first].rect;
    let horizontal = shares_extent(rect, closed, true, eps);
    let vertical = shares_extent(rect, closed, false, eps);
    if !horizontal && !vertical {
        return None;
    }
    let mut band = vec![first];
    band.extend(
        candidates.take_while(|&i| shares_extent(surfaces[i].rect, closed, horizontal, eps)),
    );

    let mut u = surfaces[band[0]].rect;
    for &i in &band[1..] {
        u = union_rect(u, surfaces[i].rect);
    }
    let closed_size = if horizontal { closed.z } else { closed.w };
    let band_size = if horizontal { u.z } else { u.w };
    if (band_size - closed_size).abs() < eps {
        Some(band)
    } else {
        None
    }
}

/// Whether `rect` shares `closed`'s cross-axis extent.
///
/// The y-range for a horizontal (side-by-side) band, the x-range for a
/// vertical one.
fn shares_extent(rect: Vec4, closed: Vec4, horizontal: bool, eps: f32) -> bool {
    if horizontal {
        rect.y >= closed.y - eps && rect.y + rect.w <= closed.y + closed.w + eps
    } else {
        rect.x >= closed.x - eps && rect.x + rect.z <= closed.x + closed.z + eps
    }
}
