// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Platform-specific behavior facades. Simple value differences use
//! `cfg_select!`; the macOS-only pieces (live-resize, Metal, titlebar) stay
//! `#[cfg]`-gated because they use platform-specific types.

use std::time::Duration;

use winit::keyboard::{KeyCode, ModifiersState};

/// Quiet period after the last macOS `Resized` event before the
/// `presentWithTransaction` resize flag is turned back off.
pub(crate) const RESIZE_QUIET: Duration = Duration::from_millis(32);

/// macOS live-resize state; inert elsewhere.
#[cfg(target_os = "macos")]
#[derive(Default)]
pub(crate) struct LiveResize {
    resizing: bool,
    quiet: Option<std::time::Instant>,
}

#[cfg(not(target_os = "macos"))]
#[derive(Default)]
pub(crate) struct LiveResize;

#[cfg(target_os = "macos")]
impl LiveResize {
    /// Records a resize event.
    pub(crate) fn begin(&mut self) {
        self.quiet = Some(std::time::Instant::now());
    }

    /// Update the resizing flag; returns true when it changed.
    pub(crate) const fn set(&mut self, resizing: bool) -> bool {
        if self.resizing == resizing {
            return false;
        }
        self.resizing = resizing;
        true
    }

    /// True once the resize stream has been quiet for `quiet`.
    pub(crate) fn settle(&mut self, quiet: Duration) -> bool {
        if self.resizing && self.quiet.is_some_and(|t| t.elapsed() >= quiet) {
            self.quiet = None;
            self.resizing = false;
            return true;
        }
        false
    }
}

#[cfg(not(target_os = "macos"))]
impl LiveResize {
    pub(crate) fn begin(&mut self) {}

    pub(crate) fn set(&mut self, resizing: bool) -> bool {
        let _ = resizing;
        false
    }

    pub(crate) fn settle(&mut self, quiet: Duration) -> bool {
        let _ = quiet;
        false
    }
}

/// The copy/paste chord: Cmd on macOS, Ctrl+Shift elsewhere.
pub(crate) fn copy_paste_mods(mods: ModifiersState) -> bool {
    cfg_select! {
        target_os = "macos" => mods.meta_key(),
        _ => mods.control_key() && mods.shift_key(),
    }
}

/// The link-open modifier: Cmd on macOS, Alt elsewhere.
pub(crate) const fn link_modifier(mods: ModifiersState) -> bool {
    cfg_select! {
        target_os = "macos" => mods.contains(ModifiersState::META),
        _ => mods.contains(ModifiersState::ALT),
    }
}

/// Copy-command-output chord: Cmd+Shift+C on macOS, Ctrl+Shift+O elsewhere.
pub(crate) fn copy_output_chord(mods: ModifiersState) -> bool {
    cfg_select! {
        target_os = "macos" => mods.meta_key() && mods.shift_key(),
        _ => mods.control_key() && mods.shift_key(),
    }
}

/// The key bound to copy-command-output.
pub(crate) const fn copy_output_key() -> KeyCode {
    cfg_select! {
        target_os = "macos" => KeyCode::KeyC,
        _ => KeyCode::KeyO,
    }
}

/// The text sent to the engine for a key press.
pub(crate) fn event_text<'a>(
    event: &'a winit::event::KeyEvent,
    text: Option<&'a str>,
) -> Option<&'a str> {
    cfg_select! {
        target_os = "macos" => event.text_with_all_modifiers.as_deref().or(text),
        _ => text,
    }
}

/// Show a desktop notification (OSC 9 / OSC 777), best-effort.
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

/// Builds the winit event loop.
pub(crate) fn event_loop() -> Result<winit::event_loop::EventLoop, winit::error::EventLoopError> {
    winit::event_loop::EventLoop::new()
}

pub(crate) fn window_attributes(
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
                    .with_fullsize_content_view(false)
                    .with_titlebar_transparent(true)
                    .box_clone(),
            );
        }
        target_os = "linux" => {
            use winit::platform::wayland::WindowAttributesWayland;
            use winit::window::ActivationToken;
            let name = class.unwrap_or(env!("CARGO_PKG_NAME"));
            let mut wayland = WindowAttributesWayland::default().with_name(name, name);
            if let Some(token) = activation_token {
                wayland =
                    wayland.with_activation_token(ActivationToken::from_raw(token.to_owned()));
            }
            attrs = attrs.with_platform_attributes(Box::new(wayland));
        }
        _ => {}
    }
    let _ = (class, activation_token);
    attrs
}

pub(crate) fn set_background(w: &dyn winit::window::Window, bg: [f32; 4]) {
    cfg_select! {
        target_os = "macos" => {
            macos_set_background(w, bg);
        }
        _ => {
            let _ = (w, bg);
        }
    }
}

pub(crate) fn set_represented_url(w: &dyn winit::window::Window, path: &std::path::Path) {
    cfg_select! {
        target_os = "macos" => {
            macos_set_represented_url(w, path);
        }
        _ => {
            let _ = (w, path);
        }
    }
}

pub(crate) fn configure_surface(s: &wgpu::Surface<'static>, bg: [f32; 4]) {
    cfg_select! {
        target_os = "macos" => {
            configure_metal_layer(s, bg);
        }
        _ => {
            let _ = (s, bg);
        }
    }
}

#[cfg(target_os = "macos")]
/// Sets the macOS window's appearance (dark/light) to match the surface
/// background, so the opaque titlebar and its text + traffic lights stay
/// readable and clickable.
fn macos_set_background(w: &dyn winit::window::Window, bg: [f32; 4]) {
    use objc2_app_kit::{
        NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
        NSColor, NSView,
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = w.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return;
    };
    // SAFETY: the NSView pointer is valid for the window's lifetime.
    unsafe {
        let view: &NSView = &*(h.ns_view.as_ptr() as *const NSView);
        let Some(window) = view.window() else { return };
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(
            bg[0] as _, bg[1] as _, bg[2] as _, bg[3] as _,
        );
        window.setBackgroundColor(Some(&color));
        // Match the titlebar's text + traffic lights to the background's
        // luminance (Rec. 709).
        let lum = 0.2126 * bg[0] + 0.7152 * bg[1] + 0.0722 * bg[2];
        let name = if lum < 0.5 {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        };
        if let Some(appearance) = NSAppearance::appearanceNamed(name) {
            window.setAppearance(Some(&appearance));
        }
    }
}

#[cfg(target_os = "macos")]
/// Sets the titlebar proxy icon (the folder next to the title) to the shell's
/// OSC 7 working directory.
fn macos_set_represented_url(w: &dyn winit::window::Window, path: &std::path::Path) {
    use std::ffi::CString;
    use std::ptr::NonNull;

    use objc2_app_kit::NSView;
    use objc2_foundation::{NSString, NSURL};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Some(path) = path.to_str() else { return };
    let Ok(cstr) = CString::new(path) else { return };
    let Ok(handle) = w.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return;
    };
    // SAFETY: the NSView pointer is valid for the window's lifetime; the C
    // string stays alive for the duration of the call.
    unsafe {
        let view: &NSView = &*(h.ns_view.as_ptr() as *const NSView);
        let Some(window) = view.window() else { return };
        let Some(path) = NSString::stringWithUTF8String(
            NonNull::new(cstr.as_ptr().cast_mut()).expect("non-null C string"),
        ) else {
            return;
        };
        let url = NSURL::fileURLWithPath(&path);
        window.setRepresentedURL(Some(&url));
    }
}

#[cfg(target_os = "macos")]
/// Configure the macOS Metal layer.
///
/// Batch presents, pin top-left, redisplay on bounds change, match the
/// background.
fn configure_metal_layer(s: &wgpu::Surface<'static>, bg: [f32; 4]) {
    // SAFETY: `as_hal` is the wgpu-provided safe downcast to the Metal backend.
    unsafe {
        if let Some(x) = s.as_hal::<wgpu::hal::api::Metal>() {
            let layer = x.render_layer().lock();
            layer.setPresentsWithTransaction(false);
            layer.setContentsGravity(objc2_quartz_core::kCAGravityTopLeft);
            layer.setNeedsDisplayOnBoundsChange(true);
            let color = objc2_core_graphics::CGColor::new_srgb(
                bg[0] as f64,
                bg[1] as f64,
                bg[2] as f64,
                1.0,
            );
            layer.setBackgroundColor(Some(&color));
        }
    }
}
