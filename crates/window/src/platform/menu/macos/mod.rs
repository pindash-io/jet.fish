// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! macOS menu bar and Dock menu.

use muda::Menu;

use super::{DockTab, MenuAction};

mod dock_menu;
mod menu;

/// Builds the main menu and installs it as the `NSApp` main menu.
pub(crate) fn install_menu() -> Option<Menu> {
    Some(menu::build_main_menu())
}

/// Builds the Dock menu, right-click / `Ctrl+click` the Dock icon.
pub(crate) fn install_dock_menu(tabs: &[DockTab]) -> Option<Menu> {
    let dock = dock_menu::build(tabs);
    dock_menu::store(&dock);
    dock_menu::install_delegate();
    Some(dock)
}

/// Rebuilds the Dock menu from the current tab list and swaps it in.
pub(crate) fn rebuild_dock_menu(tabs: &[DockTab]) -> Option<Menu> {
    let dock = dock_menu::build(tabs);
    dock_menu::store(&dock);
    Some(dock)
}

/// Polls the muda event channel.
pub(crate) fn poll_menu_events() -> MenuAction {
    let mut action = MenuAction::None;
    while let Ok(event) = muda::MenuEvent::receiver().try_recv() {
        action = match event.id().as_ref() {
            "new-window" => MenuAction::NewWindow,
            "new-tab" => MenuAction::NewTab,
            "split-right" => MenuAction::SplitRight,
            "split-down" => MenuAction::SplitDown,
            "split-left" => MenuAction::SplitLeft,
            "split-up" => MenuAction::SplitUp,
            "close" => MenuAction::CloseSurface,
            "close-tab" => MenuAction::CloseTab,
            "close-window" => MenuAction::CloseWindow,
            "close-all-windows" => MenuAction::CloseAllWindows,
            "copy" => MenuAction::Copy,
            "paste" => MenuAction::Paste,
            "zoom-in" => MenuAction::ZoomIn,
            "zoom-out" => MenuAction::ZoomOut,
            "zoom-reset" => MenuAction::ZoomReset,
            "quit" => MenuAction::Quit,
            _ => match event.id().as_ref().strip_prefix("switch-tab-") {
                Some(rest) => {
                    let (w, t) = rest.split_once('-').unwrap_or(("0", "0"));
                    MenuAction::SwitchTab {
                        window: w.parse::<usize>().unwrap_or(0),
                        tab: t.parse::<usize>().unwrap_or(0),
                    }
                }
                None => action,
            },
        };
    }
    action
}
