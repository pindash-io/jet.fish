// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Rendering state.
//!
//! Color resolution, palette, cursor shape/visibility, and image payloads.

#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
use glam::USizeVec2;
use jetfish_color::{ColorPair, Palette};
use jetfish_command::DefaultColor;
use jetfish_globals::Bold;
use jetfish_image::Image;
use jetfish_style::Attrs;
#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
use log::info;
use vtty::{ColorId, CursorStyle, SgrFlags, TermFlags};

use crate::CellScreen;

/// The kitty `U=1` placeholder character.
///
/// Fg color encodes the image id and the underline color
/// encodes the placement id.
#[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
const IMAGE_PLACEHOLDER: char = '\u{10EEEE}';

impl CellScreen {
    /// Returns `true` if the cursor is currently visible, `CSI ?25h/l`.
    #[must_use]
    pub fn cursor_visible(&self) -> bool {
        self.buf.flags.contains(TermFlags::CURSOR_VISIBLE)
    }

    /// Returns `true` if the cursor should blink, `DEC 12`, `CSI ?12h/l`.
    #[must_use]
    pub fn cursor_blink(&self) -> bool {
        self.buf.flags.contains(TermFlags::CURSOR_BLINK)
    }

    /// Returns `true` if any cell carries the `SGR 5` blink attribute.
    #[must_use]
    pub fn has_blink(&self) -> bool {
        self.styles.iter().any(|a| a.flags().intersects(SgrFlags::BLINK | SgrFlags::BLINK_RAPID))
    }

    /// Returns the `DECSCUSR` cursor shape.
    ///
    /// - `0` = block.
    /// - `1` = bar.
    /// - `2` = underline.
    #[must_use]
    pub fn cursor_shape(&self) -> CursorStyle {
        self.buf.cursor_shape
    }

    /// Returns the active hyperlink URL, `OSC 8`.
    #[must_use]
    pub fn hyperlink(&self) -> Option<&str> {
        self.pen_hyperlink.as_deref().map(|h| h.uri.as_str())
    }

    /// Returns the current `SGR 58` underline color, if set.
    #[must_use]
    pub fn pen_underline_color(&self) -> Option<ColorId> {
        self.pen.underline_color()
    }

    /// Returns the pen as stored in cells.
    #[must_use]
    pub fn pen_attrs(&self) -> Attrs {
        self.pen
    }

    /// Returns the default color, `OSC 10/11/12` as `0xRRGGBBAA`.
    #[must_use]
    pub fn default_color(&self, target: DefaultColor) -> Option<u32> {
        match target {
            DefaultColor::Foreground => self.active_palette().default_fg(),
            DefaultColor::Background => self.active_palette().default_bg(),
            DefaultColor::Cursor => Some(self.shared.theme.defaults.cursor),
        }
    }

    /// Returns the palette entry, `OSC 4` overriding the static table, as
    /// `0xRRGGBBAA`.
    #[must_use]
    pub fn palette_color(&self, index: usize) -> u32 {
        self.active_palette().get(ColorId::from(index)).unwrap_or(0)
    }

    /// Resolves a cell's effective foreground. `Default` maps to the screen's
    /// default fg and `Indexed` to the palette. `SGR` 7 inverse then swaps fg
    /// and bg, while `SGR` 2/8, faint/invisible blend toward the background.
    #[must_use]
    #[inline]
    pub fn resolve_fg(&self, a: &Attrs, default_fg: u32, default_bg: u32) -> u32 {
        self.resolve_pair(a, default_fg, default_bg).fg
    }

    /// Resolves a cell's effective background, see [`Self::resolve_fg`].
    #[must_use]
    #[inline]
    pub fn resolve_bg(&self, a: &Attrs, default_fg: u32, default_bg: u32) -> u32 {
        self.resolve_pair(a, default_fg, default_bg).bg
    }

    /// Resolves both effective colors via [`jetfish_style::resolve_colors`].
    #[must_use]
    #[inline]
    pub fn resolve_pair(&self, a: &Attrs, default_fg: u32, default_bg: u32) -> ColorPair {
        jetfish_style::resolve_colors(
            self.active_palette(),
            a.to_style(),
            self.buf.flags.contains(TermFlags::REVERSE_COLORS),
            default_fg,
            default_bg,
            Bold::is_bright(),
        )
    }

    /// Returns the dynamic color table, 256 + defaults + interned RGBs.
    #[must_use]
    #[inline]
    pub fn palette_colors(&self) -> &Palette {
        self.active_palette()
    }

    /// Materializes a kitty `U=1` virtual placement. Returns `true` if
    /// consumed.
    #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
    pub fn materialize_placeholder_if(&mut self, text: &str) -> bool {
        if !text.starts_with(IMAGE_PLACEHOLDER) {
            return false;
        }
        let (image_id, placement_id) = {
            let attrs = self.pen_attrs();
            let palette = self.palette_colors();
            let image_id = palette.rgb(attrs.fg());
            let placement_id = attrs.underline_color().map_or(0, |c| palette.rgb(c));
            (image_id, placement_id)
        };
        if self.buf.images.contains_key(&image_id) {
            // The image was already placed; update the scale in place.
            if let Some(vp) = self.shared.image.parsers.virtual_placement(image_id, placement_id)
                && let Some(img) = self.buf.images.get_mut(&image_id)
            {
                img.cell_size = vp.cell_size;
                img.cell_offset = vp.cell_offset;
                img.z_index = vp.z_index;
            }
            return true;
        }
        let anchor = USizeVec2::new(self.cursor.x, self.cursor.y);
        let Some(image) =
            self.shared.image.parsers.materialize_placeholder(image_id, placement_id, anchor)
        else {
            // The image is unknown; still consume the cell, the tofu must never
            // render.
            info!(target: "image",
                "placeholder: image_id={image_id} placement_id={placement_id} has no image; blanking",
            );
            return true;
        };
        self.buf.place_image(image);
        self.bump_content();
        true
    }

    /// No-op when every image protocol is disabled.
    #[cfg(not(any(feature = "kitty", feature = "iterm2", feature = "sixel")))]
    pub fn materialize_placeholder_if(&mut self, _text: &str) -> bool {
        false
    }

    /// Returns the most recently decoded image, Sixel / kitty / iTerm2.
    #[must_use]
    #[cfg(any(feature = "kitty", feature = "iterm2", feature = "sixel"))]
    pub fn image(&self) -> Option<&Image> {
        self.buf.image()
    }

    /// No image when every image protocol is disabled.
    #[must_use]
    #[cfg(not(any(feature = "kitty", feature = "iterm2", feature = "sixel")))]
    pub const fn image(&self) -> Option<&Image> {
        None
    }
}
