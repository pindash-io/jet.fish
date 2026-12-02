// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor-icon name mapping for OSC 22.

/// Maps an OSC 22 mouse cursor icon name to a winit cursor icon. Unknown names
/// fall back to the default arrow. Accepts the CSS/cursor-icon name forms
/// (`text`, `pointer`, `crosshair`, `wait`, `grab`, `grabbing`, …).
#[must_use]
pub fn cursor_icon_from_name(name: &str) -> winit::cursor::CursorIcon {
    name.trim()
        .to_ascii_lowercase()
        .parse()
        .unwrap_or(winit::cursor::CursorIcon::Default)
}

#[cfg(test)]
#[path = "../../tests/utils/cursor.rs"]
mod tests;
