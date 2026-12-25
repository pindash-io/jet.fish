// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! macOS Dock menu.

use std::ptr::null_mut;
use std::sync::Once;
use std::sync::atomic::{AtomicPtr, Ordering};

use compact_str::format_compact;
use muda::{CheckMenuItem, ContextMenu, Menu, MenuItem, PredefinedMenuItem};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSMenu};
use objc2_foundation::{NSObject, NSObjectProtocol};

use super::DockTab;

/// The strong reference to the dock menu's `NSMenu`.
static DOCK_MENU: AtomicPtr<NSMenu> = AtomicPtr::new(null_mut());

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "JetfishAppDelegate"]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method_id(applicationDockMenu:))]
        #[allow(
            non_snake_case,
            reason = "the selector `applicationDockMenu:` must match its Objective-C name"
        )]
        fn applicationDockMenu(&self, _sender: &NSApplication) -> Option<Retained<NSMenu>> {
            // SAFETY: `DOCK_MENU` holds a leaked +1; retain a fresh one
            // for AppKit.
            unsafe { Retained::retain(DOCK_MENU.load(Ordering::Relaxed)) }
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        // SAFETY: the `alloc`/`init` pair follows objc2's
        // designated-initializer contract, and `mtm` pins the
        // construction to the main thread.
        unsafe { msg_send![super(Self::alloc(mtm).set_ivars(())), init] }
    }
}

/// Builds the Dock menu.
pub(super) fn build(tabs: &[DockTab]) -> Menu {
    let dock = Menu::new();
    // Tabs first, like the standard macOS window list, then the actions.
    for t in tabs {
        let label =
            if t.title.is_empty() { format_compact!("Tab {}", t.tab + 1) } else { t.title.clone() };
        let item = CheckMenuItem::with_id(
            format_compact!("switch-tab-{}-{}", t.window, t.tab),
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

/// Retains `menu`'s `NSMenu`, which muda only lends through `ns_menu()`.
pub(super) fn store(menu: &Menu) {
    // SAFETY: `ns_menu()` borrows from the live menu; `retain` takes a +1
    // reference that `into_raw` leaks into the dock-menu pointer.
    let Some(ns_menu) = (unsafe { Retained::retain(menu.ns_menu() as *mut NSMenu) }) else {
        return;
    };
    DOCK_MENU.store(Retained::into_raw(ns_menu), Ordering::Relaxed);
}

/// Registers the `NSApplicationDelegate`, since winit 0.31 registers none:
/// `applicationDockMenu:` lives here rather than being injected onto
/// a nonexistent winit delegate.
pub(super) fn install_delegate() {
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
