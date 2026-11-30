// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Parley layout builders for the cell screen.

use core::range::Range;

use parley::setting::Tag;
use parley::{Alignment, AlignmentOptions};
use parley::{FontContext, LayoutContext};
use parley::{FontFamily, FontFeature, FontFeatures, StyleProperty};
use parley::{FontWeight, LineHeight};
use parley::{Layout, RangedBuilder};

use vtty::SgrFlags;

use jetfish_log::log;
use jetfish_protocol::resolve_packed;
use jetfish_protocol::{Font, Palette, Spans, Style};
use jetfish_text::ColorBrush;

/// The OpenType feature the vendored Lilex (and Fira Code) use for all
/// programming ligatures (`->`, `=>`, `||`, `...`, `..`): contextual
/// alternates. Neither font ships `liga`/`clig`/`dlig`/`rlig`, so turning off
/// `calt` alone disables the ligatures the terminal must break.
const LIGATURES_OFF: [FontFeature; 1] =
    [FontFeature::new(Tag::new(b"calt"), 0)];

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
    // SGR 5 blink: when the phase is off the glyph is invisible: paint it
    // with the cell background.
    let fg_id =
        if style.flags.intersects(SgrFlags::BLINK | SgrFlags::BLINK_RAPID)
            && !jetfish_globals::Phase::blink_on()
        {
            style.bg
        } else {
            style.fg
        };
    let fg = resolve_packed(palette, fg_id, default_fg, default_bg);
    builder.push(StyleProperty::Brush(ColorBrush::new(fg)), range);
    if style.flags.contains(SgrFlags::BOLD) {
        log!(
            "font",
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

/// Push the terminal's default font, weight, size, line height, and brush.
fn push_default_styles(
    builder: &mut RangedBuilder<'_, ColorBrush>,
    font: &Font,
    cell_h: f32,
    default_fg: [f32; 4],
    ligatures: bool,
) {
    let families = jetfish_text::FontManager::font_families(font);
    log!(
        "font",
        "default weight={} bold_weight={} size={} family={:?}",
        font.weight,
        font.bold_weight,
        font.size,
        font.family,
    );
    builder.push_default(FontFamily::from(families.as_slice()));
    // Ligatures and contextual alternates are a deliberate feature, but their
    // OpenType feature filtering (`SetDigest::may_have` per lookup per glyph)
    // is the dominant shaping cost. `[font] ligatures = false` disables them
    // for high-throughput streaming output.
    if !ligatures {
        builder.push_default(FontFeatures::from(&LIGATURES_OFF));
    }
    builder.push_default(FontWeight::new(font.weight));
    builder.push_default(StyleProperty::FontSize(font.size));
    // A fixed line height (not `LineHeight::normal` / `MetricsRelative`):
    // `normal` resolves per-run from the font metrics, so a fallback glyph
    // with a taller ascent/descent (the Kangxi radical `⿏` U+2FCF) inflates
    // that line's common baseline and shifts the whole row's glyphs (`│`
    // border included) down past the fixed cell. `Absolute` pins every row
    // to the grid cell height.
    builder.push_default(LineHeight::Absolute(cell_h / font.scale_factor));
    builder.push_default(StyleProperty::Brush(ColorBrush::new(
        vtty::rgba_to_u32(default_fg),
    )));
}

/// Whether two adjacent cells can form a multi-cell programming ligature.
/// Derived from Lilex's `calt` arrow/hyphen/number-sign/underscore and
/// period ligatures (the font the terminal actually shapes with), plus the
/// common FiraCode-style arrow pairs Lilex inherits.
pub fn ligature_pair(a: char, b: char) -> bool {
    matches!(
        (a, b),
        ('=', '=')
            | ('=', '<')
            | ('=', '>')
            | ('=', '|')
            | ('=', '/')
            | ('=', ':')
            | ('=', '!')
            | ('<', '=')
            | ('>', '=')
            | ('|', '=')
            | ('/', '=')
            | (':', '=')
            | ('!', '=')
            | ('<', '<')
            | ('>', '>')
            | ('|', '|')
            | ('/', '/')
            | ('-', '-')
            | ('-', '<')
            | ('-', '>')
            | ('-', '|')
            | ('<', '-')
            | ('>', '-')
            | ('|', '-')
            | ('#', '#')
            | ('_', '_')
            | ('_', '|')
            | ('|', '_')
            | ('.', '.')
            | ('.', '=')
            | ('.', '<')
            | ('.', '?')
            | ('?', '.')
            | ('?', '?')
            | ('?', '=')
            | ('!', '!')
            | ('!', '.')
            | ('!', '-')
            | ('#', '!')
            | ('#', '?')
            | ('<', '!')
            | ('<', '|')
            | ('<', '+')
            | ('<', '*')
            | ('<', '$')
            | ('<', '/')
            | ('|', '>')
            | ('+', '+')
            | ('+', '>')
            | ('*', '*')
            | ('*', '>')
            | ('*', '/')
            | ('/', '>')
            | ('$', '>')
            | ('\\', '/')
            | ('/', '\\')
            | ('^', '=')
            | ('~', '~')
            | ('~', '>')
            | ('~', '@')
            | ('~', '-')
    )
}

/// Apply the line's in-memory SGR spans onto `b`, returning the byte ranges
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
        // ranges (analysis/mod.rs asserts start < end), so never push one.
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
                if fc == '|' && p.style.bg == s.style.bg && p.style != s.style
                {
                    disable_ligatures.push(p.range);
                    disable_ligatures.push(Range { start: ls, end: le });
                } else {
                    shaping_splits.push(ls);
                }
            } else if ligature_pair(pc, fc) {
                // Different-char ligature boundary (`-`|`>`, `!`|`=`): a
                // run split keeps `calt` on both sides while breaking the
                // cross-boundary ligature (Pi's SGR selection highlight).
                shaping_splits.push(ls);
            }
        }
        let range = Range { start: ls, end: le };
        prev = Some(PrevSpan {
            range,
            style: s.style,
            last_char: layout_text[ls..le].chars().next_back(),
        });
        push_span_style(
            builder,
            s.style,
            range,
            palette,
            default_fg,
            default_bg,
            bold_weight,
        );
    }
    (disable_ligatures, shaping_splits)
}

/// Push the ligature feature off for `range`.
fn push_ligatures_off(
    builder: &mut RangedBuilder<'_, ColorBrush>,
    range: Range<usize>,
) {
    builder.push(FontFeatures::from(&LIGATURES_OFF), range);
}

/// Break ligatures at same-char style boundaries and around the cursor cell.
fn push_ligature_breaks(
    builder: &mut RangedBuilder<'_, ColorBrush>,
    layout_text: &str,
    disable_ligatures: &[Range<usize>],
    cursor_range: Option<Range<usize>>,
    shaping_splits: &[usize],
) {
    // `calt` off on the whole span so even the within-span ligature breaks
    // (htop's `||`).
    for r in disable_ligatures {
        push_ligatures_off(builder, *r);
    }
    // Isolate the cursor cell so a ligature cannot form across it.
    if let Some(cr) = cursor_range {
        let cs =
            layout_text.floor_char_boundary(cr.start.min(layout_text.len()));
        let ce = layout_text.ceil_char_boundary(cr.end.min(layout_text.len()));
        if cs < ce {
            push_ligatures_off(builder, Range { start: cs, end: ce });
        }
    }
    // Same-char style boundaries: a run split breaks the cross-boundary
    // ligature while each side keeps its internal ligatures.
    for &split in shaping_splits {
        let split =
            layout_text.floor_char_boundary(split.min(layout_text.len()));
        if split > 0 && split < layout_text.len() {
            builder.push_shaping_split(split);
        }
    }
}

/// Build the parley layout for a single line, applying SGR spans for the
/// line's in-memory portion (bold / italic / foreground color).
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
    // Empty lines get a placeholder space so parley gives them a row height
    // (an empty string produces no lines and the row would collapse).
    let layout_text = if line.is_empty() { " " } else { line };

    let mut builder = layout_cx.ranged_builder(
        font_context,
        layout_text,
        font.scale_factor,
        true,
    );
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
    // Shape only: the caller re-breaks at the current wrap width (cheap)
    // so a resize re-flows without re-shaping. `build_into` reuses the
    // caller's `Layout` buffer (the cached per-line layout), avoiding a
    // fresh `Layout` + its internal `Vec` allocations on every re-shape.
    let _shape_span = fastrace::local::LocalSpan::enter_with_local_parent(
        "build_into_parley",
    );
    builder.build_into(layout, layout_text);
}

/// Apply the window's in-memory SGR spans onto `b`, translating state-byte
/// ranges into combined-text ranges.
fn push_window_spans(
    builder: &mut RangedBuilder<'_, ColorBrush>,
    text: &str,
    lines: &[crate::line::Line],
    prefix: usize,
    spans: &Spans,
    palette: &Palette,
    default_fg: [f32; 4],
    default_bg: [f32; 4],
    bold_weight: f32,
) {
    let mem_offset = lines
        .iter()
        .take_while(|l| l.state_byte == usize::MAX)
        .map(|l| l.text.len() + 1)
        .sum::<usize>();
    let Some(first_mem) = lines.iter().find(|l| l.state_byte != usize::MAX)
    else {
        return;
    };
    let state_base = first_mem.state_byte;
    let state_end = state_base
        + lines
            .iter()
            .filter(|l| l.state_byte != usize::MAX)
            .map(|l| l.text.len() + 1)
            .sum::<usize>();
    for s in spans {
        let sr = s.range;
        if sr.start >= sr.end || sr.end <= state_base || sr.start >= state_end
        {
            continue;
        }
        // Clamp + translate the span's byte range into layout-text
        // coordinates (the mem prefix + placeholder offset).
        let start =
            (sr.start.max(state_base) - state_base) + mem_offset + prefix;
        let end = (sr.end.min(state_end) - state_base) + mem_offset + prefix;
        // Clamp to char boundaries: the span byte offsets can land inside a
        // multi-byte char (CJK/emoji) when the combined text differs from the
        // state text by placeholder bytes.
        let ls = text.floor_char_boundary(start);
        let le = text.ceil_char_boundary(end);
        if ls < le {
            push_span_style(
                builder,
                s.style,
                Range { start: ls, end: le },
                palette,
                default_fg,
                default_bg,
                bold_weight,
            );
        }
    }
}

/// Build one parley layout for the whole visible window, applying SGR spans
/// for the in-memory portion (page layout).
#[must_use]
pub fn build_window_layout(
    font_context: &mut FontContext,
    layout_cx: &mut LayoutContext<ColorBrush>,
    text: &str,
    lines: &[crate::line::Line],
    prefix: usize,
    spans: &Spans,
    font: Font,
    default_fg: [f32; 4],
    default_bg: [f32; 4],
    width: f32,
    palette: &Palette,
    primary: Option<&str>,
) -> Layout<ColorBrush> {
    let font_blob =
        jetfish_text::FontManager::mono_font(primary).unwrap().blob;
    // The fixed cell height from the base font (the grid's cell_h).
    let cell_h = jetfish_text::FontManager::natural_line_height(
        font_blob.as_ref(),
        font.size * font.scale_factor,
    );
    let mut builder =
        layout_cx.ranged_builder(font_context, text, font.scale_factor, true);
    push_default_styles(&mut builder, &font, cell_h, default_fg, true);
    push_window_spans(
        &mut builder,
        text,
        lines,
        prefix,
        spans,
        palette,
        default_fg,
        default_bg,
        font.bold_weight,
    );

    let mut layout = builder.build(text);
    layout.break_all_lines(Some(width.max(200.0)));
    layout.set_alignment(Alignment::Start, AlignmentOptions::default());
    layout
}

#[cfg(test)]
#[path = "../tests/build/mod.rs"]
mod tests;
