// Copyright © Fangdun Tsai <fundon@pindash.io>
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Glyph, image, and selection vertex upload plus clipping.

use super::*;

/// Offsets a quad into surface coords and y-clips it to the padded grid,
/// returning `false` when it is fully outside.
fn offset_and_clip(
    pos: &mut Vec2,
    size: &mut Vec2,
    vscale: f32,
    pad: Vec2,
    inner_top: f32,
    inner_bottom: f32,
) -> bool {
    offset_quad(pos, size, vscale, pad);
    let top = pos.y;
    let bottom = top + size.y;
    if bottom <= inner_top || top >= inner_bottom {
        return false;
    }
    if bottom > inner_bottom {
        size.y -= bottom - inner_bottom;
    }
    if top < inner_top {
        size.y -= inner_top - top;
        pos.y = inner_top;
    }
    true
}

/// Counter-shifts the overlay UI by the content's `y_shift`.
///
/// The view matrix translates every vertex by `y_shift` so the text scrolls
/// sub-cell, but the overlay (scrollbar, split lines) must stay fixed. The
/// UI is placed in final surface coords, so subtract the shift the matrix
/// will re-apply.
pub(crate) fn counter_shift_ui(ui: &mut [Primitive], y_shift: f32) {
    if y_shift == 0.0 {
        return;
    }
    for g in ui {
        let mut pos = g.pos();
        pos.y -= y_shift;
        g.set_pos(pos);
    }
}

impl SurfaceRender {
    /// Uploads the glyph, image, selection, and UI vertices for the frame.
    #[fastrace::trace]
    #[cfg_attr(feature = "hotpath", hotpath::measure)]
    pub fn update_glyphs(
        &mut self,
        gpu: &mut GpuState,
        id: u64,
        scale_factor: f32,
        glyphs: &Arc<Vec<Primitive>>,
        atlas_pixmaps: &[Arc<Pixmap>],
        images: &[ImageQuad],
        frame: GlyphFrame,
        selection: Vec<Primitive>,
        ui: Vec<Primitive>,
    ) {
        let GlyphFrame {
            scroll_y,
            atlas_gen,
            cell_h,
            viewport_cropped,
            is_alt,
            anchor,
            content_overflows,
            post_tui,
            padding,
            inner,
        } = frame;
        // Any update_glyphs call rewrites the vertex buffers, or the atlas textures,
        // so the next frame must draw them.
        self.needs_render = true;

        let page_max = glyphs.iter().map(Primitive::page).max().unwrap_or_default();

        // Auto-scroll: shift so an overflowing buffer's bottom is visible, and in
        // bottom-up mode always; top-down adds the sub-cell remainder.
        let y_shift: f32 = match (glyphs.is_empty(), post_tui) {
            (true, _) => 0.0,
            (false, true) => post_tui_shift(inner.y, cell_h, content_overflows),
            (false, false) => compute_y_shift(YShift {
                text_bottom: glyph_max_bottom(glyphs),
                viewport_h: inner.y,
                cell_h,
                scroll_y,
                viewport_cropped,
                anchor,
                content_overflows,
            }),
        };
        self.last_y_shift = y_shift;
        log::info!(target:
            "yshift",
            "y_shift={y_shift} scroll_y={scroll_y} cell_h={cell_h} inner_y={} grid_h={} post_tui={post_tui} overflow={content_overflows} anchor={:?}",
            inner.y,
            snapped_grid_h(inner.y, cell_h),
            anchor,
        );
        // The glyph positions are physical px; the padding is logical:
        // scale it before offsetting.
        let pad = padding * scale_factor;
        self.last_pad = pad;

        // The ALT screen is a fixed grid and stretches to fill `inner` exactly;
        // the MAIN screen keeps fractional scroll, so it stays unstretched.
        let vscale = grid_vscale(
            is_alt,
            inner.y,
            cell_h,
            matches!(anchor, ScrollAnchor::Top),
            scroll_y >= cell_h,
        );
        self.last_vscale = vscale;

        // Selection tint draws between the page-0 solids and the text, in its
        // own buffer, so a drag re-uploads only the selection rects.
        self.build_selection(gpu, &selection, pad, vscale);

        // Damage-track the glyph pipeline: when the glyphs, the view transform,
        // the atlas page count and the UI overlay are all unchanged, the
        // clipped/sorted/built vertices are still correct in the scratch
        // buffers, so the whole clip `→` sort `→` build pass is skipped.
        let clip_hit = self
            .clip_cache
            .as_ref()
            .is_some_and(|c| c.matches(glyphs, y_shift, vscale, pad, inner, &ui));

        if !clip_hit {
            // Glyphs arrive in grid coords: offset into surface coords and clip to
            // the padded grid, so the partial bottom row cannot spill into it.
            self.clip_glyphs(glyphs.as_slice(), y_shift, pad, vscale, inner);
            let visible = &mut self.visible_scratch;

            // The UI overlay uses viewport coords and a synthetic last page drawn
            // over the text; it never samples the atlas, so it reuses that bind group.
            if !ui.is_empty() {
                let ui_page = page_max.saturating_add(1);
                let mut shifted_ui = ui.clone();
                for g in &mut shifted_ui {
                    g.set_page(ui_page);
                }
                counter_shift_ui(&mut shifted_ui, y_shift);
                visible.extend(shifted_ui);
            }
        }

        let visible = &self.visible_scratch;

        // Upload terminal images to the image texture and build their vertices
        // into the separate buffer, drawn after the glyphs.
        let mut image_quads = if images.is_empty() {
            self.image_cache = None;
            self.under_image_vertex_count = 0;
            Vec::new()
        } else {
            let hash = ImageQuad::hash_all(images);
            // Under-text images, z < 0 are drawn before the glyph pass; sort
            // them first so the vertex buffer is [under `…`, over `…`].
            self.under_image_vertex_count = images.iter().filter(|i| i.z_index < 0).count() as u32;
            match &self.image_cache {
                Some(cache) if cache.hash == hash => cache.quads.clone(),
                _ => {
                    let mut ordered: Vec<ImageQuad> = images.to_vec();
                    ordered.sort_by_key(|i| i.z_index >= 0);
                    let quads = upload_images(&gpu.queue, &gpu.image_texture, &ordered);
                    self.image_cache = Some(ImageCache { hash, quads: quads.clone() });
                    quads
                }
            }
        };
        // Images arrive in grid coords: offset them like the glyphs so they
        // align with the padded text.
        for g in &mut image_quads {
            offset_quad(&mut g.pos, &mut g.size, vscale, pad);
        }
        build_image_vertices(&image_quads, &mut self.image_vertex_scratch);
        upload_vertex_buffer(
            &gpu.device,
            &gpu.queue,
            id,
            true,
            &self.image_vertex_scratch,
            &mut gpu.image_vertex_buf,
            &mut gpu.image_buf_owner,
        );
        self.image_vertex_count = self.image_vertex_scratch.len() as u32;

        if visible.is_empty() && self.image_vertex_count == 0 {
            // Clear the ranges when there is nothing to draw, or the previous frame's
            // vertices stay live and redraw as an afterimage.
            self.vertex_scratch.path_ranges.clear();
            return;
        }

        // Re-upload the atlas only when new glyphs were rasterized; scrolling
        // within the same layout window reuses them. The atlas is shared
        // across windows, so whichever window observes the generation bump
        // first uploads once and every window binds the same texture.
        {
            let mut atlas = jetfish_globals::lock(&gpu.atlas);
            if atlas_gen != atlas.last_gen {
                let SharedAtlas { texture, bg, scratch, last_gen } = &mut *atlas;
                let atlas_bg = upload_atlas(
                    &gpu.device,
                    &gpu.queue,
                    atlas_pixmaps,
                    &Raster::shared().take_dirty_pages(),
                    texture,
                    &gpu.pipeline.glyph_bgl,
                    &gpu.pipeline.sampler,
                    scratch,
                );
                *bg = atlas_bg;
                *last_gen = atlas_gen;
            }
        }

        if visible.len() > 100_000 {
            let atlas_mem: u64 = jetfish_globals::lock(&gpu.atlas)
                .texture
                .as_ref()
                .map_or(0, |t| u64::from(t.width()) * u64::from(t.height()) * 4);
            let image_mem =
                u64::from(gpu.image_texture.width()) * u64::from(gpu.image_texture.height()) * 4;
            let glyph_buf: u64 = gpu.glyph_vertex_buf.iter().map(|b| b.size()).sum();
            let path_buf: u64 = gpu.path_vertex_buf.iter().map(|b| b.size()).sum();
            log::info!(target:
                "mem",
                "gpu visible={} atlas_mem={} image_atlas={} glyph_buf={} path_buf={}",
                visible.len(),
                atlas_mem,
                image_mem,
                glyph_buf,
                path_buf,
            );
        }
        // Build vertices, shared logic, split path versus glyph. On a clip-cache
        // hit the previous vertices are still correct, so skip it too.
        if !clip_hit {
            build_vertices(visible, &mut self.vertex_scratch);
            self.clip_cache = Some(ClipCache {
                glyphs: Arc::clone(glyphs),
                y_shift,
                vscale,
                pad,
                inner,
                ui: ui.clone(),
            });
        }
        // Upload into the current blink buffer: `render` draws the same one via
        // `blink_state`, so a mid-frame flip cannot read the stale sibling.
        let state = Phase::cursor_blink_on() as usize;
        // The cursor is a path quad, so its blink flips the path buffer's
        // content; the glyphs are unaffected by the blink.
        let path_changed = !clip_hit || state != self.blink_state;
        self.blink_state = state;
        upload_vertex_buffer(
            &gpu.device,
            &gpu.queue,
            id,
            path_changed,
            &self.vertex_scratch.path_vertices,
            &mut gpu.path_vertex_buf[state],
            &mut gpu.path_buf_owner[state],
        );
        // Upload atlas-glyph vertices into the current blink-state buffer.
        upload_vertex_buffer(
            &gpu.device,
            &gpu.queue,
            id,
            !clip_hit,
            &self.vertex_scratch.glyph_vertices,
            &mut gpu.glyph_vertex_buf[state],
            &mut gpu.glyph_buf_owner[state],
        );

        self.shrink_scratch_buffers();
    }

    /// Offsets `glyphs` into surface coords and clips them to the padded
    /// grid, pushing the survivors into the visible scratch.
    pub(super) fn clip_glyphs(
        &mut self,
        glyphs: &[Primitive],
        y_shift: f32,
        pad: Vec2,
        vscale: f32,
        inner: Vec2,
    ) {
        // The viewport in the unshifted (pre-matrix) space: the matrix carries
        // `y_shift`, so the clip subtracts it here.
        let inner_top = pad.y - y_shift;
        let inner_bottom = pad.y + inner.y - y_shift;
        let visible = &mut self.visible_scratch;
        visible.clear();
        // A 0-cell mark follows its base glyph (same `cell_col`, `cells > 0`)
        // for the boundary check: the Khmer vowel signs overhang the row.
        let mut current_base: Option<(u32, f32, f32)> = None;
        for &prim in glyphs {
            let mut g = prim;
            match &mut g {
                Primitive::Glyph(gl) => {
                    let mut pos = gl.pos;
                    let mut size = gl.size;
                    offset_quad(&mut pos, &mut size, vscale, pad);
                    if gl.cells == 0 {
                        // The mark is kept unclipped iff its base is on-screen;
                        // it never clips to its own quad, so the overhanging
                        // vowel signs stay at their natural position.
                        let base_on_screen = current_base.is_some_and(|(col, top, bottom)| {
                            col == gl.cell_col && bottom > inner_top && top < inner_bottom
                        });
                        if base_on_screen {
                            gl.pos = pos;
                            gl.size = size;
                        } else {
                            continue;
                        }
                    } else {
                        let top = pos.y;
                        let bottom = top + size.y;
                        current_base = Some((gl.cell_col, top, bottom));
                        if bottom <= inner_top || top >= inner_bottom {
                            continue;
                        }
                        // Bottom clip, the partial last row.
                        if bottom > inner_bottom {
                            let cut = bottom - inner_bottom;
                            let frac = (size.y - cut) / size.y;
                            size.y -= cut;
                            if gl.atlas_size.y > 0 {
                                gl.atlas_size.y =
                                    (gl.atlas_size.y as f32 * frac).round().max(1.0) as u16;
                            }
                        }
                        // Top clip, defensive.
                        if top < inner_top {
                            let cut = inner_top - top;
                            let frac = (size.y - cut) / size.y;
                            size.y -= cut;
                            if gl.atlas_size.y > 0 {
                                let removed =
                                    (gl.atlas_size.y as f32 * (1.0 - frac)).round() as u16;
                                gl.atlas_pos.y += removed;
                                gl.atlas_size.y =
                                    (gl.atlas_size.y as f32 * frac).round().max(1.0) as u16;
                            }
                            pos.y = inner_top;
                        }
                        gl.pos = pos;
                        gl.size = size;
                    }
                }
                Primitive::Path(p) => {
                    if !offset_and_clip(
                        &mut p.pos,
                        &mut p.size,
                        vscale,
                        pad,
                        inner_top,
                        inner_bottom,
                    ) {
                        continue;
                    }
                }
                Primitive::Image(img) => {
                    if !offset_and_clip(
                        &mut img.pos,
                        &mut img.size,
                        vscale,
                        pad,
                        inner_top,
                        inner_bottom,
                    ) {
                        continue;
                    }
                }
            }
            visible.push(g);
        }
    }

    /// Shrinks the vertex scratch with hysteresis, after [`SHRINK_FRAMES`]
    /// frames with the used length under half capacity.
    fn shrink_scratch_buffers(&mut self) {
        const SHRINK_FRAMES: u32 = 16;
        let path = self.vertex_scratch.path_vertices.len();
        let glyph = self.vertex_scratch.glyph_vertices.len();
        let image = self.image_vertex_scratch.len();
        let visible = self.visible_scratch.len();
        let small = (path * 4 < self.vertex_scratch.path_vertices.capacity())
            && (glyph * 4 < self.vertex_scratch.glyph_vertices.capacity())
            && (image * 4 < self.image_vertex_scratch.capacity())
            && (visible * 4 < self.visible_scratch.capacity());
        if !small {
            self.scratch_shrink_counter = 0;
            return;
        }
        self.scratch_shrink_counter += 1;
        if self.scratch_shrink_counter < SHRINK_FRAMES {
            return;
        }
        self.scratch_shrink_counter = 0;
        self.vertex_scratch.path_vertices.shrink_to_fit();
        self.vertex_scratch.glyph_vertices.shrink_to_fit();
        self.image_vertex_scratch.shrink_to_fit();
        self.visible_scratch.shrink_to_fit();
    }
}
