// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! macOS menu bar construction.

use muda::accelerator::{Accelerator, CMD_OR_CTRL, Key, KeyAccelerator};
use muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};

/// The main menu.
///
/// App, file, edit, view, and the `NSApp` windows menu.
pub(super) fn build_main_menu() -> Menu {
    let menu = Menu::new();

    let _ = menu.append(&build_app_menu());
    let _ = menu.append(&build_file_menu());
    let _ = menu.append(&build_edit_menu());
    let _ = menu.append(&build_view_menu());

    // Registered as the NSApp windows menu so AppKit puts Enter Full
    // Screen, and the window list here, not the View menu.
    let window = build_window_menu();
    let _ = menu.append(&window);
    window.set_as_windows_menu_for_nsapp();

    menu.init_for_nsapp();
    menu
}

/// The macOS app menu. Native items are OS-handled. Quit exits the loop.
fn build_app_menu() -> Submenu {
    let app = Submenu::new("Jetfish", true);

    // The About panel's application name comes from muda's AboutMetadata.
    let about_meta =
        muda::AboutMetadata { name: Some("Jetfish".into()), ..muda::AboutMetadata::default() };
    let _ = app.append(&PredefinedMenuItem::about(Some("About Jetfish"), Some(about_meta)));
    let _ = app.append(&PredefinedMenuItem::separator());
    let _ = app.append(&PredefinedMenuItem::services(Some("Services")));
    let _ = app.append(&PredefinedMenuItem::separator());
    let _ = app.append(&PredefinedMenuItem::hide(Some("Hide Jetfish")));
    let _ = app.append(&PredefinedMenuItem::hide_others(Some("Hide Others")));
    let _ = app.append(&PredefinedMenuItem::show_all(Some("Show All")));
    let _ = app.append(&PredefinedMenuItem::separator());
    let _ = app.append(&MenuItem::with_id("quit", "Quit Jetfish", true, accel("CmdOrCtrl+Q")));

    app
}

/// The file menu, window/tab creation, splits, and close ops.
fn build_file_menu() -> Submenu {
    let file = Submenu::new("File", true);

    let _ = file.append(&MenuItem::with_id("new-window", "New Window", true, accel("CmdOrCtrl+N")));
    let _ = file.append(&MenuItem::with_id("new-tab", "New Tab", true, accel("CmdOrCtrl+T")));
    let _ = file.append(&PredefinedMenuItem::separator());
    let _ =
        file.append(&MenuItem::with_id("split-right", "Split Right", true, accel("CmdOrCtrl+D")));
    let _ = file.append(&MenuItem::with_id(
        "split-down",
        "Split Down",
        true,
        accel("CmdOrCtrl+Shift+D"),
    ));
    let _ = file.append(&MenuItem::with_id(
        "split-left",
        "Split Left",
        true,
        accel("CmdOrCtrl+Shift+O"),
    ));
    let _ =
        file.append(&MenuItem::with_id("split-up", "Split Up", true, accel("CmdOrCtrl+Shift+I")));
    let _ = file.append(&PredefinedMenuItem::separator());
    let _ = file.append(&MenuItem::with_id("close", "Close", true, accel("CmdOrCtrl+W")));
    let _ =
        file.append(&MenuItem::with_id("close-tab", "Close Tab", true, accel("CmdOrCtrl+Alt+W")));
    let _ = file.append(&MenuItem::with_id(
        "close-window",
        "Close Window",
        true,
        accel("CmdOrCtrl+Shift+W"),
    ));
    let _ = file.append(&MenuItem::with_id(
        "close-all-windows",
        "Close All Windows",
        true,
        accel("CmdOrCtrl+Alt+Shift+W"),
    ));

    file
}

/// The edit menu, clipboard ops mirroring the keyboard shortcuts.
fn build_edit_menu() -> Submenu {
    let edit = Submenu::new("Edit", true);

    let _ = edit.append(&MenuItem::with_id("copy", "Copy", true, accel("CmdOrCtrl+C")));
    let _ = edit.append(&MenuItem::with_id("paste", "Paste", true, accel("CmdOrCtrl+V")));

    edit
}

/// The view menu, font-size controls, not surface zoom.
fn build_view_menu() -> Submenu {
    let view = Submenu::new("View", true);

    let _ = view.append(&MenuItem::with_id(
        "zoom-reset",
        "Reset Font Size",
        true,
        accel("CmdOrCtrl+0"),
    ));
    let increase = MenuItem::with_id("zoom-in", "Increase Font Size", true, None);
    // '+' isn't representable by the Code-based `Accelerator`, `=` is the
    // unshifted key; use the Key-based form so the menu shows '+'.
    let _ = increase
        .set_key_accelerator(Some(KeyAccelerator::new(CMD_OR_CTRL, Key::Character("+".into()))));
    let _ = view.append(&increase);
    let _ = view.append(&MenuItem::with_id(
        "zoom-out",
        "Decrease Font Size",
        true,
        accel("CmdOrCtrl+-"),
    ));

    view
}

/// The window menu, standard window ops, `fullscreen`
/// where macOS expects it.
fn build_window_menu() -> Submenu {
    let window = Submenu::new("Window", true);

    let _ = window.append(&PredefinedMenuItem::minimize(Some("Minimize")));
    let _ = window.append(&PredefinedMenuItem::zoom(Some("Zoom")));
    let _ = window.append(&PredefinedMenuItem::fullscreen(Some("Enter Full Screen")));
    let _ = window.append(&PredefinedMenuItem::separator());
    let _ = window.append(&PredefinedMenuItem::bring_all_to_front(Some("Bring All to Front")));

    window
}

fn accel(s: &str) -> Option<Accelerator> {
    s.parse::<Accelerator>().ok()
}
