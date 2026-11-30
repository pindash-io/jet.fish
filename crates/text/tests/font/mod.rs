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
        eprintln!("no font available; skipping");
        return;
    };
    let blob = font.blob;
    font_context.collection.register_fonts(blob.clone(), None);

    let size = 14.0 * 2.0; // DPI_SCALE
    let via_ctx = FontManager::measure_monospace_advance(None, size);
    let raw = FontManager::monospace_advance(blob.data(), size);
    assert!((via_ctx - raw).abs() < 0.01, "context {via_ctx} != raw {raw}");
    assert!(via_ctx > 0.0, "measurement fell back to zero");
}
