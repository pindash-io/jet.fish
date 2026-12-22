// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! [`App`] shell.
//!
//! Lifecycle, window actions, and user events.

use std::sync::{Arc, Once, OnceLock};

use compact_str::CompactString;
use jetfish_color::Theme;
use jetfish_config::{Config, POINT_TO_PX};
use jetfish_engine::Engine;
use jetfish_geometry::{Font, ScrollAnchor};
use jetfish_globals::{Bold, set_debounce, set_line_height};
use jetfish_gpu::SharedGpu;
use jetfish_gpu::pipeline::GpuContext;
use jetfish_protocol::Result;
use snafu::ResultExt;
use vtty::u32_to_rgba;

use crate::ipc::{Ipc, NewWindowRequest};
use crate::utils::time::Timer;
use crate::window::{
    EngineFactory, RenderConfig, SpawnRequest, SplitDirection, Window, focus_after_remove,
    focused_window_index,
};
use crate::{SharedConfig, TerminalSurface};

mod action;
mod event_loop;
mod handler;
mod windows;

pub(crate) use action::WindowAction;

/// The terminal application, holding the window/tab/split shell, the shared GPU
/// context and the winit event loop. Build it with [`App::new`], drive
/// it with [`App::run`].
pub struct App {
    pub(crate) windows: Vec<Window>,
    /// The index of the currently focused window, updated on every window event.
    pub(crate) focused_window: usize,
    pub(crate) spawn: Option<Box<EngineFactory>>,
    pub(crate) proxy: winit::event_loop::EventLoopProxy,
    pub(crate) gpu: GpuContext,
    /// The pipelines and glyph atlas shared by every window, built lazily on
    /// the first window.
    pub(crate) shared_gpu: Option<SharedGpu>,
    /// The event loop, moved out by [`App::run`].
    pub(crate) event_loop: Option<winit::event_loop::EventLoop>,
    /// The cross-thread IPC requests, drained on `proxy_wake_up`.
    pub(crate) ipc_rx: Option<std::sync::mpsc::Receiver<NewWindowRequest>>,
    pub(crate) startup_error: Arc<std::sync::Mutex<Option<jetfish_protocol::Error>>>,
    pub(crate) menu: Option<muda::Menu>,
    pub(crate) dock_menu: Option<muda::Menu>,
    /// The tab list the Dock menu was last built from.
    pub(crate) dock_tabs: Vec<crate::menu::DockTab>,
    /// The theme, resolved lazily from config on the first window.
    pub(crate) theme: OnceLock<Theme>,
    /// The spawn font, resolved lazily from config on the first window.
    pub(crate) font: OnceLock<Font>,
    /// The render config, resolved lazily from config/env on the first window.
    pub(crate) render: OnceLock<RenderConfig>,
    /// Guards the one-time config load.
    pub(crate) load: Once,
    pub(crate) scroll_anchor: ScrollAnchor,
    /// The system clipboard, `None` when unavailable, e.g. headless.
    pub(crate) clipboard: Option<arboard::Clipboard>,
    /// The initial window title from `--title`, consumed by the first window.
    pub(crate) title: Option<CompactString>,
    /// The initial window class/app-id from `--class`, consumed by the first
    /// window.
    pub(crate) class: Option<CompactString>,
    /// The startup-notification token from the launching desktop, consumed by the
    /// first window.
    pub(crate) activation_token: Option<CompactString>,
    /// The last cursor-blink redraw tick, every ~500ms while a surface blinks.
    pub(crate) last_blink_tick: Timer,
    /// The last `SGR 5` text-blink phase flip, every ~500ms while text blinks.
    pub(crate) last_text_blink_tick: Timer,
    /// The last framed-output keep-alive tick, the ~4ms frame wake.
    pub(crate) last_frame_tick: Timer,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("windows", &self.windows.len())
            .field("focused_window", &self.focused_window)
            .field("render", &self.render.get())
            .field("scroll_anchor", &self.scroll_anchor)
            .finish_non_exhaustive()
    }
}

impl App {
    /// Creates the app and the winit event loop.
    ///
    /// # Errors
    ///
    /// Returns an error if the event loop cannot be created.
    pub fn new(title: Option<CompactString>, class: Option<CompactString>) -> Result<Self> {
        let scroll_anchor = std::env::var("JETFISH_SCROLL_ANCHOR")
            .map_or(ScrollAnchor::DEFAULT, |s| ScrollAnchor::parse(&s));

        let event_loop = crate::platform::event_loop()
            .whatever_context::<_, jetfish_protocol::Error>("failed to create event loop")?;
        let proxy = event_loop.create_proxy();

        // The GL backend needs the native display to pick the EGL platform;
        // Metal doesn't.
        let display = crate::platform::display_handle(&event_loop);

        Ok(Self {
            windows: Vec::new(),
            focused_window: 0,
            spawn: None,
            proxy,
            gpu: GpuContext::new(display)?,
            shared_gpu: None,
            event_loop: Some(event_loop),
            ipc_rx: None,
            startup_error: Arc::new(std::sync::Mutex::new(None)),
            menu: None,
            dock_menu: None,
            dock_tabs: Vec::new(),
            theme: OnceLock::new(),
            font: OnceLock::new(),
            render: OnceLock::new(),
            load: Once::new(),
            scroll_anchor,
            clipboard: arboard::Clipboard::new().ok(),
            title,
            class,
            activation_token: crate::platform::activation_token(),
            last_blink_tick: Timer::now(),
            last_text_blink_tick: Timer::now(),
            last_frame_tick: Timer::now(),
        })
    }

    /// Registers the engine factory used to spawn each window.
    #[must_use]
    pub fn spawn(
        mut self,
        spawn: impl FnMut(SpawnRequest, &Theme, &Font) -> Result<Engine> + 'static,
    ) -> Self {
        self.spawn = Some(Box::new(spawn));
        self
    }

    /// Loads config, theme, font, and the render config on the first use.
    fn ensure_loaded(&self) {
        self.load.call_once(|| {
            let config = Config::load();
            let theme = config.resolve_theme();
            let font = config.font.clone();
            let debounce = config.debounce;

            Bold::set_bright(config.bold_is_bright);
            set_line_height(font.line_height.clamp(1.0, 3.0));
            set_debounce(debounce);

            // Config/env font size is in points; the engine works in logical px.
            let font_size = (font.size * POINT_TO_PX).clamp(4.0, 72.0);
            let mode: u32 = env_parse("JETFISH_RENDER_MODE", 0);
            let padding = config.window.padding.clamped();
            let bg_color = u32_to_rgba(theme.defaults.bg);
            let font = Font { size: font_size, ..font };

            let _ = self.theme.set(theme);
            let _ = self.font.set(font);
            let _ = self.render.set(RenderConfig { mode, bg_color, padding });
        });
    }

    /// Serves forwarded requests, then runs the event loop to completion.
    ///
    /// # Panics
    ///
    /// Panics if the app is run twice, since [`App::new`] builds the one
    /// event loop it can take.
    ///
    /// # Errors
    ///
    /// Returns the first startup error recorded during window creation.
    pub fn run(mut self, ipc: Ipc) -> Result<()> {
        // Serve later `--single-instance` invocations on a background thread:
        // they push into a channel and wake the loop via the proxy.
        let (tx, rx) = std::sync::mpsc::channel();
        let proxy = self.proxy.clone();
        ipc.serve(move |req| {
            let _ = tx.send(req);
            proxy.wake_up();
        });
        self.ipc_rx = Some(rx);

        let startup_error = Arc::clone(&self.startup_error);
        let event_loop = self.event_loop.take().expect("event loop");
        event_loop
            .run_app(Box::new(self))
            .whatever_context::<_, jetfish_protocol::Error>("event loop failed")?;
        if let Some(e) = jetfish_globals::lock(&startup_error).take() {
            return Err(e);
        }
        Ok(())
    }
}

/// Parses a `JETFISH_*` env var into `T`, falling back to `default`.
fn env_parse<T>(name: &str, default: T) -> T
where
    T: std::str::FromStr + Copy,
{
    std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(default)
}
