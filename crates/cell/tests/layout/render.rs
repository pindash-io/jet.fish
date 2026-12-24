// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared "variation keeps the glyph layout stable" tests.
//!
//! Selecting, highlighting, or reverse-videoing a run must never change the
//! glyph shapes. One corpus per script drives the same assertions, instead of
//! a copy-pasted render + loop pair per script file.

use super::*;

/// One script corpus: the font to register and its sentence.
struct RenderCase {
    name: &'static str,
    font: &'static str,
    text: &'static str,
}

const RENDER_SCRIPTS: &[RenderCase] = &[
    RenderCase { name: "Khmer", font: "Noto Sans Khmer", text: khmer::KHMER },
    RenderCase { name: "Lao", font: "Lao Sangam MN", text: lao::LAO },
    RenderCase { name: "Thai", font: "Thonburi", text: thai::THAI },
];

/// Renders `❯ {text}` in the alt screen, optionally highlighting the byte span
/// `[s, e)` with a reverse-video color or selecting `[2, active]`, returning
/// the outline glyph shapes. `None` when the font isn't installed.
fn render_shapes(
    font: &str,
    text: &str,
    highlight: Option<(usize, usize)>,
    selection: Option<usize>,
) -> Option<Vec<(u32, f32, f32)>> {
    if !register_font(font) {
        return None;
    }
    let (cw, cell_h) = test_font()?;
    let mut state = CellScreen::new(Grid::new(80, 0));
    state.set_rows(5);
    state.set_cell_size(cw as usize, cell_h as usize);
    let bytes = match highlight {
        Some((s, e)) => format!(
            "❯ {}\x1b[38;2;255;252;240;48;2;16;15;15m{}\x1b[0;39;49m{}",
            &text[..s],
            &text[s..e],
            &text[e..],
        ),
        None => format!("❯ {text}"),
    };
    let mut parser = vtty::Parser::new();
    parser.advance(&mut state, b"\x1b[?1049h");
    parser.advance(&mut state, bytes.as_bytes());
    state.flush();
    let mut ct = test_term(state, U16Vec2::new(80, 5), glam::Vec2::new(cw, cell_h), false);
    if let Some(active) = selection {
        ct.set_selection(SelectionState::Linear {
            anchor: CellPoint { col: 2, line: 0 },
            active: CellPoint { col: active as u16, line: 0 },
        });
    }
    let glyphs = layout_glyphs(&mut ct, 80.0 * cw);
    Some(outline_shapes(&glyphs))
}

/// Selecting any `[2, n]` range must not change the glyph shapes.
#[test]
fn selection_keeps_the_layout_stable() {
    for case in RENDER_SCRIPTS {
        let _g = atlas_guard();
        let Some(mut plain) = render_shapes(case.font, case.text, None, None) else {
            continue;
        };
        plain.sort_by_key(|g| (g.0, g.1.to_bits()));
        for active in 2..=plain.len() {
            let Some(mut glyphs) = render_shapes(case.font, case.text, None, Some(active)) else {
                continue;
            };
            glyphs.sort_by_key(|g| (g.0, g.1.to_bits()));
            assert_eq!(
                glyphs, plain,
                "{} selection [2, {active}] must not change the glyph shapes",
                case.name,
            );
        }
    }
}

/// Highlighting any single char must not change the glyph shapes.
#[test]
fn reverse_video_keeps_the_clusters() {
    for case in RENDER_SCRIPTS {
        let _g = atlas_guard();
        let Some(plain) = render_shapes(case.font, case.text, None, None) else {
            continue;
        };
        let mut i = 0;
        while i < case.text.len() {
            let c = case.text[i..].chars().next().unwrap();
            let Some(glyphs) =
                render_shapes(case.font, case.text, Some((i, i + c.len_utf8())), None)
            else {
                continue;
            };
            assert_eq!(
                glyphs, plain,
                "{} highlight at byte {i} must not change the glyph shapes",
                case.name,
            );
            i += c.len_utf8();
        }
    }
}

/// Highlighting every byte span must not change the glyph shapes.
#[test]
fn all_spans_keep_the_layout() {
    for case in RENDER_SCRIPTS {
        let _g = atlas_guard();
        let Some(plain) = render_shapes(case.font, case.text, None, None) else {
            continue;
        };
        let bytes: Vec<usize> = case.text.char_indices().map(|(i, _)| i).collect();
        for &s in &bytes {
            for &e in &bytes {
                if e <= s {
                    continue;
                }
                let Some(glyphs) = render_shapes(case.font, case.text, Some((s, e)), None) else {
                    continue;
                };
                assert_eq!(glyphs, plain, "{} span ({s}, {e}) changed the glyph layout", case.name,);
            }
        }
    }
}
