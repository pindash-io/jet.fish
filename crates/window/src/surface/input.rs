// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Pointer, touch and modifier input state.

use std::time::Instant;

use glam::{U16Vec2, Vec2};
use jetfish_engine::CellPoint;
use winit::keyboard::ModifiersState;

use super::*;

/// The pointer/touch/modifier input state.
pub(crate) struct InputState {
    pub(crate) cursor: Vec2,
    pub(crate) touch_start: Option<Vec2>,
    pub(crate) touch_last_y: f32,
    pub(crate) touch_scrolled: bool,
    pub(crate) modifiers: ModifiersState,
    pub(crate) left_held: bool,
    pub(crate) last_click: Option<(Instant, CellPoint, u8)>,
    pub(crate) last_motion_cell: Option<U16Vec2>,
}

impl InputState {
    pub(crate) fn new() -> Self {
        Self {
            cursor: Vec2::ZERO,
            touch_start: None,
            touch_last_y: 0.0,
            touch_scrolled: false,
            modifiers: ModifiersState::default(),
            left_held: false,
            last_click: None,
            last_motion_cell: None,
        }
    }
}

impl TerminalSurface {
    pub(crate) fn forward_mouse_at(
        &mut self,
        button: crate::MouseButton,
        pressed: bool,
        wx: f32,
        wy: f32,
    ) {
        // Suppress mouse tracking during a live resize.
        if jetfish_globals::Phase::is_resizing() {
            return;
        }
        // Motion maps to the sub-cell so a drag ends at a wide glyph's trailing
        // cell; presses keep the lead cell.
        let motion =
            matches!(button, crate::MouseButton::Motion | crate::MouseButton::MotionNoButton);
        let cell = if motion { self.mouse_cell_sub(wx, wy) } else { self.mouse_cell(wx, wy) };
        self.engine.handle_mouse(button, cell.x, cell.y, pressed);
    }

    /// Returns the dominant wheel button for a wheel delta.
    pub(crate) fn wheel_button(dx: f32, dy: f32) -> Option<crate::MouseButton> {
        let horizontal = dx.abs() > dy.abs();
        match (horizontal, dx, dy) {
            (true, x, _) if x > 0.0 => Some(crate::MouseButton::WheelLeft),
            (true, x, _) if x < 0.0 => Some(crate::MouseButton::WheelRight),
            (_, _, y) if y > 0.0 => Some(crate::MouseButton::WheelUp),
            (_, _, y) if y < 0.0 => Some(crate::MouseButton::WheelDown),
            _ => None,
        }
    }

    /// Accumulates vertical wheel travel, forwarding one event per full line.
    pub(crate) fn accumulate_wheel(&mut self, lines: f32, cx: f32, cy: f32) {
        self.scroll.wheel_accum += lines;
        let whole = self.scroll.wheel_accum.trunc();
        if whole.abs() < 1.0 {
            return;
        }
        self.scroll.wheel_accum -= whole;
        let b =
            if whole > 0.0 { crate::MouseButton::WheelUp } else { crate::MouseButton::WheelDown };
        for _ in 0..(whole.abs() as u32) {
            self.forward_mouse_at(b, true, cx, cy);
        }
    }

    /// Routes a wheel delta: horizontal forwards one event, vertical
    /// accumulates.
    fn handle_wheel_delta(&mut self, dx: f32, dy: f32, vertical_lines: f32, cx: f32, cy: f32) {
        if dx.abs() > dy.abs() {
            if let Some(b) = Self::wheel_button(dx, 0.0) {
                self.forward_mouse_at(b, true, cx, cy);
            }
        } else {
            self.accumulate_wheel(vertical_lines, cx, cy);
        }
    }

    /// Forwards a mouse event to the terminal engine, a no-op for non-mouse
    /// events. Shift overrides tracking for the left button.
    pub(crate) fn forward_mouse(&mut self, ev: &winit::event::WindowEvent) {
        let cx = self.input.cursor.x;
        let cy = self.input.cursor.y;
        match ev {
            winit::event::WindowEvent::PointerButton { state, button, .. } => {
                let b = match button {
                    winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left) => {
                        crate::MouseButton::Left
                    }
                    winit::event::ButtonSource::Mouse(winit::event::MouseButton::Right) => {
                        crate::MouseButton::Right
                    }
                    winit::event::ButtonSource::Mouse(winit::event::MouseButton::Middle) => {
                        crate::MouseButton::Middle
                    }
                    _ => return,
                };
                let pressed = *state == winit::event::ElementState::Pressed;
                if b == crate::MouseButton::Left {
                    self.input.left_held = pressed;
                    if self.input.modifiers.contains(ModifiersState::SHIFT) {
                        return;
                    }
                }
                self.forward_mouse_at(b, pressed, cx, cy);
                // Pin the motion dedupe to the click cell.
                self.input.last_motion_cell = Some(self.mouse_cell(cx, cy));
            }
            winit::event::WindowEvent::MouseWheel { delta, .. } => match *delta {
                winit::event::MouseScrollDelta::LineDelta(x, y) => {
                    self.handle_wheel_delta(x, y, y, cx, cy);
                }
                winit::event::MouseScrollDelta::PixelDelta(p) => {
                    let cell_h = self.engine.cell_size().y.max(1.0);
                    self.handle_wheel_delta(p.x as f32, p.y as f32, p.y as f32 / cell_h, cx, cy);
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Synthesizes mouse events from a touch gesture. Tap = click, drag = scroll.
    pub(crate) fn forward_touch(&mut self, phase: winit::event::TouchPhase, x: f32, y: f32) {
        let pos = Vec2::new(x, y);
        self.input.cursor = pos;
        match phase {
            winit::event::TouchPhase::Started => {
                self.input.touch_start = Some(pos);
                self.input.touch_last_y = y;
                self.input.touch_scrolled = false;
                // Press now; a matching release makes it a tap.
                self.forward_mouse_at(crate::MouseButton::Left, true, x, y);
            }
            winit::event::TouchPhase::Moved => {
                let dy = y - self.input.touch_last_y;
                self.input.touch_last_y = y;
                // Promote to a scroll once the finger travels far enough.
                let scrolling = self.input.touch_scrolled
                    || self
                        .input
                        .touch_start
                        .is_some_and(|start| pos.distance(start) >= TOUCH_DRAG_THRESHOLD_PX);
                self.input.touch_scrolled = scrolling;
                if scrolling {
                    // Finger up reveals older content, matching the trackpad's
                    // natural direction.
                    let amount = -dy * TOUCH_SCROLL_FACTOR;
                    let button = if dy > 0.0 {
                        crate::MouseButton::WheelDown
                    } else {
                        crate::MouseButton::WheelUp
                    };
                    // Forward wheel so a sub-view scrolls instead of the whole
                    // grid.
                    self.forward_mouse_at(button, true, x, y);
                    self.apply_scroll(amount);
                } else {
                    self.forward_mouse_at(crate::MouseButton::Motion, true, x, y);
                }
            }
            winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => {
                self.forward_mouse_at(crate::MouseButton::Left, false, x, y);
                self.input.touch_start = None;
                self.input.touch_scrolled = false;
            }
        }
    }

    /// Handles a surface-local event; window-level events are handled by
    /// [`crate::window::Window`].
    pub(crate) fn handle_event(
        &mut self,
        ev: &winit::event::WindowEvent,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        self.forward_mouse(ev);
        match ev {
            winit::event::WindowEvent::MouseWheel { .. } => self.handle_scroll(ev),
            winit::event::WindowEvent::Moved(_) => {
                self.resize.last_move = Timer::now();
            }
            winit::event::WindowEvent::ModifiersChanged(mods) => {
                self.input.modifiers = mods.state();
                log::info!(target: "mods", "state={:?}", self.input.modifiers,);
                self.update_hover_hyperlink();
            }
            winit::event::WindowEvent::Focused(focused) => {
                // `DEC 1004`: notify the child of focus.
                self.engine.report_focus(*focused);
            }
            winit::event::WindowEvent::ThemeChanged(theme) => {
                // `DEC 2031`: notify the child of the OS appearance.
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
            } => self.handle_press(button),
            winit::event::WindowEvent::PointerButton {
                state: winit::event::ElementState::Released,
                button,
                ..
            } => self.handle_release(button, clipboard),
            winit::event::WindowEvent::PointerMoved { position, .. } => {
                self.input.cursor = Vec2::new(position.x as f32, position.y as f32);
                self.update_hover_hyperlink();
                // `DEC 1003`/`DEC 1002`: forward motion; dedupe by cell.
                let any_motion = self.engine.mouse_any_motion();
                let button_motion = self.engine.mouse_button_motion();
                if should_forward_motion(
                    any_motion,
                    button_motion,
                    self.input.left_held,
                    self.selection.selecting,
                ) {
                    let cell = self.mouse_cell_sub(self.input.cursor.x, self.input.cursor.y);
                    if motion_cell_changed(self.input.last_motion_cell, cell) {
                        self.input.last_motion_cell = Some(cell);
                        let b = if self.input.left_held {
                            crate::MouseButton::Motion
                        } else {
                            crate::MouseButton::MotionNoButton
                        };
                        self.forward_mouse_at(b, true, self.input.cursor.x, self.input.cursor.y);
                    }
                }
                if self.scroll.drag {
                    let cy = self.surface_cursor(self.input.cursor.x, self.input.cursor.y).y;
                    // Convert the thumb top from surface to grid coords.
                    let thumb_top = cy - self.scroll.drag_offset - self.pad().y;
                    self.scroll.target = self.scroll_from_thumb_top(thumb_top);
                    self.scroll.activity = Timer::now();
                    self.scroll.dirty = true;
                    self.request_redraw();
                }
                // `Option+drag`: turn the pending press into a rectangle
                // selection past the threshold.
                if let Some(anchor) = self.selection.alt_drag_anchor
                    && self.input.left_held
                    && self.link_modifier_pressed()
                {
                    let moved = (self.input.cursor - self.selection.alt_press_pos).length();
                    if moved > MOUSE_DRAG_THRESHOLD_PX {
                        self.selection.alt_drag_anchor = None;
                        self.start_cell_selection(anchor, true);
                    }
                }
                // Plain left-press: start the cell selection past the
                // threshold.
                if let Some(anchor) = self.selection.pending_cell_anchor
                    && self.input.left_held
                {
                    let moved = (self.input.cursor - self.selection.cell_press_pos).length();
                    if moved > MOUSE_DRAG_THRESHOLD_PX {
                        self.selection.pending_cell_anchor = None;
                        self.start_cell_selection(anchor, false);
                    }
                }
                // Extend an in-progress cell selection; word/line selections
                // are sticky.
                if self.selection.selecting && self.selection.mode == SelectionMode::Cell {
                    let cx = self.input.cursor.x;
                    let cy = self.input.cursor.y;
                    // The drag active edge's local x.
                    self.selection.drag_active_x = self.local_cursor(cx, cy).x;
                    let mut cell = self.active_cell_at_viewport(cx, cy);
                    // Clamp to the visible grid.
                    let rows = self.engine.rows().max(1) as u16;
                    cell.y = cell.y.min(rows - 1);
                    let abs = self.engine.viewport_start_line(self.scroll.y) + cell.y as usize;
                    let point = CellPoint { col: cell.x, line: abs };
                    if self.selection.active != Some(point) {
                        self.selection.active = Some(point);
                        self.overlay_dirty = true;
                        self.request_redraw();
                    }
                }
            }
            // Forward key presses to engine, terminal PTY
            winit::event::WindowEvent::KeyboardInput {
                event: event @ winit::event::KeyEvent { logical_key, text, state, location, .. },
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
                // Any key press restarts the cursor blink.
                if *state == winit::event::ElementState::Pressed {
                    self.engine.reset_cursor_blink();
                    // Typing brings the input line back into view, only when
                    // scrolled out.
                    if !is_mod {
                        self.scroll_to_input_if_offscreen();
                    }
                }
                if *state == winit::event::ElementState::Pressed
                    && (!is_mod || self.engine.wants_modifier_keys())
                {
                    // The encoder's base codepoint comes from
                    // `key_without_modifiers`.
                    let key = match logical_key {
                        Key::Named(_) | Key::Dead(_) => logical_key.clone(),
                        Key::Character(_) => event.key_without_modifiers.clone(),
                        Key::Unidentified(_) => logical_key.clone(),
                    };
                    let engine_text = crate::platform::event_text(event, text.as_deref());
                    if let Some((pkey, pmods)) =
                        crate::keyboard::winit_key(&key, self.input.modifiers, *location)
                    {
                        self.engine.handle_key_event(&pkey, pmods, engine_text);
                    }
                }
            }
            _ => {}
        }
    }

    /// Starts a cell selection at the pointer, past the drag threshold.
    fn start_cell_selection(&mut self, anchor: CellPoint, rectangle: bool) {
        let cell = self.active_cell_at_viewport(self.input.cursor.x, self.input.cursor.y);
        let abs = self.engine.viewport_start_line(self.scroll.y) + cell.y as usize;
        self.selection.anchor = Some(anchor);
        self.selection.active = Some(CellPoint { col: cell.x, line: abs });
        self.selection.rectangle = rectangle;
        self.selection.mode = SelectionMode::Cell;
        self.selection.selecting = true;
        self.overlay_dirty = true;
        self.request_redraw();
    }

    /// Handles a left-press: starts a scrollbar drag, then tracks the click,
    /// link click, rectangle selection, or single/double/triple click.
    pub(crate) fn handle_press(&mut self, button: &winit::event::ButtonSource) {
        let winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left) = button else {
            return;
        };
        if let Some(thumb) = self.scrollbar().last() {
            let c = self.surface_cursor(self.input.cursor.x, self.input.cursor.y);
            let thumb_min = thumb.pos();
            let thumb_max = thumb_min + thumb.size();
            let over_thumb = c.cmpge(thumb_min).all() && c.cmple(thumb_max).all();
            if over_thumb {
                self.scroll.drag = true;
                self.scroll.drag_offset = c.y - thumb.pos().y;
            }
        }
        // A left-press starts a selection without mouse tracking, or with
        // Shift.
        let local_gesture = !self.scroll.drag
            && (!self.engine.mouse_tracking()
                || self.input.modifiers.contains(ModifiersState::SHIFT));
        if !local_gesture {
            // Clear any prior selection when not a local gesture.
            self.selection.reset();
        }
        log::info!(target:
            "altclick",
            "press local_gesture={} alt={} shift={} tracking={} cursor=({:.1},{:.1})",
            local_gesture,
            self.link_modifier_pressed(),
            self.input.modifiers.contains(ModifiersState::SHIFT),
            self.engine.mouse_tracking(),
            self.input.cursor.x,
            self.input.cursor.y,
        );
        if !local_gesture {
            self.selection.alt_drag_anchor = None;
            return;
        }
        // `Option+press` is a link click, or a rectangle selection past the
        // threshold.
        if self.link_modifier_pressed() {
            let cx = self.input.cursor.x;
            let cy = self.input.cursor.y;
            let cell = self.cell_at_viewport(cx, cy);
            let abs = self.engine.viewport_start_line(self.scroll.y) + cell.y as usize;
            self.selection.alt_drag_anchor = Some(CellPoint { col: cell.x, line: abs });
            self.selection.alt_press_pos = Vec2::new(cx, cy);
            self.selection.pending_cell_anchor = None;
            return;
        }
        self.selection.alt_drag_anchor = None;
        self.track_click();
    }

    /// Counts the click and starts the matching selection: triple = line,
    /// double = word, single = pending cell.
    pub(crate) fn track_click(&mut self) {
        let cursor = self.input.cursor;
        let cell = self.cell_at_viewport(cursor.x, cursor.y);
        let point = CellPoint {
            col: cell.x,
            line: self.engine.viewport_start_line(self.scroll.y) + cell.y as usize,
        };
        let now = Instant::now();
        let clicks = match self.input.last_click {
            Some((t, CellPoint { col: c, line: l }, n))
                if t.elapsed().as_millis() < 400 && (c, l) == (point.col, point.line) =>
            {
                n + 1
            }
            _ => 1,
        };
        self.input.last_click = Some((now, point, clicks));
        match clicks {
            // Triple-click: the whole logical line, including soft-wrapped
            // continuations.
            3.. => {
                let (start, end) = self.engine.semantic_line_bounds(point.line);
                self.selection.anchor = Some(CellPoint { col: 0, line: start });
                self.selection.active =
                    Some(CellPoint { col: u16::MAX, line: end.saturating_sub(1) });
                self.selection.rectangle = false;
                self.selection.kind = SelectionKind::Row;
                self.selection.mode = SelectionMode::Line;
                self.selection.selecting = true;
                self.selection.pending_cell_anchor = None;
            }
            // Double-click: the whole word.
            2 if let Some((left, right)) =
                self.engine.semantic_word_bounds(point.col, point.line) =>
            {
                self.selection.anchor = Some(CellPoint { col: left, line: point.line });
                self.selection.active = Some(CellPoint { col: right, line: point.line });
                self.selection.rectangle = false;
                self.selection.kind = SelectionKind::Text;
                self.selection.mode = SelectionMode::Word;
                self.selection.selecting = true;
                self.selection.pending_cell_anchor = None;
            }
            // Single click: start the selection once the cursor drags past
            // the threshold.
            _ => {
                self.selection.anchor = None;
                self.selection.active = None;
                self.selection.rectangle = false;
                self.selection.mode = SelectionMode::Cell;
                self.selection.selecting = false;
                self.selection.pending_cell_anchor = Some(point);
                self.selection.cell_press_pos = cursor;
                // The drag anchor's local x.
                self.selection.drag_anchor_x = self.local_cursor(cursor.x, cursor.y).x;
            }
        }
        self.overlay_dirty = true;
    }

    /// Handles a left-release: opens an `Option+click` link, then finalizes
    /// or clears the selection.
    pub(crate) fn handle_release(
        &mut self,
        button: &winit::event::ButtonSource,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        let winit::event::ButtonSource::Mouse(winit::event::MouseButton::Left) = button else {
            return;
        };
        let cursor = self.input.cursor;
        // A stationary `Option+press` opens the hovered hyperlink.
        let alt_click = self.selection.alt_drag_anchor.take().is_some() && !self.scroll.drag;
        log::info!(target:
            "altclick",
            "release alt_click={} alt={} scrollbar_drag={} cursor=({:.1},{:.1})",
            alt_click,
            self.link_modifier_pressed(),
            self.scroll.drag,
            cursor.x,
            cursor.y,
        );
        if alt_click {
            let local = self.local_cursor(cursor.x, cursor.y);
            if let Some((url, _)) = self.engine.hyperlink_at(local.x, local.y, self.scroll.y) {
                log::info!(target: "altclick", "open url={url}");
                if let Err(e) = open::that(&url) {
                    log::error!(target: "altclick", "failed to open {url}: {e}");
                }
            }
        }
        self.scroll.drag = false;
        // The selection stays visible but is no longer extended.
        self.selection.selecting = false;
        if self.selection.pending_cell_anchor.take().is_some() {
            // A stationary plain click clears any previous highlight.
            self.selection.anchor = None;
            self.selection.active = None;
            self.selection.rectangle = false;
            self.selection.mode = SelectionMode::Cell;
            self.overlay_dirty = true;
            self.request_redraw();
            return;
        }
        if !alt_click {
            // Copy the selection, keeping the highlight visible.
            self.copy_selection(clipboard);
        }
    }

    /// Pastes the system clipboard into the terminal engine, a no-op when
    /// the clipboard is empty or unavailable.
    pub(crate) fn paste(&mut self, clipboard: &mut Option<arboard::Clipboard>) {
        let Some(text) = clipboard.as_mut().and_then(|cb| cb.get_text().ok()) else {
            return;
        };
        self.engine.handle_paste(&text);
    }
}
