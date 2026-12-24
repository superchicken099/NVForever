// The view through binoculars at the eyes (binoculars.rs): a square turned as the head is,
// straight ahead of each eye, so both see one view far away. Its coordinates are in radii of
// the opening. The light, the rim and the dark inside of the barrels around it are FNVVR
// Reborn's (vr_scope_lens.cpp `vrComputeScopeGlass`).
import bevy_pbr::{
    render::mesh_functions,
    render::mesh_view_bindings::view,
    render::view_transformations::position_world_to_clip,
};
@if(TONEMAP_IN_SHADER) import bevy_core_pipeline::tonemapping::tone_mapping;

// x: how raised, 0 to 1; y: the picture's light; z: the opening's radius now, as a tangent;
// w: the whole view's.
@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> glasses: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;

// How far ahead the square is, game units: beyond the near plane, no more is asked of it (it
// is drawn over everything).
const AHEAD: f32 = 40.0;

struct GlassesVertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
}

struct GlassesOut {
    @builtin(position) position: vec4<f32>,
    @location(0) at: vec2<f32>,
}

@vertex
fn vertex(v: GlassesVertex) -> GlassesOut {
    var out: GlassesOut;
    let turn = mesh_functions::get_world_from_local(v.instance_index);
    let ray = vec3<f32>(v.position.xy * glasses.z, v.position.z);
    out.position = position_world_to_clip(view.world_position + (turn * vec4<f32>(ray, 0.0)).xyz * AHEAD);
    out.at = v.position.xy;
    return out;
}

@fragment
fn fragment(in: GlassesOut) -> @location(0) vec4<f32> {
    let r = length(in.at);
    // The picture keeps its scale while the opening grows over it.
    let uv = vec2<f32>(0.5) + vec2<f32>(0.5, -0.5) * in.at * (glasses.z / glasses.w);
    let seen = textureSampleLevel(picture, picture_sampler, uv, 0.0).rgb * glasses.y * (1.0 - smoothstep(0.82, 1.0, r));
    // The glass itself, there as soon as they start to come up; the barrels' dark around it.
    let glass = max(smoothstep(0.0, 0.3, glasses.x), glasses.x);
    let around = glasses.x * (1.0 - smoothstep(1.7, 2.6, r));
    var o = vec4<f32>(select(vec3<f32>(0.0), seen, r < 1.0), 1.0);
    @if(TONEMAP_IN_SHADER) {
        o = tone_mapping(o, view.color_grading);
    }
    return vec4<f32>(o.rgb, mix(glass, around, smoothstep(0.98, 1.0, r)));
}
