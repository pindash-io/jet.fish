// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-grid line-height override.

use std::sync::OnceLock;

static LINE_HEIGHT_OVERRIDE: OnceLock<f32> = OnceLock::new();

/// Overrides the cell-grid line height. Call once at startup, before engines
/// spawn.
pub fn set_line_height(v: f32) {
    let _ = LINE_HEIGHT_OVERRIDE.set(v);
}

/// Returns the active cell-grid line height.
///
/// Defaults to the compiled font line height.
#[must_use]
pub fn line_height() -> f32 {
    *LINE_HEIGHT_OVERRIDE.get_or_init(|| jetfish_geometry::Font::DEFAULT.line_height)
}
