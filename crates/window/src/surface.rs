// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Terminal surface.
//!
//! Per-window rendering state and `TextEngine` adapter.

use std::sync::Arc;

use glam::{U16Vec2, Vec2, Vec4};
use vello_cpu::Pixmap;
use winit::keyboard::ModifiersState;

use jetfish_engine::{CellPoint, Engine, ImageQuad};
use jetfish_geometry::ScrollAnchor;
use jetfish_gpu::config::{
    MOUSE_DRAG_THRESHOLD_PX, RESIZE_SCROLL_DEBOUNCE, SCROLL_TO_INPUT_DEBOUNCE, SCROLLBAR_FADE_SECS,
    TOUCH_DRAG_THRESHOLD_PX, TOUCH_SCROLL_FACTOR,
};
use jetfish_gpu::pipeline::{GpuContext, GpuSetup, RenderParams, SharedPipeline};
use jetfish_gpu::scroll::{Scrollbar, anchored_scroll, snapped_scroll_max};
use jetfish_gpu::{GlyphFrame, GpuState};
use jetfish_primitive::Primitive;
use jetfish_text::Raster;

pub(crate) struct SharedConfig {
    pub(crate) scale_factor: f32,
    pub(crate) render: crate::RenderConfig,
    pub(crate) scroll_anchor: ScrollAnchor,
}

/// Selection granularity: single/double/triple click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectionMode {
    /// Single cell.
    Cell,
    /// Whole word (double-click).
    Word,
    /// Whole logical line (triple-click).
    Line,
}

/// One terminal surface.
///
/// Engine + GPU state + scroll + layout.
pub(crate) struct TerminalSurface {
    pub(crate) engine: Engine,
    /// Font size at launch: Cmd+0 resets zoom to this.
    pub(crate) default_font_size: f32,
    pub(crate) scale_factor: f32,
    /// Layout rect within the window in physical px (x, y, w, h). Full window
    /// for a focused tab; a split cell when multiple surfaces share a tab.
    pub(crate) rect: Vec4,
    pub(crate) scroll_y: f32,
    /// Set when a scroll event changed `scroll_y` but the relayout hasn't run
    /// yet. Coalesces multiple trackpad deltas into one relayout per frame.
    pub(crate) scroll_dirty: bool,
    /// The `viewport_bottom` value used in the last `layout()` call.
    pub(crate) layout_bottom: f32,
    pub(crate) render_mode: u32,
    pub(crate) bottom_up: bool,
    pub(crate) gamma: [f32; 4],
    pub(crate) bg_color: [f32; 4],
    pub(crate) padding: jetfish_geometry::Padding,
    pub(crate) state: Option<GpuState>,
    pub(crate) cached_atlas: Vec<Arc<Pixmap>>,
    pub(crate) cached_glyphs: Arc<Vec<Primitive>>,
    pub(crate) cached_images: Vec<ImageQuad>,
    /// Last uploaded UI overlay glyphs (scrollbar / split dividers), so a
    /// selection-only change can skip the full glyph re-upload.
    pub(crate) cached_ui: Vec<Primitive>,
    pub(crate) glyph_count: usize,
    /// Last seen layout generation.
    ///
    /// Skip redundant GPU uploads on idle frames.
    pub(crate) last_layout_gen: u64,
    /// Last shared-atlas generation seen. A change means another surface (or
    /// the queue drain) rasterized glyphs: force a re-probe + texture upload.
    pub(crate) last_atlas_gen: u64,
    /// Whether the last layout enqueued missing glyphs (skip cross-surface
    /// re-layouts for idle views that have nothing pending).
    pub(crate) pending_raster: bool,
    /// Current keyboard modifier state.
    pub(crate) modifiers: ModifiersState,
    /// Last OSC 0/2 window title (persists after `take_title` consumes it).
    pub(crate) title: String,
    /// Last OSC 7 working directory (for the titlebar proxy icon).
    pub(crate) cwd: Option<std::path::PathBuf>,
    /// True while dragging the overlay scrollbar thumb.
    pub(crate) scrollbar_drag: bool,
    /// Cursor y offset inside the thumb when the drag started.
    pub(crate) scrollbar_drag_offset: f32,
    /// Last known cursor position in physical pixels.
    pub(crate) cursor_pos: Vec2,
    /// Touch gesture start position (physical px).
    ///
    /// `None` when no finger is down. Used to distinguish a tap (click) from
    /// a drag (scroll).
    pub(crate) touch_start: Option<Vec2>,
    /// Last touch y, for per-frame scroll deltas.
    pub(crate) touch_last_y: f32,
    /// True once the current touch exceeded the drag threshold (scroll mode).
    pub(crate) touch_scrolled: bool,
    /// Scroll target (set by wheel/drag).
    pub(crate) scroll_target: f32,
    /// Resize anchor mode (auto / top / bottom).
    pub(crate) scroll_anchor: ScrollAnchor,
    /// Stable id, used to bind a scroll gesture to the surface that started it.
    pub(crate) id: u64,
    /// True when this surface is the active (focused) one; blurred surfaces
    /// hide their scrollbar.
    pub(crate) focused: bool,
    /// True when the mouse hovers this surface (the wheel target). Its
    /// scrollbar shows even when a different surface has the cursor.
    pub(crate) hovered: bool,
    /// Set when focus changed.
    ///
    /// Force a scrollbar overlay rebuild next redraw.
    pub(crate) overlay_dirty: bool,
    /// Last alt-screen state, to hide/show the scrollbar on `?1049h/l`.
    pub(crate) was_alt: bool,
    /// Last scroll activity, for the overlay fade.
    pub(crate) scroll_activity: crate::utils::time::Timer,
    /// When the last scroll-to-input happened (typing/click).
    ///
    /// Wheel momentum is ignored for a short window so it doesn't scroll back
    /// up.
    pub(crate) last_scroll_to_bottom: crate::utils::time::Timer,
    /// Scrollbar opacity: `1.0` while the overlay is visible, `0.0` hidden.
    pub(crate) scrollbar_alpha: f32,
    /// Time of the last window move, to detect top-edge resizes.
    pub(crate) last_move: crate::utils::time::Timer,
    /// Last window origin y, to detect top-edge resizes deterministically.
    pub(crate) last_origin_y: Option<i32>,
    /// Time of the last resize event, to debounce wheel/momentum scroll.
    pub(crate) last_resize: crate::utils::time::Timer,
    /// Set on resize; cleared when the shell's prompt redraw (PTY data)
    /// arrives. While set, the present is skipped so the reflowed-but-not-
    /// redrawn frame never flashes (the resize flicker).
    pub(crate) resize_pending: Option<std::time::Instant>,
    /// Set by `handle_resize`; consumed once per frame in `redraw_layout`.
    /// The layout/upload is deferred there so a rapid resize drag runs one
    /// layout per frame instead of one per `Resized` event.
    pub(crate) resize_dirty: bool,
    /// Vertical trackpad pixel-delta accumulator.
    ///
    /// A swipe reports many tiny `PixelDelta` events, and each must not
    /// forward a whole wheel event to the child (herdr/nvim would scroll or
    /// switch tabs N times per swipe). Accumulate here and forward one wheel
    /// event per line of travel.
    pub(crate) wheel_accum: f32,
    /// Text-selection anchor (absolute cell.
    ///
    /// Col, absolute line), set on left-press when the child has no mouse
    /// tracking. `None` = no selection. Anchored to content so the highlight
    /// follows the text on scroll.
    pub(crate) selection_anchor: Option<CellPoint>,
    /// Live selection end (absolute cell), updated on drag.
    pub(crate) selection_active: Option<CellPoint>,
    /// True while the selection is a rectangle (Alt+drag) rather than linear.
    pub(crate) selection_rectangle: bool,
    /// Pending Option+left-press cell, held until the cursor moves past the
    /// drag threshold (a stationary Option+click opens the link instead).
    pub(crate) alt_drag_anchor: Option<CellPoint>,
    /// Cursor position when the Option+left-press began (drag-threshold test).
    pub(crate) alt_press_pos: Vec2,
    /// Pending plain-left-press cell, held until the cursor moves past the
    /// drag threshold (a stationary plain click selects nothing).
    pub(crate) pending_cell_anchor: Option<CellPoint>,
    /// Cursor position when the plain left-press began (drag-threshold test).
    pub(crate) cell_press_pos: Vec2,
    /// Selection granularity (single-click cell vs double-click word vs
    /// triple-click line). Word/line selections are sticky on drag.
    pub(crate) selection_mode: SelectionMode,
    /// True while the left button is held during a selection drag. After
    /// release the selection stays visible but is no longer extended by mouse
    /// moves (until the next press).
    pub(crate) selecting: bool,
    /// True while the left button is held.
    ///
    /// Used to report drag-motion (SGR `cb=32`) instead of pure hover
    /// (`cb=35`) to a mouse-tracking child.
    pub(crate) left_held: bool,
    /// Time of the last left-press (for double-click word selection).
    /// Time/position/count of the last left-press (for double/triple-click).
    pub(crate) last_click: Option<(std::time::Instant, CellPoint, u8)>,
    /// Last forwarded motion cell (any-motion 1003 dedup).
    ///
    /// A sub-cell pixel jitter must not emit a `Drag`/`Moved` event that
    /// resets the child's double-click tracking (herdr/PI).
    pub(crate) last_motion_cell: Option<U16Vec2>,
}

impl TerminalSurface {
    pub(crate) fn new(engine: Engine, shared: &SharedConfig) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let last_atlas_gen = engine.atlas_generation();
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            focused: false,
            hovered: false,
            overlay_dirty: false,
            was_alt: engine.is_alt(),
            default_font_size: engine.font_size(),
            engine,
            scale_factor: shared.scale_factor,
            rect: Vec4::new(0.0, 0.0, 1.0, 1.0),
            scroll_y: 0.0,
            scroll_dirty: false,
            layout_bottom: 0.0,
            render_mode: shared.render.render_mode,
            bottom_up: shared.render.bottom_up,
            gamma: shared.render.gamma,
            bg_color: shared.render.bg_color,
            padding: shared.render.padding,
            state: None,
            cached_atlas: Vec::new(),
            cached_glyphs: Arc::new(Vec::new()),
            cached_images: Vec::new(),
            cached_ui: Vec::new(),
            glyph_count: 0,
            last_layout_gen: u64::MAX,
            last_atlas_gen,
            pending_raster: false,
            modifiers: ModifiersState::default(),
            title: String::new(),
            cwd: None,
            scrollbar_drag: false,
            scrollbar_drag_offset: 0.0,
            cursor_pos: Vec2::ZERO,
            touch_start: None,
            touch_last_y: 0.0,
            touch_scrolled: false,
            scroll_target: 0.0,
            scroll_anchor: shared.scroll_anchor,
            // Start in the past so a freshly focused view doesn't flash the
            // scrollbar (it should only fade in on an actual scroll/hover).
            scroll_activity: crate::utils::time::Timer::started(std::time::Duration::from_secs(10)),
            last_scroll_to_bottom: crate::utils::time::Timer::started(
                std::time::Duration::from_secs(10),
            ),
            scrollbar_alpha: 0.0,
            last_move: crate::utils::time::Timer::started(std::time::Duration::from_secs(10)),
            last_origin_y: None,
            last_resize: crate::utils::time::Timer::started(std::time::Duration::from_secs(10)),
            resize_pending: None,
            resize_dirty: false,
            wheel_accum: 0.0,
            selection_anchor: None,
            selection_active: None,
            selection_rectangle: false,
            alt_drag_anchor: None,
            alt_press_pos: Vec2::ZERO,
            pending_cell_anchor: None,
            cell_press_pos: Vec2::ZERO,
            selection_mode: SelectionMode::Cell,
            selecting: false,
            left_held: false,
            last_click: None,
            last_motion_cell: None,
        }
    }

    /// Sets the focus flag (dirtying the overlay on change) and sync the
    /// engine's `activated` flag: window and split-pane focus fold into one
    /// so only the active pane blinks.
    pub(crate) fn set_focused(&mut self, focused: bool) {
        if self.focused != focused {
            self.focused = focused;
            self.overlay_dirty = true;
        }
        self.engine.set_activated(focused);
    }

    /// Sets the hover flag (the wheel target).
    ///
    /// Controls the scrollbar only, never the cursor blink.
    pub(crate) const fn set_hovered(&mut self, hovered: bool) {
        if self.hovered != hovered {
            self.hovered = hovered;
            self.overlay_dirty = true;
        }
    }

    /// Re-layout text, extending `viewport_bottom` past current scroll + screen
    /// height to ensure scrolled-into-view text has been rasterized.
    pub(crate) fn layout_extend_force(&mut self, size: Vec2) {
        // Clamp the scroll to the current content height: entering nvim's
        // alternate screen shrinks `full_height` to the viewport, so a stale
        // scroll offset from the main-screen scrollback would otherwise show
        // the wrong (scrolled-up) rows.
        let screen_h = size.y;
        self.clamp_scroll(screen_h);
        let scroll_physical = self.scroll_y;
        let needed = (scroll_physical + screen_h * 2.0).max(screen_h);
        // Sync the selection before layout so the cell engine can break
        // multi-cell ligatures at the selection edges.
        self.engine.set_selection(
            self.selection_anchor,
            self.selection_active,
            self.selection_rectangle,
        );
        // Pass the actual viewport bottom (not the generous raster bound) so
        // the cell layout can render a partial last row to the viewport edge.
        let (glyphs, pixmaps) = self
            .engine
            .layout(size.x, scroll_physical, scroll_physical + screen_h)
            .unwrap();
        // Diagnostic: how far the glyph quads actually span vs the viewport
        // width/height we asked for. If span << size, the glyphs are stale or
        // in the wrong units.
        let span_x = glyphs
            .iter()
            .map(|g| g.pos().x + g.size().x)
            .fold(0.0_f32, f32::max);
        let span_y = glyphs
            .iter()
            .map(|g| g.pos().y + g.size().y)
            .fold(0.0_f32, f32::max);
        log::info!(target:
            "layout",
            "size={}x{} cell={}x{} glyphs={} span={}x{} scale={}",
            size.x,
            size.y,
            self.engine.cell_size().x,
            self.engine.cell_size().y,
            glyphs.len(),
            span_x,
            span_y,
            self.scale_factor,
        );
        self.last_layout_gen = self.engine.layout_generation();
        self.pending_raster = self.engine.pending_raster();
        self.cached_glyphs = glyphs;
        self.cached_atlas = pixmaps;
        self.cached_images = self.engine.images().unwrap_or_default();
        self.glyph_count = self.cached_glyphs.len();
        self.layout_bottom = needed;
    }

    /// Sync the engine's selection, clearing it when the alt screen was
    /// entered or left: the abs-line coords reference the other buffer's
    /// content (xterm clears the selection on a buffer switch). Also flips
    /// the scrollbar overlay rebuild on the switch.
    fn sync_selection(&mut self) {
        let is_fixed_now = self.engine.is_alt() || self.engine.is_main_tui();
        if is_fixed_now != self.was_alt {
            self.was_alt = is_fixed_now;
            self.overlay_dirty = true;
            // Reset the fade so the scrollbar re-appears cleanly on exit.
            self.scrollbar_alpha = 0.0;
            if !is_fixed_now {
                // Leaving the fixed grid (a TUI exit) snaps back to the
                // bottom. The box-follow scroll parked `scroll_y` at the box
                // top; leaving it there would scroll the resumed shell, and
                // the next TUI entry: off-screen.
                self.scroll_y = 0.0;
                self.scroll_target = 0.0;
                self.scroll_dirty = true;
            }
            self.selection_anchor = None;
            self.selection_active = None;
            self.selection_rectangle = false;
            self.selection_mode = SelectionMode::Cell;
            self.selecting = false;
            self.alt_drag_anchor = None;
            self.pending_cell_anchor = None;
        }
        self.engine.set_selection(
            self.selection_anchor,
            self.selection_active,
            self.selection_rectangle,
        );
    }

    pub(crate) fn layout_extend(&mut self, size: Vec2) -> bool {
        // Sync the selection first: it bumps the engine's layout generation
        // when it changed, so the early-return below sees the new generation
        // and re-lays-out (breaking multi-cell ligatures at the selection).
        self.sync_selection();
        let generation = self.engine.layout_generation();
        if generation == self.last_layout_gen {
            return false;
        }
        self.last_layout_gen = generation;
        let screen_h = size.y;
        self.clamp_scroll(screen_h);
        let scroll_physical = self.scroll_y;
        let needed = (scroll_physical + screen_h * 2.0).max(screen_h);
        let (glyphs, pixmaps) = self
            .engine
            .layout(size.x, scroll_physical, scroll_physical + screen_h)
            .unwrap();
        self.pending_raster = self.engine.pending_raster();
        self.cached_glyphs = glyphs;
        self.cached_atlas = pixmaps;
        self.cached_images = self.engine.images().unwrap_or_default();
        self.glyph_count = self.cached_glyphs.len();
        self.layout_bottom = needed;
        true
    }

    /// Effective resize anchor.
    ///
    /// The engine's own preference (alt screen = [`ScrollAnchor::Top`]) wins;
    /// otherwise the host's configured anchor applies. The result feeds both
    /// `anchored_scroll` (resize) and `update_glyphs` (debounced-frame glyph
    /// shift).
    pub(crate) fn effective_anchor(&self) -> ScrollAnchor {
        match self.engine.resize_anchor() {
            ScrollAnchor::Auto => self.scroll_anchor,
            a => a,
        }
    }

    /// Unified post-change flow.
    ///
    /// Re-layout, update GPU resources, redraw. Always runs layout (gen check
    /// only for periodic `handle_redraw` path).
    pub(crate) fn relayout_and_update(&mut self) {
        // The content/viewport ratio may have changed (resize, zoom, or new
        // shell output), so the scrollbar thumb geometry must rebuild.
        self.overlay_dirty = true;
        let size = {
            let Some(st) = self.state.as_ref() else {
                return;
            };
            self.inner_size(Vec2::new(st.size().x, st.size().y))
        };
        // Poll the shell before the layout so the SIGWINCH repaint lands in
        // the same frame as the reflow. When data arrived, stop coalescing
        // immediately: the shell's redraw is the final content, so presenting
        // it right away avoids the ~50ms coalesce lag on the prompt.
        match self.engine.poll() {
            Ok(true) => {
                self.resize_pending = None;
            }
            Ok(false) => {}
            Err(e) => log::error!("poll failed: {e}"),
        }
        // The hovered link is tied to the content under the cursor, so a
        // scroll/resize/zoom can move a different line under a stationary
        // cursor. Refresh it here (the event path also refreshes on cursor
        // moves and modifier changes).
        self.update_hover_hyperlink();
        // Force layout on resize/scroll (ignore gen check: window changed)
        self.layout_extend_force(size);
        // Rasterize the enqueued glyphs now and re-layout, so `update_glyphs`
        // gets the complete glyph set this frame. The launch/scroll path has
        // no `about_to_wait` drain before the first draw: a cold atlas would
        // otherwise render the prompt blank (the launch instability).
        if Raster::shared().pending().unwrap_or(false) {
            self.cached_atlas = Vec::new();
            let _ = Raster::shared().drain();
            self.layout_extend_force(size);
        }
        let atlas_gen = self.engine.atlas_generation();
        if !self.flush_glyphs(atlas_gen) {
            return;
        }
        if let Some(st) = &mut self.state {
            st.update_scroll(self.scroll_y);
        }
        self.request_redraw();
    }

    /// Zoom the font by `delta` logical px (Cmd+= / Cmd+- / Cmd+0). The font
    /// size drives the cell grid, so a change recomputes cols/rows and sends
    /// SIGWINCH to the shell before re-laying out.
    pub(crate) fn zoom_font(&mut self, delta: f32) {
        let old = self.engine.font_size();
        let new = if delta == 0.0 {
            self.default_font_size
        } else {
            (old + delta).clamp(6.0, 40.0)
        };
        if (new - old).abs() < 0.01 {
            return;
        }
        self.engine.set_font_size(new);
        // Recompute the grid + SIGWINCH at the viewport's pixel size. The
        // selection is re-anchored through logical coordinates so it follows
        // the text across the reflow.
        if let Some(st) = self.state.as_ref() {
            let size = self.inner_size(Vec2::new(st.size().x, st.size().y));
            self.resize_with_reanchored_selection(|s| {
                s.engine.resize(size);
            });
        }
        // A zoom changes the content/viewport ratio: fade the scrollbar in so
        // an overflowing buffer shows it immediately (the thumb is rebuilt via
        // `relayout_and_update`'s `overlay_dirty`).
        self.scroll_activity = crate::utils::time::Timer::now();
        self.relayout_and_update();
    }

    /// Applies a new window scale factor (moved between displays). The cell
    /// size derives from this scale, so: like a font zoom: the grid is
    /// recomputed and SIGWINCH is sent before re-laying out.
    pub(crate) fn set_scale_factor(&mut self, scale_factor: f32) {
        if (self.scale_factor - scale_factor).abs() < f32::EPSILON {
            return;
        }
        self.scale_factor = scale_factor;
        self.engine.set_scale_factor(scale_factor);
        if let Some(st) = &mut self.state {
            st.set_scale_factor(scale_factor);
        }
        // Defer the grid relayout to the `Resized` event that accompanies the
        // scale change: relayouting now would use the stale physical size and
        // produce a double reflow (grid shrinks then grows back).
    }

    /// Copies the current text selection (Cmd+C / mouse-release finalization).
    /// Keeps the highlight visible; the next click collapses it.
    pub(crate) fn copy_selection(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let (Some(a), Some(b)) = (self.selection_anchor, self.selection_active) else {
            return;
        };
        if a == b {
            return;
        }
        let text = if self.selection_rectangle {
            self.engine.selection_text_rectangle(a, b)
        } else {
            trim_copy(&self.engine.selection_text(a, b))
        };
        if !text.is_empty()
            && let Some(cb) = clipboard
        {
            let _ = cb.set_text(&text);
        }
    }

    /// Queue a redraw on the surface's window (a no-op before the GPU state
    /// and window exist).
    fn request_redraw(&self) {
        if let Some(st) = self.state.as_ref()
            && let Some(w) = &st.window
        {
            w.request_redraw();
        }
    }

    /// Rebuild the glyph/UI vertex buffers from the cached layout, clearing
    /// `cached_atlas`. Returns `false` when the GPU state isn't ready yet.
    fn flush_glyphs(&mut self, atlas_gen: u64) -> bool {
        let (selection, ui) = self.overlay();
        let anchor = self.effective_anchor();
        let content_overflows = self.raw_overflows();
        let inner = self
            .state
            .as_ref()
            .map_or(Vec2::ZERO, |s| self.inner_size(s.size()));
        let Some(st) = self.state.as_mut() else {
            return false;
        };
        st.update_glyphs(
            &self.cached_glyphs,
            &self.cached_atlas,
            &self.cached_images,
            GlyphFrame {
                scroll_y: self.scroll_y,
                atlas_gen,
                cell_h: self.engine.cell_size().y,
                viewport_cropped: self.engine.viewport_cropped(),
                is_alt: self.engine.is_alt(),
                anchor,
                content_overflows,
                post_tui: self.engine.post_tui(),
                padding: Vec2::new(self.padding.left, self.padding.top),
                inner,
            },
            selection,
            ui,
        );
        self.cached_atlas = Vec::new();
        true
    }

    /// Jump the scroll target to `target` px from the bottom (`0` = the
    /// prompt; `f32::MAX` clamps to the scrollback top). Marks a coalesced
    /// relayout like [`Self::apply_scroll`].
    pub(crate) fn scroll_to(&mut self, target: f32) {
        let max_scroll = self.max_scroll();
        if max_scroll <= 0.0 {
            return;
        }
        self.scroll_target = target.min(max_scroll).max(0.0);
        self.scroll_activity = crate::utils::time::Timer::now();
        self.scroll_dirty = true;
        self.request_redraw();
    }

    /// Scroll to the input line (the bottom) only when the cursor is not
    /// already in the viewport. The cursor's viewport row comes from the
    /// engine at scroll 0; once `scroll_target` advances past it by a full
    /// row it is off-screen and typing should bring it back. The alt screen
    /// has no scrollback, so `scroll_to` no-ops there.
    fn scroll_to_input_if_offscreen(&mut self) {
        // Main-screen only: the alt screen has no scrollback and must not
        // scroll (its full_height still counts the main screen's archive).
        if self.engine.is_alt() {
            return;
        }
        let cell_h = self.engine.cell_size().y;
        let rows = self.engine.rows();
        if cell_h <= 0.0 || rows == 0 {
            return;
        }
        let cursor_row = self.engine.cursor_cell().y as usize;
        let offscreen_lines = rows.saturating_sub(cursor_row);
        if self.scroll_target >= offscreen_lines as f32 * cell_h {
            self.scroll_to(0.0);
            // Cancel the trackpad's inertial scroll: its continued wheel
            // deltas would otherwise scroll back up.
            self.wheel_accum = 0.0;
            self.last_scroll_to_bottom = crate::utils::time::Timer::now();
        }
    }

    /// Applies a scroll delta (physical px) to the scroll target, clamping to
    /// the scrollable range and marking a coalesced relayout.
    pub(crate) fn apply_scroll(&mut self, amount: f32) {
        // The alt screen and the MAIN-screen TUI overlay (fzf/zi) have no
        // user scrollback: the wheel goes to the child via `forward_mouse`.
        if self.engine.is_alt() || self.engine.is_main_tui() {
            return;
        }
        let max_scroll = self.max_scroll();
        // No scrollback (alt screen, or content shorter than the viewport):
        // forward the wheel to the child: nothing to scroll here.
        if max_scroll <= 0.0 {
            return;
        }
        // wheel/trackpad down -> scroll toward older content (scroll_y up);
        // wheel up -> toward the bottom (scroll_y down), clamped at 0.
        self.scroll_target = (self.scroll_target + amount).clamp(0.0, max_scroll);
        self.scroll_activity = crate::utils::time::Timer::now();
        // Coalesce: don't relayout per scroll tick: run it once per frame.
        self.scroll_dirty = true;
        self.request_redraw();
    }

    /// Whether the wheel should be ignored right now.
    ///
    /// A resize gesture or a scroll-to-input jump both start a debounce
    /// window so trackpad momentum doesn't fight them.
    fn scroll_suppressed(&self) -> bool {
        !self.last_resize.finished(RESIZE_SCROLL_DEBOUNCE)
            || !self
                .last_scroll_to_bottom
                .finished(SCROLL_TO_INPUT_DEBOUNCE)
    }

    pub(crate) fn handle_scroll(&mut self, ev: &winit::event::WindowEvent) {
        if let winit::event::WindowEvent::MouseWheel { delta, .. } = ev {
            log::info!(target: "wheel", "delta={delta:?}");
        }
        // Terminal mouse tracking: wheel events also go to the engine (SGR/
        // X10), so nvim can scroll / switch tabs with the wheel.
        self.forward_mouse(ev);
        // Resize + scroll-to-input both suppress wheel deltas briefly so the
        // trackpad's inertial momentum doesn't fight the jump/anchoring.
        if self.scroll_suppressed() {
            return;
        }
        let winit::event::WindowEvent::MouseWheel { delta, .. } = ev else {
            return;
        };
        // LineDelta is wheel notches: one line (the line height) per notch.
        // PixelDelta is an Apple trackpad's physical pixels, so scroll 1:1
        // (the content follows the fingers).
        let cell_h = self.engine.cell_size().y.max(1.0);
        let amount: f32 = match *delta {
            winit::event::MouseScrollDelta::LineDelta(_, y) => y * cell_h,
            winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32,
            _ => 0.0,
        };
        // macOS natural scrolling reports swipe-up as a negative delta;
        // subtract so swipe-up increases scroll_y (reveals older content).
        self.apply_scroll(amount);

        // Alt screen: the wheel scrolls the child (pi's internal scroll),
        // so shift the selection by the same travel to keep it on the same
        // content. Fires when a selection exists, regardless of the button.
        if self.engine.is_alt()
            && self.selection_anchor.is_some()
            && self.selection_mode == SelectionMode::Cell
        {
            let lines = (amount / cell_h).round() as i64;
            if lines != 0 {
                let rows = self.engine.rows().max(1) as i64;
                let shift = |p: CellPoint| CellPoint {
                    col: p.col,
                    line: (p.line as i64 + lines).clamp(0, rows - 1) as usize,
                };
                self.selection_anchor = self.selection_anchor.map(shift);
                self.selection_active = self.selection_active.map(shift);
                self.overlay_dirty = true;
                self.request_redraw();
            }
        } else if self.selecting && self.selection_mode == SelectionMode::Cell {
            // Main screen: during a live drag, follow the cell now under the
            // cursor as the scrollback moves.
            let new_scroll = self.scroll_target;
            let local = self.local_cursor(self.cursor_pos.x, self.cursor_pos.y);
            let cell = viewport_cell_at(
                local,
                self.engine.cell_size(),
                self.content_shift(new_scroll),
            );
            let abs = self.engine.viewport_start_line(new_scroll) + cell.y as usize;
            if self.selection_active
                != Some(CellPoint {
                    col: cell.x,
                    line: abs,
                })
            {
                self.selection_active = Some(CellPoint {
                    col: cell.x,
                    line: abs,
                });
                self.overlay_dirty = true;
            }
        }
    }

    /// Computes the scrollbar geometry for this surface.
    fn scrollbar_geometry(&self) -> Option<Scrollbar> {
        let st = self.state.as_ref()?;
        let viewport = self.inner_size(st.size());
        Scrollbar::new(
            viewport,
            self.engine.full_height(),
            self.scroll_y,
            self.engine.cell_size().y,
            self.scale_factor,
        )
    }

    /// Computes the overlay scrollbar (track + thumb) in viewport coords,
    /// with rounded corners and fade.
    pub(crate) fn scrollbar(&self) -> Vec<Primitive> {
        // Non-focused, non-hovered views hide their scrollbar; only the
        // cursor pane or the hovered (wheeled) pane shows its scroll offset.
        // The alt screen (nvim/herdr) and the MAIN-screen TUI overlay
        // (fzf/zi) are fixed grids with no user scrollback, never show a
        // scrollbar there.
        if (!self.focused && !self.hovered) || self.engine.is_alt() || self.engine.is_main_tui() {
            return Vec::new();
        }
        // The overlay is drawn only while its opacity is non-zero.
        let alpha = self.scrollbar_alpha;
        if alpha <= 0.0 {
            return Vec::new();
        }
        let Some(geom) = self.scrollbar_geometry() else {
            return Vec::new();
        };
        let Some(st) = self.state.as_ref() else {
            return Vec::new();
        };

        // The geometry's Y is in grid coords (inner size), so offset it by
        // the top padding like the text glyphs. X anchors to the surface
        // right edge: the scrollbar is window chrome, not grid content, so
        // it must not be inset by the grid's right padding.
        let thumb = geom.thumb;
        let thumb = Primitive::rounded(
            scrollbar_thumb_x(st.size().x, thumb.size.x, self.scale_factor),
            thumb.pos.y + self.pad().y,
            thumb.size.x,
            thumb.size.y,
            vtty::rgba_to_u32([
                jetfish_gpu::config::SCROLLBAR_COLOR[0],
                jetfish_gpu::config::SCROLLBAR_COLOR[1],
                jetfish_gpu::config::SCROLLBAR_COLOR[2],
                alpha,
            ]),
        );
        vec![thumb]
    }

    /// Split divider lines on this surface's left/top edges (in its local
    /// coords). A line is drawn only when the surface has a neighbour in that
    /// direction (its normalized rect does not start at the window edge).
    pub(crate) fn split_lines(&self) -> Vec<Primitive> {
        let Some(st) = self.state.as_ref() else {
            return Vec::new();
        };
        let w = st.size().x;
        let h = st.size().y;
        let [r, g, b, _] = self.engine.default_fg();
        let color = [r, g, b, 0.1];
        let mut lines = Vec::new();
        if self.rect.x > 0.0 {
            lines.push(Primitive::solid(
                0.0,
                0.0,
                jetfish_gpu::config::SPLIT_LINE_WIDTH as f32,
                h.ceil(),
                vtty::rgba_to_u32(color),
            ));
        }
        if self.rect.y > 0.0 {
            lines.push(Primitive::solid(
                0.0,
                0.0,
                w.ceil(),
                jetfish_gpu::config::SPLIT_LINE_WIDTH as f32,
                vtty::rgba_to_u32(color),
            ));
        }
        lines
    }

    /// Overlay drawn in viewport coords.
    ///
    /// Scrollbar + split divider lines. (selection highlight, UI overlay):
    /// separated so the selection tint can be drawn behind the text ink but
    /// over the cell backgrounds, while the scrollbar/split dividers stay a
    /// plain front overlay.
    #[fastrace::trace]
    pub(crate) fn overlay(&self) -> (Vec<Primitive>, Vec<Primitive>) {
        let selection = self.selection_rects();
        let mut ui = self.scrollbar();
        ui.extend(self.split_lines());
        (selection, ui)
    }

    /// While a cell selection drag is active and the cursor sits at/past the
    /// viewport's top or bottom edge, auto-scroll one line per frame and
    /// extend the selection to the edge. Alt screen: forwarded to the child;
    /// main screen: scrolls the scrollback. Returns true when it scrolled.
    #[fastrace::trace]
    fn selection_drag_autoscroll(&mut self) -> bool {
        if !self.selecting || self.selection_mode != SelectionMode::Cell {
            return false;
        }
        let viewport_h = self.state.as_ref().map_or(0.0, |s| s.config.height as f32);
        let local = self.local_cursor(self.cursor_pos.x, self.cursor_pos.y);
        let beyond_top = local.y < 0.0;
        let beyond_bottom = viewport_h > 0.0 && local.y >= viewport_h;
        if !beyond_top && !beyond_bottom {
            return false;
        }
        // Scroll toward the overflowed edge.
        if self.engine.is_alt() {
            // Forward a synthesized wheel to the child (pi's own scroll).
            let b = if beyond_bottom {
                crate::MouseButton::WheelDown
            } else {
                crate::MouseButton::WheelUp
            };
            self.forward_mouse_at(b, true, self.cursor_pos.x, self.cursor_pos.y);
        } else {
            let cell_h = self.engine.cell_size().y.max(1.0);
            let delta = if beyond_bottom { -cell_h } else { cell_h };
            self.apply_scroll(delta);
        }
        // Clamp the active edge to the overflowed edge row.
        let rows = self.engine.rows().max(1) as u16;
        let cell = self.cell_at_viewport(self.cursor_pos.x, self.cursor_pos.y);
        let y = if beyond_bottom { rows - 1 } else { 0 };
        let abs = self.engine.viewport_start_line(self.scroll_y) + y as usize;
        if self.selection_active
            != Some(CellPoint {
                col: cell.x,
                line: abs,
            })
        {
            self.selection_active = Some(CellPoint {
                col: cell.x,
                line: abs,
            });
            self.overlay_dirty = true;
        }
        self.request_redraw();
        true
    }

    pub(crate) fn update_scroll(&mut self) {
        // Auto-scroll a selection drag at the viewport edge.
        self.selection_drag_autoscroll();
        // Scrolling follows the target directly.
        let max = self.max_scroll();
        self.scroll_target = self.scroll_target.clamp(0.0, max);
        self.scroll_y = self.scroll_target;
        // Same `scrollbar_show()` condition as the visibility window so the
        // step alpha can never disagree with the fade target.
        self.scrollbar_alpha = if self.scrollbar_show() { 1.0 } else { 0.0 };
    }

    /// The maximum scroll offset (0 = bottom, max = top).
    pub(crate) fn max_scroll(&self) -> f32 {
        let viewport_h = self
            .state
            .as_ref()
            .map_or(0.0, |s| self.inner_size(s.size()).y);
        self.snapped_max_scroll(viewport_h)
    }

    /// Whether the content overflows the viewport (used for the bottom-
    /// anchor). Uses the trailing-blank-trimmed height (`full_height`) so a
    /// shell prompt's `CSI J`-blanked padding below it doesn't flip the flag
    /// and jump the prompt by the glue; a sync TUI's box still overflows
    /// because its border/text is the trailing content.
    fn raw_overflows(&self) -> bool {
        let viewport_h = self
            .state
            .as_ref()
            .map_or(0.0, |s| self.inner_size(s.size()).y);
        snapped_scroll_max(
            self.engine.full_height(),
            viewport_h,
            self.engine.cell_size().y,
        ) > 0.0
    }

    /// Keep a MAIN-screen TUI box (fzf/zi) in view by following the query
    /// cursor: scroll up so the box top (`┌`, one row above the cursor) parks
    /// at the viewport top. Runs per frame, so a quick zoom toggle keeps the
    /// box under the cursor even as zi's own SIGWINCH redraw re-moves it.
    fn follow_tui_box(&mut self) {
        if !self.engine.is_main_tui() {
            return;
        }
        let cell_h = self.engine.cell_size().y.max(1.0);
        let total_lines = (self.engine.full_height() / cell_h).floor();
        let rows = self.engine.rows() as f32;
        let box_top = self.engine.cursor_abs_row() - 1.0;
        let follow = ((total_lines - rows - box_top).max(0.0) * cell_h).min(self.max_scroll());
        if self.scroll_y < follow {
            self.scroll_y = follow;
            self.scroll_target = follow;
            self.scroll_dirty = true;
        }
    }

    /// The padding-adjusted inner extent (the grid's physical size), derived
    /// from the window's full size and the configured padding. The engine
    /// sizes its grid from this, so every layout call must use it too:
    /// passing the full window size left the glyphs offset by the padding.
    fn inner_size(&self, size: Vec2) -> Vec2 {
        let s = self.scale_factor.max(f32::EPSILON);
        let pad = (Vec2::new(
            self.padding.left + self.padding.right,
            self.padding.top + self.padding.bottom,
        ) * s)
            .round();
        (size - pad).max(Vec2::ZERO)
    }

    /// The top-left padding offset in physical px (where the grid starts).
    pub(crate) fn pad(&self) -> Vec2 {
        Vec2::new(self.padding.left, self.padding.top) * self.scale_factor
    }

    /// The vertical offset of the content's top within the grid viewport.
    ///
    /// The inverse of `compute_y_shift`'s bottom-anchor glue / sub-cell
    /// remainder. Used to map a cursor back to the cell it is over.
    fn content_shift(&self, scroll_y: f32) -> f32 {
        let cell_h = self.engine.cell_size().y.max(1.0);
        // Cell rendering is whole-line aligned: `compute_y_shift` never
        // applies the sub-cell scroll remainder (partial lines are not
        // drawn), so hit-testing must not subtract it either, otherwise a
        // trackpad scroll leaves `cell_at_viewport` one row off.
        if scroll_y >= cell_h {
            return 0.0;
        }
        if self.max_scroll() > 0.0 {
            let inner_h = self
                .state
                .as_ref()
                .map_or(0.0, |s| self.inner_size(s.size()).y);
            let grid_h = self.engine.rows() as f32 * cell_h;
            return (inner_h - grid_h).max(0.0);
        }
        0.0
    }

    /// Clamp `scroll_y` to the snapped range and assert the never-negative
    /// lower bound (the wheel handler documents it; a negative offset reads
    /// as scrolling into the future).
    fn clamp_scroll(&mut self, viewport_h: f32) {
        self.scroll_y = self.scroll_y.min(self.snapped_max_scroll(viewport_h));
        debug_assert!(self.scroll_y >= 0.0, "scroll_y went negative");
    }

    /// The scrollable range, snapped to whole cells. The viewport's leftover
    /// margin (`viewport_h - rows*cell_h`) must not shorten the range, or the
    /// scrollbar top lands one line short of the first scrollback line, and
    /// every clamp site must agree, or `scroll_y` jitters between the raw and
    /// snapped values on each relayout (cursor blink).
    fn snapped_max_scroll(&self, viewport_h: f32) -> f32 {
        snapped_scroll_max(
            self.engine.full_height(),
            viewport_h,
            self.engine.cell_size().y,
        )
    }

    /// Whether the scrollbar should be visible.
    ///
    /// The cursor pane or the hovered (wheeled) pane, recently scrolled, and
    /// not mid-resize (the resize keeps it hidden so it doesn't flicker over
    /// the reflowing grid).
    fn scrollbar_show(&self) -> bool {
        (self.focused || self.hovered)
            && self.scroll_activity.elapsed_secs_f32() < SCROLLBAR_FADE_SECS
            && self.last_resize.finished(RESIZE_SCROLL_DEBOUNCE)
    }

    /// Maps a thumb-top y (viewport coords) back to a scroll offset.
    pub(crate) fn scroll_from_thumb_top(&self, thumb_top: f32) -> f32 {
        let Some(geom) = self.scrollbar_geometry() else {
            return 0.0;
        };
        geom.scroll_from_thumb_top(thumb_top)
    }

    /// Whether this resize is a top-edge drag (top moved, bottom fixed). A
    /// window move (float/unfloat) moves both edges and must not count as top
    /// that would re-anchor the scroll and strand the prompt mid-viewport.
    pub(crate) fn detect_top_resize(
        &self,
        origin_y: Option<i32>,
        old_height: i32,
        new_height: i32,
    ) -> bool {
        match (self.last_origin_y, origin_y) {
            (Some(prev), Some(cur)) => {
                // Bottom edge is origin + height (physical px). A top-edge
                // resize keeps it fixed; a move shifts it with the window.
                cur != prev && (prev + old_height - (cur + new_height)).abs() <= 2
            }
            _ => false,
        }
    }

    /// Runs `resize` (which re-wraps the grid) while keeping the selection on
    /// the same text: snapshot the anchor/active in reflow-invariant logical
    /// coordinates, resize, then resolve them back to physical rows.
    fn resize_with_reanchored_selection(&mut self, resize: impl FnOnce(&mut Self)) {
        let logical_anchor = self.selection_anchor.map(|c| self.engine.logical_anchor(c));
        let logical_active = self.selection_active.map(|c| self.engine.logical_anchor(c));
        resize(self);
        self.selection_anchor = logical_anchor.map(|c| self.engine.physical_anchor(c));
        self.selection_active = logical_active.map(|c| self.engine.physical_anchor(c));
    }

    pub(crate) fn handle_resize(&mut self, width: u32, height: u32) {
        let size = self.inner_size(Vec2::new(width as f32, height as f32));
        log::info!(target:
            "resize",
            "handle_resize {width}x{height} padding={:?} scale={} inner={}x{}",
            self.padding,
            self.scale_factor,
            size.x,
            size.y
        );
        // The grid sizes from the padding-adjusted inner extent; the anchor's
        // rows must too: the full height drifted a cell across padding
        // boundaries.
        let cell_size = self.engine.cell_size();
        let cell_h = cell_size.y.max(1.0);
        // The old extent is padding-adjusted the same way, not `old − new pad`.
        let old_inner = self
            .state
            .as_ref()
            .map_or(Vec2::ZERO, |st| self.inner_size(st.size()));
        // Clamp to ≥ 1 cell (a `rows_new` of 0 breaks the top-anchored math).
        let rows_old = (old_inner.y / cell_h).floor().max(1.0);
        let rows_new = (size.y / cell_h).floor().max(1.0);
        // A pixel-only resize keeps cols/rows intact and does not SIGWINCH the
        // child, so it must not arm the coalesce either.
        let grid_changed = resize_changes_grid(old_inner, size, cell_size);

        // Which edge is being dragged? A top-edge resize moves the origin
        // but keeps the bottom edge fixed; a move (float/unfloat) moves both.
        let origin_y = self
            .state
            .as_ref()
            .and_then(|s| s.window.as_ref())
            .and_then(|w| w.outer_position().ok())
            .map(|p| p.y);
        let old_height = self
            .state
            .as_ref()
            .map(|st| st.size().y as i32)
            .unwrap_or(0);
        let top_resize = self.detect_top_resize(origin_y, old_height, height as i32);

        // Apply the engine resize immediately: no coalescing/debounce. The
        // selection is re-anchored through logical coordinates so a
        // double/triple-clicked word/line follows the text across the reflow.
        self.resize_with_reanchored_selection(|s| {
            s.engine.resize(size);
        });
        // Defer the re-layout to `redraw_layout` (once per frame): a live drag
        // delivers `Resized` faster than frames, so per-event layout+upload
        // left the old swapchain frame stretched (the "lazy afterimage").
        self.overlay_dirty = true;
        self.resize_dirty = true;
        {
            let Some(st) = &mut self.state else { return };
            st.config.width = width;
            st.config.height = height;
        }
        let max_scroll_y = self.snapped_max_scroll(size.y);

        let cursor_abs = self.engine.cursor_abs_row();

        self.scroll_y = anchored_scroll(
            self.scroll_y,
            cell_h,
            rows_old,
            rows_new,
            max_scroll_y,
            self.effective_anchor(),
            top_resize,
            cursor_abs,
        );
        // A resize reflows the grid to whole cells, so snap the sub-cell scroll
        // remainder onto the grid. Keeping it shifts the content down by `frac`,
        // clipping the new bottom row and leaving the previous line's sliver at
        // the top (the "wrapped first line").
        self.scroll_y = (self.scroll_y / cell_h).floor() * cell_h;
        self.scroll_target = self.scroll_y;
        // Keep the scrollbar hidden during the resize (the grid is reflowing);
        // it fades back in on the next real scroll/hover.
        if let Some(st) = &mut self.state {
            st.update_scroll(self.scroll_y);
        }
        self.last_origin_y = origin_y;
        self.last_resize = crate::utils::time::Timer::now();
        // Keep the cursor steady during the live drag (no blink jump).
        jetfish_globals::Phase::set_resizing(true);
        // `resize_pending` is a quiet-period timer: armed once on the first
        // grid-changing resize, cleared when the child's frame lands
        // (`?2026l` for ALT) or the `about_to_wait` timeout expires (MAIN).
        // A pixel-only resize does not SIGWINCH the child, so arming here
        // would wait for a redraw that never arrives (the idle spin).
        if grid_changed && self.resize_pending.is_none() {
            self.resize_pending = Some(self.last_resize.as_instant());
        }
        self.request_redraw();
    }

    /// Whether this surface fills the whole window (not a split). The
    /// in-band resize request (`CSI 8;rows;cols t`) must only resize the
    /// window when the requesting surface is full-window; a split's request
    /// is ignored so the other split isn't dragged along.
    fn is_full_window(&self) -> bool {
        self.rect.z >= 0.999 && self.rect.w >= 0.999
    }

    #[fastrace::trace]
    pub(crate) fn redraw_layout(&mut self, clipboard: &mut Option<arboard::Clipboard>) -> bool {
        let mut dirty = false;

        // Sync the selection first: it bumps the engine's layout generation
        // when it changed, so the `needs_layout` gate below re-shapes (and
        // breaks multi-cell ligatures at the selection edges). Entering/
        // leaving the alt screen clears the selection (xterm behavior) and
        // rebuilds the scrollbar overlay.
        self.sync_selection();
        // Follow the TUI box's query cursor before the layout so the
        // frame renders at the followed scroll (not the stale one).
        self.follow_tui_box();

        // Host-requested resize (CSI 8;rows;cols t). Ignored in the ALT
        // screen: the alt grid is fixed rows×cols and already fills the
        // viewport, so any in-band resize re-flows it and the child can echo
        // its stale size back, desyncing the grid (clip/offset until redraw).
        if let Some(cells) = self.engine.take_requested_resize() {
            // `cells` is a USizeVec2 (x = cols, y = rows); convert to pixels
            // only at the request boundary.
            let cell_w = self.engine.cell_size().x;
            let cell_h = self.engine.cell_size().y;
            let px_w = (cells.x as f32 * cell_w).ceil().max(1.0) as u32;
            let px_h = (cells.y as f32 * cell_h).ceil().max(1.0) as u32;
            log::info!(target:
                "resize",
                "resize-request cols={} rows={} px={px_w}x{px_h} full={}",
                cells.x,
                cells.y,
                self.rect.z >= 0.999 && self.rect.w >= 0.999
            );
            // Only resize the window when this surface fills it. A split
            // view's in-band resize (nvim in a top/bottom or left/right
            // split) must not resize the shared window: the split is a fixed
            // fraction and the app adapts to its own view via SIGWINCH.
            let is_full_window = self.is_full_window();
            // While the ALT screen is active, ignore the request entirely:
            // the alt screen is a fixed rows×cols grid that fills the viewport
            // edge-to-edge; nvim echoes its stale pre-reflow size back, so
            // applying it desyncs the grid (clip/offset until redraw).
            let is_alt = self.engine.is_alt();
            if is_full_window
                && !is_alt
                && let Some(st) = self.state.as_ref()
                && let Some(win) = &st.window
            {
                // macOS `request_inner_size` always returns `None` after
                // applying `setContentSize`; the resize still happens (the
                // `Resized` event follows). Don't treat `None` as a rejection.
                let _ = win.request_surface_size(winit::dpi::PhysicalSize::new(px_w, px_h).into());
            }
        }

        // OSC title / clipboard (polled once per redraw)
        if let Some(state) = self.state.as_ref()
            && let (Some(title), Some(w)) = (self.engine.take_title(), &state.window)
        {
            w.set_title(&title);
            // Persist for the Dock menu (the engine only queues the title
            // once; `take_title` above clears it).
            self.title = title.to_string();
        }
        // OSC 7 working directory: show its folder as the titlebar proxy icon.
        if let Some(cwd) = self.engine.cwd()
            && self.cwd.as_deref() != Some(cwd.as_path())
            && let Some(w) = self.state.as_ref().and_then(|s| s.window.as_ref())
        {
            crate::platform::set_represented_url(&**w, &cwd);
            self.cwd = Some(cwd);
        }
        // OSC 11 default background → titlebar + surface clear
        // The engine's default bg can change at runtime (OSC 11); keep the
        // macOS titlebar and the wgpu clear/view color in lockstep with
        // the rendered grid so the chrome never disagrees with the cells.
        let engine_bg = self.engine.default_bg();
        if engine_bg != self.bg_color {
            self.bg_color = engine_bg;
            if let Some(st) = self.state.as_mut() {
                st.set_bg(engine_bg);
                if let Some(w) = st.window.as_ref() {
                    crate::platform::set_background(&**w, engine_bg);
                }
            }
        }
        if let Some(payload) = self.engine.take_clipboard()
            && let Ok(decoded) = bases::Base64::decode(payload.trim_ascii())
        {
            // Sanitize the decoded payload like iTerm2 does: strip control
            // characters except tab/lf/cr, so a hostile OSC 52 cannot inject
            // esc sequences that would be interpreted when the user pastes.
            let sanitized: Vec<u8> = decoded
                .into_iter()
                .filter(|&c| c == b'\t' || c == b'\n' || c == b'\r' || c >= 0x20)
                .collect();
            if let Some(cb) = clipboard {
                let _ = cb.set_text(String::from_utf8_lossy(&sanitized));
            }
        }
        // OSC 9 / OSC 777 desktop notification (polled once per redraw)
        if let Some(msg) = self.engine.take_notification() {
            crate::notify(&msg);
        }
        // OSC 22 mouse cursor icon (polled once per redraw)
        if let Some(state) = self.state.as_ref()
            && let (Some(name), Some(w)) = (self.engine.take_mouse_cursor(), &state.window)
        {
            w.set_cursor(crate::utils::cursor::cursor_icon_from_name(&name).into());
        }
        // bel: request user attention (flash the window)
        if self.engine.take_bell()
            && let Some(state) = self.state.as_ref()
            && let Some(w) = &state.window
        {
            w.request_user_attention(Some(winit::window::UserAttentionType::Informational));
        }

        // Follow the scroll target directly.
        self.update_scroll();

        log::trace!(target:
            "redraw",
            "framed={} gen={} last_gen={}",
            self.engine.framed_output_active(),
            self.engine.layout_generation(),
            self.last_layout_gen,
        );

        // Framed output (DEC 2026 sync, or the alt screen's implicit
        // post-resize frame): defer the layout + GPU upload so the burst
        // renders as one frame. The keep-alive wake is driven by
        // `about_to_wait` (~16ms while a surface frames): re-requesting an
        // immediate redraw here spun the event loop at the display refresh.
        if self.engine.framed_output_active() {
            return true;
        }

        // Focus change: rebuild the overlay (scrollbar show/hide).
        // Pass the GPU state's current atlas gen so this branch never
        // re-uploads (using `self.last_atlas_gen` here could upload the
        // stale pixmap list and skip the next fresh upload: "page N out of
        // bounds").
        if self.overlay_dirty {
            self.overlay_dirty = false;
            dirty = true;
            let (selection, ui) = self.overlay();
            let ui_changed = ui != self.cached_ui;
            if ui_changed {
                self.cached_ui = ui.clone();
            }
            let anchor = self.effective_anchor();
            let content_overflows = self.raw_overflows();
            let inner = self
                .state
                .as_ref()
                .map_or(Vec2::ZERO, |s| self.inner_size(s.size()));
            let Some(st) = self.state.as_mut() else {
                return dirty;
            };
            if ui_changed {
                let gpu_atlas_gen = st.last_atlas_gen;
                st.update_glyphs(
                    &self.cached_glyphs,
                    &self.cached_atlas,
                    &self.cached_images,
                    GlyphFrame {
                        scroll_y: self.scroll_y,
                        atlas_gen: gpu_atlas_gen,
                        cell_h: self.engine.cell_size().y,
                        viewport_cropped: self.engine.viewport_cropped(),
                        is_alt: self.engine.is_alt(),
                        anchor,
                        content_overflows,
                        post_tui: self.engine.post_tui(),
                        padding: Vec2::new(self.padding.left, self.padding.top),
                        inner,
                    },
                    selection,
                    ui,
                );
                self.cached_atlas = Vec::new();
            } else {
                // Selection-only change: rebuild just the small selection
                // buffer, leaving the glyph + UI vertex buffers untouched.
                st.update_selection_only(&selection);
            }
        }

        // Pending scroll: relayout once per frame, not per tick
        if self.scroll_dirty {
            self.scroll_dirty = false;
            dirty = true;
            let size = {
                let Some(st) = self.state.as_ref() else {
                    return dirty;
                };
                self.inner_size(st.size())
            };
            match self.engine.poll() {
                Ok(true) => {
                    self.resize_pending = None;
                }
                Ok(false) => {}
                Err(e) => log::error!("poll failed: {e}"),
            }
            self.layout_extend_force(size);
            let atlas_gen = self.engine.atlas_generation();
            if !self.flush_glyphs(atlas_gen) {
                return dirty;
            }
            if let Some(st) = &mut self.state {
                st.update_scroll(self.scroll_y);
            }
        }

        // Pending resize: relayout once per frame, not per event
        // `handle_resize` reflows + sends SIGWINCH on every `Resized` event
        // but defers the layout/upload here, so a rapid drag runs one layout
        // per frame instead of one per event.
        if self.resize_dirty {
            self.resize_dirty = false;
            dirty = true;
            if let Some(st) = &mut self.state {
                st.update_scroll(self.scroll_y);
            }
            // Re-layout the buffer at the new grid. `handle_resize` already
            // re-sized the buffer (`resize_alt` dropped/added the bottom
            // rows), so re-laying out shapes the current rows. Re-uploading
            // the stale `cached_glyphs` instead flashed the old rows clipped
            // at the new viewport: the flicker.
            let size = {
                let Some(st) = self.state.as_ref() else {
                    return dirty;
                };
                self.inner_size(st.size())
            };
            self.layout_extend_force(size);
            let atlas_gen = self.engine.atlas_generation();
            if !self.flush_glyphs(atlas_gen) {
                return dirty;
            }
            self.last_atlas_gen = atlas_gen;
        }

        // Layout when new PTY data arrived (generation changed since the
        // last layout). Gating on the generation (not `poll()`) avoids the
        // redraw-driven keep-alive spin during nvim bursts / the debounce.
        {
            let needs_layout = self.engine.layout_generation() != self.last_layout_gen;
            if needs_layout {
                dirty = true;
                let size = {
                    let Some(st) = self.state.as_ref() else {
                        return dirty;
                    };
                    self.inner_size(st.size())
                };
                self.layout_extend_force(size);
                // Rasterize the enqueued glyphs now and re-layout so
                // `update_glyphs` gets the complete set this frame (a one-frame
                // gap never settles under rapid nvim redraws). Drop the probe
                // layout's `Arc<Pixmap>` clones only when there is work: the drain
                // needs unique ownership, and an empty queue must keep them.
                if Raster::shared().pending().unwrap_or(false) {
                    self.cached_atlas = Vec::new();
                    let _ = Raster::shared().drain();
                    // Re-layout: the drain rasterized the glyphs the probe
                    // enqueued, so re-probe to pick them up.
                    self.layout_extend_force(size);
                    dirty = true;
                }
                let atlas_gen = self.engine.atlas_generation();
                if !self.flush_glyphs(atlas_gen) {
                    return dirty;
                }
                // Mark `atlas_gen` as consumed so the shared-atlas branch below
                // doesn't re-layout a third time in this same frame.
                self.last_atlas_gen = atlas_gen;
            }

            // Shared atlas changed (queue drained, or another surface rasterized):
            // re-probe glyphs and re-upload textures even without new PTY data, but
            // only when this surface enqueued missing glyphs last layout, or an
            // idle view would re-lay-out each time another surface drains.
            // surface drains the shared queue.
            let atlas_gen = self.engine.atlas_generation();
            if atlas_gen != self.last_atlas_gen {
                self.last_atlas_gen = atlas_gen;
                if self.pending_raster {
                    dirty = true;
                    let size = {
                        let Some(st) = self.state.as_ref() else {
                            return dirty;
                        };
                        self.inner_size(st.size())
                    };
                    self.layout_extend_force(size);
                    if !self.flush_glyphs(atlas_gen) {
                        return dirty;
                    }
                }
            }
        }

        // Idle: no new PTY data, no scroll, no layout: stop requesting
        // frames so the GPU/CPU go idle until the next event.
        if dirty
            && let Some(st) = &self.state
            && let Some(w) = &st.window
        {
            w.request_redraw();
        }
        dirty
    }

    /// Render the surface's content into the swapchain texture at `rect`.
    /// `clear` is true for the first surface of a frame (clears the shared
    /// MSAA); subsequent surfaces load to preserve the others.
    #[fastrace::trace]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub(crate) fn render_into(
        &mut self,
        swapchain_tex: &wgpu::Texture,
        msaa_tex: Option<&wgpu::Texture>,
        rect: Vec4,
        clear: bool,
    ) {
        let Some(st) = self.state.as_mut() else {
            return;
        };
        st.render(swapchain_tex, msaa_tex, rect, clear);
    }
}

impl TerminalSurface {
    /// Creates the render state for an already-configured window surface.
    pub(crate) fn init_gpu(
        &mut self,
        gpu: &GpuContext,
        config: wgpu::SurfaceConfiguration,
        window: Arc<dyn winit::window::Window>,
        shared: &SharedPipeline,
    ) {
        let size = self.inner_size(Vec2::new(config.width as f32, config.height as f32));

        // Initial layout at window width (probes the shared atlas and enqueues
        // any missing glyph runs).
        self.layout_extend(size);

        // Rasterize the enqueued glyphs now so the first window builds its
        // GpuState against the real atlas, not the 1×1 dummy. Drop the probe
        // layout's Arc<Pixmap> clones first (the drain needs unique ownership).
        self.cached_atlas = Vec::new();
        let _ = Raster::shared().drain();
        self.layout_extend_force(size);

        let (aw, ah) = self
            .cached_atlas
            .first()
            .map_or((512, 512), |p| (p.width() as u32, p.height() as u32));
        let scale = self.scale_factor.recip();
        let params = RenderParams {
            scale,
            scale_factor: self.scale_factor,
            render_mode: self.render_mode,
            bg: self.bg_color,
            gamma: self.gamma,
            bottom_up: self.bottom_up,
        };
        self.state = Some(GpuState::create(
            GpuSetup {
                device: &gpu.device,
                queue: &gpu.queue,
                window: Some(window),
                config,
                atlas_pixmaps: &self.cached_atlas,
                glyphs: &self.cached_glyphs,
            },
            shared,
            aw,
            ah,
            0.0, // scroll_offset
            params,
        ));
        self.glyph_count = self.cached_glyphs.len();
        self.cached_glyphs = Arc::new(Vec::new());
        self.cached_atlas = Vec::new();
    }

    /// Maps a window-space cursor to surface-local physical px.
    ///
    /// The split offset removed, the padding not subtracted (overlays
    /// hit-test in surface coords).
    fn surface_cursor(&self, wx: f32, wy: f32) -> Vec2 {
        // `self.rect` is normalized [0..1] within the window; the cursor is in
        // window physical px. Scale the normalized offset by the window size
        // (not the surface's `config`: that is the split-cell size, updated
        // per-surface by `handle_resize`).
        let window_size =
            self.state
                .as_ref()
                .and_then(|s| s.window.as_ref())
                .map_or(Vec2::ONE, |w| {
                    let sz = w.surface_size();
                    Vec2::new(sz.width as f32, sz.height as f32)
                });
        split_local_cursor(window_size, self.rect, Vec2::new(wx, wy))
    }

    fn local_cursor(&self, wx: f32, wy: f32) -> Vec2 {
        // The engine's grid is the window minus the padding; the glyphs are
        // drawn at the padding offset, so subtract it before mapping to a
        // cell. Otherwise hover/click/selection land `padding` cells right.
        self.surface_cursor(wx, wy) - self.pad()
    }

    /// Map window coords to the grid cell they hover (padding and the
    /// alt-grid vscale applied).
    fn mouse_cell(&self, wx: f32, wy: f32) -> U16Vec2 {
        let local = self.local_cursor(wx, wy);
        let vscale = self.effective_vscale();
        let local = Vec2::new(local.x, local.y / vscale);
        self.engine.cell_at(local, self.scroll_y)
    }

    pub(crate) fn forward_mouse_at(
        &mut self,
        button: crate::MouseButton,
        pressed: bool,
        wx: f32,
        wy: f32,
    ) {
        // During a live resize the pointer is dragging the window edge, not
        // interacting with the child: suppress mouse tracking so the TUI
        // doesn't get spurious press/move events mid-drag.
        if jetfish_globals::Phase::is_resizing() {
            return;
        }
        let cell = self.mouse_cell(wx, wy);
        self.engine.handle_mouse(button, cell.x, cell.y, pressed);
    }

    /// Maps a wheel delta (in wheel-notches or pixel units) to the dominant
    /// wheel button. Horizontal wins when `|dx| > |dy|` (trackpad tab swipe).
    /// The horizontal follows the macOS convention: positive x is a swipe
    /// whose content scrolls left, so it maps to `WheelLeft`.
    pub(crate) fn wheel_button(dx: f32, dy: f32) -> Option<crate::MouseButton> {
        if dx.abs() > dy.abs() {
            if dx > 0.0 {
                return Some(crate::MouseButton::WheelLeft);
            }
            if dx < 0.0 {
                return Some(crate::MouseButton::WheelRight);
            }
            return None;
        }
        if dy > 0.0 {
            return Some(crate::MouseButton::WheelUp);
        }
        if dy < 0.0 {
            return Some(crate::MouseButton::WheelDown);
        }
        None
    }

    /// Accumulate vertical wheel travel (in lines) and forward one child
    /// wheel event per full line, keeping the fractional remainder so macOS
    /// accelerated scrolling (0.1 → 7.5) scrolls the same distance.
    fn accumulate_wheel(&mut self, lines: f32, cx: f32, cy: f32) {
        self.wheel_accum += lines;
        let whole = self.wheel_accum.trunc();
        if whole.abs() < 1.0 {
            return;
        }
        self.wheel_accum -= whole;
        let b = if whole > 0.0 {
            crate::MouseButton::WheelUp
        } else {
            crate::MouseButton::WheelDown
        };
        for _ in 0..(whole.abs() as u32) {
            self.forward_mouse_at(b, true, cx, cy);
        }
    }

    /// Forward a mouse event to the terminal engine (SGR/X10 mouse tracking).
    /// No-op for non-mouse events or when the engine has tracking disabled.
    /// Shift overrides tracking for the left button (xterm/iTerm2 behavior):
    /// the child app must not see the mouse when the user is selecting locally.
    pub(crate) fn forward_mouse(&mut self, ev: &winit::event::WindowEvent) {
        let cx = self.cursor_pos.x;
        let cy = self.cursor_pos.y;
        match ev {
            winit::event::WindowEvent::PointerButton { state, button, .. } => {
                let Some(button) = button.clone().mouse_button() else {
                    return;
                };
                let b = match button {
                    winit::event::MouseButton::Left => crate::MouseButton::Left,
                    winit::event::MouseButton::Right => crate::MouseButton::Right,
                    winit::event::MouseButton::Middle => crate::MouseButton::Middle,
                    _ => return,
                };
                if b == crate::MouseButton::Left {
                    self.left_held = *state == winit::event::ElementState::Pressed;
                    if self.modifiers.contains(ModifiersState::SHIFT) {
                        return;
                    }
                }
                self.forward_mouse_at(b, *state == winit::event::ElementState::Pressed, cx, cy);
                // A stationary click still reports a sub-cell PointerMoved
                // between press and release; pin the motion dedupe to the
                // click cell so it does not forward as a drag.
                self.last_motion_cell = Some(self.mouse_cell(cx, cy));
            }
            winit::event::WindowEvent::MouseWheel { delta, .. } => {
                match *delta {
                    winit::event::MouseScrollDelta::LineDelta(x, y) => {
                        // macOS accelerated scrolling reports fractional line
                        // deltas (0.1 → 7.5 across one gesture). Accumulate the
                        // vertical travel and forward one wheel event per full
                        // line; horizontal forwards one event (tab switching).
                        if x.abs() > y.abs() {
                            if let Some(b) = Self::wheel_button(x, 0.0) {
                                self.forward_mouse_at(b, true, cx, cy);
                            }
                        } else {
                            self.accumulate_wheel(y, cx, cy);
                        }
                    }
                    winit::event::MouseScrollDelta::PixelDelta(p) => {
                        // Trackpad: a swipe reports many tiny pixel deltas;
                        // accumulate and forward one wheel event per line of
                        // travel (matches one wheel notch).
                        let cell_h = self.engine.cell_size().y.max(1.0);
                        if p.x.abs() > p.y.abs() {
                            // Horizontal trackpad swipe (tab switching) forwards
                            // on its own; it is a rarer gesture.
                            if let Some(b) = Self::wheel_button(p.x as f32, 0.0) {
                                self.forward_mouse_at(b, true, cx, cy);
                            }
                        } else {
                            self.accumulate_wheel(p.y as f32 / cell_h, cx, cy);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// Synthesize mouse events from a touch gesture.
    ///
    /// Tap = click, drag = scroll (the vertical delta is forwarded as wheel
    /// events so nvim scrolls the sub-view under the finger; the main screen
    /// scrolls its scrollback).
    pub(crate) fn forward_touch(&mut self, phase: winit::event::TouchPhase, x: f32, y: f32) {
        self.cursor_pos = Vec2::new(x, y);
        match phase {
            winit::event::TouchPhase::Started => {
                self.touch_start = Some(Vec2::new(x, y));
                self.touch_last_y = y;
                self.touch_scrolled = false;
                // Press now; if the gesture stays under the threshold the
                // matching release below makes it a tap/click.
                self.forward_mouse_at(crate::MouseButton::Left, true, x, y);
            }
            winit::event::TouchPhase::Moved => {
                let dy = y - self.touch_last_y;
                self.touch_last_y = y;
                // Promote to a scroll once the finger travels far enough.
                if !self.touch_scrolled
                    && let Some(start) = self.touch_start
                    && Vec2::new(x, y).distance(start) >= TOUCH_DRAG_THRESHOLD_PX
                {
                    self.touch_scrolled = true;
                }
                if self.touch_scrolled {
                    // Finger up (dy < 0) reveals older content (scroll_y up),
                    // matching the trackpad's natural direction.
                    let amount = -dy * TOUCH_SCROLL_FACTOR;
                    let button = if dy > 0.0 {
                        crate::MouseButton::WheelDown
                    } else {
                        crate::MouseButton::WheelUp
                    };
                    // Forward wheel to the engine so a sub-view (nvim split)
                    // under the finger scrolls instead of the whole grid.
                    self.forward_mouse_at(button, true, x, y);
                    self.apply_scroll(amount);
                } else {
                    self.forward_mouse_at(crate::MouseButton::Motion, true, x, y);
                }
            }
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                self.forward_mouse_at(crate::MouseButton::Left, false, x, y);
                self.touch_start = None;
                self.touch_scrolled = false;
            }
        }
    }

    /// The vertical grid stretch for the ALT screen (1.0 elsewhere).
    ///
    /// The grid is scaled to fill the inner area, so cell/click mapping must
    /// use the same effective cell height.
    fn effective_vscale(&self) -> f32 {
        let cell_h = self.engine.cell_size().y.max(1.0);
        let inner_h = self
            .state
            .as_ref()
            .map_or(cell_h, |s| self.inner_size(s.size()).y);
        jetfish_gpu::alt_grid_vscale(
            inner_h,
            cell_h,
            matches!(self.effective_anchor(), ScrollAnchor::Top),
            self.scroll_y >= cell_h,
        )
    }

    /// Maps a window-space cursor position to a 0-based cell in the visible
    /// viewport (row 0 = top of the window), for text selection.
    pub(crate) fn cell_at_viewport(&self, cx: f32, cy: f32) -> U16Vec2 {
        let cell = self.engine.cell_size();
        let vscale = self.effective_vscale();
        viewport_cell_at(
            self.local_cursor(cx, cy),
            Vec2::new(cell.x, cell.y * vscale),
            self.content_shift(self.scroll_y),
        )
    }

    /// Full-cell selection-highlight rects (viewport coordinates), drawn
    /// behind the glyphs on page 0. `None` when no selection is active.
    pub(crate) fn selection_rects(&self) -> Vec<Primitive> {
        let (Some(a), Some(b)) = (self.selection_anchor, self.selection_active) else {
            return Vec::new();
        };
        let (s, e) = if a.line < b.line || (a.line == b.line && a.col <= b.col) {
            (a, b)
        } else {
            (b, a)
        };
        let cw = self.engine.cell_size().x.max(1.0);
        let ch = self.engine.cell_size().y.max(1.0);
        // The surface rect is normalized (0..1 of the window); the pixel
        // viewport size lives on the GPU state's config.
        let viewport_w = self
            .state
            .as_ref()
            .map_or(self.rect.z, |s| self.inner_size(s.size()).x);
        // The full-width highlight must span the grid (`floor`, matching
        // `cells_for_extent`), not `ceil`: a sub-cell viewport margin would
        // otherwise widen the highlight one cell past the right edge.
        let viewport_cols = (viewport_w / cw).floor().max(1.0) as u16;
        // Absolute → viewport: the highlight follows the content as the user
        // scrolls the scrollback (or new output scrolls the screen).
        let view_start = self.engine.viewport_start_line(self.scroll_y);
        let viewport_rows = self.engine.rows();
        // Translucent selection blue (OSC 19 override, else default), blended
        // behind the text by the shader.
        let color = self.engine.highlight_bg().unwrap_or([0.2, 0.45, 0.9, 0.35]);
        let mut rects = Vec::new();
        for abs_line in s.line..=e.line {
            // Absolute → viewport row: only fully-visible rows are emitted
            // (no sub-cell slivers), so anything above row 0 is off-viewport.
            let row = abs_line as isize - view_start as isize;
            if row < 0 {
                continue; // entirely above the viewport
            }
            if row >= viewport_rows as isize {
                break; // entirely below the viewport
            }
            let c0 = if self.selection_rectangle {
                s.col.min(e.col)
            } else if abs_line == s.line {
                s.col
            } else {
                0
            };
            // `u16::MAX` is the triple-click "full line" sentinel: the last
            // line must span the whole grid (`viewport_cols`), not
            // `u16::MAX` cells: which drew a 65535-cell highlight.
            let c1 = if self.selection_rectangle {
                s.col.max(e.col).saturating_add(1)
            } else if abs_line == e.line && e.col != u16::MAX {
                e.col.saturating_add(1)
            } else {
                viewport_cols
            };
            let x = c0 as f32 * cw;
            let w = (c1.saturating_sub(c0) as f32 * cw).max(cw);
            let y = row as f32 * ch;
            rects.push(Primitive::solid(x, y, w, ch, vtty::rgba_to_u32(color)));
        }
        log::trace!(target:
            "selection",
            "rects={} anchor={:?} active={:?} view_start={} rows={}",
            rects.len(),
            self.selection_anchor,
            self.selection_active,
            view_start,
            viewport_rows,
        );
        rects
    }

    /// Whether the platform's link-click modifier is held (Cmd on macOS,
    /// Alt elsewhere).
    const fn link_modifier_pressed(&self) -> bool {
        crate::platform::link_modifier(self.modifiers)
    }

    /// Recompute the Option+hover OSC 8 hyperlink and hand it to the engine
    /// (the engine underlines it in the next layout). Called on mouse move,
    /// modifier changes, and after scroll/resize relayouts: all three can
    /// move a different line under a stationary cursor.
    fn update_hover_hyperlink(&mut self) {
        let alt = self.link_modifier_pressed();
        let local = self.local_cursor(self.cursor_pos.x, self.cursor_pos.y);
        let cell = self.cell_at_viewport(self.cursor_pos.x, self.cursor_pos.y);
        let abs_line = self.engine.viewport_start_line(self.scroll_y) + cell.y as usize;
        let hover = if alt {
            self.engine
                .hyperlink_cell_at(abs_line, cell.x as usize)
                .map(|(uri, _id)| uri)
        } else {
            None
        };
        if alt {
            log::trace!(target:
                "hover",
                "cursor=({:.1},{:.1}) local=({:.1},{:.1}) scroll={:.1} cell=({},{}) abs={} hover={:?}",
                self.cursor_pos.x,
                self.cursor_pos.y,
                local.x,
                local.y,
                self.scroll_y,
                cell.x,
                cell.y,
                abs_line,
                hover,
            );
        }
        if self
            .engine
            .set_hover_link(hover.as_deref(), abs_line, cell.x as usize)
        {
            self.request_redraw();
        }
        // Option+hover over a link shows the click/pointer cursor.
        if let Some(state) = self.state.as_ref()
            && let Some(w) = &state.window
        {
            w.set_cursor(if hover.is_some() {
                winit::cursor::CursorIcon::Pointer.into()
            } else {
                winit::cursor::CursorIcon::Default.into()
            });
        }
    }

    /// Handles a surface-local event (scroll/keys). Window-level events
    /// (resize/redraw/close/tab shortcuts) are handled by [`Window`].
    pub(crate) fn handle_event(
        &mut self,
        ev: &winit::event::WindowEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        self.forward_mouse(ev);
        match ev {
            winit::event::WindowEvent::MouseWheel { .. } => {
                if self.state.is_some() {
                    self.handle_scroll(ev);
                }
            }
            winit::event::WindowEvent::Moved(_) => {
                self.last_move = crate::utils::time::Timer::now();
            }
            winit::event::WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
                log::info!(target: "mods", "state={:?}", self.modifiers,);
                self.update_hover_hyperlink();
            }
            winit::event::WindowEvent::Focused(focused) => {
                // DEC 1004 focus reporting: notify the child so TUIs (Pi)
                // can drop selections / reset state on window blur.
                self.engine.report_focus(*focused);
            }
            winit::event::WindowEvent::ThemeChanged(theme) => {
                // DEC 2031 (xtcolormod): notify the child of the OS
                // light/dark appearance so it can switch palettes live.
                let scheme = match theme {
                    winit::window::Theme::Light => 2,
                    winit::window::Theme::Dark => 1,
                };
                self.engine.set_color_scheme(scheme);
            }
            // Overlay scrollbar drag
            winit::event::WindowEvent::PointerButton {
                state: winit::event::ElementState::Pressed,
                button,
                ..
            } => {
                if button.clone().mouse_button() != Some(winit::event::MouseButton::Left) {
                    return;
                }
                if let Some(thumb) = self.scrollbar().last() {
                    let c = self.surface_cursor(self.cursor_pos.x, self.cursor_pos.y);
                    let thumb_min = thumb.pos();
                    let thumb_max = thumb_min + thumb.size();
                    let over_thumb = c.cmpge(thumb_min).all() && c.cmple(thumb_max).all();
                    if over_thumb {
                        self.scrollbar_drag = true;
                        self.scrollbar_drag_offset = c.y - thumb.pos().y;
                    }
                }
                // When the child has no mouse tracking, a left-press starts a
                // text selection (the drag below extends it). With tracking on
                // (herdr/nvim) the press was already forwarded to the child:
                // unless Shift is held, which forces local selection.
                let local_gesture = !self.scrollbar_drag
                    && (!self.engine.mouse_tracking()
                        || self.modifiers.contains(ModifiersState::SHIFT));
                if !local_gesture {
                    // A left-press that is not a local selection gesture (a
                    // scrollbar drag, or a press forwarded to the child under
                    // mouse tracking) clears any prior selection: the user
                    // clicked elsewhere, not extended the highlight. Without
                    // this a Shift+drag selection lingered after the next
                    // plain click into a mouse-tracking TUI (Pi).
                    self.selection_anchor = None;
                    self.selection_active = None;
                    self.selection_rectangle = false;
                    self.selection_mode = SelectionMode::Cell;
                    self.alt_drag_anchor = None;
                    self.pending_cell_anchor = None;
                }
                log::info!(target:
                    "altclick",
                    "press local_gesture={} alt={} shift={} tracking={} cursor=({:.1},{:.1})",
                    local_gesture,
                    self.link_modifier_pressed(),
                    self.modifiers.contains(ModifiersState::SHIFT),
                    self.engine.mouse_tracking(),
                    self.cursor_pos.x,
                    self.cursor_pos.y,
                );
                if local_gesture && self.link_modifier_pressed() {
                    // Option+left-press is a link click when released without
                    // moving, or a rectangle selection once the cursor drags
                    // past `MOUSE_DRAG_THRESHOLD_PX` (see `CursorMoved`).
                    let cx = self.cursor_pos.x;
                    let cy = self.cursor_pos.y;
                    let cell = self.cell_at_viewport(cx, cy);
                    let abs = self.engine.viewport_start_line(self.scroll_y) + cell.y as usize;
                    self.alt_drag_anchor = Some(CellPoint {
                        col: cell.x,
                        line: abs,
                    });
                    self.alt_press_pos = Vec2::new(cx, cy);
                    self.pending_cell_anchor = None;
                } else if local_gesture {
                    self.alt_drag_anchor = None;
                    let cx = self.cursor_pos.x;
                    let cy = self.cursor_pos.y;
                    let cell = self.cell_at_viewport(cx, cy);
                    let abs = self.engine.viewport_start_line(self.scroll_y) + cell.y as usize;
                    let now = std::time::Instant::now();
                    let clicks = match self.last_click {
                        Some((t, CellPoint { col: c, line: l }, n))
                            if t.elapsed().as_millis() < 400 && (c, l) == (cell.x, abs) =>
                        {
                            n + 1
                        }
                        _ => 1,
                    };
                    self.last_click = Some((
                        now,
                        CellPoint {
                            col: cell.x,
                            line: abs,
                        },
                        clicks,
                    ));
                    match clicks {
                        // Triple-click: select the whole logical line
                        // (including soft-wrapped continuations). Sticky: a
                        // sub-cell jitter during the click must not downgrade
                        // it to a single cell.
                        3.. => {
                            let (start, end) = self.engine.semantic_line_bounds(abs);
                            self.selection_anchor = Some(CellPoint {
                                col: 0,
                                line: start,
                            });
                            self.selection_active = Some(CellPoint {
                                col: u16::MAX,
                                line: end.saturating_sub(1),
                            });
                            self.selection_rectangle = false;
                            self.selection_mode = SelectionMode::Line;
                            self.selecting = true;
                            self.pending_cell_anchor = None;
                        }
                        // Double-click: select the whole word (inclusive cell
                        // bounds from the engine). Sticky: a sub-cell jitter
                        // during the click must not downgrade it to a cell.
                        2 if let Some((left, right)) =
                            self.engine.semantic_word_bounds(cell.x, abs) =>
                        {
                            self.selection_anchor = Some(CellPoint {
                                col: left,
                                line: abs,
                            });
                            self.selection_active = Some(CellPoint {
                                col: right,
                                line: abs,
                            });
                            self.selection_rectangle = false;
                            self.selection_mode = SelectionMode::Word;
                            self.selecting = true;
                            self.pending_cell_anchor = None;
                        }
                        // Single click: don't select yet. Remember the cell
                        // and start the selection only once the cursor drags
                        // past `MOUSE_DRAG_THRESHOLD_PX` (see `CursorMoved`).
                        _ => {
                            self.selection_anchor = None;
                            self.selection_active = None;
                            self.selection_rectangle = false;
                            self.selection_mode = SelectionMode::Cell;
                            self.selecting = false;
                            self.pending_cell_anchor = Some(CellPoint {
                                col: cell.x,
                                line: abs,
                            });
                            self.cell_press_pos = Vec2::new(cx, cy);
                        }
                    }
                    self.overlay_dirty = true;
                } else {
                    self.alt_drag_anchor = None;
                }
            }
            winit::event::WindowEvent::PointerButton {
                state: winit::event::ElementState::Released,
                button,
                ..
            } => {
                if button.clone().mouse_button() != Some(winit::event::MouseButton::Left) {
                    return;
                }
                // A stationary Option+left-press (not a scrollbar drag) opens
                // the hovered hyperlink and never copies a selection; an
                // Option+drag became a rectangle selection on the first move.
                let alt_click = self.alt_drag_anchor.take().is_some() && !self.scrollbar_drag;
                log::info!(target:
                    "altclick",
                    "release alt_click={} alt={} scrollbar_drag={} cursor=({:.1},{:.1})",
                    alt_click,
                    self.link_modifier_pressed(),
                    self.scrollbar_drag,
                    self.cursor_pos.x,
                    self.cursor_pos.y,
                );
                if alt_click {
                    let cx = self.cursor_pos.x;
                    let cy = self.cursor_pos.y;
                    let local = self.local_cursor(cx, cy);
                    if let Some((url, _id)) =
                        self.engine.hyperlink_at(local.x, local.y, self.scroll_y)
                    {
                        log::info!(target: "altclick", "open url={}", url,);
                        if let Err(e) = open::that(&url) {
                            log::info!(target: "altclick", "failed to open {url}: {e}",);
                        }
                    }
                }
                self.scrollbar_drag = false;
                // Release the drag state: the selection stays visible but is
                // no longer extended by mouse moves.
                self.selecting = false;
                let pending_click = self.pending_cell_anchor.take();
                if pending_click.is_some() {
                    // Stationary plain click (no drag), never select, and
                    // clear any previous highlight so a click never leaves a
                    // one-cell background.
                    self.selection_anchor = None;
                    self.selection_active = None;
                    self.selection_rectangle = false;
                    self.selection_mode = SelectionMode::Cell;
                    self.overlay_dirty = true;
                    self.request_redraw();
                } else if !alt_click {
                    // Finalize a text selection: copy it, but keep the
                    // highlight visible (like iTerm2/macOS): the next click
                    // clears it. A stationary Option+click opens a link
                    // instead of copying a selection.
                    self.copy_selection(clipboard);
                }
            }
            winit::event::WindowEvent::PointerMoved { position, .. } => {
                self.cursor_pos = Vec2::new(position.x as f32, position.y as f32);
                self.update_hover_hyperlink();
                // DEC 1003 any-motion / DEC 1002 button-motion: forward motion
                // so mouse-first TUIs (herdr/PI) can track hover and selection
                // drags. Skip a local selection drag, and dedupe by cell so a
                // sub-cell jitter doesn't emit a spurious Drag.
                let any_motion = self.engine.mouse_any_motion();
                let button_motion = self.engine.mouse_button_motion();
                if should_forward_motion(any_motion, button_motion, self.left_held, self.selecting)
                {
                    let cell = self.mouse_cell(self.cursor_pos.x, self.cursor_pos.y);
                    if motion_cell_changed(self.last_motion_cell, cell) {
                        self.last_motion_cell = Some(cell);
                        let b = if self.left_held {
                            crate::MouseButton::Motion
                        } else {
                            crate::MouseButton::MotionNoButton
                        };
                        self.forward_mouse_at(b, true, self.cursor_pos.x, self.cursor_pos.y);
                    }
                }
                if self.scrollbar_drag {
                    let cy = self.surface_cursor(self.cursor_pos.x, self.cursor_pos.y).y;
                    // The thumb top is tracked in surface coords; convert to
                    // grid coords (subtract the top padding) before inverting
                    // to a scroll offset.
                    let thumb_top = cy - self.scrollbar_drag_offset - self.pad().y;
                    self.scroll_target = self.scroll_from_thumb_top(thumb_top);
                    self.scroll_activity = crate::utils::time::Timer::now();
                    self.scroll_dirty = true;
                    self.request_redraw();
                }
                // Option+drag: once the cursor travels past the drag threshold,
                // turn the pending Option+press into a rectangle selection.
                if let Some(anchor) = self.alt_drag_anchor
                    && self.left_held
                    && self.link_modifier_pressed()
                {
                    let moved = (self.cursor_pos - self.alt_press_pos).length();
                    if moved > MOUSE_DRAG_THRESHOLD_PX {
                        let cx = self.cursor_pos.x;
                        let cy = self.cursor_pos.y;
                        let cell = self.cell_at_viewport(cx, cy);
                        let abs = self.engine.viewport_start_line(self.scroll_y) + cell.y as usize;
                        self.selection_anchor = Some(anchor);
                        self.selection_active = Some(CellPoint {
                            col: cell.x,
                            line: abs,
                        });
                        self.selection_rectangle = true;
                        self.selection_mode = SelectionMode::Cell;
                        self.selecting = true;
                        self.alt_drag_anchor = None;
                        self.overlay_dirty = true;
                        self.request_redraw();
                    }
                }
                // Plain left-press: start the cell selection only after the
                // cursor drags past the threshold. A stationary click keeps
                // `pending_cell_anchor` set and is cleared on release.
                if let Some(anchor) = self.pending_cell_anchor
                    && self.left_held
                {
                    let moved = (self.cursor_pos - self.cell_press_pos).length();
                    if moved > MOUSE_DRAG_THRESHOLD_PX {
                        let cx = self.cursor_pos.x;
                        let cy = self.cursor_pos.y;
                        let cell = self.cell_at_viewport(cx, cy);
                        let abs = self.engine.viewport_start_line(self.scroll_y) + cell.y as usize;
                        self.selection_anchor = Some(anchor);
                        self.selection_active = Some(CellPoint {
                            col: cell.x,
                            line: abs,
                        });
                        self.selection_rectangle = false;
                        self.selection_mode = SelectionMode::Cell;
                        self.selecting = true;
                        self.pending_cell_anchor = None;
                        self.overlay_dirty = true;
                        self.request_redraw();
                    }
                }
                // Extend an in-progress selection while the button is held (an
                // anchor alone would follow the mouse after release) and only
                // cell-by-cell for a single-click selection: a word or line
                // selection is sticky, so click jitter cannot downgrade it.
                // during the click must not downgrade it to a single cell.
                if self.selecting && self.selection_mode == SelectionMode::Cell {
                    let cx = self.cursor_pos.x;
                    let cy = self.cursor_pos.y;
                    let mut cell = self.cell_at_viewport(cx, cy);
                    // Clamp to the visible grid: dragging past the top/bottom
                    // edge must not extend past the last row; the per-frame
                    // auto-scroll handles revealing more content.
                    let rows = self.engine.rows().max(1) as u16;
                    cell.y = cell.y.min(rows - 1);
                    let abs = self.engine.viewport_start_line(self.scroll_y) + cell.y as usize;
                    if self.selection_active
                        != Some(CellPoint {
                            col: cell.x,
                            line: abs,
                        })
                    {
                        self.selection_active = Some(CellPoint {
                            col: cell.x,
                            line: abs,
                        });
                        self.overlay_dirty = true;
                        self.request_redraw();
                    }
                }
            }
            // Forward key presses to engine (terminal PTY)
            winit::event::WindowEvent::KeyboardInput {
                event:
                    event @ winit::event::KeyEvent {
                        logical_key,
                        text,
                        state,
                        location,
                        ..
                    },
                ..
            } => {
                use winit::keyboard::Key;
                let is_mod = matches!(
                    logical_key,
                    Key::Named(
                        winit::keyboard::NamedKey::Shift
                            | winit::keyboard::NamedKey::Control
                            | winit::keyboard::NamedKey::Alt
                            | winit::keyboard::NamedKey::Meta
                            | winit::keyboard::NamedKey::AltGraph
                    )
                );
                // kitty report_all_keys (flag 8) wants raw modifier keys.
                // Any key press cancels the cursor blink (typing shows the
                // cursor and restarts the blink timer).
                if *state == winit::event::ElementState::Pressed {
                    self.engine.reset_cursor_blink();
                    // Typing brings the input line back into view, but only
                    // when it scrolled out of the viewport: a key at the
                    // bottom must not dirty the layout or fade the
                    // scrollbar. Modifier-only presses are excluded; the alt
                    // screen has no scrollback, so the scroll no-ops there.
                    if !is_mod {
                        self.scroll_to_input_if_offscreen();
                    }
                }
                if *state == winit::event::ElementState::Pressed
                    && (!is_mod || self.engine.wants_modifier_keys())
                {
                    // The winit macOS `logical_key` is shifted for punctuation
                    // (`Shift+-` arrives as `Character("_")`), so the
                    // encoder's base codepoint must come from
                    // `key_without_modifiers` (the unshifted `-`). Named keys
                    // keep their logical key so the encoder's named sequences
                    // own the bytes. The shifted character travels in `text`.
                    let key = match logical_key {
                        Key::Named(_) | Key::Dead(_) => logical_key.clone(),
                        Key::Character(_) => event.key_without_modifiers.clone(),
                        Key::Unidentified(_) => logical_key.clone(),
                    };
                    let engine_text = crate::platform::event_text(event, text.as_deref());
                    if let Some((pkey, pmods)) =
                        crate::keyboard::winit_key(&key, self.modifiers, *location)
                    {
                        self.engine.handle_key_event(&pkey, pmods, engine_text);
                    }
                }
            }
            _ => {}
        }
    }

    /// Paste the system clipboard into the terminal engine (no-op when the
    /// clipboard is empty or unavailable).
    pub(crate) fn paste(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        if let Some(text) = clipboard.as_mut().and_then(|cb| cb.get_text().ok()) {
            self.engine.handle_paste(&text);
        }
    }
}

/// Converts a window-space cursor position to surface-local coordinates for a
/// normalized split rect. Pure math (no window/GPU) so it is unit-testable.
pub(crate) fn split_local_cursor(window_size: Vec2, rect: Vec4, pos: Vec2) -> Vec2 {
    pos - Vec2::new(rect.x, rect.y) * window_size
}

/// The overlay scrollbar thumb's left edge in surface coords. The scrollbar
/// is window chrome, so its margin sits at the window/split right edge, not
/// the grid's right edge (the padding is empty; the thumb must not be inset
/// by it).
fn scrollbar_thumb_x(surface_width: f32, thumb_w: f32, scale_factor: f32) -> f32 {
    surface_width - thumb_w - jetfish_gpu::config::SCROLLBAR_MARGIN * scale_factor
}

/// Maps a local pixel to a cell, accounting for the sub-cell scroll shift.
pub(crate) fn viewport_cell_at(local: Vec2, cell_size: Vec2, y_shift: f32) -> U16Vec2 {
    let cell_size = cell_size.max(Vec2::ONE);
    let x = (local.x / cell_size.x).floor().max(0.0) as u16;
    let y = ((local.y - y_shift) / cell_size.y).floor().max(0.0) as u16;
    U16Vec2::new(x, y)
}

/// Trims a copied selection.
///
/// Trailing spaces/tabs per line, trailing blank lines dropped.
pub(crate) fn trim_copy(text: &str) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut out = String::with_capacity(text.len());
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(line.trim_end_matches([' ', '\t']));
    }
    out
}

/// Whether a 1003 motion event forwards.
///
/// Only when the cell changed, so sub-cell jitter doesn't reset double-click
/// tracking.
#[inline]
pub(crate) fn motion_cell_changed(last: Option<U16Vec2>, current: U16Vec2) -> bool {
    last != Some(current)
}

/// Whether a resize changes the cell grid (cols/rows). A pixel-only resize
/// keeps the grid, so the child is not `SIGWINCH`ed and the coalesce must not
/// arm (waiting for a redraw that never arrives spins the loop).
#[inline]
fn resize_changes_grid(old_inner: Vec2, new_inner: Vec2, cell: Vec2) -> bool {
    let cell = cell.max(Vec2::ONE);
    (old_inner / cell).max(Vec2::ONE).floor() != (new_inner / cell).max(Vec2::ONE).floor()
}

/// Whether a cursor-motion event forwards.
///
/// 1003 on every move, 1002 only while a button is held; a text-selection
/// drag never forwards.
#[inline]
const fn should_forward_motion(
    any_motion: bool,
    button_motion: bool,
    left_held: bool,
    selecting: bool,
) -> bool {
    (any_motion || (button_motion && left_held)) && !selecting
}

#[cfg(test)]
#[path = "../tests/surface/mod.rs"]
mod tests;
