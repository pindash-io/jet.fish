// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! iTerm2 inline images protocol (`OSC 1337;File=...`), per the [iTerm2 images]
//! reference.
//!
//! ```notrust
//! esc ] 1337 ; File=name=...;size=...;width=...;height=...;inline=1 : <base64>
//! `BEL`/st ```
//!
//! [iTerm2 images]: <https://iterm2.com/documentation-images.html>

use alloc::sync::Arc;
use alloc::vec::Vec;

use bases::Base64;
use compact_str::CompactString;
use glam::{USizeVec2, UVec2};

use crate::{Image, ImageCtx};

/// A parsed iTerm2 inline image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Iterm2Image {
    /// The `name=` argument (a filename/key, informational).
    pub name: Option<CompactString>,
    /// The display width (`width=`), if any.
    pub width: Option<Resize>,
    /// The display height (`height=`), if any.
    pub height: Option<Resize>,
    /// Whether to preserve the aspect ratio (`preserveAspectRatio=1`,
    /// the default). `preserveAspectRatio=0` stretches.
    pub preserve_aspect_ratio: bool,
    /// The `WezTerm` extension: `doNotMoveCursor=1` leaves the cursor in place
    /// (TUIs on the bottom row). Otherwise it moves right of the image.
    pub do_not_move_cursor: bool,
    /// The decoded file bytes (base64 to PNG/raw).
    pub bytes: Vec<u8>,
}

/// An iTerm2 image size argument (`width=`/`height=`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resize {
    /// Number of character cells (no unit).
    Cells(u32),
    /// Number of pixels (`Npx`).
    Pixels(u32),
    /// Percentage of the window (`N%`).
    Percent(u32),
    /// Computed from the original image size (`auto` or omitted).
    Auto,
}

/// Parses an `OSC 1337;File=...` parameter list. `None` when not `inline=1`
/// or the base64 is invalid.
#[must_use]
pub fn parse_iterm2(params: &[&[u8]]) -> Option<Iterm2Image> {
    let (first, rest) = match params {
        // The first body param carries the `File=` prefix.
        [b"1337", [b'F', b'i', b'l', b'e', b'=', first @ ..], rest @ ..] => (first, rest),
        _ => return None,
    };

    // Skip the key-value parse when no `inline=` key is present: the probe
    // shape (name/size only) carries no image.
    if !first.starts_with(b"inline=") && !rest.iter().any(|p| p.starts_with(b"inline=")) {
        return None;
    }

    let mut name: Option<CompactString> = None;
    let mut width = None;
    let mut height = None;
    let mut preserve_aspect_ratio = true;
    let mut do_not_move_cursor = false;
    let mut inline = false;
    let mut contents: Option<&[u8]> = None;

    for (i, (key, mut value)) in [first]
        .iter()
        .chain(rest.iter())
        .filter_map(|pair| pair.split_once(|&b| b == b'='))
        .enumerate()
    {
        // The last param carries the base64 after the first ':'.
        if i == rest.len()
            && let Some((left, right)) = value.split_once(|&b| b == b':')
        {
            value = left;
            contents = Some(right);
        }

        match key {
            // Defer the copy: the no-inline case returns below without
            // ever using it.
            b"name" => name = CompactString::from_utf8(value).ok(),
            b"width" => width = parse_resize(value),
            b"height" => height = parse_resize(value),
            b"preserveAspectRatio" => preserve_aspect_ratio = value != b"0",
            b"doNotMoveCursor" => do_not_move_cursor = value == b"1",
            b"inline" => inline = value == b"1",
            _ => {}
        }
    }

    if !inline {
        return None;
    }
    let bytes = Base64::decode(contents?).ok()?;

    Some(Iterm2Image { name, width, height, preserve_aspect_ratio, do_not_move_cursor, bytes })
}

/// Parses an iTerm2 `width=`/`height=` value.
///
/// `N` cells, `Npx` pixels, `N%` window percent, or `auto`/empty for auto.
fn parse_resize(value: &[u8]) -> Option<Resize> {
    if value.is_empty() || value == b"auto" {
        return Some(Resize::Auto);
    }
    let first_nondigit = value.iter().position(|b| !b.is_ascii_digit());
    let Some(pos) = first_nondigit else {
        return CompactString::from_utf8(value).ok()?.parse().ok().map(Resize::Cells);
    };
    let (num, unit) = value.split_at(pos);
    let n: u32 = CompactString::from_utf8(num).ok()?.parse().ok()?;
    let resize = match unit {
        b"%" => Resize::Percent(n),
        b"px" => Resize::Pixels(n),
        _ => return None,
    };
    Some(resize)
}

/// Decodes an iTerm2 inline image payload to `(width, height, RGBA8)` with
/// the configured backend, `simple` = PNG, else the `image` crate's features.
#[must_use]
pub(crate) fn decode_iterm2(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    crate::decode_image(bytes)
}

/// Decodes and lays out an iTerm2 inline image at the cursor.
#[must_use]
pub fn place_iterm2(img: &Iterm2Image, ctx: ImageCtx) -> Option<Image> {
    let (w, h, rgba) = decode_iterm2(&img.bytes)?;
    Some(Image::new_with_iterm2(
        USizeVec2::new(
            ctx.cursor_col.saturating_sub(1),
            ctx.screen_start + ctx.cursor_row.saturating_sub(1),
        ),
        UVec2::new(w, h),
        Arc::from(rgba),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_png() {
        // "aaaa" base64-decodes to 3 bytes; PNG validity is the host's job.
        let params: [&[u8]; 4] = [b"1337", b"File=name=hello.png", b"size=3", b"inline=1:AAAA"];
        let img = parse_iterm2(&params).unwrap();
        assert_eq!(img.name.as_deref(), Some("hello.png"));
        assert!(!img.do_not_move_cursor);
        assert!(img.preserve_aspect_ratio);
        assert_eq!(img.bytes, vec![0, 0, 0]);
    }

    #[test]
    fn single_parameter_form() {
        let params: [&[u8]; 2] = [b"1337", b"File=inline=1:AAAA"];
        let img = parse_iterm2(&params).unwrap();
        assert_eq!(img.bytes, vec![0, 0, 0]);
    }

    #[test]
    fn resize_units() {
        assert_eq!(parse_resize(b"10"), Some(Resize::Cells(10)));
        assert_eq!(parse_resize(b"50px"), Some(Resize::Pixels(50)));
        assert_eq!(parse_resize(b"25%"), Some(Resize::Percent(25)));
        assert_eq!(parse_resize(b"auto"), Some(Resize::Auto));
        assert_eq!(parse_resize(b""), Some(Resize::Auto));
        assert_eq!(parse_resize(b"abc"), None);
    }

    #[test]
    fn rejects_non_inline() {
        let params: [&[u8]; 2] = [b"1337", b"File=inline=0:AAAA"];
        assert!(parse_iterm2(&params).is_none());
    }
}
