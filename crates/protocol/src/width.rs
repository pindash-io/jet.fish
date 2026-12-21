// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Byte/cell width helpers.
//!
//! Re-exported from `vtty_width`, the width model's source of truth, so the
//! line and cell screens share one implementation.

use alloc::string::String;

pub use vtty_width::{
    Boundary, EmojiTrace, SplitBoundaries, TextWidths, cell_col_byte_widths, cell_width,
    cell_width_sum, cell_widths, classify_cell, splice_offset, wrap_width,
};

use crate::insc::{IndicJoin, Insc, indic_join_override, is_preposed_vowel};

/// Returns the byte offset just past the trailing width-0 marks at `byte`.
///
/// Widths come from the whole `text` so a ZWJ continuation stays 0-width.
#[must_use]
#[inline]
pub fn grapheme_tail_end(text: &str, byte: usize) -> usize {
    let widths = cell_widths(text);
    TextWidths::new(text, &widths).grapheme_tail_end(byte)
}

/// Returns `true` if `c` joins the preceding base, a vowel or mark written
/// after the consonant.
///
/// Unicode classifies these as `Other`/`Extend`/`SpacingMark`, but they form
/// one visual syllable with the preceding consonant. The rule is
/// property-driven. `Gcb::Extend`/`SpacingMark`, the postposed
/// [`Insc`] values, and the Lao `ອ`/`ຽ` override.
#[must_use]
#[inline]
pub fn joins_preceding_base(c: char) -> bool {
    // One packed lookup for both the GCB and the folded syllable class.
    let props = vtty_width::Properties::get(c);
    matches!(props.gcb(), vtty_width::Gcb::Extend | vtty_width::Gcb::SpacingMark)
        || (matches!(props.insc(), Insc::VowelDependent | Insc::Mark) && !is_preposed_vowel(c))
        || matches!(indic_join_override(c), IndicJoin::Preceding)
}

/// Returns `true` if `c` joins the following base, a preposed vowel or a virama
/// written before the consonant it belongs to, so the two are one visual
/// syllable.  Lao `ເ ແ ໂ ໃ ໄ`, Khmer `្`, coeng, Myanmar `ေ`/`္`, Sinhala `්`
/// and Malayalam `്` all draw the following consonant as a subscript or
/// ligature, which is why the cluster has to start here rather than after it.
/// The rule is property-driven. [`Insc::Virama`], virama, coeng/stacker,
/// preceding-repha, plus the preposed vowels.
#[must_use]
#[inline]
pub fn joins_following_base(c: char) -> bool {
    matches!(vtty_width::Properties::get(c).insc(), Insc::Virama)
        || is_preposed_vowel(c)
        || matches!(indic_join_override(c), IndicJoin::Following)
}

/// Returns the byte offset of the cluster start for `byte`.
///
/// `SpacingMark`, Thai `ำ`, Lao `ໍ`, and more and `Extend` join the preceding base,
/// so cursor isolation splits at the base, not inside the cluster.
#[must_use]
pub fn grapheme_start(text: &str, byte: usize) -> usize {
    // When `byte` sits on a base, not a mark, not joined by a preceding
    // coeng/preposed vowel, the cluster starts right there.
    if let Some(c) = text[byte..].chars().next() {
        let prev = text[..byte].chars().next_back();
        if !joins_preceding_base(c) && !prev.is_some_and(joins_following_base) {
            return byte;
        }
    }
    // Otherwise walk back to the base, treating a base preceded by a coeng,
    // `ខ្` + `ញ` or preposed vowel, `ແ` + `ກ` as part of the same cluster.
    let mut start = byte;
    for (i, c) in text.char_indices().rev() {
        if i >= byte {
            continue;
        }
        if joins_preceding_base(c) {
            continue;
        }
        if text[..i].chars().next_back().is_some_and(joins_following_base) {
            continue;
        }
        start = i;
        break;
    }
    start
}

/// Returns the byte offset just past the grapheme cluster containing `byte`.
///
/// Includes trailing `Extend`/`SpacingMark` chars, Thai `ำ` and Lao `ໍ`, the Thai
/// spacing vowels `ะ`/`า`, and the Lao postposed/preposed vowels. ZWJ families
/// keep their member isolation, so `ZWJ` is not included.
#[must_use]
pub fn grapheme_end(text: &str, byte: usize) -> usize {
    let mut end = byte;
    let mut first = true;
    let mut prev: Option<char> = None;
    for (i, c) in text.char_indices() {
        if i < byte {
            continue;
        }
        if first {
            end = i + c.len_utf8();
            first = false;
            prev = Some(c);
            continue;
        }
        if joins_preceding_base(c) || prev.is_some_and(joins_following_base) {
            end = i + c.len_utf8();
            prev = Some(c);
        } else {
            break;
        }
    }
    end
}

/// Returns the display cell width of a char.
///
/// Wide/CJK = 2, else 1. 0 for control chars.
#[must_use]
#[inline]
pub fn char_cell_width(c: char) -> usize {
    cell_width(c).unwrap_or(0)
}

/// Returns the display cell width of a line.
#[must_use]
#[inline]
pub fn line_cell_width(line: &str) -> usize {
    // `cell_width_sum` is a single allocation-free pass with its own ASCII
    // fast path, one cell per byte.
    cell_width_sum(line)
}

/// Returns the byte offset of a cell column, clamped to the line end, floor
/// semantics. A wide char's second cell maps to its start.
#[must_use]
#[inline]
pub fn cell_col_byte(line: &str, cell_col: usize) -> usize {
    cell_col_byte_widths(line, cell_col)
}

/// Returns the char covering cell column `col`.
///
/// A wide char's continuation cell returns `' '`. `None` past the row.
#[must_use]
#[inline]
pub(crate) fn row_cell_char(text: &str, col: usize) -> Option<char> {
    let mut cell = 0_usize;
    for c in text.chars() {
        let w = char_cell_width(c);
        // Combining marks and controls occupy no column; they belong to the
        // preceding base cell, so they must not advance the column count.
        if w == 0 {
            continue;
        }
        if col < cell + w {
            return if col == cell { Some(c) } else { Some(' ') };
        }
        cell += w;
    }
    None
}

/// Returns the `DECRQCRA`, `CSI ... * y` rectangle checksum.
///
/// Sum of every cell's codepoint, blank or past-end cells count as 32,
/// masked to 16
/// bits, matching xterm's `checksumExtension`.
#[must_use]
#[inline]
pub fn decrcra_checksum(
    mut row_text: impl FnMut(usize) -> Option<String>,
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
) -> u32 {
    let mut sum: u32 = 0;
    for row in top..=bottom {
        let text = row_text(row).unwrap_or_default();
        for col in left..=right {
            let ch = row_cell_char(&text, col).unwrap_or(' ');
            sum = sum.wrapping_add(ch as u32);
        }
    }
    sum & 0xffff
}

#[cfg(test)]
mod tests {
    use alloc::string::{String, ToString};

    use super::{decrcra_checksum, grapheme_end, grapheme_start, row_cell_char};

    #[test]
    fn thai_spacing_vowels_join_the_preceding_base() {
        // The decomposed `ทำ`, `ท` + NIKHAHIT + SARA AA is one cursor-isolation
        // cluster. Both the 0-width mark and the spacing vowel `า` join the base.
        let text = "ท\u{0E4D}\u{0E32}";
        assert_eq!(grapheme_start(text, "ท".len()), 0);
        assert_eq!(grapheme_end(text, "ท".len()), text.len());
        // The precomposed `ำ`, SARA AM is a `SpacingMark` and joins too.
        let text = "ท\u{0E33}";
        assert_eq!(grapheme_end(text, 0), text.len());
        // `ะ`, SARA A is a spacing vowel, Unicode `Other`, but still joins.
        let text = "ก\u{0E30}";
        assert_eq!(grapheme_end(text, 0), text.len());
    }

    #[test]
    fn row_cell_char_maps_ascii_and_wide() {
        // In ASCII, column == char index.
        assert_eq!(row_cell_char("AB", 0), Some('A'));
        assert_eq!(row_cell_char("AB", 1), Some('B'));
        assert_eq!(row_cell_char("AB", 2), None);
        // A wide CJK char occupies two cells; its continuation is a space.
        let wide = "\u{6cf3}"; // 泳 (width 2)
        assert_eq!(row_cell_char(wide, 0), Some('泳'));
        assert_eq!(row_cell_char(wide, 1), Some(' '));
        assert_eq!(row_cell_char(wide, 2), None);
        // Combining marks occupy no column. `e` + U+0301 is one cell, `x` the next.
        let mark = "e\u{0301}x";
        assert_eq!(row_cell_char(mark, 0), Some('e'));
        assert_eq!(row_cell_char(mark, 1), Some('x'));
        assert_eq!(row_cell_char(mark, 2), None);
    }

    #[test]
    fn decrcra_checksum_sums_codepoints_and_blanks() {
        // `2x2` area of A/B/C/D, `0x41`+`0x42`+`0x43`+`0x44` = `0x10a`.
        let rows = |row: usize| match row {
            0 => Some("AB".to_string()),
            1 => Some("CD".to_string()),
            _ => None,
        };
        assert_eq!(decrcra_checksum(rows, 0, 0, 1, 1), 0x010a);

        // A `1x1` area past the content counts one blank cell, a space, `0x20`.
        let empty = |_row: usize| -> Option<String> { None };
        assert_eq!(decrcra_checksum(empty, 0, 0, 0, 0), 0x0020);

        // Columns past the row end count as spaces.
        let short = |row: usize| match row {
            0 => Some("A".to_string()),
            _ => None,
        };
        assert_eq!(decrcra_checksum(short, 0, 0, 0, 1), 0x41 + 0x20);
    }

    #[test]
    fn halfwidth_katakana_marks_are_single_cell() {
        assert_eq!(super::char_cell_width('\u{FF9E}'), 1);
        assert_eq!(super::char_cell_width('\u{FF9F}'), 1);
    }

    #[test]
    fn hangul_jamo_vowels_and_finals_are_zero_width() {
        let ranges = [0x1160..=0x11ff_u32, 0xd7b0..=0xd7c6_u32, 0xd7cb..=0xd7fb_u32];
        for cp in ranges.into_iter().flatten() {
            let Some(c) = char::from_u32(cp) else {
                continue;
            };
            assert_eq!(super::char_cell_width(c), 0, "U+{cp:04X} must be 0-width");
        }
    }

    #[test]
    fn cell_col_byte_steps_over_merged_emoji() {
        // `泳` is 2 cells, so cell 2 is the byte after it, 3 bytes.
        assert_eq!(super::cell_col_byte("泳ab", 0), 0);
        assert_eq!(super::cell_col_byte("泳ab", 2), 3);
        // VS16 emoji merges to 2 cells, `⚠️` then 'x'. Cell 2 is 'x', byte 6.
        assert_eq!(super::cell_col_byte("⚠\u{FE0F}x", 2), 6);
        // ZWJ family merges to 2 cells; cell 2 is 'x'.
        assert_eq!(
            super::cell_col_byte("👨\u{200D}👩\u{200D}👧\u{200D}👦x", 2),
            "👨\u{200D}👩\u{200D}👧\u{200D}👦".len(),
        );
        // A column landing in the second cell of a wide char maps back to
        // that wide char, not to the char after it.
        assert_eq!(super::cell_col_byte("泳ab", 1), 0);
        assert_eq!(super::cell_col_byte("a泳b", 2), 1);
        assert_eq!(super::cell_col_byte("⚠\u{FE0F}x", 1), 0);
    }

    #[test]
    fn skin_tone_lone_is_a_two_cell_swatch() {
        // A lone skin-tone modifier is 2 cells, the swatch, so the byte/cell
        // mapping steps over it like a wide char.
        let lone = "\u{1F3FB}"; // 🏻 light skin tone (4 bytes)
        assert_eq!(super::line_cell_width(lone), 2);
        assert_eq!(super::cell_col_byte(lone, 0), 0);
        assert_eq!(super::cell_col_byte(lone, 1), 0); // the 2nd cell maps to the lead
        assert_eq!(super::cell_col_byte(lone, 2), lone.len());
        assert_eq!(grapheme_end(lone, 0), lone.len());
        // No trailing zero-width marks, the 2-cell swatch is not a mark.
        assert_eq!(super::grapheme_tail_end(lone, 0), 0);
    }

    #[test]
    fn skin_tones_attach_to_modifier_bases() {
        // `☝`, U+261D is text-default 1 cell alone; a skin tone forces the
        // emoji presentation, 2 cells and stays zero-width, for every shade.
        assert_eq!(super::line_cell_width("☝"), 1);
        for s in ["☝\u{1F3FB}", "☝\u{1F3FC}", "☝\u{1F3FD}", "☝\u{1F3FE}", "☝\u{1F3FF}"] {
            assert_eq!(super::line_cell_width(s), 2);
            // The base maps to cell 0, the attached skin tone to cell 1.
            assert_eq!(super::cell_col_byte(s, 0), 0, "lead");
            assert_eq!(super::cell_col_byte(s, 1), 0, "trailer");
            assert_eq!(super::cell_col_byte(s, 2), s.len(), "end");
        }
    }

    #[test]
    fn lao_vowels_join_the_base() {
        use crate::width::{grapheme_end, grapheme_start};
        // `ຂອ`, `ຂ` + the postposed `ອ` vowel is one syllable.
        let kh = "ຂອ";
        assert_eq!(grapheme_end(kh, 0), kh.len(), "ອ must join the preceding ຂ");
        // `ກາ`, `ກ` + the postposed `າ` vowel is one syllable.
        let ka = "ກາ";
        assert_eq!(grapheme_end(ka, 0), ka.len(), "າ must join the preceding ກ");
        assert!(crate::width::joins_preceding_base('\u{0EB2}'), "າ joins its base");
        // `ແກ`, the preposed `ແ` + `ກ` is one syllable.
        let ae = "ແກ";
        assert_eq!(grapheme_end(ae, 0), ae.len(), "ກ must join the preceding ແ");
        assert_eq!(grapheme_start(ae, ae.len()), 0, "ແກ starts at ແ");
    }

    #[test]
    fn khmer_coeng_joins_the_following_consonant() {
        use crate::width::{grapheme_end, grapheme_start};
        // `ខ្ញុំ`, base + coeng + sub-consonant + marks is one syllable.
        let k = "ខ្ញុំ";
        assert_eq!(grapheme_end(k, 0), k.len(), "្ញុំ must join the base ខ");
        assert_eq!(grapheme_start(k, k.len()), 0, "ខ្ញុំ starts at ខ");
    }

    #[test]
    fn myanmar_signs_join_the_base() {
        use crate::width::{grapheme_end, grapheme_start};
        // `တော်`, base + preposed `ေ` + `ာ` + asat `်` is one syllable.
        let t = "တော်";
        assert_eq!(grapheme_end(t, 0), t.len(), "ော် must join the base တ");
        assert_eq!(grapheme_start(t, t.len()), 0, "တော် starts at တ");
    }

    #[test]
    fn sinhala_signs_join_the_base() {
        use crate::width::{grapheme_end, grapheme_start};
        // `කෑ`, base + the `ෑ` vowel is one syllable.
        let k = "කෑ";
        assert_eq!(grapheme_end(k, 0), k.len(), "ෑ must join the base ක");
        assert_eq!(grapheme_start(k, k.len()), 0, "කෑ starts at ක");
    }

    #[test]
    fn malayalam_virama_joins_the_following_consonant() {
        use crate::width::{grapheme_end, grapheme_start};
        // `ക്ക`, base + virama + sub-consonant is one syllable.
        let k = "ക്ക";
        assert_eq!(grapheme_end(k, 0), k.len(), "ക്ക must be one syllable");
        assert_eq!(grapheme_start(k, k.len()), 0, "ക്ക starts at ക");
    }

    #[test]
    fn indic_syllable_joins_cover_the_scripts() {
        use crate::width::{grapheme_end, joins_following_base, joins_preceding_base};
        // Thai preposed vowels join the following base, previously missing.
        for c in ['\u{0E40}', '\u{0E41}', '\u{0E42}', '\u{0E43}', '\u{0E44}'] {
            assert!(joins_following_base(c), "{c:?} must join the following base");
            assert!(!joins_preceding_base(c), "{c:?} must not join the preceding base");
        }
        // The full Brahmic virama set joins the following consonant.
        for virama in [
            '\u{094D}', '\u{09CD}', '\u{0A4D}', '\u{0ACD}', '\u{0B4D}', '\u{0BCD}', '\u{0C4D}',
            '\u{0CCD}',
        ] {
            assert!(joins_following_base(virama), "{virama:?} must join the following base");
        }
        // Devanagari `क्क`, `क` + virama + `क` is one syllable.
        let kka = "क्क";
        assert_eq!(grapheme_end(kka, 0), kka.len(), "क्क must be one syllable");
        // Myanmar postposed vowels and visarga join the preceding base.
        for c in ['\u{102B}', '\u{102C}', '\u{1038}'] {
            assert!(joins_preceding_base(c), "{c:?} must join the preceding base");
        }
        // The Lao `ອ`/`ຽ` script overrides still join the preceding base.
        assert!(joins_preceding_base('ອ'), "Lao ອ joins the preceding base");
        assert!(joins_preceding_base('ຽ'), "Lao ຽ joins the preceding base");
        // Tibetan subjoined consonants join the preceding base.
        assert!(joins_preceding_base('\u{0F90}'), "ྐ joins the preceding base");
    }
}
