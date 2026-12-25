// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Application menu bar, via muda, macOS only. The shared types live here;
//! each platform's module supplies the facade.

use compact_str::CompactString;

/// A tab entry in the Dock menu, a window index + its tab index + title.
#[derive(Clone, PartialEq)]
pub(crate) struct DockTab {
    pub(crate) window: usize,
    pub(crate) tab: usize,
    pub(crate) title: CompactString,
    /// The focused window's active tab: gets a checkmark.
    pub(crate) checked: bool,
}

/// The actions polled from the menu bar.
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "the menu bar only polls actions on macOS")
)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum MenuAction {
    None,
    NewWindow,
    NewTab,
    SplitRight,
    SplitLeft,
    SplitDown,
    SplitUp,
    CloseSurface,
    CloseTab,
    CloseWindow,
    CloseAllWindows,
    Copy,
    Paste,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SwitchTab { window: usize, tab: usize },
    Quit,
}

cfg_select! {
    target_os = "macos" => {
        #[path = "macos/mod.rs"]
        mod base;
        pub(crate) use self::base::{
            install_dock_menu, install_menu, poll_menu_events, rebuild_dock_menu,
        };
    }
    _ => {
        #[path = "fallback.rs"]
        mod base;
        pub(crate) use self::base::{
            install_dock_menu, install_menu, poll_menu_events, rebuild_dock_menu,
        };
    }
}
