// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Application menu bar (via muda), macOS only. The shared types live here;
//! each platform's `imp` module supplies the facade, re-exported below.

/// One tab entry in the Dock menu (a window index + its tab index + title).
#[derive(Clone, PartialEq)]
pub(crate) struct DockTab {
    pub(crate) window: usize,
    pub(crate) tab: usize,
    pub(crate) title: String,
    /// The focused window's active tab: gets a checkmark.
    pub(crate) checked: bool,
}

/// Actions polled from the menu bar.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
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

#[cfg(target_os = "macos")]
mod imp {
    use muda::accelerator::{Accelerator, CMD_OR_CTRL, Key, KeyAccelerator};
    use muda::{CheckMenuItem, ContextMenu, Menu, MenuItem, PredefinedMenuItem, Submenu};

    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSMenu};
    use objc2_foundation::{NSObject, NSObjectProtocol};

    use super::{DockTab, MenuAction};

    /// Builds the main menu and install it as the `NSApp` main menu.
    pub(crate) fn install_menu() -> Option<Menu> {
        Some(build_main_menu())
    }

    /// Builds the Dock menu (right-click / Ctrl+click the Dock icon).
    pub(crate) fn install_dock_menu(tabs: &[DockTab]) -> Option<Menu> {
        let dock = build_dock_menu(tabs);
        store_dock_menu(&dock);
        install_delegate();
        Some(dock)
    }

    /// Rebuild the Dock menu with the current tab list and swap it in.
    pub(crate) fn rebuild_dock_menu(tabs: &[DockTab]) -> Option<Menu> {
        let dock = build_dock_menu(tabs);
        store_dock_menu(&dock);
        Some(dock)
    }

    /// Poll the muda event channel; the menu items post to the same channel
    /// as the menu bar, so this dispatches both without extra plumbing.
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

    /// The main menu.
    ///
    /// App, file, edit, view, and the `NSApp` windows menu.
    fn build_main_menu() -> Menu {
        let menu = Menu::new();

        let _ = menu.append(&build_app_menu());
        let _ = menu.append(&build_file_menu());
        let _ = menu.append(&build_edit_menu());
        let _ = menu.append(&build_view_menu());

        // Registered as the NSApp windows menu so AppKit puts Enter Full
        // Screen (and the window list) here, not the View menu.
        let window = build_window_menu();
        let _ = menu.append(&window);
        window.set_as_windows_menu_for_nsapp();

        menu.init_for_nsapp();
        menu
    }

    fn build_dock_menu(tabs: &[DockTab]) -> Menu {
        let dock = Menu::new();
        // Tabs first (like the standard macOS window list), then the actions.
        for t in tabs {
            let label = if t.title.is_empty() {
                format!("Tab {}", t.tab + 1)
            } else {
                t.title.clone()
            };
            let item = CheckMenuItem::with_id(
                format!("switch-tab-{}-{}", t.window, t.tab),
                label,
                true,
                t.checked,
                None,
            );
            let _ = dock.append(&item);
        }
        if !tabs.is_empty() {
            let _ = dock.append(&PredefinedMenuItem::separator());
        }
        let _ = dock.append(&MenuItem::with_id("new-window", "New Window", true, None));
        let _ = dock.append(&MenuItem::with_id("new-tab", "New Tab", true, None));
        dock
    }

    /// Strong reference to the dock menu's `NSMenu`, so the delegate method
    /// can hand back a live pointer for the whole app lifetime.
    static DOCK_MENU: std::sync::atomic::AtomicPtr<NSMenu> =
        std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "JetfishAppDelegate"]
        struct AppDelegate;

        unsafe impl NSObjectProtocol for AppDelegate {}

        unsafe impl NSApplicationDelegate for AppDelegate {
            #[unsafe(method_id(applicationDockMenu:))]
            #[allow(non_snake_case)]
            fn applicationDockMenu(&self, _sender: &NSApplication) -> Option<Retained<NSMenu>> {
                use std::sync::atomic::Ordering;
                // SAFETY: `DOCK_MENU` holds a leaked +1; retain a fresh one
                // for AppKit.
                unsafe { Retained::retain(DOCK_MENU.load(Ordering::Relaxed)) }
            }
        }
    );

    impl AppDelegate {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            unsafe { msg_send![super(Self::alloc(mtm).set_ivars(())), init] }
        }
    }

    /// Retain `menu`'s `NSMenu` (muda only lends `ns_menu()`) and leak it
    /// into the delegate's return pointer.
    fn store_dock_menu(menu: &Menu) {
        use objc2::rc::Retained;
        use objc2_app_kit::NSMenu;
        use std::sync::atomic::Ordering;

        let Some(ns_menu) = (unsafe { Retained::retain(menu.ns_menu() as *mut NSMenu) }) else {
            return;
        };
        DOCK_MENU.store(Retained::into_raw(ns_menu), Ordering::Relaxed);
    }

    /// Register our own `NSApplicationDelegate`. Winit 0.31 does not register
    /// an app delegate, so `applicationDockMenu:` lives here instead of being
    /// injected onto a (nonexistent) winit delegate.
    fn install_delegate() {
        use std::sync::Once;

        static INSTALLED: Once = Once::new();
        INSTALLED.call_once(|| {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            let app = NSApplication::sharedApplication(mtm);
            let delegate = AppDelegate::new(mtm);
            app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
            // `NSApp.delegate` is weak; leak ours so it stays alive.
            std::mem::forget(delegate);
        });
    }

    /// The macOS app menu; native items are OS-handled, Quit exits the loop.
    fn build_app_menu() -> Submenu {
        let app = Submenu::new("Jetfish", true);

        // The About panel's application name comes from muda's AboutMetadata.
        let about_meta = muda::AboutMetadata {
            name: Some("Jetfish".into()),
            ..muda::AboutMetadata::default()
        };
        let _ = app.append(&PredefinedMenuItem::about(
            Some("About Jetfish"),
            Some(about_meta),
        ));
        let _ = app.append(&PredefinedMenuItem::separator());
        let _ = app.append(&PredefinedMenuItem::services(Some("Services")));
        let _ = app.append(&PredefinedMenuItem::separator());
        let _ = app.append(&PredefinedMenuItem::hide(Some("Hide Jetfish")));
        let _ = app.append(&PredefinedMenuItem::hide_others(Some("Hide Others")));
        let _ = app.append(&PredefinedMenuItem::show_all(Some("Show All")));
        let _ = app.append(&PredefinedMenuItem::separator());
        let _ = app.append(&MenuItem::with_id(
            "quit",
            "Quit Jetfish",
            true,
            accel("CmdOrCtrl+Q"),
        ));

        app
    }

    /// File menu: window/tab creation, splits, and close ops.
    fn build_file_menu() -> Submenu {
        let file = Submenu::new("File", true);

        let _ = file.append(&MenuItem::with_id(
            "new-window",
            "New Window",
            true,
            accel("CmdOrCtrl+N"),
        ));
        let _ = file.append(&MenuItem::with_id(
            "new-tab",
            "New Tab",
            true,
            accel("CmdOrCtrl+T"),
        ));
        let _ = file.append(&PredefinedMenuItem::separator());
        let _ = file.append(&MenuItem::with_id(
            "split-right",
            "Split Right",
            true,
            accel("CmdOrCtrl+D"),
        ));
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
        let _ = file.append(&MenuItem::with_id(
            "split-up",
            "Split Up",
            true,
            accel("CmdOrCtrl+Shift+I"),
        ));
        let _ = file.append(&PredefinedMenuItem::separator());
        let _ = file.append(&MenuItem::with_id(
            "close",
            "Close",
            true,
            accel("CmdOrCtrl+W"),
        ));
        let _ = file.append(&MenuItem::with_id(
            "close-tab",
            "Close Tab",
            true,
            accel("CmdOrCtrl+Alt+W"),
        ));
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

    /// Edit menu: clipboard ops mirroring the keyboard shortcuts.
    fn build_edit_menu() -> Submenu {
        let edit = Submenu::new("Edit", true);

        let _ = edit.append(&MenuItem::with_id(
            "copy",
            "Copy",
            true,
            accel("CmdOrCtrl+C"),
        ));
        let _ = edit.append(&MenuItem::with_id(
            "paste",
            "Paste",
            true,
            accel("CmdOrCtrl+V"),
        ));

        edit
    }

    /// View menu: font-size controls (not surface zoom: the font size
    /// drives the cell grid and reflows the terminal).
    fn build_view_menu() -> Submenu {
        let view = Submenu::new("View", true);

        let _ = view.append(&MenuItem::with_id(
            "zoom-reset",
            "Reset Font Size",
            true,
            accel("CmdOrCtrl+0"),
        ));
        let increase = MenuItem::with_id("zoom-in", "Increase Font Size", true, None);
        // '+' isn't representable by the Code-based `Accelerator` (`=` is the
        // unshifted key); use the Key-based form so the menu shows '+'.
        let _ = increase.set_key_accelerator(Some(KeyAccelerator::new(
            CMD_OR_CTRL,
            Key::Character("+".into()),
        )));
        let _ = view.append(&increase);
        let _ = view.append(&MenuItem::with_id(
            "zoom-out",
            "Decrease Font Size",
            true,
            accel("CmdOrCtrl+-"),
        ));

        view
    }

    /// Window menu: standard window ops, `fullscreen` where macOS expects it.
    fn build_window_menu() -> Submenu {
        let window = Submenu::new("Window", true);

        let _ = window.append(&PredefinedMenuItem::minimize(Some("Minimize")));
        let _ = window.append(&PredefinedMenuItem::zoom(Some("Zoom")));
        let _ = window.append(&PredefinedMenuItem::fullscreen(Some("Enter Full Screen")));
        let _ = window.append(&PredefinedMenuItem::separator());
        let _ = window.append(&PredefinedMenuItem::bring_all_to_front(Some(
            "Bring All to Front",
        )));

        window
    }

    fn accel(s: &str) -> Option<Accelerator> {
        s.parse::<Accelerator>().ok()
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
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
}

pub(crate) use imp::{install_dock_menu, install_menu, poll_menu_events, rebuild_dock_menu};
