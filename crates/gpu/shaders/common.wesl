// Shared by all three pipelines: the view uniform, the fragment output, and
// the quad transforms. Vertex inputs and bind groups stay per-pipeline.

struct View {
    screen_size: vec2f,
    scale: f32,
    scroll_offset: f32,
    render_mode: u32,
    bg: vec4f,
    gamma: vec4f,
}

struct FragmentOutput {
    @location(0) color: vec4f,
}

// Unit quad corner (triangle strip: 0=TL, 1=BL, 2=TR, 3=BR).
public fn quad_corner(idx: u32) -> vec2f {
    return vec2f(
        f32(idx == 2u || idx == 3u),
        f32(idx == 1u || idx == 3u),
    );
}

// A quad corner in logical px → NDC. y is flipped (bottom-up terminal) and
// scroll_offset pans it in device px.
public fn quad_ndc(pos: vec2f, size: vec2f, corner: vec2f, view: View) -> vec2f {
    let scaled = (pos + corner * size) * view.scale;
    let y = scaled.y - view.scroll_offset;
    return vec2f(
        (scaled.x / view.screen_size.x) * 2.0 - 1.0,
        1.0 - (y / view.screen_size.y) * 2.0,
    );
}

// Packed x | y << 14 and w | h << 16 → the quad corner's UV in [0, 1].
public fn packed_uv(uv_packed: u32, size_packed: u32, corner: vec2f, tex_size: vec2f) -> vec2f {
    let origin = vec2f(f32(uv_packed & 0x3FFFu), f32((uv_packed >> 14u) & 0x3FFFu));
    let size = vec2f(f32(size_packed & 0xFFFFu), f32(size_packed >> 16u));
    return (origin + corner * size) / tex_size;
}

// The 3-bit kind in uv_packed's top bits.
public fn packed_kind(uv_packed: u32) -> u32 {
    return uv_packed >> 29u;
}
