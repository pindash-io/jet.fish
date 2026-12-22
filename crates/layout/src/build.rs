// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Parley layout builders for the cell screen.

use core::range::Range;

use jetfish_color::Palette;
use jetfish_geometry::Font;
use jetfish_protocol::Spans;
use jetfish_style::Style;
use jetfish_text::{ColorBrush, FontManager};
use log::info;
use parley::setting::Tag;
use parley::{
    FontContext, FontFamily, FontFeature, FontFeatures, FontWeight, Layout, LayoutContext,
    LineHeight, RangedBuilder, StyleProperty,
};
use vtty::SgrFlags;

use crate::ligature::{
    extract_ligature_pairs, ligature_pair, ligature_pairs_registered, register_ligature_pairs,
};

/// The OpenType feature the vendored Lilex and Fira Code use for programming
/// ligatures, contextual alternates.
const LIGATURES_OFF: [FontFeature; 1] = [FontFeature::new(Tag::new(b"calt"), 0)];

/// The previous span's trailing state, used to detect same-char boundaries.
#[derive(Clone, Copy)]
struct PrevSpan {
    style: Style,
    range: Range<usize>,
    last_char: Option<char>,
}

fn push_span_style(
    builder: &mut RangedBuilder<'_, ColorBrush>,
    style: Style,
    range: Range<usize>,
    palette: &Palette,
    default_fg: [f32; 4],
    default_bg: [f32; 4],
    bold_weight: f32,
) {
    // `SGR 5` blink: while the phase is off the glyph is invisible, so paint
    // it with the cell background. This is the only per-span brush: the
    // color pass re-applies the resolved fg per cell, and a brush change
    // would split the run, re-resolving the font, e.g. a fallback after
    // a colored emoji.
    if style.flags.intersects(SgrFlags::BLINK | SgrFlags::BLINK_RAPID)
        && !jetfish_globals::Phase::blink_on()
    {
        let bg = palette.resolve_packed(style.bg, default_fg, default_bg);
        builder.push(StyleProperty::Brush(ColorBrush::new(bg)), range);
    }
    if style.flags.contains(SgrFlags::BOLD) {
        info!(target: "font",
            "bold span weight={bold_weight} range={:?} flags={:?}",
            range,
            style.flags,
        );
        builder.push(FontWeight::new(bold_weight), range);
    }
    if style.flags.contains(SgrFlags::ITALIC) {
        builder.push(parley::FontStyle::Italic, range);
    }
}

/// Pushes the terminal's default font, weight, size, line height, and brush.
fn push_default_styles(
    builder: &mut RangedBuilder<'_, ColorBrush>,
    font: &Font,
    cell_h: f32,
    default_fg: [f32; 4],
    ligatures: bool,
) {
    let families = FontManager::font_families(font);
    info!(target: "font",
        "default weight={} bold_weight={} size={} family={:?}",
        font.weight,
        font.bold_weight,
        font.size,
        font.family,
    );
    builder.push_default(FontFamily::from(families.as_slice()));
    // Ligatures and contextual alternates are a deliberate feature, but their
    // OpenType feature filtering, `SetDigest::may_have` per lookup per glyph
    // is the dominant shaping cost. `[font] ligatures = false` disables them
    // for high-throughput streaming output.
    if !ligatures {
        builder.push_default(FontFeatures::from(&LIGATURES_OFF));
    }
    builder.push_default(FontWeight::new(font.weight));
    builder.push_default(StyleProperty::FontSize(font.size));
    // `Absolute`, not `LineHeight::normal`: `normal` resolves per-run, so a
    // fallback glyph with a taller ascent shifts that row's baseline and pushes
    // its glyphs past the fixed cell. `Absolute` pins every row to the cell.
    builder.push_default(LineHeight::Absolute(cell_h / font.scale_factor));
    builder.push_default(StyleProperty::Brush(ColorBrush::new(vtty::rgba_to_u32(default_fg))));
}

/// Applies the line's in-memory `SGR` spans onto `b`, returning the byte ranges
/// where a same-char style boundary must break a ligature.
fn push_line_spans(
    builder: &mut RangedBuilder<'_, ColorBrush>,
    layout_text: &str,
    spans: &Spans,
    mem_byte_range: (usize, usize),
    palette: &Palette,
    default_fg: [f32; 4],
    default_bg: [f32; 4],
    bold_weight: f32,
) -> (Vec<Range<usize>>, Vec<usize>) {
    let (mem_base_byte, mem_end_byte) = mem_byte_range;
    // Ranges to disable `calt` on, and byte offsets for a plain run split.
    let mut disable_ligatures = Vec::new();
    let mut shaping_splits = Vec::new();
    if mem_base_byte == usize::MAX {
        return (disable_ligatures, shaping_splits);
    }
    let first = spans.partition_point(|s| s.range.end <= mem_base_byte);
    let end = spans.partition_point(|s| s.range.start < mem_end_byte);
    let mut prev: Option<PrevSpan> = None;
    for s in &spans[first..end] {
        let sr = s.range;
        if sr.start >= sr.end {
            continue; // defensive: skip empty spans
        }
        // Clamp the span's byte range to the line's in-memory range.
        let start = sr.start.max(mem_base_byte);
        let end = sr.end.min(mem_end_byte);
        if start >= end {
            continue;
        }
        // Clamp to the layout text length: spans may cover the trailing
        // newline byte that the fetch strips. parley panics on empty style
        // ranges, analysis/mod.rs asserts start < end, so never push one.
        let ls = layout_text.floor_char_boundary(start - mem_base_byte);
        let le = layout_text.ceil_char_boundary(end - mem_base_byte);
        if ls >= le {
            continue;
        }
        let first_char = layout_text[ls..le].chars().next();
        if let (Some(p), Some(fc)) = (prev, first_char)
            && let Some(pc) = p.last_char
        {
            if pc == fc {
                // Lilex's `calt` ligates `||` into a zero-height first bar,
                // so htop's differently-colored adjacent bars collapse.
                // Disable the feature on both `|` spans: a run split alone
                // still ligates within each same-colored block. Other
                // same-char style boundaries only need the run split.
                if fc == '|' && p.style.bg == s.style.bg && p.style != s.style {
                    disable_ligatures.push(p.range);
                    disable_ligatures.push(Range { start: ls, end: le });
                } else {
                    shaping_splits.push(ls);
                }
            } else if ligature_pair(pc, fc) {
                // Different-char ligature boundary, `-`|`>`, `!`|`=`: a
                // run split keeps `calt` on both sides while breaking the
                // cross-boundary ligature, Pi's `SGR` selection highlight.
                shaping_splits.push(ls);
            }
        }
        let range = Range { start: ls, end: le };
        prev = Some(PrevSpan {
            range,
            style: s.style,
            last_char: layout_text[ls..le].chars().next_back(),
        });
        push_span_style(builder, s.style, range, palette, default_fg, default_bg, bold_weight);
    }
    (disable_ligatures, shaping_splits)
}

/// Pushes the ligature feature off for `range`.
fn push_ligatures_off(builder: &mut RangedBuilder<'_, ColorBrush>, range: Range<usize>) {
    builder.push(FontFeatures::from(&LIGATURES_OFF), range);
}

/// Breaks ligatures at same-char style boundaries and around the cursor cell.
fn push_ligature_breaks(
    builder: &mut RangedBuilder<'_, ColorBrush>,
    layout_text: &str,
    disable_ligatures: &[Range<usize>],
    cursor_range: Option<Range<usize>>,
    shaping_splits: &[usize],
) {
    // `calt` off on the whole span so even the within-span ligature breaks,
    // htop's `||`.
    for r in disable_ligatures {
        push_ligatures_off(builder, *r);
    }
    // Isolate the cursor cell so a ligature cannot form across it. Only the
    // ASCII programming-ligature chars, `, ->`, `==`, `||`, `..` need this:
    // turning `calt` off on a Thai/Tibetan cluster would split its required
    // mark/base shaping and shift the following columns.
    if let Some(cr) = cursor_range {
        let cs = layout_text.floor_char_boundary(cr.start.min(layout_text.len()));
        let ce = layout_text.ceil_char_boundary(cr.end.min(layout_text.len()));
        if cs < ce && layout_text[cs..ce].is_ascii() {
            push_ligatures_off(builder, Range { start: cs, end: ce });
        }
    }
    // Same-char style boundaries: a run split breaks the cross-boundary
    // ligature while each side keeps its internal ligatures.
    for &split in shaping_splits {
        let split = layout_text.floor_char_boundary(split.min(layout_text.len()));
        if split > 0 && split < layout_text.len() {
            builder.push_shaping_split(split);
        }
    }
}

/// Builds the parley layout for a single line, applying `SGR` spans for
/// the line's in-memory portion, bold / italic / foreground color.
pub fn build_line_layout(
    layout: &mut Layout<ColorBrush>,
    font_context: &mut FontContext,
    layout_cx: &mut LayoutContext<ColorBrush>,
    line: &str,
    mem_byte_range: (usize, usize),
    spans: &Spans,
    font: Font,
    cell_h: f32,
    default_fg: [f32; 4],
    default_bg: [f32; 4],
    palette: &Palette,
    cursor_range: Option<Range<usize>>,
    selection_splits: &[usize],
    ligatures: bool,
) {
    // Register the mono font's ligature pairs once, so selection and `SGR` edge
    // splitting matches the font actually being shaped, not the built-in pair
    // table. `font` names the primary family, so a configured font is honoured
    // too.
    if !ligature_pairs_registered() {
        let pairs = FontManager::mono_font(font.family.as_deref())
            .map(|f| extract_ligature_pairs(f.blob.as_ref()))
            .unwrap_or_default();
        register_ligature_pairs(pairs);
    }
    // Empty lines get a placeholder space so parley gives them a row height,
    // an empty string produces no lines and the row would collapse.
    let layout_text = if line.is_empty() { " " } else { line };

    let mut builder = layout_cx.ranged_builder(font_context, layout_text, font.scale_factor, true);
    // The terminal's line is always LTR: the cell grid runs left-to-right,
    // and RTL text is shaped, and reversed within that grid. `Auto` would
    // infer RTL from a leading RTL char and right-align the whole line to
    // the unconstrained shaping width, 1e9, producing garbage offsets.
    builder.set_base_direction(parley::BaseDirection::Ltr);
    push_default_styles(&mut builder, &font, cell_h, default_fg, ligatures);
    let (disable_ligatures, mut shaping_splits) = push_line_spans(
        &mut builder,
        layout_text,
        spans,
        mem_byte_range,
        palette,
        default_fg,
        default_bg,
        font.bold_weight,
    );
    shaping_splits.extend_from_slice(selection_splits);
    push_ligature_breaks(
        &mut builder,
        layout_text,
        &disable_ligatures,
        cursor_range,
        &shaping_splits,
    );
    // Shape only: the caller re-breaks at the current wrap width, cheap
    // so a resize re-flows without re-shaping. `build_into` reuses the
    // caller's `Layout` buffer, the cached per-line layout, avoiding a
    // fresh `Layout` + its internal `Vec` allocations on every re-shape.
    let _shape_span = fastrace::local::LocalSpan::enter_with_local_parent("build_into_parley");
    builder.build_into(layout, layout_text);
}

#[cfg(test)]
mod tests;
