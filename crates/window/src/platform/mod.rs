// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Platform-specific behavior facades. Simple value differences use
//! `cfg_select!`. The macOS-only pieces stay `#[cfg]`-gated.

use std::time::Duration;

use compact_str::CompactString;
use raw_window_handle::HasDisplayHandle;
use winit::keyboard::{KeyCode, ModifiersState};

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod base;
pub(crate) mod menu;

/// The quiet period after the last macOS `Resized` event before
/// the `presentWithTransaction` resize flag is turned back off.
pub(crate) const RESIZE_QUIET: Duration = Duration::from_millis(32);

/// Whether to exit when the last window closes: macOS apps stay running,
/// other platforms exit.
pub(crate) const EXIT_ON_LAST_WINDOW: bool = cfg_select! {
    target_os = "macos" => false,
    _ => true,
};

/// Builds the winit event loop.
pub(crate) fn event_loop() -> Result<winit::event_loop::EventLoop, winit::error::EventLoopError> {
    winit::event_loop::EventLoop::new()
}

/// Returns whether the copy/paste chord is pressed, Cmd on macOS,
/// `Ctrl+Shift` elsewhere.
pub(crate) fn copy_paste_mods(mods: ModifiersState) -> bool {
    cfg_select! {
        target_os = "macos" => mods.meta_key(),
        _ => mods.control_key() && mods.shift_key(),
    }
}

/// Returns whether the link-open modifier is pressed, Cmd on macOS, Alt
/// elsewhere.
pub(crate) const fn link_modifier(mods: ModifiersState) -> bool {
    cfg_select! {
        target_os = "macos" => mods.contains(ModifiersState::META),
        _ => mods.contains(ModifiersState::ALT),
    }
}

/// Returns whether the copy-command-output chord is pressed,
/// `Cmd+Shift+C` on macOS, `Ctrl+Shift+O` elsewhere.
pub(crate) fn copy_output_chord(mods: ModifiersState) -> bool {
    cfg_select! {
        target_os = "macos" => mods.meta_key() && mods.shift_key(),
        _ => mods.control_key() && mods.shift_key(),
    }
}

/// Returns the key bound to copy-command-output.
pub(crate) const fn copy_output_key() -> KeyCode {
    cfg_select! {
        target_os = "macos" => KeyCode::KeyC,
        _ => KeyCode::KeyO,
    }
}

/// Returns the text sent to the engine for a key press.
pub(crate) fn event_text<'a>(
    _event: &'a winit::event::KeyEvent,
    text: Option<&'a str>,
) -> Option<&'a str> {
    cfg_select! {
        target_os = "macos" => _event.text_with_all_modifiers.as_deref().or(text),
        _ => text,
    }
}

/// Shows a desktop notification, `OSC 9` or `OSC 777`, best-effort.
pub(crate) fn notify(message: &str) {
    cfg_select! {
        target_os = "macos" => {
            let text = message.replace('"', "\\\"");
            let script = format!("display notification \"{text}\" with title \"jetfish\"");
            let _ = std::process::Command::new("osascript")
                .args(["-e", &script])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        _ => {
            let _ = std::process::Command::new("notify-send")
                .args([env!("CARGO_PKG_NAME"), message])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

/// Returns the native display handle for the GL backend, `None` where the
/// backend doesn't need one.
pub(crate) fn display_handle(
    el: &winit::event_loop::EventLoop,
) -> Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>> {
    cfg_select! {
        all(unix, not(target_os = "macos")) => Some(Box::new(el.owned_display_handle())),
        _ => {
            let _ = el;
            None
        }
    }
}

/// Returns the startup-notification token the launcher passed for the first
/// window, Linux and the BSDs.
pub(crate) fn activation_token() -> Option<CompactString> {
    cfg_select! {
        any(
            target_os = "linux",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd"
        ) => std::env::var("XDG_ACTIVATION_TOKEN")
            .or_else(|_| std::env::var("DESKTOP_STARTUP_ID"))
            .ok()
            .map(CompactString::from),
        _ => None,
    }
}

pub(crate) fn window_attributes(
    display: &dyn HasDisplayHandle,
    mut attrs: winit::window::WindowAttributes,
    class: Option<&str>,
    activation_token: Option<&str>,
) -> winit::window::WindowAttributes {
    cfg_select! {
        target_os = "macos" => {
            use winit::platform::macos::WindowAttributesMacOS;
            use winit::window::PlatformWindowAttributes;
            // A transparent titlebar so the surface background shows through it.
            attrs = attrs.with_platform_attributes(
                WindowAttributesMacOS::default()
                    .with_titlebar_transparent(true)
                    .with_fullsize_content_view(false)
                    .box_clone(),
            );
        }
        any(
            target_os = "linux",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd"
        ) => {
            use raw_window_handle::RawDisplayHandle;
            use winit::window::ActivationToken;
            let name = class.unwrap_or("fish.jet.terminal");
            match display.display_handle().map(|h| h.as_raw()) {
                Ok(RawDisplayHandle::Wayland(_)) => {
                    use winit::platform::wayland::WindowAttributesWayland;
                    let mut wayland = WindowAttributesWayland::default().with_name(name, name);
                    if let Some(token) = activation_token {
                        wayland = wayland
                            .with_activation_token(ActivationToken::from_raw(token.to_owned()));
                    }
                    attrs = attrs.with_platform_attributes(Box::new(wayland));
                }
                #[cfg(feature = "x11")]
                Ok(RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)) => {
                    use winit::platform::x11::WindowAttributesX11;
                    let mut x11 = WindowAttributesX11::default().with_name(name, name);
                    if let Some(token) = activation_token {
                        x11 =
                            x11.with_activation_token(ActivationToken::from_raw(token.to_owned()));
                    }
                    attrs = attrs.with_platform_attributes(Box::new(x11));
                }
                _ => {}
            }
        }
        _ => {}
    }
    let _ = (display, class, activation_token);
    attrs
}

pub(crate) fn set_background(w: &dyn winit::window::Window, bg: [f32; 4]) {
    cfg_select! {
        target_os = "macos" => {
            base::set_background(w, bg);
        }
        _ => {
            let _ = (w, bg);
        }
    }
}

pub(crate) fn set_represented_url(w: &dyn winit::window::Window, path: &std::path::Path) {
    cfg_select! {
        target_os = "macos" => {
            base::set_represented_url(w, path);
        }
        _ => {
            let _ = (w, path);
        }
    }
}

pub(crate) fn configure_surface(s: &wgpu::Surface<'static>, bg: [f32; 4]) {
    cfg_select! {
        target_os = "macos" => {
            base::configure_metal_layer(s, bg);
        }
        _ => {
            let _ = (s, bg);
        }
    }
}

/// Toggles Metal's `presentWithTransaction` for a live resize.
pub(crate) fn set_presents_with_transaction(s: &wgpu::Surface<'static>, resizing: bool) {
    cfg_select! {
        target_os = "macos" => {
            base::set_presents_with_transaction(s, resizing);
        }
        _ => {
            let _ = (s, resizing);
        }
    }
}
