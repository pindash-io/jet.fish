// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared GUI configuration constants.

/// The minimum interval between desktop notifications. Bursts
/// collapse to one per interval.
pub const NOTIFY_MIN_INTERVAL_MS: u64 = 1_000;

/// The touch-scroll factor, finger movement in physical px to scroll delta.
/// Content follows the finger roughly `1:1`. `2.0` makes a swipe cover twice
/// the distance.
pub const TOUCH_SCROLL_FACTOR: f32 = 2.0;

/// The minimum finger travel before a touch becomes a scroll, versus a
/// tap/click.
pub const TOUCH_DRAG_THRESHOLD_PX: f32 = 8.0;

/// The minimum cursor travel before an `Option+left-press` becomes a
/// rectangle selection drag, versus a stationary click that opens the hovered
/// link.
pub const MOUSE_DRAG_THRESHOLD_PX: f32 = 4.0;

/// The overlay scrollbar thumb width, logical points, ~6pt on macOS.
pub const SCROLLBAR_WIDTH: f32 = 6.0;

/// The overlay scrollbar gap from the right window edge,
/// in logical points.
pub const SCROLLBAR_MARGIN: f32 = 3.0;

/// The overlay scrollbar thumb color, translucent neutral gray.
pub const SCROLLBAR_COLOR: [f32; 3] = [0.45, 0.45, 0.45];

/// The minimum overlay scrollbar thumb height in pixels.
pub const SCROLLBAR_MIN_THUMB: f32 = 28.0;

/// The overlay scrollbar fade-out duration in seconds.
pub const SCROLLBAR_FADE_SECS: f32 = 1.2;

/// The split divider line width, physical px.
pub const SPLIT_LINE_WIDTH: u16 = 1;

/// The duration after a resize to suppress scroll.
pub const RESIZE_SCROLL_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(200);
/// The duration that ignores the trackpad's inertial wheel deltas after
/// a scroll-to-input.
pub const SCROLL_TO_INPUT_DEBOUNCE: std::time::Duration = std::time::Duration::from_millis(1000);
/// The max wait for the shell's redraw after a resize
/// before presenting anyway.
pub const RESIZE_COALESCE: std::time::Duration = std::time::Duration::from_millis(50);
/// The duration a requested redraw may stay pending before a recovery present
/// is forced, a dropped frame callback, e.g. across workspaces.
pub const REDRAW_STALL: std::time::Duration = std::time::Duration::from_millis(500);

/// Returns the MSAA sample count.
#[must_use]
pub fn msaa_samples() -> u32 {
    std::env::var("JETFISH_MSAA").ok().and_then(|s| s.trim().parse().ok()).unwrap_or(1).clamp(1, 4)
}
