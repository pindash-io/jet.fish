// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Window management and surface construction.

use super::*;

impl App {
    /// Returns all surfaces across every window and tab.
    pub(crate) fn surfaces(&self) -> impl Iterator<Item = &TerminalSurface> {
        self.windows.iter().flat_map(|w| &w.shell.tabs).flat_map(|t| &t.surfaces)
    }

    /// Returns every tab across every window with its focused pane's title, for
    /// the Dock menu. The focused window's active tab is marked checked.
    pub(crate) fn dock_tabs(&self) -> Vec<crate::menu::DockTab> {
        let active_win = focused_window_index(self.focused_window, self.windows.len());
        self.windows
            .iter()
            .enumerate()
            .flat_map(|(wi, w)| {
                w.shell.tab_titles().into_iter().enumerate().map(move |(ti, title)| {
                    crate::menu::DockTab {
                        window: wi,
                        tab: ti,
                        title: title.into(),
                        checked: wi == active_win && ti == w.shell.active_idx,
                    }
                })
            })
            .collect()
    }

    /// Queues a redraw on every window.
    pub(crate) fn request_redraw_all(&self) {
        for w in &self.windows {
            w.request_redraw();
        }
    }

    /// Removes the window at `idx`, keeping `focused_window` on the same window,
    /// or on a neighbor when the focused one closes.
    pub(crate) fn remove_window(&mut self, idx: usize) {
        self.windows.remove(idx);
        self.focused_window = focus_after_remove(self.focused_window, idx, self.windows.len());
    }

    /// Exits when the last window closes, per the platform policy.
    ///
    /// Returns `true` when exit was requested.
    pub(crate) fn exit_if_empty(&self, el: &dyn winit::event_loop::ActiveEventLoop) -> bool {
        if crate::platform::EXIT_ON_LAST_WINDOW && self.windows.is_empty() {
            el.exit();
            return true;
        }
        false
    }

    pub(crate) fn shared_config(&self, scale_factor: f32) -> SharedConfig {
        self.ensure_loaded();
        let render = *self.render.get().expect("startup not loaded");
        SharedConfig { scale_factor, render, scroll_anchor: self.scroll_anchor }
    }

    pub(crate) fn make_surface(&mut self, request: SpawnRequest) -> Result<TerminalSurface> {
        let scale_factor = request.scale_factor;
        self.ensure_loaded();
        let theme = self.theme.get().expect("startup not loaded").clone();
        let font = self.font.get().expect("startup not loaded").clone();
        let spawn = self.spawn.as_mut().expect("spawn not registered");
        let mut engine = spawn(request, &theme, &font)?;
        let proxy = self.proxy.clone();
        engine.set_wake(Some(Arc::new(move || proxy.wake_up())));
        Ok(TerminalSurface::new(engine, &self.shared_config(scale_factor)))
    }

    /// Opens a new window, from a forwarded IPC request or the CLI defaults.
    pub(crate) fn new_window(
        &mut self,
        el: &dyn winit::event_loop::ActiveEventLoop,
        request: Option<NewWindowRequest>,
    ) -> Result<()> {
        let scale_factor = el.primary_monitor().map_or(1.0, |m| m.scale_factor() as f32);
        // Inherit the focused window's `OSC 7` cwd; the first window falls back
        // to `$HOME`.
        let ctx = self.focused_context();
        let (title, class, command, cwd, activation_token) = match request {
            Some(r) => (r.title, r.class, r.command, r.cwd, r.activation_token),
            None => {
                (self.title.take(), self.class.take(), None, None, self.activation_token.take())
            }
        };
        let cwd = cwd.or(ctx.cwd);
        let surface = self.make_surface(SpawnRequest { scale_factor, cwd, command })?;
        let w = Window::new(
            el,
            &self.gpu,
            surface,
            &mut self.shared_gpu,
            title.as_deref(),
            class.as_deref(),
            activation_token,
        )?;
        // Bring the new window to front, `Cmd+N` / Dock menu / IPC.
        w.renderer.window.focus_window();
        self.windows.push(w);
        self.focused_window = self.windows.len() - 1;
        Ok(())
    }

    /// Spawns a window for a user action, logging, not propagating failures.
    pub(crate) fn spawn_or_report(&mut self, el: &dyn winit::event_loop::ActiveEventLoop) {
        let Err(e) = self.new_window(el, None) else {
            return;
        };
        log::error!("failed to create window: {e}");
    }

    /// Returns the focused window's scale factor and `OSC 7` cwd, or `(1.0,
    /// None)` when there is no focused window yet.
    fn focused_context(&self) -> SpawnRequest {
        let idx = focused_window_index(self.focused_window, self.windows.len());
        let Some(w) = self.windows.get(idx) else {
            return SpawnRequest::with_scale(1.0);
        };
        SpawnRequest {
            scale_factor: w.scale_factor,
            cwd: w.shell.hovered_surface().and_then(|s| s.engine.cwd()),
            command: None,
        }
    }

    /// Returns the focused window index, or `None` when no windows exist.
    pub(crate) fn focused_idx(&self) -> Option<usize> {
        (!self.windows.is_empty())
            .then(|| focused_window_index(self.focused_window, self.windows.len()))
    }

    /// Returns the window at `idx`, mutable.
    pub(crate) fn window_mut(&mut self, idx: usize) -> Option<&mut Window> {
        self.windows.get_mut(idx)
    }

    /// Returns the focused window, mutable.
    pub(crate) fn focused_window_mut(&mut self) -> Option<&mut Window> {
        let idx = focused_window_index(self.focused_window, self.windows.len());
        self.window_mut(idx)
    }

    /// Returns the focused window index, spawning a window when none exists.
    /// Returns `None` only when the spawn fails, logged.
    pub(crate) fn focused_idx_or_spawn(
        &mut self,
        el: &dyn winit::event_loop::ActiveEventLoop,
    ) -> Option<usize> {
        if self.windows.is_empty() {
            self.spawn_or_report(el);
        }
        self.focused_idx()
    }

    /// Makes a surface for a new tab/split, logging, not propagating failures.
    pub(crate) fn make_surface_or_report(&mut self) -> Option<TerminalSurface> {
        // New tabs/splits inherit the focused window's scale factor and the
        // active pane's `OSC 7` cwd.
        let request = self.focused_context();
        match self.make_surface(request) {
            Ok(s) => Some(s),
            Err(e) => {
                log::error!("failed to create terminal: {e}");
                None
            }
        }
    }

    /// Makes a surface and splits the window; `before` inserts on the left/up
    /// side.
    pub(crate) fn split_surface(&mut self, idx: usize, dir: SplitDirection, before: bool) {
        let Some(surface) = self.make_surface_or_report() else { return };
        let Some(w) = self.window_mut(idx) else { return };
        w.add_split(dir, before, surface);
    }
}
