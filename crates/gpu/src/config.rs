// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared GUI configuration constants.

use jetfish_protocol::MAX_THREAD_OVERRIDE;
use jetfish_protocol::env_usize;

/// Minimum interval between desktop notifications; bursts collapse to one
/// per interval.
pub const NOTIFY_MIN_INTERVAL_MS: u64 = 1_000;

/// Touch-scroll factor: finger movement (physical px) → scroll delta. Content
/// follows the finger roughly 1:1; 2.0 makes a swipe cover twice the distance.
pub const TOUCH_SCROLL_FACTOR: f32 = 2.0;

/// Minimum finger travel before a touch becomes a scroll (vs. a tap/click).
pub const TOUCH_DRAG_THRESHOLD_PX: f32 = 8.0;

/// Minimum cursor travel before an Option+left-press becomes a rectangle
/// selection drag (vs. a stationary click that opens the hovered link).
pub const MOUSE_DRAG_THRESHOLD_PX: f32 = 4.0;

/// Overlay scrollbar thumb width, logical points (~6pt on macOS).
pub const SCROLLBAR_WIDTH: f32 = 6.0;

/// Overlay scrollbar gap from the right window edge, in logical points.
pub const SCROLLBAR_MARGIN: f32 = 3.0;

/// Overlay scrollbar thumb color (translucent neutral gray).
pub const SCROLLBAR_COLOR: [f32; 3] = [0.45, 0.45, 0.45];

/// Minimum overlay scrollbar thumb height in pixels.
pub const SCROLLBAR_MIN_THUMB: f32 = 28.0;

/// Overlay scrollbar fade-out duration in seconds.
pub const SCROLLBAR_FADE_SECS: f32 = 1.2;

/// Split divider line width (physical px).
pub const SPLIT_LINE_WIDTH: u16 = 1;

/// How long after a resize to suppress scroll, so momentum doesn't fight the
/// anchoring.
pub const RESIZE_SCROLL_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(200);
/// After a scroll-to-input (typing), ignore the trackpad's inertial wheel
/// deltas for this long so they don't scroll back up. The inertial
/// deceleration lasts ~1s, well past the resize debounce.
pub const SCROLL_TO_INPUT_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(1000);
/// Max wait for the shell's redraw after a resize before presenting anyway.
pub const RESIZE_COALESCE: std::time::Duration = std::time::Duration::from_millis(50);
/// How long a requested redraw may stay pending before it is considered
/// stalled (e.g. the Wayland frame callback was dropped when the window
/// moved across workspaces) and a recovery present is forced.
pub const REDRAW_STALL: std::time::Duration = std::time::Duration::from_millis(500);

/// Threads for the global rayon pool. The work is light, so the pool is
/// small; rasterization runs on a separate pool. Override with
/// `JETFISH_RAYON_THREADS`.
#[must_use]
pub fn rayon_threads() -> usize {
    env_usize("JETFISH_RAYON_THREADS").map_or(2, |n| n.min(MAX_THREAD_OVERRIDE))
}

/// MSAA sample count. Atlas glyphs are pre-rasterized, so 1× is usually
/// enough; override with `JETFISH_MSAA` (1 or 4).
#[must_use]
pub fn msaa_samples() -> u32 {
    std::env::var("JETFISH_MSAA")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(1)
        .clamp(1, 4)
}
