// A late-upscaled eye's output (upscaler/prep.rs `LateUpscale`, the same size as the eye's
// swapchain image) copied into that image, converted to its format (vr/render.rs `late_blit`).
@group(0) @binding(0) var source: texture_2d<f32>;

@vertex fn vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment fn fragment(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(source)) - vec2<i32>(1);
    return vec4<f32>(textureLoad(source, clamp(vec2<i32>(p.xy), vec2<i32>(0), size), 0).rgb, 1.0);
}
