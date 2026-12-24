// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! macOS window and surface behavior.

/// Sets the window's appearance, dark/light to match the surface background.
pub(super) fn set_background(w: &dyn winit::window::Window, bg: [f32; 4]) {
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
        // Rec. 709 luminance.
        let lum = 0.2126 * bg[0] + 0.7152 * bg[1] + 0.0722 * bg[2];
        let name = if lum < 0.5 { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua };
        if let Some(appearance) = NSAppearance::appearanceNamed(name) {
            window.setAppearance(Some(&appearance));
        }
    }
}

/// Sets the titlebar proxy icon to the shell's `OSC 7` working directory.
pub(super) fn set_represented_url(w: &dyn winit::window::Window, path: &std::path::Path) {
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

/// Configures the Metal layer.
///
/// Batch presents, pin top-left, redisplay on bounds change, match the
/// background.
pub(super) fn configure_metal_layer(s: &wgpu::Surface<'static>, bg: [f32; 4]) {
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

/// Toggles Metal's `presentWithTransaction`.
pub(super) fn set_presents_with_transaction(s: &wgpu::Surface<'static>, resizing: bool) {
    // SAFETY: `as_hal` is the wgpu-provided safe downcast to the Metal backend.
    unsafe {
        if let Some(x) = s.as_hal::<wgpu::hal::api::Metal>() {
            let layer = x.render_layer().lock();
            layer.setPresentsWithTransaction(resizing);
        }
    }
}
