// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `SGR`: the pen each code sets, and the fg/bg it resolves to.

use jetfish_color::base16::base16_palette;
use jetfish_command::DefaultColor;
use jetfish_globals::Bold;
use vtty::{ColorId, CursorStyle, Parser, UnderlineStyle, blend_faint};

use super::*;

#[test]
fn sgr_sets_pen() {
    let s = parse(b"\x1b[31;1m", 80);
    assert_eq!(s.pen.fg(), ColorId(1));
    assert!(s.pen.bold());
}

/// A `0m` reset fused with a following printable run must flush the buffered
/// text before resetting the pen. The `U+E0A0` glyph + `main` buffer as one
/// run (the parser emits the mixed run per-char), so a direct pen reset would
/// recolor them with the default pen.
#[test]
fn print_sgr_reset_flushes_the_buffered_pua_run() {
    let s = parse(b"\x1b[1;35m\xee\x82\xa0 main\x1b[0m \x1b[1;31m[$!?]\x1b[0m", 40);
    let cells = s.visible_cells_at(0);
    // `U+E0A0` + " main" is six cells, all bold magenta.
    for (i, cell) in cells.iter().take(6).enumerate() {
        let attrs = cell.attrs(&s.styles);
        assert_eq!(attrs.fg(), ColorId(5), "cell {i} must stay magenta");
        assert!(attrs.bold(), "cell {i} must stay bold");
    }
    // The `[$!?]` run after the reset keeps the bold red.
    for (i, cell) in cells.iter().skip(7).take(5).enumerate() {
        let attrs = cell.attrs(&s.styles);
        assert_eq!(attrs.fg(), ColorId(1), "cell {} must stay red", i + 7);
    }
}

/// The full shell prompt: cyan repo, magenta branch, red git status, orange
/// package — every span must keep its own pen after the fused `print_sgr`
/// resets between them.
#[test]
fn shell_prompt_spans_keep_their_colors() {
    let s = parse(
        b"\x1b[1;36mdev.jet.fish\x1b[0m on \x1b[1;35m\xee\x82\xa0 main\x1b[0m \x1b[1;31m[$!]\x1b[0m is \x1b[1;38;5;208m\xf0\x9f\x93\xa6 v0.1.0\x1b[0m",
        80,
    );
    let cells = s.visible_cells_at(0);
    let attrs: Vec<u16> = cells.iter().map(|c| c.attrs(&s.styles).fg().0).collect();
    // dev.jet.fish = cyan(6), " on " = default(256), " main" = magenta(5),
    // " " = default, "[$!]" = red(1), " is " = default, "📦 v0.1.0" = orange(208).
    let expected = [
        vec![6; 12],
        vec![256; 4],
        vec![5; 6],
        vec![256; 1],
        vec![1; 4],
        vec![256; 4],
        vec![208; 8],
    ]
    .concat();
    assert_eq!(attrs, expected, "prompt spans must keep their colors");
}

#[test]
fn direct_sgr_matches_general_sgr() {
    let mut shapes: Vec<Vec<i32>> = vec![vec![], vec![0]];
    // Single attribute flags, set and reset.
    shapes.extend(
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 21, 22, 23, 24, 25, 27, 28, 29, 53, 55].map(|c| vec![c]),
    );
    shapes.extend((30..=37).map(|c| vec![c]));
    shapes.extend((40..=47).map(|c| vec![c]));
    shapes.extend((90..=97).map(|c| vec![c]));
    shapes.extend((100..=107).map(|c| vec![c]));
    // Bold + ANSI color.
    for c in [31, 35, 36, 37, 44, 96, 107] {
        shapes.push(vec![1, c]);
    }
    for n in 0..=255 {
        shapes.push(vec![38, 5, n]);
        shapes.push(vec![48, 5, n]);
        shapes.push(vec![58, 5, n]);
    }
    for r in [0, 128, 255, 300, -1] {
        for g in [0, 128, 255, 300, -1] {
            for b in [0, 128, 255, 300, -1] {
                shapes.push(vec![1, 38, 2, r, g, b]);
                shapes.push(vec![1, 48, 2, r, g, b]);
                shapes.push(vec![38, 2, r, g, b]);
                shapes.push(vec![48, 2, r, g, b]);
                shapes.push(vec![58, 2, r, g, b]);
                shapes.push(vec![1, 58, 2, r, g, b]);
            }
        }
    }
    for params in &shapes {
        let mut fast = screen(80, 24);
        let handled = fast.direct_sgr(params, false);
        let mut general = screen(80, 24);
        general.sgr(params, 0);
        if handled {
            assert_eq!(fast.pen, general.pen, "direct_sgr vs sgr divergence for {params:?}");
        }
    }
}

/// The colon truecolor form, `X:2::r:g:b` (empty colorspace reads as `-1`),
/// is handled by the direct fast path too: nvim's undercurl uses `58:2::…`.
#[test]
fn direct_sgr_handles_the_colon_colorspace_form() {
    // `sep` marks params 1 and 2 (after `58` and the empty colorspace) as
    // colon-separated; `parse` routes the raw `-1` into the general path.
    for params in [
        vec![58, 2, -1, 197, 59, 83],
        vec![38, 2, -1, 200, 211, 245],
        vec![48, 2, -1, 34, 36, 54],
        vec![1, 58, 2, -1, 197, 59, 83],
    ] {
        let mut fast = screen(80, 24);
        assert!(fast.direct_sgr(&params, false), "colon shape must be direct: {params:?}");
        // The semicolon form with the same channels must yield the same pen.
        let semi: Vec<i32> = params.iter().filter(|&&p| p != -1).copied().collect();
        let mut general = screen(80, 24);
        general.sgr(&semi, 0);
        assert_eq!(fast.pen, general.pen, "colon vs semicolon divergence for {params:?}");
    }
}

#[test]
fn empty_sgr_resets_pen() {
    // fish's `reset_text_face` emits `\x1b[m`, empty param = full reset.
    let s = parse(b"\x1b[31;1mX\x1b[mY", 80);
    assert_eq!(s.line_text(0), "XY");
    assert_eq!(s.pen, Attrs::DEFAULT);
}

#[test]
fn sgr_trailing_empty_param_does_not_reset() {
    // ConPTY emits `SGR` with a trailing `;`, `ESC[48;2;R;G;B;m`. The trailing
    // empty param must be ignored, not treated as `SGR` 0, reset, otherwise
    // the just-set background is wiped.
    let s = parse(b"\x1b[48;2;255;128;0;m", 80);
    assert_eq!(resolve(&s, s.pen.bg()), 0xff8000ff);
}

#[test]
fn sgr_tracks_blink_strike_conceal_overline() {
    // iTerm2, and our own `vt` crate track these; the newer cell screen
    // dropped them and must not silently discard the `SGR` state.
    let s = parse(b"\x1b[5;9;8;53m", 80);
    assert!(s.pen.blink());
    assert!(s.pen.strikethrough());
    assert!(s.pen.invisible());
    assert!(s.pen.overline());
    // Resets clear each one individually.
    let s = parse(b"\x1b[5;9;8;53;25;29;28;55m", 80);
    assert!(!s.pen.blink());
    assert!(!s.pen.strikethrough());
    assert!(!s.pen.invisible());
    assert!(!s.pen.overline());
    // `SGR` 0 clears everything at once.
    let s = parse(b"\x1b[5;9;8;53;0m", 80);
    assert!(!s.pen.blink());
    assert!(!s.pen.strikethrough());
    assert!(!s.pen.invisible());
    assert!(!s.pen.overline());
}

#[test]
fn resolve_fg_applies_faint_and_invisible() {
    // The cell screen must apply faint, 50% blend toward bg and invisible,
    // fg is bg when resolving colors.
    let (mut s, mut parser) = fresh(10);
    parser.advance(&mut s, b"\x1b[38;5;1m\x1b[48;5;2m"); // red fg, green bg
    let red = resolve(&s, ColorId(1)); // palette entry 1 (red-ish)
    let green = resolve(&s, ColorId(2));
    let plain_fg = s.resolve_fg(&s.pen, 0, 0);
    assert_eq!(plain_fg, red, "no faint/invisible yet");
    // Faint: fg blends 50% toward bg.
    parser.advance(&mut s, b"\x1b[2m");
    let faint_fg = s.resolve_fg(&s.pen, 0, 0);
    assert_eq!(faint_fg, blend_faint(red, green));
    // Invisible: fg becomes bg.
    parser.advance(&mut s, b"\x1b[8m");
    let invisible_fg = s.resolve_fg(&s.pen, 0, 0);
    assert_eq!(invisible_fg, green);
}

#[test]
fn resolve_pair_returns_fg_then_bg() {
    // The tuple order is (fg, bg). The cell term's bg-rect loop destructured
    // it backwards once, wxmzozzz, assigning the foreground to `bg` and
    // flooding every cell with a background quad. Lock the order here.
    let (mut s, mut parser) = fresh(10);
    parser.advance(&mut s, b"\x1b[38;5;1m\x1b[48;5;2m"); // red fg, green bg
    let red = resolve(&s, ColorId(1));
    let green = resolve(&s, ColorId(2));
    let pair = s.resolve_pair(&s.pen, 0, 0);
    assert_eq!(pair.fg, red, "fg is the FIRST element");
    assert_eq!(pair.bg, green, "bg is the SECOND element");
}

#[test]
fn bold_maps_ansi_fg_to_bright() {
    // `SGR` 1 + 31 resolves to bright red, palette 9 when bold_is_bright is
    // on. Non-ANSI fg is untouched.
    Bold::set_bright(true);
    let (mut s, mut parser) = fresh(10);
    parser.advance(&mut s, b"\x1b[31m");
    assert_eq!(s.resolve_fg(&s.pen, 0, 0), resolve(&s, ColorId(1)));
    parser.advance(&mut s, b"\x1b[1m");
    assert_eq!(s.resolve_fg(&s.pen, 0, 0), resolve(&s, ColorId(9)), "bold maps red to bright red");
    Bold::set_bright(false);
}

#[test]
fn sgr_58_underline_color_is_stored_per_cell() {
    // A cell written with an underline color keeps it in its packed Attrs, the old
    // separate pen field lost it at render: the cell-span bridge set
    // `underline_color = None`.
    let s = parse(b"\x1b[58;5;196m\x1b[4mtext", 80);
    let cells = s.visible_cells_at(0);
    for c in &cells {
        assert_eq!(c.attrs(&s.styles).underline_color(), Some(ColorId(196)));
        assert_eq!(c.attrs(&s.styles).underline_style(), UnderlineStyle::Single);
        assert!(c.attrs(&s.styles).underline());
    }
    // Clearing the color, 59 keeps the underline but drops the color.
    let s = parse(b"\x1b[58;5;196m\x1b[4m\x1b[59mtext", 80);
    let cells2 = s.visible_cells_at(0);
    for c in &cells2 {
        assert_eq!(c.attrs(&s.styles).underline_color(), None);
        assert!(c.attrs(&s.styles).underline());
    }
}

#[test]
fn sgr_58_underline_color_is_tracked() {
    // `SGR` 58;5;n / 58;2;r;g;b set the underline color; 59 and 0 clear it.
    let s = parse(b"\x1b[58;5;196m", 80);
    assert_eq!(s.pen_underline_color(), Some(ColorId(196)));
    let s = parse(b"\x1b[58;2;10;20;30m", 80);
    assert_eq!(s.pen_underline_color().map(|id| resolve(&s, id)), Some(0x0a141eff));
    let s = parse(b"\x1b[58;5;196;59m", 80);
    assert_eq!(s.pen_underline_color(), None);
    let s = parse(b"\x1b[58;5;196;0m", 80);
    assert_eq!(s.pen_underline_color(), None);
    // `DECSC`/`DECRC` preserves it with the rest of the pen.
    let s = parse(b"\x1b[58;5;196m\x1b7\x1b[59m\x1b8", 80);
    assert_eq!(s.pen_underline_color(), Some(ColorId(196)));
    // ISO colon forms, fish emits these: `58:5`:n and `58:2`::r:g:b.
    let s = parse(b"\x1b[58:5:196m", 80);
    assert_eq!(s.pen_underline_color(), Some(ColorId(196)));
    let s = parse(b"\x1b[58:2::196:20:30m", 80);
    assert_eq!(s.pen_underline_color().map(|id| resolve(&s, id)), Some(0xc4141eff));
}

#[test]
fn sgr_direct_color_skips_colorspace_param() {
    // The ISO colon form may carry a colorspace, `38:2`:cs:r:g:b; xterm
    // skips it: no CMY conversion, and reads the triplet as RGB.
    let s = parse(b"\x1b[38:2:0:10:20:30m", 80);
    assert_eq!(resolve(&s, s.pen.fg()), 0x0a141eff);
    let s = parse(b"\x1b[38:2:1:10:20:30m", 80);
    assert_eq!(resolve(&s, s.pen.fg()), 0x0a141eff);
    let s = parse(b"\x1b[48:2:0:10:20:30m", 80);
    assert_eq!(resolve(&s, s.pen.bg()), 0x0a141eff);
}

#[test]
fn chalk_colors_fixture_is_fully_parsed() {
    let bytes = include_bytes!("../../../tests/fixtures/cell/chalk/colors.txt");
    let (mut screen, mut parser) = fresh(80);
    parser.advance(&mut screen, bytes);
    screen.flush();
    // One row per source line, a few wrap, and the final pen is default.
    assert!(screen.line_count() >= 549);
    assert_eq!(screen.pen, Attrs::DEFAULT);
}

#[test]
fn chalk_sgr_values_match_ansi_styles() {
    let s = parse(b"\x1b[38;5;255m", 80);
    assert_eq!(s.pen.fg(), ColorId(255));
    let s = parse(b"\x1b[48;5;0m", 80);
    assert_eq!(s.pen.bg(), ColorId(0));
    let s = parse(b"\x1b[38;2;255;255;255m", 80);
    assert_eq!(resolve(&s, s.pen.fg()), 0xffffffff);
    let s = parse(b"\x1b[48;2;10;20;30m", 80);
    assert_eq!(resolve(&s, s.pen.bg()), 0x0a141eff);
    let s = parse(b"\x1b[58;5;15m", 80);
    assert_eq!(s.pen_underline_color(), Some(ColorId(15)));
    // Extended underline styles, chalk emits `4:2`..5, close 24.
    let s = parse(b"\x1b[4:3m", 80);
    assert_eq!(s.pen.underline_style(), UnderlineStyle::Curly);
    let s = parse(b"\x1b[4:2;24m", 80);
    assert_eq!(s.pen.underline_style(), UnderlineStyle::None);
}

#[test]
fn osc22_sets_mouse_cursor_icon() {
    let mut s = parse(b"\x1b]22;text\x1b\\", 80);
    assert_eq!(s.take_mouse_cursor().as_deref(), Some("text"));
    // Consumed once.
    assert_eq!(s.take_mouse_cursor(), None);
}

#[test]
fn osc22_empty_releases_named_shape() {
    let mut s = parse(b"\x1b]22;pointer\x1b\\", 80);
    assert_eq!(s.take_mouse_cursor().as_deref(), Some("pointer"));
    // Empty `OSC 22` releases the shape, empty name: default cursor.
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]22;\x1b\\");
    assert_eq!(s.take_mouse_cursor().as_deref(), Some(""));
}

#[test]
fn osc50_sets_cursor_shape() {
    // CursorShape=0 block, 1 beam, bar, 2 underline.
    let s = parse(b"\x1b]50;CursorShape=1\x1b\\", 80);
    assert_eq!(s.cursor_shape(), CursorStyle::Bar);
    let s = parse(b"\x1b]50;CursorShape=2\x1b\\", 80);
    assert_eq!(s.cursor_shape(), CursorStyle::Underline);
    let s = parse(b"\x1b]50;CursorShape=9\x1b\\", 80);
    assert_eq!(s.cursor_shape(), CursorStyle::Block);
}

#[test]
fn sgr_underline_styles() {
    let attrs = |input: &[u8]| {
        let s = parse(input, 80);
        let cells = s.visible_cells_at(0);
        cells[0].attrs(&s.styles)
    };
    assert_eq!(attrs(b"\x1b[4:2mX").underline_style(), UnderlineStyle::Double);
    assert_eq!(attrs(b"\x1b[4:3mX").underline_style(), UnderlineStyle::Curly);
    assert_eq!(attrs(b"\x1b[4:5mX").underline_style(), UnderlineStyle::Dashed);
    // Plain `4` is single, `21` is double, `24` clears.
    assert_eq!(attrs(b"\x1b[4mX").underline_style(), UnderlineStyle::Single);
    assert_eq!(attrs(b"\x1b[21mX").underline_style(), UnderlineStyle::Double);
    let off = attrs(b"\x1b[24mX");
    assert_eq!(off.underline_style(), UnderlineStyle::None);
    assert!(!off.underline());
}

#[test]
fn color_stack_push_pop() {
    // `XTPUSHCOLORS`/`XTPOPCOLORS` must round-trip the pen colors, the cell screen
    // used to no-op them.
    let s = parse(b"\x1b[31m\x1b[#P\x1b[32m\x1b[#Q", 80);
    // After pop, the pen fg is back to palette 1, red, not 2, green.
    assert_eq!(s.pen.fg(), ColorId(1));
}

#[test]
fn osc10_11_12_set_default_colors() {
    let s = parse(b"\x1b]10;rgb:ff/00/00\x1b\\\x1b]11;#00ff00\x1b\\\x1b]12;rgb:00/00/ff\x1b\\", 80);
    assert_eq!(s.default_color(DefaultColor::Foreground), Some(0xff0000ff));
    assert_eq!(s.default_color(DefaultColor::Background), Some(0x00ff00ff));
    assert_eq!(s.default_color(DefaultColor::Cursor), Some(0x0000ffff));
}

#[test]
fn osc17_19_set_highlight_colors() {
    let s = parse(b"\x1b]17;#ffffff\x1b\\\x1b]19;#123456\x1b\\", 80);
    assert_eq!(s.highlight_bg(), Some(0xffffffff));
    assert_eq!(s.highlight_fg(), Some(0x123456ff));
}

#[test]
fn osc110_117_119_reset_colors() {
    // Set then reset the default/selection colors.
    let mut s = parse(b"\x1b]10;#ff0000\x1b\\\x1b]17;#00ff00\x1b\\\x1b]19;#0000ff\x1b\\", 80);
    assert_eq!(s.default_color(DefaultColor::Foreground), Some(0xff0000ff));
    assert_eq!(s.highlight_bg(), Some(0x00ff00ff));
    assert_eq!(s.highlight_fg(), Some(0x0000ffff));
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]110\x1b\\\x1b]117\x1b\\");
    assert_eq!(s.default_color(DefaultColor::Foreground), None);
    assert_eq!(s.highlight_bg(), None);
    assert_eq!(s.highlight_fg(), Some(0x0000ffff));
    // `OSC 119` resets the highlight foreground.
    p.advance(&mut s, b"\x1b]119\x1b\\");
    assert_eq!(s.highlight_fg(), None);
}

#[test]
fn osc21_set_query_reset() {
    // Set the foreground + a palette entry, then query them back.
    let mut s = parse(b"\x1b]21;foreground=rgb:ff/00/00;7=rgb:00/ff/00\x1b\\", 80);
    assert_eq!(s.default_color(DefaultColor::Foreground), Some(0xff0000ff));
    assert_eq!(resolve(&s, ColorId(7)), 0x00ff00ff);

    send(&mut s, b"\x1b]21;foreground=?;7=?\x1b\\");
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(&b"\x1b]21;foreground=rgb:ffff/0000/0000;7=rgb:0000/ffff/0000\x1b\\"[..])
    );

    // Bare key resets the foreground; empty value sets the dynamic color.
    send(&mut s, b"\x1b]21;foreground;7=\x1b\\");
    assert_eq!(s.default_color(DefaultColor::Foreground), None);
}

#[test]
fn osc4_sets_palette_entry() {
    let s = parse(b"\x1b]4;1;#0000ff\x1b\\", 80);
    assert_eq!(s.palette_color(1), 0x0000ffff);
}

#[test]
fn osc4_multi_entry_sets_all_colors() {
    let s = parse(b"\x1b]4;0;#111111;1;#222222;2;#333333;3;#444444\x1b\\", 80);
    assert_eq!(s.palette_color(0), 0x111111ff);
    assert_eq!(s.palette_color(1), 0x222222ff);
    assert_eq!(s.palette_color(2), 0x333333ff);
    assert_eq!(s.palette_color(3), 0x444444ff);
}

#[test]
fn osc104_resets_palette() {
    let mut s = parse(b"\x1b]4;1;#0000ff\x1b\\", 80);
    assert_eq!(s.palette_color(1), 0x0000ffff);
    // `OSC 104;<n>` resets one entry; bare `OSC 104` resets all.
    s.set_cols(80); // (no-op width, just reuses the screen)
    let mut p = Parser::new();
    p.advance(&mut s, b"\x1b]104;1\x1b\\");
    assert_eq!(s.palette_color(1), base16_palette()[1]);
    p.advance(&mut s, b"\x1b]104\x1b\\");
    assert_eq!(s.palette_color(2), base16_palette()[2]);
}

#[test]
fn sgr_leading_empty_param_means_reset() {
    // fzf emits `\x1b[;<codes>m`: the empty first parameter is `SGR` 0, reset,
    // so the sequence fully determines the `SGR` state.
    let s = parse(b"\x1b[4m\x1b[;1mX", 80);
    let cells = s.visible_cells_at(0);
    let cell = &cells[0];
    assert!(cell.attrs(&s.styles).bold(), "SGR 1 sets bold");
    assert!(
        !cell.attrs(&s.styles).underline(),
        "the leading empty param (SGR 0) must clear the prior underline"
    );
}

#[test]
fn osc11_background_query_doubled_hex() {
    // lipgloss's `BackgroundColor` queries `OSC 11;?` for adaptive colors;
    // the reply uses the X11 doubled-hex form, `XParseColor`-compatible.
    let mut s = CellScreen::new(Grid::new(80, 0));
    send(&mut s, b"\x1b]11;#ff0000\x1b\\\x1b]11;?\x07");
    assert_eq!(
        s.take_pending_reply().as_deref(),
        Some(b"\x1b]11;rgb:ffff/0000/0000\x1b\\".as_slice())
    );
}

#[test]
fn sweep_styles_compacts_dead_styles_and_preserves_live_colors() {
    let mut screen = screen(10, 2);
    let mut p = Parser::new();
    // Red X at col 0, then a mid-line edit, bs + Y forces the cell grid so
    // the red style is interned into the screen table.
    p.advance(&mut screen, b"\x1b[31mX");
    p.advance(&mut screen, b"\x08");
    p.advance(&mut screen, b"Y");
    screen.flush();
    let Line::Cells(cells) = &screen.lines[0] else {
        panic!("line not materialized");
    };
    let red_id = cells[0].style_id();
    assert_ne!(red_id, 0, "the red style must be interned");
    assert_eq!(screen.styles.attrs(red_id).fg(), ColorId(1));
    let before = screen.styles.len();
    assert!(before > 1);

    // Erase the scrollback, `ED` 3: the sweep compacts the table but the
    // live red cell keeps its color.
    p.advance(&mut screen, b"\x1b[3J");
    screen.flush();
    let after = screen.styles.len();
    assert!(after <= before, "the sweep must not grow the table ({before} -> {after})");
    let Line::Cells(cells) = &screen.lines[0] else {
        panic!("line not materialized after ED 3");
    };
    let id = cells[0].style_id();
    assert_eq!(
        screen.styles.attrs(id).fg(),
        ColorId(1),
        "the red cell must keep its color through the sweep"
    );
}

#[test]
fn style_table_sweeps_at_threshold() {
    let mut screen = CellScreen::new(Grid::new(10, 0));
    // Intern one more than the threshold, none referenced by a live cell.
    for i in 0..(STYLE_SWEEP_THRESHOLD as u16 + 1) {
        let _ = screen.styles.intern(Attrs::DEFAULT.with_fg(ColorId(i)));
    }
    assert!(screen.styles.len() >= STYLE_SWEEP_THRESHOLD);
    // The next content change crosses STYLE_SWEEP_THRESHOLD and compacts
    // every unreferenced style away, only the pinned blank id 0 survives.
    screen.bump_content();
    assert_eq!(screen.styles.len(), 1, "the threshold sweep must drop all unreferenced styles");
}
