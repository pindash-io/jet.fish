// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared setup for the examples in this directory: shape one line with the
//! real terminal font stack, rasterize it through the shared atlas, and print
//! the resulting GPU primitives.

// Each example compiles this module whole and calls the helpers it needs.
#![allow(dead_code, reason = "each example uses a subset of the helpers")]

use parley::{
    Alignment, AlignmentOptions, FontFamily, LayoutContext, StyleProperty,
};
use skrifa::raw::FontRef;
use skrifa::string::StringId;
use skrifa::{MetadataProvider, instance::Location, instance::Size};

use jetfish_text::{
    ColorBrush, FontManager, Primitive, Raster, rasterize_and_build_gpu_glyphs,
};

/// Font size in points, before the device scale.
pub(crate) const SIZE: f32 = 14.0;

/// Device scale factor: the terminal lays text out in physical px.
pub(crate) const SCALE: f32 = 2.0;

/// Cell advance in device px, the width a wide glyph is fitted into.
pub(crate) const CELL_W: f32 = 17.0;

/// Which face to shape the line with.
pub(crate) struct Line {
    /// Primary family; `None` auto-discovers the OS monospace.
    pub(crate) family: Option<&'static str>,
    /// Weight request (700 resolves the Bold face when the family has one).
    pub(crate) weight: f32,
    /// Italic request.
    pub(crate) italic: bool,
}

impl Line {
    /// The terminal defaults: auto-discovered family, regular, upright.
    pub(crate) const DEFAULT: Self =
        Self { family: None, weight: 400.0, italic: false };
}

/// Shape `text` as one line with `line`'s face.
pub(crate) fn layout(text: &str, line: &Line) -> parley::Layout<ColorBrush> {
    let mut font_context = FontManager::shared().context();
    let mut layout_cx: LayoutContext<ColorBrush> = LayoutContext::new();
    let config = jetfish_protocol::Font {
        family: line.family.map(Into::into),
        ..jetfish_protocol::Font::DEFAULT
    };
    let families = FontManager::font_families(&config);
    let mut builder =
        layout_cx.ranged_builder(&mut font_context, text, SCALE, true);
    builder.push_default(FontFamily::from(families.as_slice()));
    builder.push_default(StyleProperty::FontSize(SIZE));
    builder.push_default(StyleProperty::FontWeight(parley::FontWeight::new(
        line.weight,
    )));
    if line.italic {
        builder
            .push_default(StyleProperty::FontStyle(parley::FontStyle::Italic));
    }
    builder.push_default(StyleProperty::LineHeight(
        parley::LineHeight::FontSizeRelative(1.2),
    ));
    builder.push_default(StyleProperty::Brush(ColorBrush::WHITE));
    let mut layout = builder.build(text);
    layout.break_all_lines(Some(400.0));
    layout.set_alignment(Alignment::Start, AlignmentOptions::default());
    layout
}

/// Shape `text`, rasterize it into the shared atlas, and return its GPU
/// primitives.
///
/// The first pass enqueues whatever the atlas is missing and the drain
/// rasterizes it; the second pass reads the slots back. That round trip is
/// what the terminal does per frame, and it is why a diagnostic can print
/// atlas coordinates at all.
pub(crate) fn render(text: &str, line: &Line) -> Vec<Primitive> {
    let layout = layout(text, line);
    let res = Raster::shared().resources();
    let _ = rasterize_and_build_gpu_glyphs(
        &layout,
        &res,
        true,
        f32::MIN,
        f32::MAX,
        CELL_W,
        text,
    );
    let _ = Raster::shared().drain();
    let (primitives, _) = rasterize_and_build_gpu_glyphs(
        &layout,
        &res,
        false,
        f32::MIN,
        f32::MAX,
        CELL_W,
        text,
    )
    .expect("rasterize a shaped line");
    primitives
}

/// Print one row per primitive: the quad, then what it draws.
pub(crate) fn print(primitives: &[Primitive]) {
    for (i, prim) in primitives.iter().enumerate() {
        let (pos, size) = (prim.pos(), prim.size());
        match prim.glyph() {
            Some(g) => println!(
                "[{i}] glyph pos=({:.2},{:.2}) size=({:.2},{:.2}) atlas=({},{}) page={} kind={:?}",
                pos.x,
                pos.y,
                size.x,
                size.y,
                g.atlas_pos.x,
                g.atlas_pos.y,
                g.page_index,
                g.kind,
            ),
            None => match prim.path() {
                Some(p) => println!(
                    "[{i}] path pos=({:.2},{:.2}) size=({:.2},{:.2}) shape={:?}",
                    pos.x, pos.y, size.x, size.y, p.shape,
                ),
                None => println!(
                    "[{i}] image pos=({:.2},{:.2}) size=({:.2},{:.2})",
                    pos.x, pos.y, size.x, size.y,
                ),
            },
        }
    }
}

/// The English family and subfamily name of a font resource, or `None` when
/// the data does not parse.
pub(crate) fn face_names(data: &[u8], index: u32) -> Option<(String, String)> {
    let font = FontRef::from_index(data, index).ok()?;
    let name = |id| {
        let strings: Vec<_> = font.localized_strings(id).collect();
        // Prefer English; a fallback face may carry only its own script.
        strings
            .iter()
            .find(|s| s.language() == Some("en"))
            .or_else(|| strings.first())
            .map_or_else(|| "?".to_owned(), |s| s.to_string())
    };
    Some((name(StringId::FAMILY_NAME), name(StringId::SUBFAMILY_NAME)))
}

/// Whether the font resource has a cmap entry for `c`.
pub(crate) fn covers(data: &[u8], index: u32, c: char) -> bool {
    FontRef::from_index(data, index)
        .is_ok_and(|font| font.charmap().map(c).is_some())
}

/// The font's ascent and descent at `size`, in device px.
pub(crate) fn vertical_metrics(data: &[u8], size: f32) -> Option<(f32, f32)> {
    let font = FontRef::from_index(data, 0).ok()?;
    let metrics = font.metrics(Size::new(size), &Location::default());
    Some((metrics.ascent, metrics.descent))
}
