// The camera's back screen: a pre-war picture tube showing the view from its lens
// (vr/camera_screen.rs `tube_pass`). Ported from FNVVR Reborn's vr_tube_screen.hlsl, whose
// colours are display-encoded: the lens's linear picture is encoded on the way in and the
// tube's decoded on the way out. The picture's intensity stays in the alpha for the next
// picture, so a bright thing leaves a trail on the phosphor.
@group(0) @binding(0) var view: texture_2d<f32>;
@group(0) @binding(1) var previous: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;
// x: seconds, wrapped; y: a random number of this picture; z: the shutter's flash, 0 to 1;
// w: 1 while the recording light is on.
@group(0) @binding(3) var<uniform> state: vec4<f32>;

const LUMA = vec3<f32>(0.30, 0.59, 0.11);
const PHOSPHOR = vec3<f32>(0.20, 1.00, 0.46);
const HOT = vec3<f32>(0.78, 1.00, 0.84);
const BULGE = 0.085;
const LINES = 150.0;
const AFTERGLOW = 0.58;
const PI = 3.14159265;

@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

fn intensity_at(tube: vec2<f32>) -> f32 {
    let linear = clamp(textureSampleLevel(view, smooth_sampler, 0.5 + 0.5 * tube, 0.0).rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    return dot(pow(linear, vec3<f32>(1.0 / 2.2)), LUMA);
}

fn mark(offset: vec2<f32>, size: vec2<f32>) -> f32 {
    let inside = step(abs(offset), size);
    return inside.x * inside.y;
}

@fragment fn tube(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = p.xy / vec2<f32>(textureDimensions(previous));
    let screen = 2.0 * uv - 1.0;
    // Through the curved glass, and the raster's unsteady sweep.
    var tube = screen * (1.0 + BULGE * dot(screen, screen));
    tube.x += 0.004 * sin(9.0 * tube.y + 2.7 * state.x) + 0.0015 * sin(61.0 * tube.y - 11.0 * state.x);
    // The rounded edge of the lit part of the tube.
    let edge = saturate(1.0 - tube * tube);
    let lit = saturate(26.0 * edge.x * edge.y);
    // A video signal is soft along its lines.
    let blur = vec2<f32>(0.006, 0.0);
    var now = 0.5 * intensity_at(tube) + 0.25 * intensity_at(tube + blur) + 0.25 * intensity_at(tube - blur);
    // Low contrast and lifted blacks, a tube is never quite dark.
    now = 0.035 + 0.965 * saturate(1.18 * now * (1.25 - 0.25 * now) - 0.015);
    now = mix(now, 1.0, state.z);
    // Phosphor still glowing from the last picture.
    let glow = max(now, AFTERGLOW * textureSampleLevel(previous, smooth_sampler, uv, 0.0).a);
    // A slow hum bar rolling up the picture, and a film of static.
    let bar = saturate(1.0 - 9.0 * abs(fract(0.5 * tube.y + 0.11 * state.x) - 0.5));
    let grain = fract(sin(dot(uv + state.yy, vec2<f32>(12.9898, 78.233))) * 43758.5453) - 0.5;
    // Framing marks and the recording light, drawn by the tube itself.
    let corner = abs(screen) - vec2<f32>(0.70, 0.66);
    let marks = mark(corner + vec2<f32>(0.05, 0.0), vec2<f32>(0.06, 0.012))
        + mark(corner + vec2<f32>(0.0, 0.05), vec2<f32>(0.009, 0.06))
        + mark(screen, vec2<f32>(0.03, 0.004)) + mark(screen, vec2<f32>(0.003, 0.04));
    let light = screen - vec2<f32>(0.55, -0.54);
    let rec = state.w * saturate(1.0 - 900.0 * dot(light, light));
    var shown = glow * (0.92 + 0.10 * bar) + 0.055 * grain;
    shown = saturate(shown + 0.5 * saturate(marks) + rec);
    // Dark scanlines, bright areas bloom over them.
    let scan = 0.5 + 0.5 * cos(PI * LINES * tube.y);
    shown *= mix(0.56 + 0.44 * scan, 1.0, shown * shown);
    // The tube is dimmer away from the gun.
    shown *= 1.0 - 0.34 * dot(screen, screen) * dot(screen, screen);
    shown *= lit;
    let colour = mix(PHOSPHOR, HOT, shown * shown * shown) * shown;
    return vec4<f32>(pow(max(colour, vec3<f32>(0.0)), vec3<f32>(2.2)), glow * lit);
}

// The next smaller mip of the picture (`view` is the one above): from arm's length the
// scanlines are finer than the headset's pixels.
@fragment fn smaller(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = p.xy * 2.0 / vec2<f32>(textureDimensions(view));
    return textureSampleLevel(view, smooth_sampler, uv, 0.0);
}
