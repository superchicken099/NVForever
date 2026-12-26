//! Foveated rendering (docs/design/vr-foveated-rendering.md, phases 1 and 3): each eye is drawn
//! twice, the whole field of view into a small image and its middle, where the lens is sharp
//! and the eye mostly looks, into one of full density. The two are laid together as the eye's
//! picture ([`join`], `fovea_join.wgsl`), which goes to the runtime as the eye's image always
//! has. Really fewer pixels at the edges, not a lower shading rate.
//!
//! The middle is a camera of its own ([`VrInset`]) with the eye's own pose. Its picture is a
//! rectangle of the eye's (stereo.rs `eye_frustum`: the same full frustum, a smaller part of
//! it), so a direction falls on the same point of the joined picture in both, near or far.
//! stereo.rs `sync_eyes` keeps it as it keeps the eyes; it is there only while the mode is on.
//!
//! With FSR or DLSS each of the four pictures is upscaled by itself, last, as a whole eye is
//! (upscaler/prep.rs `LateUpscale`), with a history of its own; the two parts take different
//! quality modes ([`split`]). The other upscalers are set aside while the mode is on, and the
//! game's temporal filter smooths the eyes in their place (stereo.rs `stand_in_filter`).

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Frustum;
use bevy::camera::{ManualTextureViewHandle, SubCameraView};
use bevy::prelude::*;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::texture::{GpuImage, ManualTextureViews};
use bevy::render::RenderApp;
use openxr as xr;
use wgpu::util::DeviceExt;

use super::VrState;
use crate::upscaler::prep::{LateUpscale, PreparedUpscale};
use crate::upscaler::UpscaleQuality;

/// The camera that draws the sharp middle of eye 0 (left) or 1 (right).
#[derive(Component)]
pub struct VrInset(pub usize);

/// How an eye is divided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// The whole picture's pixels against the eye image's, along a side.
    pub edge: f32,
    /// The middle's, the same way.
    pub centre: f32,
    /// How far from the lens axis the middle is seen, up, down and to each side (radians).
    pub half: f32,
    /// The last part of that, over which it fades into the whole picture (radians).
    pub fade: f32,
}

impl Default for Shape {
    fn default() -> Self {
        // [design: the edges at the density Quad-Views-Foveated takes by default (0.4), the
        // middle at the headset's own; 30° since the eyes turn 15° to 20° before the head
        // follows; docs/design/vr-foveated-rendering.md "Where the inset goes".]
        Self { edge: 0.4, centre: 1.0, half: 30f32.to_radians(), fade: 3f32.to_radians() }
    }
}

/// How an eye is divided with FSR or DLSS, for the mode the player chose, and the modes of the
/// whole picture and of the middle: the densities are of the pictures the upscaler puts out.
/// [design: each costs the graphics card about what the player's mode costs over the whole eye,
/// and draws the middle from more pixels; docs/design/vr-foveated-rendering.md "Phase 3, as
/// built" has the measurements.]
pub fn split(chosen: UpscaleQuality) -> (Shape, [UpscaleQuality; 2]) {
    use UpscaleQuality::*;
    let (half, modes) = match chosen {
        NativeAa => (30f32, [Quality, NativeAa]),
        Quality => (30.0, [Performance, NativeAa]),
        Balanced => (25.0, [Performance, NativeAa]),
        Performance => (30.0, [Performance, Quality]),
        UltraPerformance => (25.0, [Performance, Performance]),
    };
    (Shape { edge: 0.5, half: half.to_radians(), ..default() }, modes)
}

/// Test aid `NVF_VR_TEST_FOVEA=<edge>,<centre>,<half angle>[,<edge mode>,<middle mode>]`:
/// another division, and with the modes (0 Native AA to 4 Ultra Performance) other ones.
fn asked() -> Option<(Shape, Option<[UpscaleQuality; 2]>)> {
    static ASKED: std::sync::OnceLock<Option<(Shape, Option<[UpscaleQuality; 2]>)>> = std::sync::OnceLock::new();
    *ASKED.get_or_init(|| {
        let v = std::env::var("NVF_VR_TEST_FOVEA").ok()?;
        let asked = parse_asked(&v);
        info!("test aid NVF_VR_TEST_FOVEA: {asked:?}");
        asked
    })
}

fn parse_asked(v: &str) -> Option<(Shape, Option<[UpscaleQuality; 2]>)> {
    let v: Vec<f32> = v.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
    let [edge, centre, half, ref modes @ ..] = v[..] else { return None };
    let shape = Shape { edge: edge.clamp(0.1, 1.0), centre: centre.clamp(0.1, 2.0), half: half.clamp(5.0, 60.0).to_radians(), ..default() };
    let mode = |m: f32| [UpscaleQuality::NativeAa, UpscaleQuality::Quality, UpscaleQuality::Balanced, UpscaleQuality::Performance, UpscaleQuality::UltraPerformance].get(m as usize).copied();
    Some((shape, if let [a, b] = *modes { mode(a).zip(mode(b)).map(|(a, b)| [a, b]) } else { None }))
}

/// The upscaler's mode for a part of a foveated eye ([`split`], or the test aid's).
pub fn mode(chosen: UpscaleQuality, middle: bool) -> UpscaleQuality {
    asked().and_then(|a| a.1).unwrap_or_else(|| split(chosen).1)[middle as usize]
}

/// Pixels of its own the inset is drawn past what is seen of it, for the passes that read
/// beside a pixel.
const GUARD: f32 = 32.0;

/// An eye's two images and where the inset lies, in pixels of the eye's image.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// The eye's image.
    pub eye: UVec2,
    /// The whole picture's image.
    pub whole: UVec2,
    /// The inset's place: its left top corner and its size there.
    pub at: UVec2,
    pub size: UVec2,
    /// The inset's image.
    pub inset: UVec2,
    /// Where the inset is no longer seen: left, top, right, bottom.
    pub shown: Vec4,
    /// The fade's width inside of that.
    pub fade: Vec2,
}

/// How an eye with the field of view `f` is divided; nothing before the runtime has said one.
pub fn plan(f: &xr::Fovf, eye: UVec2, s: &Shape) -> Option<Plan> {
    let (l, r, u, d) = (f.angle_left.tan(), f.angle_right.tan(), f.angle_up.tan(), f.angle_down.tan());
    if !(r - l > 0.1 && u - d > 0.1) || eye.min_element() < 64 {
        return None;
    }
    let size = eye.as_vec2();
    // Pixels a unit of tangent; the lens axis, not the image's middle, is what is looked along.
    let per = Vec2::new(size.x / (r - l), size.y / (u - d));
    let axis = Vec2::new(-l, u) * per;
    let reach = s.half.tan() * per;
    let guard = GUARD / s.centre;
    // Whole pixels, so that at the eye's own density a texel is a pixel.
    let at = (axis - reach - guard).floor().clamp(Vec2::ZERO, size - 2.0);
    let end = (axis + reach + guard).ceil().clamp(at + 2.0, size);
    let part = end - at;
    let image = |v: Vec2| v.round().as_uvec2().max(UVec2::splat(2));
    Some(Plan {
        eye,
        whole: image(size * s.edge),
        at: at.as_uvec2(),
        size: part.as_uvec2(),
        inset: image(part * s.centre),
        shown: Vec4::new(axis.x - reach.x, axis.y - reach.y, axis.x + reach.x, axis.y + reach.y),
        fade: (s.half.tan() - (s.half - s.fade).max(0.0).tan()) * per,
    })
}

/// The inset's part of the full frustum, `whole` the eye's own part of it (stereo.rs `eye_frustum`).
pub fn inset_view(whole: &SubCameraView, p: &Plan) -> SubCameraView {
    let k = whole.size.as_vec2() / p.eye.as_vec2();
    SubCameraView {
        full_size: whole.full_size,
        offset: whole.offset + p.at.as_vec2() * k,
        size: (p.size.as_vec2() * k).round().as_uvec2().max(UVec2::ONE),
    }
}

/// Both eyes while they are foveated; `None` while the mode is off.
#[derive(Resource, Default)]
pub struct Fovea(pub Option<[Plan; 2]>);

/// What [`join`] needs, on the inset's camera (the later of the two to draw): stereo.rs
/// `late_targets` writes it, which gives every camera its image.
#[derive(Component, Clone, ExtractComponent, PartialEq)]
#[extract_app(RenderApp)]
pub struct JoinView {
    pub plan: Plan,
    /// The images the whole eye's camera and the inset's draw into.
    pub parts: [Handle<Image>; 2],
    /// Both are upscaled last: what is joined is what FSR or DLSS put out for them, under
    /// these numbers (`LateUpscale::slot`).
    pub late: Option<[usize; 2]>,
    /// The eye's swapchain image (stereo.rs `EyeHandles`).
    pub swapchain: u32,
    /// Test aid (`shots`): the whole picture, the inset and the joined one once more, to be
    /// read back.
    pub copies: Option<[Handle<Image>; 3]>,
}

/// An image a camera draws an eye's part into.
pub fn picture(world: &mut World, size: UVec2) -> Handle<Image> {
    let mut image = Image::new_fill(
        Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::COPY_SRC | TextureUsages::RENDER_ATTACHMENT;
    world.resource_mut::<Assets<Image>>().add(image)
}

/// The mode switched on or off (vr/comfort.rs `Foveation`) and the division kept as the
/// headset's field of view asks for. Before stereo.rs `sync_eyes`, which places the insets.
pub fn foveate(world: &mut World) {
    world.init_resource::<Fovea>();
    let wanted = world.get_resource::<super::comfort::VrComfort>().is_some_and(|c| c.foveation == super::comfort::Foveation::Fixed);
    let was = world.resource::<Fovea>().0.is_some();
    if !wanted {
        if was {
            world.resource_mut::<Fovea>().0 = None;
            let insets: Vec<Entity> = world.query_filtered::<Entity, With<VrInset>>().iter(world).collect();
            for e in insets {
                world.entity_mut(e).despawn();
            }
            info!("VR: foveated rendering off");
        }
        return;
    }
    let Some(eye) = world.get_resource::<super::stereo::EyeSize>().map(|s| s.0) else { return };
    let fovs = world.resource::<VrState>().fovs;
    let shape = asked().map(|a| a.0).unwrap_or_else(|| super::stereo::upscaled_last(world).map_or_else(Shape::default, |q| split(q).0));
    let [Some(left), Some(right)] = fovs.map(|f| plan(&f, eye, &shape)) else { return };
    let plans = [left, right];
    if world.resource::<Fovea>().0 == Some(plans) {
        return;
    }
    let insets: Vec<usize> = world.query::<&VrInset>().iter(world).map(|i| i.0).collect();
    for (i, p) in plans.iter().enumerate() {
        info!(
            "VR: foveated rendering: eye {i}: {}x{} from {}x{}, its middle {}x{} at {},{} from {}x{}",
            p.eye.x, p.eye.y, p.whole.x, p.whole.y, p.size.x, p.size.y, p.at.x, p.at.y, p.inset.x, p.inset.y
        );
        if insets.contains(&i) {
            continue;
        }
        world.spawn((
            Name::new(if i == 0 { "VR left eye's middle" } else { "VR right eye's middle" }),
            VrInset(i),
            Camera3d::default(),
            // After both eyes: the join, at the end of the inset's own passes, reads the eye's
            // picture. Not drawing until `sync_eyes` has placed it.
            Camera { order: inset_order(i), is_active: false, ..default() },
            Projection::Perspective(PerspectiveProjection { near: 5.0, ..default() }),
            Transform::default(),
            // The sun's shadow maps and the exposure are the left eye's, as for the right eye
            // (stereo.rs `spawn_eyes`): one scene, one look.
            crate::shadow_rate::ShadowShareView,
            bevy::post_process::auto_exposure::AutoExposureSharing::Receiver,
            crate::menu_view::DrawsUnderMenu,
            crate::upscaler::prep::DlssViewport(2 + i as u32),
        ));
    }
    world.resource_mut::<Fovea>().0 = Some(plans);
}

/// An inset's place in the frame: after both eyes (-10 and -9, stereo.rs).
pub fn inset_order(eye: usize) -> isize {
    -8 + eye as isize
}

/// The insets leave out what lies outside their own part of the view: Bevy culls a camera by
/// its projection and does not look at its sub-view [observed: bevy_camera 0.20.1
/// `update_frusta`]. After `UpdateFrusta`, before the visibility is checked.
pub fn inset_frusta(mut insets: Query<(&GlobalTransform, &Projection, &Camera, &mut Frustum), With<VrInset>>) {
    for (at, projection, camera, mut frustum) in &mut insets {
        if let Some(sub) = &camera.sub_camera_view {
            *frustum = frustum_of(at, projection, sub);
        }
    }
}

fn frustum_of(at: &GlobalTransform, projection: &Projection, sub: &SubCameraView) -> Frustum {
    let clip_from_world = projection.get_clip_from_view_for_sub(sub) * Mat4::from(at.affine().inverse());
    Frustum(bevy::shape::ViewFrustum::from_clip_from_world_custom_far(&clip_from_world, &at.translation(), &at.back(), projection.far()))
}

/// The uniform of `fovea_join.wgsl` `Join`.
fn uniform(p: &Plan, tint: bool) -> Vec<u8> {
    let (at, size, eye) = (p.at.as_vec2(), p.size.as_vec2(), p.eye.as_vec2());
    let tint = if tint { [0.45, 1.0, 0.45, 1.0] } else { [1.0, 1.0, 1.0, 0.0] };
    [at.x, at.y, size.x, size.y, p.shown.x, p.shown.y, p.shown.z, p.shown.w, p.fade.x.max(1.0), p.fade.y.max(1.0), eye.x, eye.y]
        .into_iter()
        .chain(tint)
        .flat_map(f32::to_ne_bytes)
        .collect()
}

/// Test aid `NVF_VR_FOVEA_TINT=1`: the sharp middle is green, so where it lies is seen.
fn tinted() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("NVF_VR_FOVEA_TINT").is_ok_and(|v| v == "1"))
}

/// [`join`]'s layout, sampler and a pipeline per entry point and image format.
#[derive(Default)]
pub struct Join {
    parts: Option<(wgpu::BindGroupLayout, wgpu::Sampler)>,
    pipelines: Vec<((&'static str, TextureFormat), wgpu::RenderPipeline)>,
}

/// An eye's two pictures into its swapchain image, once the inset, the later one, is drawn.
#[allow(clippy::too_many_arguments)]
pub fn join(
    view: bevy::render::renderer::ViewQuery<&JoinView>,
    upscaled: Query<(&PreparedUpscale, &LateUpscale)>,
    images: Res<RenderAssets<GpuImage>>,
    manual: Res<ManualTextureViews>,
    device: Res<bevy::render::renderer::RenderDevice>,
    mut kept: Local<Join>,
    mut ctx: bevy::render::renderer::RenderContext,
) {
    let view = view.into_inner();
    // The two pictures: the upscaler's of this frame, once it has made ones of these sizes
    // (the frame after a change none is joined, as none is shown of a whole eye: `late_blit`).
    let part = |i: usize, size: UVec2| match view.late {
        Some(slots) => upscaled.iter().find(|(p, l)| l.slot == slots[i] && p.output_size == size).and_then(|(p, _)| Some(p.late.as_ref()?.view.clone())),
        None => images.get(&view.parts[i]).map(|g| (*g.texture_view).clone()),
    };
    let (Some(whole), Some(inset)) = (part(0, view.plan.whole), part(1, view.plan.inset)) else { return };
    let Some(target) = manual.get(&ManualTextureViewHandle(view.swapchain)) else { return };
    let device = device.wgpu_device();
    let (layout, sampler) = kept.parts.get_or_insert_with(|| make_parts(device)).clone();
    // The runtime's image, and with the test aid copies that can be read back.
    let mut targets = vec![("fragment", &*target.texture_view, target.view_format)];
    if let Some(copies) = &view.copies {
        for (entry, copy) in ["whole_part", "inset_part", "fragment"].into_iter().zip(copies) {
            targets.extend(images.get(copy).map(|g| (entry, &*g.texture_view, g.texture_descriptor.format)));
        }
    }
    for (entry, _, format) in &targets {
        let key = (*entry, *format);
        if !kept.pipelines.iter().any(|(k, _)| *k == key) {
            let pipeline = crate::upscaler::prep::fullscreen_pipeline(device, "vr_fovea_join", include_str!("fovea_join.wgsl"), &layout, entry, &[(*format, wgpu::ColorWrites::ALL)]);
            kept.pipelines.push((key, pipeline));
        }
    }
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("vr_fovea_join"), contents: &uniform(&view.plan, tinted()), usage: wgpu::BufferUsages::UNIFORM });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("vr_fovea_join"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&whole) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&inset) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
            wgpu::BindGroupEntry { binding: 3, resource: uniform.as_entire_binding() },
        ],
    });
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    use bevy::render::diagnostic::RecordDiagnostics;
    let encoder = ctx.command_encoder();
    let span = diagnostics.time_span(encoder, "vr_fovea_join");
    for (entry, to, format) in targets {
        let Some((_, pipeline)) = kept.pipelines.iter().find(|(k, _)| *k == (entry, format)) else { continue };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vr_fovea_join"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: to,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    span.end(encoder);
}

fn make_parts(device: &wgpu::Device) -> (wgpu::BindGroupLayout, wgpu::Sampler) {
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vr_fovea_join"),
        entries: &[
            texture(0),
            texture(1),
            wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
        ],
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("vr_fovea_join"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        ..default()
    });
    (layout, sampler)
}

/// Test aid `NVF_VR_TEST_FOVEA_SHOT=<folder>`: every five seconds of play, both eyes' whole
/// picture, inset and joined picture of one frame as raw RGBA (rows padded to 256 bytes), to be
/// measured against each other.
pub mod shots {
    use super::*;

    pub fn folder() -> Option<&'static str> {
        static FOLDER: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        FOLDER.get_or_init(|| std::env::var("NVF_VR_TEST_FOVEA_SHOT").ok().filter(|f| !f.is_empty())).as_deref()
    }

    /// The images [`join`] copies an eye's pictures into for `take`; none without the aid.
    pub fn copies(world: &mut World, p: &Plan, kept: Option<&JoinView>) -> Option<[Handle<Image>; 3]> {
        folder()?;
        if let Some(k) = kept.filter(|k| k.plan == *p) {
            return k.copies.clone();
        }
        Some([p.whole, p.inset, p.eye].map(|size| picture(world, size)))
    }

    pub fn take(mut commands: Commands, eyes: Query<(&VrInset, &JoinView)>, play: Option<Res<State<nvf_play::PlayState>>>, time: Res<Time<Real>>, mut due: Local<(f32, u32)>) {
        let Some(folder) = folder() else { return };
        if eyes.is_empty() || play.is_some_and(|p| *p.get() == nvf_play::PlayState::Loading) {
            return;
        }
        due.0 += time.delta_secs();
        if due.0 < 5.0 {
            return;
        }
        due.0 = 0.0;
        due.1 += 1;
        for (VrInset(i), join) in &eyes {
            let (p, i) = (join.plan, *i);
            let Some(copies) = &join.copies else { continue };
            for (what, image, size) in [("whole", &copies[0], p.whole), ("inset", &copies[1], p.inset), ("joined", &copies[2], p.eye)] {
                let path = format!("{folder}/{}-{}-{what}-{}x{}-at{},{},{}x{}.raw", due.1, ["left", "right"][i], size.x, size.y, p.at.x, p.at.y, p.size.x, p.size.y);
                commands.spawn(ReadbackOnce::texture(image.clone())).observe(move |read: On<ReadbackComplete>, mut commands: Commands| {
                    match std::fs::write(&path, &read.data) {
                        Ok(()) => info!("test aid NVF_VR_TEST_FOVEA_SHOT: {path}"),
                        Err(e) => warn!("test aid NVF_VR_TEST_FOVEA_SHOT: {path}: {e}"),
                    }
                    commands.entity(read.entity).despawn();
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::stereo::eye_frustum;
    use super::*;
    use bevy::camera::CameraProjection;

    /// Eyes as a headset has them, the lens axis off the image's middle, and as the null
    /// headset's.
    fn lenses() -> [xr::Fovf; 3] {
        let f = |l: f32, r: f32, u: f32, d: f32| xr::Fovf { angle_left: l.to_radians(), angle_right: r.to_radians(), angle_up: u.to_radians(), angle_down: d.to_radians() };
        [f(-54.0, 44.0, 48.0, -52.0), f(-44.0, 54.0, 48.0, -52.0), f(-45.0, 45.0, 45.0, -45.0)]
    }

    /// Where a point of the eye's space (x right, y up, looking along -z) falls in an image.
    fn pixel(p: &PerspectiveProjection, sub: &SubCameraView, size: UVec2, at: Vec3) -> Vec2 {
        let ndc = p.get_clip_from_view_for_sub(sub).project_point3(at);
        Vec2::new(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * size.as_vec2()
    }

    #[test]
    fn a_point_falls_on_the_same_place_of_the_joined_picture_in_both() {
        for f in lenses() {
            for (eye, s) in [
                (UVec2::splat(3024), Shape::default()),
                (UVec2::new(2160, 2400), Shape { edge: 0.5, centre: 1.5, half: 20f32.to_radians(), ..default() }),
            ] {
                let p = plan(&f, eye, &s).unwrap();
                let (projection, whole) = eye_frustum(&f, &PerspectiveProjection { near: 5.0, ..default() }, eye);
                let inset = inset_view(&whole, &p);
                let mut most = 0.0f32;
                for near in [6.0, 70.0, 900.0, 250_000.0] {
                    for x in -5..=5 {
                        for y in -5..=5 {
                            let at = Vec3::new(x as f32 * 0.11 * near, y as f32 * 0.11 * near, -near);
                            // The join's own way from an image to the eye's (fovea_join.wgsl).
                            let a = pixel(&projection, &whole, p.whole, at) / p.whole.as_vec2() * eye.as_vec2();
                            let b = pixel(&projection, &inset, p.inset, at) / p.inset.as_vec2() * p.size.as_vec2() + p.at.as_vec2();
                            most = most.max(a.distance(b));
                        }
                    }
                }
                assert!(most < 0.05, "{most} px apart at {eye}, {s:?}");
            }
        }
    }

    #[test]
    fn the_middle_lies_about_the_lens_axis_and_inside_the_eye() {
        for f in lenses() {
            let eye = UVec2::splat(3024);
            let s = Shape::default();
            let p = plan(&f, eye, &s).unwrap();
            let (projection, whole) = eye_frustum(&f, &PerspectiveProjection { near: 5.0, ..default() }, eye);
            let axis = pixel(&projection, &whole, eye, Vec3::NEG_Z);
            assert!((Vec2::new(p.shown.x + p.shown.z, p.shown.y + p.shown.w) / 2.0).distance(axis) < 0.1);
            // The guard band all round what is seen, and an image texel for each pixel.
            assert!(p.at.as_vec2().cmple(p.shown.xy() - GUARD + 1.0).all() && (p.at + p.size).as_vec2().cmpge(p.shown.zw() + GUARD - 1.0).all(), "{p:?}");
            assert!((p.at + p.size).cmple(eye).all());
            assert_eq!(p.inset, p.size);
            assert_eq!(p.whole, UVec2::splat(1210));
            // About half of the whole eye's pixels (52 % on the rig): what it is for.
            let share = (p.whole.element_product() + p.inset.element_product()) as f32 / eye.element_product() as f32;
            assert!((0.4..0.56).contains(&share), "{share}");
        }
    }

    #[test]
    fn a_middle_wider_than_the_lens_ends_with_the_picture() {
        let f = lenses()[0];
        let p = plan(&f, UVec2::splat(2000), &Shape { half: 60f32.to_radians(), ..default() }).unwrap();
        assert_eq!((p.at, p.size), (UVec2::ZERO, UVec2::splat(2000)));
        // Nothing to fade into at the picture's own end.
        assert!(p.shown.x + p.fade.x < 0.0 || p.shown.x < 0.0);
        assert!(plan(&xr::Fovf::default(), UVec2::splat(2000), &Shape::default()).is_none(), "no field of view yet");
    }

    #[test]
    fn the_middle_draws_what_it_shows_and_leaves_out_the_rest() {
        let f = lenses()[0];
        let eye = UVec2::splat(3024);
        let p = plan(&f, eye, &Shape::default()).unwrap();
        let (projection, whole) = eye_frustum(&f, &PerspectiveProjection { near: 5.0, far: 5000.0, ..default() }, eye);
        let sub = inset_view(&whole, &p);
        let at = GlobalTransform::from(Transform::from_xyz(300.0, -20.0, 1000.0).with_rotation(Quat::from_euler(EulerRot::YXZ, 0.7, -0.2, 0.1)));
        let frustum = frustum_of(&at, &Projection::Perspective(projection), &sub);
        let sees_at = |deg: f32, side: Vec3, far: f32| {
            let to = at.transform_point(Quat::from_axis_angle(side, deg.to_radians()) * Vec3::NEG_Z * far);
            frustum.intersects_sphere(&bevy::camera::primitives::Sphere { center: to.into(), radius: 1.0 }, true)
        };
        let sees = |deg: f32, side: Vec3| sees_at(deg, side, 2000.0);
        assert!(!sees_at(0.0, Vec3::X, 5100.0), "as far as the eye itself, no farther");
        for side in [Vec3::X, Vec3::Y, Vec3::NEG_X, Vec3::NEG_Y] {
            assert!(sees(0.0, side) && sees(29.0, side), "{side}");
            assert!(!sees(35.0, side) && !sees(180.0, side), "{side}");
        }
    }

    #[test]
    fn the_joining_shader_is_sound_and_takes_the_uniform_as_written() {
        let module = wgpu::naga::front::wgsl::parse_str(include_str!("fovea_join.wgsl")).expect("parses");
        wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::empty()).validate(&module).expect("valid");
        let size = module.types.iter().find_map(|(_, t)| match &t.inner {
            wgpu::naga::TypeInner::Struct { span, .. } if t.name.as_deref() == Some("Join") => Some(*span as usize),
            _ => None,
        });
        let p = plan(&lenses()[0], UVec2::splat(3024), &Shape::default()).unwrap();
        assert_eq!(size, Some(uniform(&p, false).len()));
    }

    #[test]
    fn the_middle_is_never_upscaled_from_less_than_the_edge() {
        for q in UpscaleQuality::ALL {
            let (s, [edge, middle]) = split(q);
            assert!(s.centre / middle.ratio() > s.edge / edge.ratio(), "{q:?}");
            // More pixels in the middle than the player's own mode gives it over the whole eye
            // (there are none left to add to Native AA).
            let (own, now) = (1.0 / q.ratio(), s.centre / middle.ratio());
            assert!(now > own || (q == UpscaleQuality::NativeAa && now == own), "{q:?}");
        }
    }

    #[test]
    fn the_test_aids_division_is_read() {
        let (s, m) = parse_asked("0.5, 1.2,25").unwrap();
        assert!((s.edge, s.centre, m) == (0.5, 1.2, None) && (s.half.to_degrees() - 25.0).abs() < 1e-3);
        assert_eq!(parse_asked("0.5,1,30,3,1").unwrap().1, Some([UpscaleQuality::Performance, UpscaleQuality::Quality]));
        assert!(parse_asked("0.5,1").is_none() && parse_asked("a,1,30").is_none());
    }

    #[test]
    fn the_middles_draw_after_both_eyes_and_before_the_window() {
        assert!(inset_order(0) > -9 && inset_order(1) > inset_order(0) && inset_order(1) < 0);
    }
}
