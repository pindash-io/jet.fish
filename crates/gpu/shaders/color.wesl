// Gamma-corrected and contrast-enhanced alpha for subpixel text.
// `render_mode` 0 uses luminance-corrected alpha; any other mode uses the
// contrast/enhancement curve.

const REC601: vec3f = vec3f(0.30, 0.59, 0.11);
const REC709: vec3f = vec3f(0.2126, 0.7152, 0.0722);

// sRGB ↔ linear transfer.
fn linearize(v: f32) -> f32 {
    return select(
        pow((v + 0.055) / 1.055, 2.4),
        v / 12.92,
        v <= 0.04045,
    );
}

fn unlinearize(v: f32) -> f32 {
    return select(
        pow(v, 1.0 / 2.4) * 1.055 - 0.055,
        v * 12.92,
        v <= 0.0031308,
    );
}

fn linearize_rgb(v: vec3f) -> vec3f {
    return vec3f(linearize(v.x), linearize(v.y), linearize(v.z));
}

public fn correct_alpha(a: f32, fg: vec3f, bg: vec3f) -> f32 {
    // Blend in linear luminance, then map back to the encoded alpha.
    let fg_l = dot(linearize_rgb(fg), REC709);
    let bg_l = dot(linearize_rgb(bg), REC709);
    if abs(fg_l - bg_l) < 0.001 {
        return a;
    }
    let blend_l = linearize(
        unlinearize(fg_l) * a + unlinearize(bg_l) * (1.0 - a),
    );
    return clamp((blend_l - bg_l) / (fg_l - bg_l), 0.0, 1.0);
}

fn brightness(c: vec3f) -> f32 {
    return dot(c, REC601);
}

fn contrast(ec: f32, c: vec3f) -> f32 {
    return ec * saturate(4.0 * (0.75 - brightness(c)));
}

fn enhance(a: f32, k: f32) -> f32 {
    return a * (k + 1.0) / (a * k + 1.0);
}

public fn enhance_alpha(sample: f32, color: vec3f, ec_factor: f32, g: vec4f) -> f32 {
    let ec = contrast(ec_factor, color);
    let a = enhance(sample, ec);
    let b = brightness(color);
    let adj = g.x * b + g.y;
    return a + a * (1.0 - a) * (adj * a + (g.z * b + g.w));
}
