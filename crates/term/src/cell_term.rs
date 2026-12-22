// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The render-facing terminal and its cadence.

use super::*;

/// The implicit alt-frame settle gap.
pub(crate) const IMPLICIT_FRAME_SETTLE: std::time::Duration = std::time::Duration::from_millis(4);

/// The `?2026` resize-frame settle gap.
pub(crate) const RESIZE_FRAME_SETTLE: std::time::Duration = std::time::Duration::from_millis(50);

/// The pre-burst quiet gap.
pub(crate) const SYNC_QUIET_GAP: std::time::Duration = std::time::Duration::from_millis(50);

/// The render-facing terminal.
///
/// A [`jetfish_runtime::Term`] over the cell grid and its layout cache.
#[derive(Debug)]
pub struct CellTerm(pub jetfish_runtime::Term<CellScreen, CellTermExt>);
impl CellTerm {
    /// Spawns a shell on a PTY and drives the grid.
    ///
    /// # Errors
    ///
    /// Returns an error if the font's cell size cannot be computed or the
    /// PTY cannot be spawned.
    pub fn try_new(config: &CellConfig, spawn: &SpawnConfig<'_>) -> Result<Self> {
        // The cell height is the font's natural line height.
        let cell = jetfish_text::FontManager::cell_size(&config.font)?;

        let mut state = CellScreen::with_info(Grid::new(config.grid.x as usize, 0), config.info);
        state.set_rows(config.grid.y as usize);
        // Reserve the scrollback ring once.
        let scrollback_limit = scrollback_lines();
        // Reserve for the burst peak: the ring grows to 2× before the
        // incremental trim.
        state.reserve_lines(scrollback_limit.saturating_mul(2));
        state.set_cell_size(cell.x as usize, cell.y as usize);
        // Honor the configured initial cursor style; `DECSCUSR`/`OSC 50` can
        // still override it later.
        state.buf.cursor_shape = config.cursor_style;

        let extend = CellTermExt {
            scrollback: ScrollbackState {
                archive: ScrollbackArchive {
                    // Lazily opened: no file is created until the ring overflows.
                    db: None,
                    line_count: 0,
                    disk_limit: scrollback_disk_limit() as i64,
                },
                limit: scrollback_limit,
            },
            ..CellTermExt::new(config.font.clone())
        };
        let pty_config = jetfish_runtime::pty::PtyConfig {
            winsize: rustix::termios::Winsize {
                ws_row: config.grid.y,
                ws_col: config.grid.x,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
            cwd: spawn.cwd,
            command: spawn.command,
        };
        let term = Self(jetfish_runtime::Term::spawn(&pty_config, state, extend)?);
        Ok(term)
    }

    /// Snapshots the shared atlas pixmaps.
    pub(crate) fn atlas_pixmaps(&self) -> Vec<Arc<vello_cpu::Pixmap>> {
        jetfish_globals::lock(&self.0.ext.shaping.resources).pixmaps().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use jetfish_geometry::Grid;

    use crate::CellScreen;

    #[test]
    fn content_line_count_excludes_trailing_blank_rows() {
        // The scrollable content height, and therefore the bottom-anchor
        // `content_overflows` flag, must exclude the prefilled blank rows.
        let mut screen = CellScreen::new(Grid::new(80, 0));
        screen.set_rows(5);
        let mut parser = vtty::Parser::new();
        // Two content lines, then the cursor on the next, blank line.
        parser.advance(&mut screen, b"first\nsecond\n");
        screen.flush();
        assert_eq!(screen.content_line_count(), 2);

        // The cursor's empty last row is a trailing blank: it must not make
        // the content overflow the viewport, the missing-margin-top jitter.
        assert!(screen.line_count() > 2, "prefilled rows still counted raw");
    }

    #[test]
    fn content_line_count_counts_blank_lines_inside_content() {
        // Only trailing blanks are excluded: an interior blank line is
        // content, it belongs to the scrollback.
        let mut screen = CellScreen::new(Grid::new(80, 0));
        screen.set_rows(4);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, b"a\n\nb\n");
        screen.flush();
        assert_eq!(screen.content_line_count(), 3);
    }

    #[test]
    fn resize_growth_does_not_grow_scrollable_content() {
        // Growing the grid appends a blank padding row. The scrollable
        // content must not grow, or a bottom-anchored scrolled view shifts by
        // a whole line at each row boundary, the 2-3-line resize jump.
        let mut screen = CellScreen::new(Grid::new(80, 0));
        screen.set_rows(3);
        let mut parser = vtty::Parser::new();
        parser.advance(&mut screen, b"a\nb\n");
        screen.flush();
        assert_eq!(screen.content_line_count(), 2);
        screen.set_rows(4);
        assert_eq!(
            screen.content_line_count(),
            2,
            "grid grow must add padding, not scrollable content"
        );
        assert_eq!(screen.line_count(), 4, "raw rows still grow");
    }
}
