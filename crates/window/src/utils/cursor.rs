// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Cursor-icon name mapping for `OSC 22`.

/// Maps an `OSC 22` mouse cursor icon name to a winit cursor icon. Unknown
/// names fall back to the default arrow.
#[must_use]
pub fn cursor_icon_from_name(name: &str) -> winit::cursor::CursorIcon {
    name.trim().to_ascii_lowercase().parse().unwrap_or(winit::cursor::CursorIcon::Default)
}

#[cfg(test)]
mod tests {
    use winit::cursor::CursorIcon;

    use super::cursor_icon_from_name;

    #[test]
    fn names_map_to_winit_icons() {
        assert_eq!(cursor_icon_from_name("pointer"), CursorIcon::Pointer);
        assert_eq!(cursor_icon_from_name("text"), CursorIcon::Text);
        assert_eq!(cursor_icon_from_name("default"), CursorIcon::Default);
    }

    #[test]
    fn empty_and_unknown_fall_back_to_default() {
        // Empty, the kitty release form, and unknown names reset to the default.
        assert_eq!(cursor_icon_from_name(""), CursorIcon::Default);
        assert_eq!(cursor_icon_from_name("  "), CursorIcon::Default);
        assert_eq!(cursor_icon_from_name("not-a-real-cursor"), CursorIcon::Default);
    }
}
