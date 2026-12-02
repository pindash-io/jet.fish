// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The [`App`] shell.
//!
//! Lifecycle, window actions, and user events.

use std::sync::Arc;

use compact_str::CompactString;
use snafu::ResultExt;

use jetfish_engine::Engine;
use jetfish_geometry::ScrollAnchor;
use jetfish_gpu::pipeline::GpuContext;
use jetfish_protocol::Result;

use super::{EngineFactory, RenderConfig, SpawnRequest, SplitDirection, Window};
use super::{focus_after_remove, focused_window_index};
use crate::ipc::{Ipc, NewWindowRequest};
use crate::utils::time::Timer;
use crate::{SharedConfig, TerminalSurface};

/// The terminal application.
///
/// The window/tab/split shell plus the shared GPU context and winit event
/// loop. Build it with [`App::new`] and drive it with [`App::run`].
pub struct App {
    pub(crate) windows: Vec<Window>,
    /// Index of the currently focused window (updated on every window event).
    pub(crate) focused_window: usize,
    pub(crate) spawn: Box<EngineFactory>,
    pub(crate) proxy: winit::event_loop::EventLoopProxy,
    pub(crate) gpu: GpuContext,
    /// The event loop, moved out by [`App::run`].
    pub(crate) event_loop: Option<winit::event_loop::EventLoop>,
    /// Cross-thread IPC requests (drained on `proxy_wake_up`).
    pub(crate) ipc_rx: Option<std::sync::mpsc::Receiver<NewWindowRequest>>,
    pub(crate) startup_error: Arc<std::sync::Mutex<Option<jetfish_protocol::Error>>>,
    pub(crate) menu: Option<muda::Menu>,
    pub(crate) dock_menu: Option<muda::Menu>,
    /// The tab list the Dock menu was last built from (change detection).
    pub(crate) dock_tabs: Vec<crate::menu::DockTab>,
    pub(crate) render: RenderConfig,
    pub(crate) scroll_anchor: ScrollAnchor,
    /// System clipboard (`None` when unavailable, e.g. headless).
    pub(crate) clipboard: Option<arboard::Clipboard>,
    /// Initial window title from `--title` (consumed by the first window).
    pub(crate) title: Option<CompactString>,
    /// Initial window class/app-id from `--class` (consumed by the first window).
    pub(crate) class: Option<CompactString>,
    /// Startup-notification token from the launching desktop (consumed by the
    /// first window).
    pub(crate) activation_token: Option<CompactString>,
    /// Last cursor-blink redraw tick (every ~500ms while a surface blinks).
    pub(crate) last_blink_tick: Timer,
    /// Last SGR 5 text-blink phase flip (every ~500ms while text blinks).
    pub(crate) last_text_blink_tick: Timer,
    /// Last framed-output keep-alive tick (the ~4ms frame wake).
    pub(crate) last_frame_tick: Timer,
}

pub(crate) enum WindowAction {
    None,
    CloseWindow,
    CloseSurface,
    CloseTab,
    CloseAllWindows,
    NewWindow,
    NewTab,
    SplitRight,
    SplitLeft,
    SplitDown,
    SplitUp,
    NextSplit,
    PrevSplit,
    NextTab,
    PrevTab,
    SwitchTab(usize),
    Paste,
    ImeCommit(String),
    ImePosition,
    Copy,
    CopyCommandOutput,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ScrollToPrompt,
    ScrollToTop,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("windows", &self.windows.len())
            .field("focused_window", &self.focused_window)
            .field("render", &self.render)
            .field("scroll_anchor", &self.scroll_anchor)
            .finish_non_exhaustive()
    }
}

impl App {
    /// Creates the app.
    ///
    /// Initialize logging, the global rayon pool, and the winit event loop.
    pub fn new(
        spawn: impl FnMut(SpawnRequest) -> Result<Engine> + 'static,
        render: RenderConfig,
        title: Option<CompactString>,
        class: Option<CompactString>,
        activation_token: Option<CompactString>,
    ) -> Result<Self> {
        jetfish_log::Log::init();

        let scroll_anchor = std::env::var("JETFISH_SCROLL_ANCHOR")
            .map_or(ScrollAnchor::DEFAULT, |s| ScrollAnchor::parse(&s));

        // Cap the rayon pool (glyph culling / atlas uploads) so the terminal
        // doesn't spawn one thread per core on top of vello's pool.
        let _ = rayon::ThreadPoolBuilder::new()
            .num_threads(jetfish_gpu::config::rayon_threads())
            .build_global();

        // macOS: skip winit's default menu bar so muda's menu, installed
        // with the corrected process name, is the only menu AppKit sees.
        let event_loop = crate::platform::event_loop()
            .whatever_context::<_, jetfish_protocol::Error>("failed to create event loop")?;
        let proxy = event_loop.create_proxy();

        // The gl backend needs the native display to pick the right egl
        // platform (Wayland) instead of X11/DRI2. Metal doesn't use it.
        let display: Option<Box<dyn wgpu::wgt::WgpuHasDisplayHandle>> = cfg_select! {
            all(unix, not(target_os = "macos")) => {
                Some(Box::new(event_loop.owned_display_handle()))
            }
            _ => None,
        };

        Ok(Self {
            windows: Vec::new(),
            focused_window: 0,
            spawn: Box::new(spawn),
            proxy,
            gpu: GpuContext::new(display)?,
            event_loop: Some(event_loop),
            ipc_rx: None,
            startup_error: Arc::new(std::sync::Mutex::new(None)),
            menu: None,
            dock_menu: None,
            dock_tabs: Vec::new(),
            render,
            scroll_anchor,
            clipboard: arboard::Clipboard::new().ok(),
            title,
            class,
            activation_token,
            last_blink_tick: Timer::now(),
            last_text_blink_tick: Timer::now(),
            last_frame_tick: Timer::now(),
        })
    }

    /// Serve forwarded requests, then run the app's event loop to
    /// completion, returning the first startup error recorded during window
    /// creation.
    pub fn run(mut self, ipc: Ipc) -> Result<(), jetfish_protocol::Error> {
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
            .run_app(self)
            .whatever_context::<_, jetfish_protocol::Error>("event loop failed")?;
        if let Some(e) = startup_error.lock().unwrap().take() {
            return Err(e);
        }
        Ok(())
    }

    /// All surfaces across every window and tab (the shared read-only
    /// iteration behind the per-frame idle checks in `about_to_wait`).
    pub(crate) fn surfaces(&self) -> impl Iterator<Item = &TerminalSurface> {
        self.windows
            .iter()
            .flat_map(|w| &w.tabs)
            .flat_map(|t| &t.surfaces)
    }

    /// Every tab across every window (its focused pane's title), for the
    /// Dock menu. The focused window's active tab is marked checked.
    pub(crate) fn dock_tabs(&self) -> Vec<crate::menu::DockTab> {
        let active_win = focused_window_index(self.focused_window, self.windows.len());
        self.windows
            .iter()
            .enumerate()
            .flat_map(|(wi, w)| {
                w.tab_titles()
                    .into_iter()
                    .enumerate()
                    .map(move |(ti, title)| crate::menu::DockTab {
                        window: wi,
                        tab: ti,
                        title,
                        checked: wi == active_win && ti == w.active_tab,
                    })
            })
            .collect()
    }

    /// Queue a redraw on every window (the shared post-idle-work wake).
    pub(crate) fn request_redraw_all(&self) {
        for w in &self.windows {
            w.request_redraw();
        }
    }

    /// Remove the window at `idx` and keep `focused_window` pointing at the
    /// same window (or a neighbor when the focused one closes).
    pub(crate) fn remove_window(&mut self, idx: usize) {
        self.windows.remove(idx);
        self.focused_window = focus_after_remove(self.focused_window, idx, self.windows.len());
    }

    /// macOS apps stay running with no windows (a dock click or Cmd+N
    /// re-spawns via `resumed`); other platforms exit once the last window
    /// closes. Returns true when exit was requested.
    pub(crate) fn exit_if_empty(&self, el: &dyn winit::event_loop::ActiveEventLoop) -> bool {
        if self.windows.is_empty() && !cfg!(target_os = "macos") {
            el.exit();
            return true;
        }
        false
    }

    pub(crate) const fn shared_config(&self, scale_factor: f32) -> SharedConfig {
        SharedConfig {
            scale_factor,
            render: self.render,
            scroll_anchor: self.scroll_anchor,
        }
    }

    pub(crate) fn make_surface(
        &mut self,
        request: SpawnRequest,
    ) -> Result<TerminalSurface, jetfish_protocol::Error> {
        let scale_factor = request.scale_factor;
        let mut engine = (self.spawn)(request)?;
        let proxy = self.proxy.clone();
        engine.set_wake(Some(Arc::new(move || {
            proxy.wake_up();
        })));
        Ok(TerminalSurface::new(
            engine,
            &self.shared_config(scale_factor),
        ))
    }

    /// Open a new window. `request` is `Some` for a forwarded IPC request
    /// (command/title/class/cwd); `None` opens a plain window using the CLI
    /// `--title`/`--class` for the first window, then the defaults.
    pub(crate) fn new_window(
        &mut self,
        el: &dyn winit::event_loop::ActiveEventLoop,
        request: Option<NewWindowRequest>,
    ) -> Result<(), jetfish_protocol::Error> {
        let scale_factor = el
            .primary_monitor()
            .map_or(1.0, |m| m.scale_factor() as f32);
        // A new window inherits the focused window's active pane cwd (OSC 7);
        // the first window has no focus yet, so it falls back to `$HOME`.
        let ctx = self.focused_context();
        let (title, class, command, cwd, activation_token) = match request {
            Some(r) => (r.title, r.class, r.command, r.cwd, r.activation_token),
            None => (
                self.title.take(),
                self.class.take(),
                None,
                None,
                self.activation_token.take(),
            ),
        };
        let cwd = cwd.or(ctx.cwd);
        let surface = self.make_surface(SpawnRequest {
            scale_factor,
            cwd,
            command,
        })?;
        let w = Window::new(
            el,
            &self.gpu,
            surface,
            title.as_deref(),
            class.as_deref(),
            activation_token,
        )?;
        // Bring the new window to front (Cmd+N / Dock menu / IPC).
        if let Some(win) = &w.window {
            win.focus_window();
        }
        self.windows.push(w);
        self.focused_window = self.windows.len() - 1;
        Ok(())
    }

    /// Spawn a window for a user action, logging (not propagating) failures.
    pub(crate) fn spawn_or_report(&mut self, el: &dyn winit::event_loop::ActiveEventLoop) {
        if let Err(e) = self.new_window(el, None) {
            println!("failed to create window: {e}");
        }
    }

    /// The focused window's scale factor and active pane cwd (OSC 7), or a
    /// `(1.0, None)` default when there is no focused window yet.
    fn focused_context(&self) -> SpawnRequest {
        let idx = focused_window_index(self.focused_window, self.windows.len());
        let Some(w) = self.windows.get(idx) else {
            return SpawnRequest::with_scale(1.0);
        };
        SpawnRequest {
            scale_factor: w.scale_factor,
            cwd: w.hovered_surface().and_then(|s| s.engine.cwd()),
            command: None,
        }
    }

    /// The focused window index, or `None` when no windows exist.
    pub(crate) fn focused_idx(&self) -> Option<usize> {
        (!self.windows.is_empty())
            .then(|| focused_window_index(self.focused_window, self.windows.len()))
    }

    /// The focused window index, spawning a window when none exists.
    /// Returns `None` only when the spawn fails (logged).
    pub(crate) fn focused_idx_or_spawn(
        &mut self,
        el: &dyn winit::event_loop::ActiveEventLoop,
    ) -> Option<usize> {
        if self.windows.is_empty() {
            self.spawn_or_report(el);
        }
        self.focused_idx()
    }

    /// Makes a surface for a new tab/split, logging (not propagating) failures.
    pub(crate) fn make_surface_or_report(&mut self) -> Option<TerminalSurface> {
        // New tabs/splits inherit the focused window's scale factor and the
        // active pane's OSC 7 cwd.
        let request = self.focused_context();
        match self.make_surface(request) {
            Ok(s) => Some(s),
            Err(e) => {
                println!("failed to create terminal: {e}");
                None
            }
        }
    }

    /// Makes a surface and split the window, the shared body of the four
    /// split key actions (`before` inserts on the left/up side).
    pub(crate) fn split_surface(&mut self, idx: usize, dir: SplitDirection, before: bool) {
        let Some(surface) = self.make_surface_or_report() else {
            return;
        };
        self.windows[idx].add_split(dir, before, &self.gpu, surface);
    }
}
