// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared width-model/no-panic tests for combining-mark scripts.

use super::*;

/// One script corpus: font, sentence, and packed cell count.
struct ScriptCase {
    name: &'static str,
    font: &'static str,
    text: &'static str,
    cells: usize,
}

const SCRIPTS: &[ScriptCase] = &[
    ScriptCase {
        name: "Khmer",
        font: "Noto Sans Khmer",
        text: "ខ្ញុំអាចញុំកញ្ចក់បាន ដោយគ្មានបញ្ហារ",
        cells: 26,
    },
    ScriptCase {
        name: "Myanmar",
        font: "Noto Sans Myanmar",
        text: "တော် ကျွန်မ မှန်စားနိုင်တယ်။ ၎င်းကြောင့် ထိခိုက်မှုမရှိပါ။",
        cells: 28,
    },
    ScriptCase {
        name: "Sinhala",
        font: "Sinhala Sangam MN",
        text: "මට වීදුරු කෑමට හැකියි. එයින් මට කිසි හානියක් සිදු නොවේ.",
        cells: 41,
    },
    ScriptCase {
        name: "Malayalam",
        font: "Malayalam Sangam MN",
        text: "എനിക്ക് ഗ്ലാസ് തിന്നാം. അതെന്നെ വേദനിപ്പിക്കില്ല.",
        cells: 38,
    },
    ScriptCase {
        name: "Gothic",
        font: "Noto Sans Gothic",
        text: "𐌼𐌰𐌲 𐌲𐌻𐌴𐍃 𐌹̈𐍄𐌰𐌽, 𐌽𐌹 𐌼𐌹𐍃 𐍅𐌿 𐌽𐌳𐌰𐌽 𐌱𐍂𐌹𐌲𐌲𐌹𐌸.",
        cells: 38,
    },
    ScriptCase {
        name: "Armenian",
        font: "Noto Sans Armenian",
        text: "Կրնամ ապակի ուտել և ինծի անհանգիստ չըներ։",
        cells: 41,
    },
];

/// Each script packs to `cells`; the cursor matches the summed widths.
#[test]
fn indic_width_models_match_the_cells() {
    for case in SCRIPTS {
        let mut screen = CellScreen::new(Grid::new(80, 0));
        screen.set_rows(1);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, case.text.as_bytes());
        screen.flush();
        assert_eq!(
            screen.cursor_col(),
            case.cells,
            "{} must pack to {} cells",
            case.name,
            case.cells,
        );
        let cells = screen.visible_cells_at(0);
        let total: usize = cells.cells.iter().map(|c| c.width() as usize).sum();
        assert_eq!(screen.cursor_col(), total, "{} cursor must match the cell width", case.name);
    }
}

/// Each sentence shapes without panicking, even with a lone mark.
#[test]
fn indic_sentences_do_not_panic() {
    for case in SCRIPTS {
        let _g = atlas_guard();
        if !register_font(case.font) {
            continue;
        }
        let Some((cw, cell_h)) = test_font() else {
            continue;
        };
        let mut st = CellScreen::new(Grid::new(80, 0));
        st.set_rows(1);
        st.set_cell_size(cw as usize, cell_h as usize);
        let mut p = vtty::Parser::new();
        p.advance(&mut st, case.text.as_bytes());
        st.flush();
        let mut ct = test_term(st, U16Vec2::new(80, 1), glam::Vec2::new(cw, cell_h), false);
        let _ = layout_glyphs(&mut ct, 80.0 * cw);
    }
}
