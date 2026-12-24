// A foveated eye's two pictures as one (vr/fovea.rs `join`): the whole field of view, drawn at
// a low density, enlarged with a Catmull-Rom filter, and the sharp middle laid over it at its
// own place, faded out over the last degrees. Both show the same directions at the same place
// of the eye's image, so nothing has to be moved or bent.
struct Join {
    // The inset's place on the eye's image, pixels: left, top, width, height.
    rect: vec4<f32>,
    // Where the inset is no longer seen: left, top, right, bottom.
    shown: vec4<f32>,
    // How wide the fade inside of that is; the eye image's size.
    fade: vec2<f32>,
    eye: vec2<f32>,
    // Test aid NVF_VR_FOVEA_TINT: the inset's colour is multiplied by rgb while a is 1.
    tint: vec4<f32>,
};

@group(0) @binding(0) var whole: texture_2d<f32>;
@group(0) @binding(1) var inset: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var<uniform> join: Join;

@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

// Catmull-Rom's sixteen texels in nine bilinear taps.
fn catmull_rom(t: texture_2d<f32>, uv: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(t));
    let at = uv * size;
    let mid = floor(at - 0.5) + 0.5;
    let f = at - mid;
    let w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    let w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    let w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    let w3 = f * f * (-0.5 + 0.5 * f);
    let w12 = w1 + w2;
    let x = array<vec2<f32>, 3>((mid - 1.0) / size, (mid + w2 / w12) / size, (mid + 2.0) / size);
    let w = array<vec2<f32>, 3>(w0, w12, w3);
    var c = vec3<f32>(0.0);
    for (var j = 0; j < 3; j++) {
        for (var i = 0; i < 3; i++) {
            c += textureSampleLevel(t, smp, vec2<f32>(x[i].x, x[j].y), 0.0).rgb * w[i].x * w[j].y;
        }
    }
    return max(c, vec3<f32>(0.0));
}

@fragment fn fragment(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let p = at.xy;
    let s = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), min(p - join.shown.xy, join.shown.zw - p) / join.fade);
    let w = s.x * s.y;
    var c = vec3<f32>(0.0);
    if w < 1.0 {
        c = catmull_rom(whole, p / join.eye);
    }
    if w > 0.0 {
        let uv = (p - join.rect.xy) / join.rect.zw;
        var sharp: vec3<f32>;
        // At the eye's own density the taps fall on the texels themselves; denser, they
        // average the texels of a pixel; only a coarser inset is enlarged.
        if f32(textureDimensions(inset).x) >= 0.99 * join.rect.z {
            sharp = textureSampleLevel(inset, smp, uv, 0.0).rgb;
        } else {
            sharp = catmull_rom(inset, uv);
        }
        sharp = mix(sharp, sharp * join.tint.rgb, join.tint.a);
        c = mix(c, sharp, w);
    }
    return vec4<f32>(c, 1.0);
}

// Test aid NVF_VR_TEST_FOVEA_SHOT: a part as it is, into an image of its own size.
@fragment fn whole_part(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(whole, vec2<i32>(at.xy), 0).rgb, 1.0);
}

@fragment fn inset_part(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureLoad(inset, vec2<i32>(at.xy), 0).rgb, 1.0);
}
