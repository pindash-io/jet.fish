// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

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
    // Empty OSC 22 (the kitty release form) and unknown names reset to the
    // default cursor rather than failing.
    assert_eq!(cursor_icon_from_name(""), CursorIcon::Default);
    assert_eq!(cursor_icon_from_name("  "), CursorIcon::Default);
    assert_eq!(
        cursor_icon_from_name("not-a-real-cursor"),
        CursorIcon::Default
    );
}
