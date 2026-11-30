// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cell-grid layout overrides.

use std::sync::OnceLock;

static LINE_HEIGHT_OVERRIDE: OnceLock<f32> = OnceLock::new();

/// Override the cell-grid line height (call once at startup, before engines
/// spawn).
pub fn set_line_height(v: f32) {
    let _ = LINE_HEIGHT_OVERRIDE.set(v);
}

/// The active cell-grid line height (defaults to the compiled `LINE_HEIGHT`).
#[must_use]
pub fn line_height() -> f32 {
    *LINE_HEIGHT_OVERRIDE
        .get_or_init(|| jetfish_protocol::Font::DEFAULT.line_height)
}
