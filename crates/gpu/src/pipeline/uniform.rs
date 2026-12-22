// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Per-surface view and window-level globals uniforms.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec4};

use super::create_buffer;

/// The per-surface placement, holding the local-to-clip
/// matrix and the viewport.
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct ViewUniform {
    /// The local-to-clip transform. Identity today, kept for a per-surface
    /// origin or zoom offset.
    pub matrix: Mat4,
    /// The surface viewport, `origin_x`, `origin_y`, width and
    /// height in physical px.
    pub viewport: Vec4,
}

impl ViewUniform {
    /// Builds the view uniform for a surface of `surface_size`, translated by
    /// the scroll `y_shift` (the grid stays unshifted in the vertex data).
    #[must_use]
    pub fn new(surface_size: Vec2, y_shift: f32) -> Self {
        let matrix = Mat4::from_translation(glam::Vec3::new(0.0, y_shift, 0.0));
        let viewport = Vec4::new(0.0, 0.0, surface_size.x, surface_size.y);
        Self { matrix, viewport }
    }
}

/// The per-surface globals uniform, mirrored by the WGSL shader.
#[repr(C)]
#[derive(Copy, Clone, Default, Pod, Zeroable)]
pub struct GlobalsUniform {
    /// The debug flag for shader diagnostics.
    pub debug: u32,
    /// The render mode, 0 masked, 1 `corrected_mask`.
    pub mode: u32,
    /// The padding to a 16-byte boundary.
    pub _pad: [f32; 2],
    /// The padding to a 32-byte boundary.
    pub _pad2: [f32; 4],
}

/// Creates the window-level globals uniform buffer from a [`GlobalsUniform`].
#[must_use]
pub fn create_globals_buf(device: &wgpu::Device, globals: &GlobalsUniform) -> wgpu::Buffer {
    create_buffer(
        device,
        "globals",
        bytemuck::bytes_of(globals),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    )
}

/// Creates a per-surface view uniform buffer.
#[must_use]
pub fn create_view_buf(device: &wgpu::Device, view: &ViewUniform) -> wgpu::Buffer {
    create_buffer(
        device,
        "view",
        bytemuck::bytes_of(view),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    )
}
