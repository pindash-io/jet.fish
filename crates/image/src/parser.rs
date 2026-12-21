// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Pluggable `DCS`/APC image-protocol parsers, Sixel, kitty, and custom, offered in
//! order with the first recognizer winning. See [`crate::sixel`],
//! [`crate::kitty`].

use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use glam::{USizeVec2, UVec2, Vec2};

/// Returns the next decoded-image version, a monotonic stamp the host uses as
/// a cheap change detector, same id + same version => same pixels.
#[must_use]
#[inline]
fn next_version() -> u64 {
    static IMAGE_VERSION: AtomicU64 = AtomicU64::new(0);
    IMAGE_VERSION.fetch_add(1, Ordering::Relaxed)
}

/// The `DCS`/APC image-protocol parser, Sixel, kitty graphics, or custom.
pub trait ImageParser: 'static {
    /// Tries to decode a buffered payload. `final_byte` is `q` for Sixel or
    /// legacy kitty, or `G` for modern kitty.
    fn parse(&mut self, payload: &[u8], final_byte: u8, ctx: ImageCtx) -> ParseOutcome;

    /// Drops protocol state, stored images and the chunk buffer, on `ED` / full reset.
    fn clear(&mut self) {}

    /// Materializes a `U=1` virtual placement for a `U+10EEEE` placeholder
    /// cell. The ids are decoded from the cell's fg and underline colors.
    fn materialize_placeholder(
        &mut self,
        _image_id: u32,
        _placement_id: u32,
        _anchor: USizeVec2,
    ) -> Option<Image> {
        None
    }

    /// Returns the matching `U=1` virtual placement, geometry only, used
    /// to re-anchor/re-scale a placed image when a resize re-sends `a=p`.
    fn virtual_placement(&self, _image_id: u32, _placement_id: u32) -> Option<VirtualPlacement> {
        None
    }
}

/// A decoded terminal image, Sixel / kitty / iTerm2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// The protocol that produced the image. The host
    /// scales Sixel pixels
    /// at 6-per-cell but renders kitty/iTerm2 pixels `1:1` in device pixels.
    pub kind: ImageKind,
    /// The kitty image id, the `i=` key. Sixel/iTerm2 use 0.
    pub id: u32,
    /// The monotonic version, bumped per decode.
    pub version: u64,
    /// The anchor position, `.x` = 0-based cell column, `.y` = full-text line.
    /// the viewport row is `anchor.y - screen_start()` at render time.
    pub anchor: USizeVec2,
    /// The display size in cells, the `c=`/`r=` keys, 0 means the pixel size.
    pub cell_size: UVec2,
    /// The size in pixels.
    pub size: UVec2,
    /// The pixel offset within the starting cell, `X=`/`Y=`, kitty.
    pub cell_offset: UVec2,
    /// The z-index, the `z=` key. Negative draws the image under the text.
    pub z_index: i32,
    /// The pixel aspect ratio, `Pan:Pad`. Sixel default `2:1`, kitty `1:1`.
    pub aspect: UVec2,
    /// The rGBA pixels, `width x height x 4` bytes. Sixel is opaque, alpha 255.
    /// kitty/iTerm2 carry their source alpha for transparent backgrounds.
    pub pixels: Arc<[u8]>,
}

/// The image protocol that produced an [`Image`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// DEC Sixel, pixels are 6-per-cell vertically, aspect-corrected.
    Sixel,
    /// Kitty graphics, pixels are `1:1` device pixels.
    Kitty,
    /// iTerm2 inline images, `1:1` device pixels, like kitty.
    Iterm2,
}

/// A kitty `a=p,U=1` virtual placement.
///
/// Image materializes later, when a `U+10EEEE` placeholder cell carrying
/// the matching ids is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualPlacement {
    /// The kitty image id, the `i=` key, of the transmitted image to draw.
    pub image_id: u32,
    /// The display box in cells, the `c=`/`r=` keys.
    ///
    /// Image is aspect-fitted into it.
    pub cell_size: UVec2,
    /// The pixel offset within the starting cell, `X=`/`Y=`.
    pub cell_offset: UVec2,
    /// The z-index, the `z=` key. Negative draws under the text.
    pub z_index: i32,
}

impl Default for Image {
    #[inline]
    fn default() -> Self {
        Self {
            kind: ImageKind::Kitty,
            id: 0,
            version: next_version(),
            anchor: USizeVec2::ZERO,
            cell_size: UVec2::ZERO,
            size: UVec2::ZERO,
            cell_offset: UVec2::ZERO,
            z_index: 0,
            aspect: UVec2::ONE,
            pixels: Arc::default(),
        }
    }
}

impl Image {
    /// Creates a decoded Sixel image.
    #[must_use]
    pub fn new_with_sixel(
        anchor: USizeVec2,
        size: UVec2,
        aspect: UVec2,
        pixels: Arc<[u8]>,
    ) -> Self {
        Self { kind: ImageKind::Sixel, anchor, size, aspect, pixels, ..Self::default() }
    }

    /// Creates a decoded kitty image.
    #[must_use]
    pub fn new_with_kitty(
        id: u32,
        anchor: USizeVec2,
        cell_size: UVec2,
        size: UVec2,
        cell_offset: UVec2,
        z_index: i32,
        pixels: Arc<[u8]>,
    ) -> Self {
        Self { id, anchor, cell_size, size, cell_offset, z_index, pixels, ..Self::default() }
    }

    /// Creates a decoded iTerm2 image, `1:1` pixels, no id or cell offset.
    #[must_use]
    pub fn new_with_iterm2(anchor: USizeVec2, size: UVec2, pixels: Arc<[u8]>) -> Self {
        Self { kind: ImageKind::Iterm2, anchor, size, pixels, ..Self::default() }
    }

    /// Returns the physical pixels per source pixel.
    ///
    /// Sixel is aspect-corrected, `Pan:Pad`, default `2:1`, kitty
    /// and iTerm2 are `1:1`.
    #[must_use]
    #[inline]
    pub fn pixel_scale(&self) -> Vec2 {
        match self.kind {
            ImageKind::Sixel => Vec2::ONE.with_x(self.aspect.x as f32 / self.aspect.y as f32),
            ImageKind::Kitty | ImageKind::Iterm2 => Vec2::ONE,
        }
    }

    /// Returns the display size in physical pixels, per kitty `a=p`, fitting
    /// the `cxr` box when both are set, taking the exact size when one is,
    /// and the native pixels when neither.
    #[must_use]
    #[inline]
    pub fn display_size(&self, cell: Vec2) -> Vec2 {
        let natural = self.size.as_vec2() * self.pixel_scale();
        // The per-axis scale to the `cxr` box, guarding the division for a
        // zero-sized source; an unset axis is unbounded, so its ratio is ignored.
        let ratio = self.cell_size.as_vec2() * cell / natural.max(Vec2::splat(1.0));
        let scale = match (self.cell_size.x > 0, self.cell_size.y > 0) {
            (true, true) => ratio.min_element(),
            (true, false) => ratio.x,
            (false, true) => ratio.y,
            (false, false) => 1.0,
        };
        natural * scale
    }

    /// Returns the display size in cells, rounded up, for viewport culling.
    #[must_use]
    #[inline]
    pub fn cell_extent(&self, cell: Vec2) -> UVec2 {
        if self.cell_size.x > 0 && self.cell_size.y > 0 {
            return self.cell_size;
        }
        let px = self.display_size(cell);
        (px / cell.max(Vec2::splat(1.0))).ceil().as_uvec2()
    }

    /// Returns `true` if the image's cell extent overlaps the viewport.
    #[must_use]
    #[inline]
    pub fn intersects_viewport(
        &self,
        full_line: isize,
        view_start: usize,
        rows: usize,
        cols: usize,
        cell: Vec2,
    ) -> bool {
        let extent = self.cell_extent(cell);
        let row = full_line - view_start as isize;
        let col = self.anchor.x as isize;
        let visible_v = row + extent.y as isize > 0 && row < rows as isize;
        let visible_h = col + extent.x as isize > 0 && col < cols as isize;
        visible_v && visible_h
    }
}

/// The snapshot of the screen state an image parser needs for placement.
#[derive(Clone, Copy, Debug)]
pub struct ImageCtx {
    /// The 1-based cursor column.
    pub cursor_col: usize,
    /// The 1-based cursor row, viewport-relative.
    pub cursor_row: usize,
    /// The full-text line, 0-based, the viewport top is anchored to.
    pub screen_start: usize,
}

/// The side effects a parser asks the terminal to apply.
#[derive(Debug, Default)]
pub struct ParsedImage {
    /// The image to place, cropped and positioned, if any.
    pub image: Option<Image>,
    /// The protocol reply to write to the PTY, e.g. a kitty acknowledgement.
    pub reply: Option<Vec<u8>>,
    /// The advance-cursor flag, which advances the cursor past the placed
    /// image, kitty `C=0` default.
    pub advance_cursor: bool,
    /// The clear-image flag, which clears every displayed image, kitty `a=d` with
    /// `d=a`/`d=A`.
    pub clear_image: bool,
    /// The id of the image to delete, kitty `a=d` with `d=i`/`d=I`.
    pub delete_id: Option<u32>,
    /// The id of the stored image data to delete, kitty `a=d` with `d=I`, freeing
    /// the upload cache so a later re-place fails.
    pub delete_image_id: Option<u32>,
}

/// A parser's payload-handling outcome.
#[derive(Debug)]
pub enum ParseOutcome {
    /// Not this protocol, try the next parser.
    Skip,
    /// Recognized with no side effects, e.g. a buffered `m=1` chunk.
    Consumed,
    /// Recognized, applies [`ParsedImage`].
    Handled(ParsedImage),
}

/// The ordered registry of image parsers for a terminal.
#[derive(Default)]
pub struct ImageParsers {
    parsers: Vec<Box<dyn ImageParser>>,
}

impl core::fmt::Debug for ImageParsers {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ImageParsers").field("len", &self.parsers.len()).finish()
    }
}

impl ImageParsers {
    /// The built-in parsers, kitty graphics and DEC Sixel.
    #[must_use]
    pub fn default_parsers() -> Self {
        #[allow(unused_mut, reason = "only mutated when a protocol feature enables a push")]
        let mut parsers = Self::default();
        #[cfg(feature = "kitty")]
        parsers.push(crate::KittyParser::default());
        #[cfg(feature = "sixel")]
        parsers.push(crate::SixelParser::default());
        parsers
    }

    /// Registers a custom parser, appended after the built-ins.
    #[inline]
    pub fn push(&mut self, parser: impl ImageParser) {
        self.parsers.push(Box::new(parser));
    }

    /// Iterates the parsers mutably.
    #[inline]
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Box<dyn ImageParser>> {
        self.parsers.iter_mut()
    }

    /// Clears every parser's state.
    #[inline]
    pub fn clear(&mut self) {
        for parser in &mut self.parsers {
            parser.clear();
        }
    }

    /// Materializes a `U=1` virtual placement across all parsers. The first
    /// parser that recognizes the ids wins.
    #[must_use]
    #[inline]
    pub fn materialize_placeholder(
        &mut self,
        image_id: u32,
        placement_id: u32,
        anchor: USizeVec2,
    ) -> Option<Image> {
        for parser in &mut self.parsers {
            if let Some(image) = parser.materialize_placeholder(image_id, placement_id, anchor) {
                return Some(image);
            }
        }
        None
    }

    /// Returns the matching `U=1` virtual placement, geometry only,
    /// for re-anchoring and re-scaling an already-placed image in place.
    #[must_use]
    #[inline]
    pub fn virtual_placement(&self, image_id: u32, placement_id: u32) -> Option<VirtualPlacement> {
        for parser in &self.parsers {
            if let Some(vp) = parser.virtual_placement(image_id, placement_id) {
                return Some(vp);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// A user-defined protocol that just echoes a fixed `1x1` image.
    #[derive(Default)]
    struct CustomParser;

    impl ImageParser for CustomParser {
        fn parse(&mut self, payload: &[u8], final_byte: u8, ctx: ImageCtx) -> ParseOutcome {
            if final_byte != b'z' || payload != b"ping" {
                return ParseOutcome::Skip;
            }
            ParseOutcome::Handled(ParsedImage {
                image: Some(Image {
                    kind: ImageKind::Kitty,
                    id: 0,
                    version: 0,
                    anchor: USizeVec2::new(ctx.cursor_col.saturating_sub(1), ctx.screen_start),
                    cell_size: UVec2::ZERO,
                    size: UVec2::ONE,
                    cell_offset: UVec2::ZERO,
                    z_index: 0,
                    aspect: UVec2::ONE,
                    pixels: Arc::from(vec![255, 0, 0, 255]),
                }),
                reply: None,
                advance_cursor: false,
                clear_image: false,
                delete_id: None,
                delete_image_id: None,
            })
        }
    }

    #[test]
    fn registry_consults_custom_parser_in_order() {
        let mut parsers = ImageParsers::default_parsers();
        parsers.push(CustomParser);
        let ctx = ImageCtx { cursor_col: 1, cursor_row: 1, screen_start: 0 };
        // Built-ins skip `z`; the custom parser handles it.
        let mut hit = false;
        for parser in parsers.iter_mut() {
            match parser.parse(b"ping", b'z', ctx) {
                ParseOutcome::Skip => continue,
                ParseOutcome::Consumed => unreachable!(),
                ParseOutcome::Handled(p) => {
                    let img = p.image.expect("placed");
                    assert_eq!(img.size, UVec2::ONE);
                    assert_eq!(&img.pixels[..], &[255, 0, 0, 255]);
                    hit = true;
                    break;
                }
            }
        }
        assert!(hit, "custom parser was consulted");
    }
}
