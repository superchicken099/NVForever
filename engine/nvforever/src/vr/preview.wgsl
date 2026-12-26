// The desktop window's preview in VR (vr/preview.rs): the left eye's image, its middle cut to
// the window's 16:9 and scaled down, then the interface panel over it.
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;

// The window's aspect (vr/preview.rs WINDOW_SIZE, fixed in VR).
const WINDOW_ASPECT: f32 = 1280.0 / 720.0;

struct Out {
    @builtin(position) position: vec4<f32>,
    // 0..1 across the window, from its top left.
    @location(0) uv: vec2<f32>,
};

@vertex fn vertex(@builtin(vertex_index) index: u32) -> Out {
    let p = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: Out;
    out.position = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(p.x, 1.0 - p.y);
    return out;
}

// The window's point on the eye image: its middle at the window's aspect (preview.rs `eye_crop`).
fn eye_uv(uv: vec2<f32>) -> vec2<f32> {
    let dims = vec2<f32>(textureDimensions(source));
    let eye_aspect = dims.x / max(dims.y, 1.0);
    if WINDOW_ASPECT >= eye_aspect {
        let h = eye_aspect / WINDOW_ASPECT;
        return vec2<f32>(uv.x, 0.5 - h * 0.5 + uv.y * h);
    }
    let w = WINDOW_ASPECT / eye_aspect;
    return vec2<f32>(0.5 - w * 0.5 + uv.x * w, uv.y);
}

// Catmull-Rom's weight at a distance of x (in window pixels): sharp, with small negative lobes.
fn catmull_rom(x: f32) -> f32 {
    let a = abs(x);
    if a < 1.0 {
        return (1.5 * a - 2.5) * a * a + 1.0;
    }
    if a < 2.0 {
        return ((-0.5 * a + 2.5) * a - 4.0) * a + 2.0;
    }
    return 0.0;
}

// The eye image is 1.7 to 2.4 times the window's size (2160 to 3024 px eyes): each window pixel
// is the eye's texels under a Catmull-Rom kernel stretched over its footprint [design, the fork owner
// 2026-12-21: the first filter, four bilinear taps, looked "fuzzy"]. A plain average blurs;
// one bilinear tap shimmers.
@fragment fn eye(in: Out) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(source));
    let at = eye_uv(in.uv) * dims - 0.5;
    // Eye texels per window pixel (1 when the eye is the smaller: then plain bicubic).
    let s = clamp(abs(dpdx(at).x), 1.0, 3.0);
    let r = 2.0 * s;
    let lo = vec2<i32>(floor(at - r)) + 1;
    let hi = vec2<i32>(floor(at + r));
    let top = vec2<i32>(dims) - 1;
    var c = vec3<f32>(0.0);
    var total = 0.0;
    for (var y = lo.y; y <= hi.y; y++) {
        let wy = catmull_rom((f32(y) - at.y) / s);
        for (var x = lo.x; x <= hi.x; x++) {
            let w = catmull_rom((f32(x) - at.x) / s) * wy;
            c += w * textureLoad(source, clamp(vec2<i32>(x, y), vec2<i32>(0), top), 0).rgb;
            total += w;
        }
    }
    return vec4<f32>(max(c / max(total, 1e-4), vec3<f32>(0.0)), 1.0);
}

// The panel, fitted whole into the window (it has the window's own size in VR, so it fills
// it), premultiplied; outside it nothing.
@fragment fn panel(in: Out) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(source));
    let panel_aspect = dims.x / max(dims.y, 1.0);
    var at = in.uv;
    if panel_aspect >= WINDOW_ASPECT {
        let h = WINDOW_ASPECT / panel_aspect;
        at.y = (in.uv.y - (0.5 - h * 0.5)) / h;
    } else {
        let w = panel_aspect / WINDOW_ASPECT;
        at.x = (in.uv.x - (0.5 - w * 0.5)) / w;
    }
    if any(at < vec2<f32>(0.0)) || any(at > vec2<f32>(1.0)) {
        return vec4<f32>(0.0);
    }
    return textureSampleLevel(source, smp, at, 0.0);
}
