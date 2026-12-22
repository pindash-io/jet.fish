// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A GPU-accelerated terminal emulator.

use clap::Parser;
use compact_str::CompactString;
use glam::U16Vec2;
use jetfish::cli::Cli;
use jetfish_engine::{ScreenBackend, SpawnConfig};
use jetfish_layout::prewarm_ascii_glyphs;
use jetfish_protocol::Result;
use jetfish_term::TerminalInfo;
use jetfish_text::FontManager;
use jetfish_window::{App, Ipc, NewWindowRequest};
use smallvec::SmallVec;
use vtty::CursorStyle;

/// The terminal name reported in `XTGETTCAP` `tn` and `XTVERSION`.
const TERMINAL_NAME: &str = env!("CARGO_PKG_NAME");
/// The version reported in `XTVERSION`.
const TERMINAL_VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> Result<()> {
    let cli = Cli::parse();

    let command: Option<SmallVec<CompactString, 4>> = cli.command.map(|c| c.into_iter().collect());

    let ipc = if cli.single_instance {
        let new_window = NewWindowRequest {
            command: command.clone(),
            title: cli.title.clone(),
            class: cli.class.clone(),
            cwd: cli.cwd.clone(),
            activation_token: None,
        };
        match Ipc::acquire(TERMINAL_NAME, &new_window) {
            None => return Ok(()),
            Some(ipc) => ipc,
        }
    } else {
        Ipc::disabled()
    };

    // Capture the command/cwd for the first engine.
    let mut command = command;
    let mut cwd = cli.cwd;

    // The glyph-atlas prewarm runs once, on the first spawn.
    let prewarm = std::sync::OnceLock::new();

    jetfish_log::init();
    let app = App::new(cli.title, cli.class)?.spawn(move |request, theme, font| {
        // Lazy per-window startup: env-derived grid, cursor, and identity.
        let cols: u16 = env_parse("JETFISH_COLS", 80);
        let rows: u16 = env_parse("JETFISH_ROWS", 25);
        let cursor_style = std::env::var("JETFISH_CURSOR_STYLE")
            .map_or(CursorStyle::Bar, |s| CursorStyle::parse(&s));
        let info = TerminalInfo::new(TERMINAL_NAME, TERMINAL_VERSION, std::env::consts::OS);

        // Prime the glyph atlas on the first spawn so the first layout
        // overlaps window/GPU creation.
        prewarm.get_or_init(|| {
            let Some(f) = FontManager::mono_font(font.family.as_deref()) else {
                return;
            };
            let prewarm_font = font.clone();
            std::thread::Builder::new()
                .name("atlas-pre-warm".into())
                .spawn(move || {
                    let _ = prewarm_ascii_glyphs(f.blob.as_ref(), prewarm_font);
                })
                .ok();
        });

        let command = request.command.or_else(|| command.take());
        let cwd = request.cwd.or_else(|| cwd.take());
        let spawn = SpawnConfig::new(cwd.as_deref(), command.as_deref());
        let cell = jetfish_term::CellConfig::new(
            U16Vec2::new(cols, rows),
            // Use the window scale, not the config bootstrap default.
            jetfish_geometry::Font { scale_factor: request.scale_factor, ..font.clone() },
            cursor_style,
            info,
        );
        let backend = jetfish_term::CellBackend::new(cell);
        let mut engine = backend.spawn(&spawn)?;
        engine.set_theme(theme);
        Ok(engine)
    });
    let code = app.run(ipc);
    jetfish_log::flush();
    code
}

/// Parse a `JETFISH_*` env var into `T`, falling back to `default`.
fn env_parse<T>(name: &str, default: T) -> T
where
    T: std::str::FromStr + Copy,
{
    std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(default)
}
