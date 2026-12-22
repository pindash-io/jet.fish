// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! No-op menu facade for non-macOS platforms.

use muda::Menu;

use super::{DockTab, MenuAction};

pub(crate) fn install_menu() -> Option<Menu> {
    None
}

pub(crate) fn install_dock_menu(tabs: &[DockTab]) -> Option<Menu> {
    let _ = tabs;
    None
}

pub(crate) fn rebuild_dock_menu(tabs: &[DockTab]) -> Option<Menu> {
    let _ = tabs;
    None
}

pub(crate) fn poll_menu_events() -> MenuAction {
    MenuAction::None
}
