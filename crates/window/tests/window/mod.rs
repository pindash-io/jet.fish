// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Shared test stubs for the window module's unit tests, split by concern.

pub(super) use std::sync::{Arc, Mutex};
pub(super) use std::time::Instant;

pub(super) use glam::{U16Vec2, UVec2, Vec2, Vec4};

use jetfish_geometry::ScrollAnchor;

pub(super) use super::{SplitDirection, Tab, Window};
pub(super) use super::{focus_after_remove, focused_window_index, ime_cursor_area};
pub(super) use crate::RenderConfig;
pub(super) use crate::utils::rect::{rect_contains, union_rect};
pub(super) use crate::{SharedConfig, TerminalSurface};
pub(super) use jetfish_engine::{Engine, Geometry, Input, Lifecycle, Selection};

mod focus;
mod geometry;
mod ime;
mod poll;
mod scroll;
mod split;
mod tabs;

/// A `TextEngine` that does nothing.
///
/// Enough to construct a `TerminalSurface` for layout/focus tests without a
/// GPU or PTY.
pub(super) struct DummyEngine;
crate::stub_rendering!(DummyEngine, 14.0);

impl Input for DummyEngine {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
}

impl Geometry for DummyEngine {
    fn full_height(&self) -> f32 {
        1000.0
    }
}

impl Lifecycle for DummyEngine {}

impl Selection for DummyEngine {}

pub(super) fn surface() -> TerminalSurface {
    let shared = SharedConfig {
        scale_factor: 2.0,
        render: RenderConfig::default(),
        scroll_anchor: ScrollAnchor::Bottom,
    };
    TerminalSurface::new(Box::new(DummyEngine) as Engine, &shared)
}

/// An engine that records `set_activated` calls (for split-focus
/// assertions). Shared across the surfaces of one test tab, so the recording
/// order follows `update_focus_flags`' iteration order.
pub(super) struct ActivatedRecorder {
    calls: Arc<Mutex<Vec<bool>>>,
}
crate::stub_rendering!(ActivatedRecorder, 14.0);

impl Input for ActivatedRecorder {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
    fn set_activated(&mut self, activated: bool) {
        self.calls.lock().unwrap().push(activated);
    }
}

impl Geometry for ActivatedRecorder {
    fn full_height(&self) -> f32 {
        1000.0
    }
}

impl Lifecycle for ActivatedRecorder {}

impl Selection for ActivatedRecorder {}

pub(super) fn activated_surface(calls: Arc<Mutex<Vec<bool>>>) -> TerminalSurface {
    let shared = SharedConfig {
        scale_factor: 2.0,
        render: RenderConfig::default(),
        scroll_anchor: ScrollAnchor::Bottom,
    };
    TerminalSurface::new(Box::new(ActivatedRecorder { calls }) as Engine, &shared)
}

impl Window {
    pub(super) fn with_tabs(tabs: Vec<Tab>) -> Self {
        Self {
            id: winit::window::WindowId::from_raw(0),
            window: None,
            surface: None,
            config: None,
            msaa_tex: None,
            shared_pipeline: None,
            tabs,
            active_tab: 0,
            scale_factor: 1.0,
            scroll_owner: None,
            cursor_pos: None,
            last_ime_cell: None,
            ime_enabled: false,
            redraw_queued: std::cell::Cell::new(false),
            redraw_queued_at: std::cell::Cell::new(None),
            surface_size: UVec2::ZERO,
            resize: crate::platform::LiveResize::default(),
            is_occluded: false,
            is_focused: true,
        }
    }
}

/// An engine that records `resize` calls (for relayout assertions).
pub(super) struct RecordingEngine {
    resizes: Arc<Mutex<Vec<Vec2>>>,
}

crate::stub_rendering!(RecordingEngine, 14.0);

impl Input for RecordingEngine {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
}

impl Geometry for RecordingEngine {
    fn resize(&mut self, size: Vec2) {
        self.resizes.lock().unwrap().push(size);
    }
}

impl Lifecycle for RecordingEngine {}

impl Selection for RecordingEngine {}

pub(super) fn recording_surface(resizes: Arc<Mutex<Vec<Vec2>>>) -> TerminalSurface {
    let shared = SharedConfig {
        scale_factor: 2.0,
        render: RenderConfig::default(),
        scroll_anchor: ScrollAnchor::Bottom,
    };
    TerminalSurface::new(Box::new(RecordingEngine { resizes }) as Engine, &shared)
}

/// An engine whose `poll` advances its layout generation by a caller-controlled
/// amount: the observable half of the wake-before-redraw fix.
pub(super) struct PollingEngine {
    polls: Arc<Mutex<usize>>,
    generation: Arc<Mutex<u64>>,
    advance: u64,
}

crate::stub_rendering!(PollingEngine, 14.0);

impl Input for PollingEngine {
    type Keyboard = vtty::Modifiers;
    type Event = vtty::Key;
}

impl Geometry for PollingEngine {}

impl Lifecycle for PollingEngine {
    fn poll(&mut self) -> Result<bool, jetfish_protocol::Error> {
        *self.polls.lock().unwrap() += 1;
        *self.generation.lock().unwrap() += self.advance;
        Ok(self.advance > 0)
    }

    fn layout_generation(&self) -> u64 {
        *self.generation.lock().unwrap()
    }
}

impl Selection for PollingEngine {}

pub(super) fn polling_surface(
    polls: Arc<Mutex<usize>>,
    generation: Arc<Mutex<u64>>,
    advance: u64,
) -> TerminalSurface {
    let shared = SharedConfig {
        scale_factor: 2.0,
        render: RenderConfig::default(),
        scroll_anchor: ScrollAnchor::Bottom,
    };
    TerminalSurface::new(
        Box::new(PollingEngine {
            polls,
            generation,
            advance,
        }) as Engine,
        &shared,
    )
}

pub(super) fn set_config(w: &mut Window, width: u32, height: u32) {
    w.config = Some(wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: wgpu::TextureFormat::Bgra8Unorm,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width,
        height,
        present_mode: wgpu::PresentMode::Fifo,
        alpha_mode: wgpu::CompositeAlphaMode::Opaque,
        desired_maximum_frame_latency: 2,
        view_formats: vec![],
    });
}
