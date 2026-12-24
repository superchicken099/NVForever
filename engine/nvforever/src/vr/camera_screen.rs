//! The camera's back screen, as Reborn has it [observed: the user's FNVVR fork, README
//! "Real scopes ..., binoculars and the camera"; src/d3d9/vr/vr_scope_table.cpp
//! `cameraPlacement`, measured on the model's vertices]: held in the hand, a small screen
//! on the back of its body shows what the taking lens sees, live, on a pre-war picture tube
//! (`VrTubeScreen`, vr_tube_screen.hlsl; here [`tube_pass`], `tube_screen.wgsl`): one colour,
//! scanlines, static, an afterglow, framing marks and a blinking recording light. The lens
//! is drawn every other frame; the trigger flashes the screen and holds the picture taken
//! for a moment (`updateScreenTurn`).

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::ExtractResource;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::view::{ColorGrading, ColorGradingGlobal};

use super::VrState;

const MODEL: &str = "weapons\\1handpistol\\camera.nif";
/// In the model's frame (along the view, left, up; game units): the screen on the back,
/// the taking lens (the lower of the two on the front), and half the screen's size.
const SCREEN: Vec3 = Vec3::new(-5.42, 1.6, -7.6);
const LENS: Vec3 = Vec3::new(1.6, 0.15, -7.35);
const HALF: Vec2 = Vec2::new(3.0, 2.25);
const PX: (u32, u32) = (512, 384);
/// The lens's vertical field of view [design].
const FOV: f32 = 0.7;

/// The turn of a quad facing back from the body, its top up: and of a camera looking along
/// the view (both look down their own -Z, or face their own +Z).
pub fn screen_turn() -> Quat {
    Quat::from_mat3(&Mat3::from_cols(-Vec3::Y, Vec3::Z, -Vec3::X))
}

#[derive(Component)]
pub struct CameraLens;

/// The picture's mips: from arm's length the scanlines are finer than the headset's pixels.
const MIPS: u32 = 4;
/// Seconds the picture taken stays on the screen, and those its flash takes of them.
const HOLD: f32 = 0.7;
const FLASH: f32 = 0.25;
/// The recording light's blink: its period, and the part of it lit, seconds.
const BLINK: (f32, f32) = (1.4, 0.8);

/// The tube's picture this frame: what the lens sees, the picture made of it, and the
/// shader's state (`tube_screen.wgsl`); none while the camera is not in the hand.
#[derive(Resource, Clone, Default, ExtractResource)]
#[extract_app(RenderApp)]
pub struct TubeScreen(pub Option<(Handle<Image>, Handle<Image>, [f32; 4])>);

/// The shutter: how long the picture taken still stays.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shutter {
    held: bool,
    left: f32,
}

impl Shutter {
    /// The trigger this frame; the flash, 1 falling to 0.
    pub fn update(&mut self, trigger: bool, dt: f32) -> f32 {
        let pressed = trigger && !self.held;
        self.held = trigger;
        self.left = if pressed { HOLD } else { (self.left - dt).max(0.0) };
        ((self.left - (HOLD - FLASH)) / FLASH).max(0.0)
    }

    /// The picture taken is still shown.
    pub fn holds(&self) -> bool {
        self.left > 0.0
    }
}

#[derive(Default)]
pub struct Made {
    shutter: Shutter,
    pictures: u32,
    /// The tube's picture, shown on the screen.
    tube: Option<Handle<Image>>,
    /// The weapon's node, the lens and the screen under it.
    on: Option<(Entity, Entity, Entity)>,
    image: Option<Handle<Image>>,
    /// The form last looked up, and whether it is the camera.
    checked: Option<(u32, bool)>,
}

#[allow(clippy::too_many_arguments)]
pub fn camera_screen(
    state: Res<VrState>,
    (combat, control, play): (Option<Res<nvf_play::combat::Combat>>, Option<Res<nvf_play::control::PlayerControl>>, Option<Res<nvf_play::PlayWorld>>),
    body: Option<Res<crate::player_body::PlayerBody>>,
    main_fog: Query<&DistanceFog, (With<nvf_play::PlayerCamera>, Without<CameraLens>)>,
    mut lenses: Query<(&mut DistanceFog, &mut Camera), With<CameraLens>>,
    alive: Query<Entity>,
    (vr, time, mut tube): (Res<super::input::VrInput>, Res<Time<Real>>, ResMut<TubeScreen>),
    (mut commands, mut images, mut meshes, mut materials): (Commands, ResMut<Assets<Image>>, ResMut<Assets<Mesh>>, ResMut<Assets<nvf_assets::nif_material::NifMaterial>>),
    mut made: Local<Made>,
) {
    let weapon = combat.as_ref().and_then(|c| c.weapon_form()).filter(|_| state.tracking && control.as_ref().is_some_and(|c| c.weapon_out));
    let is_camera = match (weapon, play.as_ref()) {
        (Some(w), Some(play)) => {
            if made.checked.map(|c| c.0) != Some(w.0) {
                let path = nvf_play::dropped::model_path(play, w, 0).unwrap_or_default().to_ascii_lowercase().replace('/', "\\");
                made.checked = Some((w.0, path.ends_with(MODEL)));
            }
            made.checked.is_some_and(|c| c.1)
        }
        _ => false,
    };
    let node = body.as_ref().filter(|_| is_camera).and_then(|b| b.first_person_weapon_node());
    if let Some((under, lens, screen)) = made.on {
        if node.map(|n| n.0) != Some(under) || !alive.contains(lens) {
            for e in [lens, screen] {
                if alive.contains(e) {
                    commands.entity(e).despawn();
                }
            }
            made.on = None;
        }
    }
    let Some((under, root)) = node else {
        if tube.0.is_some() {
            tube.0 = None;
        }
        made.shutter = Shutter::default();
        return;
    };
    if let Some((_, lens, _)) = made.on {
        let flash = made.shutter.update(vr.trigger_r > 0.55, time.delta_secs());
        made.pictures = made.pictures.wrapping_add(1);
        if let Ok((mut fog, mut camera)) = lenses.get_mut(lens) {
            if let Ok(f) = main_fog.single() {
                *fog = f.clone();
            }
            // A view from the first frames on, or the picture would have nothing to show.
            let draws = made.pictures < 4 || (made.pictures % 2 == 0 && !made.shutter.holds());
            if camera.is_active != draws {
                camera.is_active = draws;
            }
        }
        if let (Some(view), Some(picture)) = (made.image.clone(), made.tube.clone()) {
            let seconds = time.elapsed_secs_wrapped();
            let random = (f64::from(made.pictures & 0xffff) * 0.618_033_988_75).fract() as f32;
            let recording = if seconds % BLINK.0 < BLINK.1 { 1.0 } else { 0.0 };
            tube.0 = Some((view, picture, [seconds, random, flash, recording]));
        }
        return;
    }
    made.pictures = 0;
    let image = made
        .image
        .get_or_insert_with(|| {
            let mut image = Image::new_uninit(Extent3d { width: PX.0, height: PX.1, depth_or_array_layers: 1 }, TextureDimension::D2, TextureFormat::Rgba16Float, bevy::asset::RenderAssetUsages::default());
            image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
            images.add(image)
        })
        .clone();
    let picture = made
        .tube
        .get_or_insert_with(|| {
            let mut picture = Image::new_uninit(Extent3d { width: PX.0, height: PX.1, depth_or_array_layers: 1 }, TextureDimension::D2, TextureFormat::Rgba16Float, bevy::asset::RenderAssetUsages::default());
            picture.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::RENDER_ATTACHMENT;
            picture.texture_descriptor.mip_level_count = MIPS;
            picture.sampler = bevy::image::ImageSampler::linear();
            images.add(picture)
        })
        .clone();
    let turn = screen_turn();
    let lens = commands
        .spawn((
            Name::new("VR camera lens"),
            CameraLens,
            Camera3d::default(),
            Camera { order: -4, ..default() },
            RenderTarget::Image(ImageRenderTarget::from(image.clone())),
            bevy::camera::Hdr,
            (Tonemapping::Linear, ColorGrading { global: ColorGradingGlobal { post_saturation: 0.0, ..default() }, ..default() }, Msaa::Sample4),
            Projection::Perspective(PerspectiveProjection { fov: FOV, near: 5.0, far: crate::sky::OUTDOOR_FAR, aspect_ratio: PX.0 as f32 / PX.1 as f32, ..default() }),
            crate::sky::initial_fog(),
            bevy::core_pipeline::prepass::DepthPrepass,
            (
                bevy::camera::visibility::RenderLayers::from_layers(&[0, crate::reflection::WATER_LAYER, crate::decals::DECAL_LAYER, crate::volumetric_clouds::FLAT_CLOUD_LAYER]),
                crate::place_layers::SlotAware,
            ),
            (crate::imagespace::ImageSpaceGrade::default(), crate::imagespace::LensGrade),
            Transform::from_matrix(root.to_matrix() * Mat4::from_rotation_translation(turn, LENS)),
            ChildOf(under),
        ))
        .id();
    // Drawn in the arms' share of the depth, as every first-person shape: a plain material
    // would lie behind the whole camera.
    let mut screen_material = nvf_assets::nif_material::NifMaterial {
        base: StandardMaterial { base_color_texture: Some(picture), unlit: true, fog_enabled: false, ..default() },
        extension: default(),
    };
    screen_material.extension.first_person = true;
    let screen_material = materials.add(screen_material);
    let screen = commands
        .spawn((
            Name::new("VR camera screen"),
            Mesh3d(meshes.add(Rectangle::new(HALF.x * 2.0, HALF.y * 2.0))),
            MeshMaterial3d(screen_material),
            Transform::from_matrix(root.to_matrix() * Mat4::from_rotation_translation(turn, SCREEN)),
            bevy::light::NotShadowCaster,
            ChildOf(under),
        ))
        .id();
    made.on = Some((under, lens, screen));
    info!("VR: the camera's screen shows what its lens sees");
}

/// What [`tube_pass`] keeps: its layout, the tube's and the smaller mips' pipelines, the
/// sampler, the state's buffer and the last picture.
pub struct TubePass {
    layout: wgpu::BindGroupLayout,
    tube: wgpu::RenderPipeline,
    smaller: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    state: wgpu::Buffer,
    previous: wgpu::Texture,
}

impl TubePass {
    fn new(device: &wgpu::Device) -> Self {
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vr_tube_layout"),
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
        let pipeline = |entry| crate::upscaler::prep::fullscreen_pipeline(device, "vr_tube", include_str!("tube_screen.wgsl"), &layout, entry, &[(TextureFormat::Rgba16Float, wgpu::ColorWrites::ALL)]);
        TubePass {
            tube: pipeline("tube"),
            smaller: pipeline("smaller"),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor { label: Some("vr_tube"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..default() }),
            state: device.create_buffer(&wgpu::BufferDescriptor { label: Some("vr_tube"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
            previous: device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vr_tube_previous"),
                size: wgpu::Extent3d { width: PX.0, height: PX.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }),
            layout,
        }
    }
}

/// The tube's picture of the frame, in the render world before the views are drawn: of the
/// lens's last view, over the last picture's afterglow.
pub fn tube_pass(
    screen: Option<Res<TubeScreen>>,
    images: Res<bevy::render::render_asset::RenderAssets<bevy::render::texture::GpuImage>>,
    device: Res<bevy::render::renderer::RenderDevice>,
    queue: Res<bevy::render::renderer::RenderQueue>,
    mut pass: Local<Option<TubePass>>,
) {
    let Some((view, picture, state)) = screen.as_ref().and_then(|s| s.0.as_ref()) else { return };
    let (Some(view), Some(picture)) = (images.get(view), images.get(picture)) else { return };
    let device = device.wgpu_device();
    let p = pass.get_or_insert_with(|| TubePass::new(device));
    let mut bytes = [0u8; 16];
    for (i, v) in state.iter().enumerate() {
        bytes[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    queue.write_buffer(&p.state, 0, &bytes);
    let mip = |level: u32| picture.texture.create_view(&wgpu::TextureViewDescriptor { base_mip_level: level, mip_level_count: Some(1), ..default() });
    let mips: Vec<_> = (0..MIPS).map(mip).collect();
    let previous = p.previous.create_view(&default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vr_tube") });
    encoder.copy_texture_to_texture(picture.texture.as_image_copy(), p.previous.as_image_copy(), wgpu::Extent3d { width: PX.0, height: PX.1, depth_or_array_layers: 1 });
    for level in 0..MIPS as usize {
        let source = if level == 0 { &*view.texture_view } else { &mips[level - 1] };
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vr_tube"),
            layout: &p.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&previous) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&p.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: p.state.as_entire_binding() },
            ],
        });
        let mut draw = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vr_tube"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &mips[level],
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        draw.set_pipeline(if level == 0 { &p.tube } else { &p.smaller });
        draw.set_bind_group(0, &group, &[]);
        draw.draw(0..3, 0..1);
    }
    queue.submit([encoder.finish()]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shutter_flashes_and_holds_the_picture_once_a_pull() {
        let mut s = Shutter::default();
        assert_eq!(s.update(false, 0.1), 0.0);
        assert!((s.update(true, 0.1) - 1.0).abs() < 1e-5 && s.holds());
        assert!((s.update(true, 0.125) - 0.5).abs() < 1e-5);
        assert_eq!(s.update(true, 0.2), 0.0);
        assert!(s.holds(), "the picture stays after the flash");
        s.update(true, 0.5);
        assert!(!s.holds() && s.update(true, 0.1) == 0.0, "held on: no second picture");
    }

    #[test]
    fn the_tube_shader_is_valid() {
        let module = wgpu::naga::front::wgsl::parse_str(include_str!("tube_screen.wgsl")).expect("parses");
        wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::empty()).validate(&module).expect("validates");
    }

    #[test]
    fn the_screen_faces_back_and_the_lens_looks_along_the_view() {
        let t = screen_turn();
        assert!((t * Vec3::Z - Vec3::NEG_X).length() < 1e-5, "the screen faces back");
        assert!((t * Vec3::Y - Vec3::Z).length() < 1e-5, "its top is up");
        assert!((t * Vec3::NEG_Z - Vec3::X).length() < 1e-5, "the lens looks ahead");
    }
}
