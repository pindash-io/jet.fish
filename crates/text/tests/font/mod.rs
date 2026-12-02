// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

/// The FontContext-resolved advance must match the raw-bytes advance for
/// the default mono font: the zoom path re-measures through parley's own
/// font store, so it has to agree with the startup measurement.
#[test]
fn measure_via_font_context_matches_raw_bytes() {
    let mut font_context = FontManager::shared().context();
    let Some(font) = FontManager::mono_font(None) else {
        println!("no font available; skipping");
        return;
    };
    let blob = font.blob;
    font_context.collection.register_fonts(blob.clone(), None);

    let size = 14.0 * 2.0; // DPI_SCALE
    let via_ctx = FontManager::measure_monospace_advance(None, size);
    let raw = FontManager::monospace_advance(blob.data(), size);
    assert!(
        (via_ctx - raw).abs() < 0.01,
        "context {via_ctx} != raw {raw}"
    );
    assert!(via_ctx > 0.0, "measurement fell back to zero");
}

/// The pi TUI draws mixed-weight box borders (`┎ ┏ …` U+250E/U+250F). The
/// font must cover every box-drawing codepoint, or the missing glyph renders
/// as the .notdef (a diamond-question-mark tofu).
#[test]
fn lilex_covers_all_box_drawing() {
    use skrifa::raw::FontRef;
    let bytes = std::fs::read("/Users/ein/Library/Fonts/LilexNerdFontMono-Regular.ttf").unwrap();
    let font_ref = FontRef::from_index(&bytes, 0).unwrap();
    let charmap = font_ref.charmap();
    let missing: Vec<char> = (0x2500..=0x257f)
        .filter_map(char::from_u32)
        .filter(|&c| charmap.map(c).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "Lilex is missing box-drawing glyphs: {missing:?}"
    );
}
