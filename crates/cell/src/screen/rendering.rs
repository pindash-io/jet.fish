// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Rendering state: color resolution, palette, cursor shape/visibility, and
//! image payloads.

use glam::USizeVec2;

use vtty::{ColorId, CursorStyle, SgrFlags, TermFlags};

use jetfish_command::DefaultColor;
use jetfish_globals::Bold;
use jetfish_image::Image;
use jetfish_log::log;
use jetfish_protocol::{Attrs, Palette};

use crate::CellScreen;

/// The kitty `U=1` placeholder character: the fg color encodes the image id
/// and the underline color encodes the placement id.
const IMAGE_PLACEHOLDER: char = '\u{10EEEE}';

impl CellScreen {
    /// Whether the cursor is currently visible (`CSI ?25h/l`).
    pub fn cursor_visible(&self) -> bool {
        self.buf.flags.contains(TermFlags::CURSOR_VISIBLE)
    }

    /// Whether the cursor should blink (DEC 12 `CSI ?12h/l`).
    pub fn cursor_blink(&self) -> bool {
        self.buf.flags.contains(TermFlags::CURSOR_BLINK)
    }

    /// Whether any cell carries the SGR 5 blink attribute (so the host knows
    /// to run the text-blink tick). Scans the dedup'd style table: O(styles),
    /// not O(cells).
    pub fn has_blink(&self) -> bool {
        self.styles.iter().any(|a| {
            a.flags().intersects(SgrFlags::BLINK | SgrFlags::BLINK_RAPID)
        })
    }

    /// The DECSCUSR cursor shape: 0 = block, 1 = bar, 2 = underline.
    #[must_use]
    pub fn cursor_shape(&self) -> CursorStyle {
        self.buf.cursor_shape
    }

    /// The active hyperlink URL (OSC 8).
    pub fn hyperlink(&self) -> Option<&str> {
        self.pen_hyperlink.as_deref().map(|h| h.uri.as_str())
    }

    /// The current SGR 58 underline color, if set.
    #[must_use]
    pub fn pen_underline_color(&self) -> Option<ColorId> {
        self.pen.underline_color()
    }

    /// The pen as stored in cells: the packed [`Attrs`] (fg / bg / flags /
    /// underline style / underline color in one value).
    #[must_use]
    pub fn pen_attrs(&self) -> Attrs {
        self.pen
    }

    /// A default color (OSC 10/11/12) as 0xRRGGBBAA.
    #[must_use]
    pub fn default_color(&self, target: DefaultColor) -> Option<u32> {
        match target {
            DefaultColor::Foreground => self.active_palette().default_fg(),
            DefaultColor::Background => self.active_palette().default_bg(),
            DefaultColor::Cursor => Some(self.shared.theme.defaults.cursor),
        }
    }

    /// A palette entry (OSC 4 overrides the static table) as 0xRRGGBBAA.
    #[must_use]
    pub fn palette_color(&self, index: usize) -> u32 {
        self.active_palette().get(ColorId::from(index)).unwrap_or(0)
    }

    /// Resolve a cell's effective foreground: `Default` → the screen's
    /// default fg, `Indexed` → the palette, then SGR 7 inverse swaps fg/bg
    /// and SGR 2/8 (faint/invisible) blend toward the background.
    #[must_use]
    pub fn resolve_fg(
        &self,
        a: &Attrs,
        default_fg: u32,
        default_bg: u32,
    ) -> u32 {
        self.resolve_pair(a, default_fg, default_bg).0
    }

    /// Resolve a cell's effective background (see [`Self::resolve_fg`]).
    #[must_use]
    pub fn resolve_bg(
        &self,
        a: &Attrs,
        default_fg: u32,
        default_bg: u32,
    ) -> u32 {
        self.resolve_pair(a, default_fg, default_bg).1
    }

    /// Both effective colors via [`jetfish_protocol::resolve_colors`]: DECSCNM
    /// reverse → bold→bright → palette → faint/invisible/inverse. Use this once,
    /// not `resolve_fg` + `resolve_bg`, which each run the palette lookup.
    #[must_use]
    pub fn resolve_pair(
        &self,
        a: &Attrs,
        default_fg: u32,
        default_bg: u32,
    ) -> (u32, u32) {
        jetfish_protocol::resolve_colors(
            self.active_palette(),
            a.to_style(),
            self.buf.flags.contains(TermFlags::REVERSE_COLORS),
            default_fg,
            default_bg,
            Bold::is_bright(),
        )
    }

    /// Borrow the dynamic color table (256 + defaults + interned RGBs).
    pub fn palette_colors(&self) -> &Palette {
        self.active_palette()
    }

    /// Materialize a kitty `U=1` virtual placement when `text` starts with
    /// `U+10EEEE`: the fg color encodes the image id, the underline color the
    /// placement id. Returns whether the placeholder cells were consumed. An
    /// already-placed image is re-anchored from the latest `a=p`, not decoded.
    pub fn materialize_placeholder_if(&mut self, text: &str) -> bool {
        if !text.starts_with(IMAGE_PLACEHOLDER) {
            return false;
        }
        let (image_id, placement_id) = {
            let attrs = self.pen_attrs();
            let palette = self.palette_colors();
            let image_id = palette.rgb(attrs.fg());
            let placement_id =
                attrs.underline_color().map_or(0, |c| palette.rgb(c));
            (image_id, placement_id)
        };
        if self.buf.images.contains_key(&image_id) {
            // Already placed: a resize re-sent `a=p` with a new `c`/`r` box.
            // Update the scale in place (pixels + anchor are unchanged).
            if let Some(vp) = self
                .shared
                .image
                .parsers
                .virtual_placement(image_id, placement_id)
                && let Some(img) = self.buf.images.get_mut(&image_id)
            {
                img.cell_size = vp.cell_size;
                img.cell_offset = vp.cell_offset;
                img.z_index = vp.z_index;
            }
            return true;
        }
        let anchor = USizeVec2::new(self.cursor.x, self.cursor.y);
        let Some(image) = self.shared.image.parsers.materialize_placeholder(
            image_id,
            placement_id,
            anchor,
        ) else {
            // The image is unknown (e.g. a failed `t=f` conversion). Still
            // consume the cell: the U+10EEEE tofu must never render.
            log!(
                "image",
                "placeholder: image_id={image_id} placement_id={placement_id} has no image; blanking",
            );
            return true;
        };
        self.buf.place_image(image);
        self.bump_content();
        true
    }

    /// The most recently decoded image (Sixel / kitty / iTerm2).
    pub fn image(&self) -> Option<&Image> {
        self.buf.image()
    }
}
