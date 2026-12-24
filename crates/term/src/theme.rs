// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Theme impl, color scheme and palette.

use jetfish_engine::Rgba;

use super::*;

impl Theme for CellTerm {
    fn set_color_scheme(&mut self, scheme: u8) {
        let Some(report) = self.0.state.set_color_scheme(scheme) else {
            return;
        };
        self.0.write_pty(report.as_bytes());
    }

    fn regenerate_palette(&mut self, harmonious: bool) {
        self.0.state.regenerate_palette(harmonious);
        self.0.ext.clear_layout_cache();
        self.0.ext.clear_line_glyphs();
    }

    fn set_theme(&mut self, theme: &jetfish_color::Theme) {
        let state = &mut self.0.state;
        state.shared.theme = theme.clone();
        // A theme swap resets the per-buffer `OSC 4/10`-19 overrides; both
        // buffers re-derive from the new shared default on next use.
        state.main.buf.palette = None;
        state.alt.buf.palette = None;
        self.0.ext.clear_layout_cache();
        self.0.ext.clear_line_glyphs();
    }

    fn highlight_bg(&self) -> Option<Rgba> {
        // `OSC 19` supplies the RGB; the alpha stays the default 0.35.
        self.0.state.highlight_bg().map(|rgb| {
            let [r, g, b, _] = vtty::u32_to_rgba(rgb);
            [r, g, b, 0.35]
        })
    }

    fn default_bg(&self) -> Rgba {
        vtty::u32_to_rgba(self.0.state.default_bg_u32())
    }

    fn default_fg(&self) -> Rgba {
        vtty::u32_to_rgba(self.0.state.default_fg_u32())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_theme_applies_to_both_buffers() {
        let (mut term, _tx) = bench_term();
        let mut ansi = [0_u32; 16];
        ansi[7] = 0x6f_6e_69;
        term.set_theme(&jetfish_color::Theme::themed(&ansi, None, None, None, None, None));
        // A full-screen TUI, btm/nvim switches to the alt buffer; the themed
        // ANSI 7 must survive the switch, the old code themed only MAIN.
        term.0.parser.advance(&mut term.0.state, b"\x1b[?1049h");
        term.0.parser.advance(&mut term.0.state, b"\x1b[38;5;7m");
        assert_eq!(term.0.state.resolve_fg(&term.0.state.pen, 0, 0), 0x6f_6e_69);
    }
}
