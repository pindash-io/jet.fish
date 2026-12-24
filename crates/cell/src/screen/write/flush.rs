// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Flushing the buffered print run.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::CellScreen;

impl CellScreen {
    /// Flushes the buffered print run to the current line as one cluster.
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub fn flush(&mut self) {
        // Don't reset `grapheme_open`: `REP` leaves it open, and closing it
        // would make the next mark attach at the cursor instead of before it.
        if self.pending.is_empty() {
            return;
        }
        #[cfg(debug_assertions)]
        self.pending.debug_assert_valid();
        self.close_grapheme();
        let mut run = self.pending.take();
        self.bump_content();
        let ascii = run.ascii;
        // Printable ASCII is one cell per byte, and the `ASCII` flag is kept
        // incrementally.
        if ascii {
            self.put_ascii_run(run.text.as_bytes());
        } else if run.dfa {
            // Sequence-aware widths; the rare DFA path re-decodes `run.text`.
            let widths = vtty_width::cell_widths(&run.text);
            let mut text = String::with_capacity(run.text.len());
            let mut text_widths: Vec<u8> = Vec::with_capacity(run.text.len());
            let mut width = 0_usize;
            let mut last_base: Option<char> = None;
            for (c, &w) in run.text.chars().zip(widths.iter()) {
                if w > 0 {
                    text.push(c);
                    text_widths.push(w as u8);
                    width += w;
                    last_base = Some(c);
                } else if vtty_width::cell_width(c).is_some() && !text.is_empty() {
                    // Attach a 0-width mark/ZWJ to the preceding base, UAX #29 GB9; a stray ZWJ/VS
                    // after a non-emoji base is rejected by the DFA.
                    let stray = last_base
                        .is_some_and(|b| !vtty_width::Selector::from_char(c).is_attachable_to(b));
                    if !stray {
                        text.push(c);
                        text_widths.push(0);
                    }
                }
                // Elide control chars, `cell_width` is `None`.
            }
            if !text.is_empty() {
                // Trailing 0-width marks after a space need per-char processing
                // only from the second mark; a single mark folds into the bulk
                // `put_run`.
                let trimmed = text.trim_end_matches(|c| vtty_width::cell_width(c) == Some(0));
                let marks = &text[trimmed.len()..];
                if trimmed.len() < text.len()
                    && trimmed.ends_with(' ')
                    && marks.chars().count() >= 2
                {
                    let trimmed_chars = trimmed.chars().count();
                    let marks = marks.to_string();
                    self.put_run(trimmed, width, Some(&text_widths[..trimmed_chars]), true);
                    for m in marks.chars() {
                        vtty::Perform::print(self, m);
                    }
                } else {
                    self.put_run(&text, width, Some(&text_widths), true);
                }
            }
        } else {
            // A simple run's widths are the intrinsic single-char widths.
            let width = run.width;
            if width > 0 {
                // A pure width-2 run appends directly.
                let direct = run.widths.iter().all(|&w| w == 2)
                    && self.put_wide_run(&run.text, width as u16);
                if !direct {
                    self.put_run(&run.text, width, Some(&run.widths), false);
                }
            }
        }
        // Reuse the emptied run's buffers across flushes.
        run.text.clear();
        run.widths.clear();
        run.width = 0;
        run.dfa = false;
        run.ascii = true;
        self.pending = run;
    }
}
