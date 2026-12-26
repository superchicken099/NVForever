//! Binoculars brought to the eyes, as FNVVR Reborn has them [observed: the fork owner's FNVVR
//! fork, README "Binoculars: raise them to your eyes"; vr_scope_lens.cpp `vrRaiseBinoculars`,
//! `vrComputeBinocularsEyeLens`, `vrComputeScopeGlass`]: held in the right hand and
//! brought up to the eyes, their two eyepieces merge into one round magnified view about
//! 58° across that follows the head. How raised they are is how near (the eyepieces within
//! 9 to 20 game units of the head) times how much they face the way the head looks (the
//! cosine from 0.766 to 0.94, smoothed). As they come up the opening grows to its whole
//! width, the picture brightens (full at 0.7 raised) and the dark inside of the barrels
//! closes around it, fading back into the world from 1.7 to 2.6 of the opening's radius.
//!
//! The view is a camera of its own on the world, at the head, magnified as the weapon's
//! sights zoom (nvf_play `AimZoom`), drawn into an image shown before each eye, straight
//! ahead of it (so the two see one view, far away) and over everything nearer
//! (`binoculars.wesl`). [design: the eyepieces are taken at the right controller's grip,
//! 5 cm up; with no sight zoom known the magnification is 4; the opening starts from
//! [`EYEPIECE_TANGENT`] straight ahead, not from where each eyepiece is.]

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::render::render_resource::{AsBindGroup, CompareFunction, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureDimension, TextureFormat, TextureUsages};
use bevy::shader::ShaderRef;

use super::input::VrInput;
use super::{UNITS_PER_METER, VrState};

/// The view's angular radius as a tangent (58° across).
pub const APPARENT_TANGENT: f32 = 0.55;
/// Near: the eyepieces this close to the head (game units), fully; none past the second.
pub const NEAR: (f32, f32) = (9.0, 20.0);
/// Facing: the cosine between their forward and the head's, from none to fully.
pub const FACING: (f32, f32) = (0.766, 0.94);
/// An eyepiece's angular radius as a tangent, before the eyes are at it [design: a glass of
/// 4 cm some 17 cm away].
const EYEPIECE_TANGENT: f32 = 0.12;
/// How raised they are when the picture starts to come up and is at its full light.
const SETTLED: (f32, f32) = (0.15, 0.7);
/// The dark around the opening reaches this far, in radii of it.
const SURROUND: f32 = 2.6;
const PX: u32 = 1024;

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How raised the binoculars are, 0 to 1: `eyes` and `head_forward` the head's, `at` and
/// `forward` the eyepieces' (stage, metres).
pub fn raised(eyes: Vec3, head_forward: Vec3, at: Vec3, forward: Vec3) -> f32 {
    let near = 1.0 - smoothstep(NEAR.0, NEAR.1, at.distance(eyes) * UNITS_PER_METER);
    let facing = smoothstep(FACING.0, FACING.1, forward.normalize_or_zero().dot(head_forward.normalize_or_zero()));
    near * facing
}

/// Marks the binoculars' camera.
#[derive(Component)]
pub struct BinocularCamera;

#[derive(Default)]
pub struct Glasses {
    camera: Option<Entity>,
    view: Option<(Entity, Handle<GlassesMaterial>)>,
    said: [bool; 2],
}

const SHADER: &str = "embedded://nvforever/vr/binoculars.wesl";

/// The view before the eyes (`binoculars.wesl`).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct GlassesMaterial {
    /// x: how raised, 0 to 1; y: the picture's light, 0 to 1; z: the opening's radius now, as
    /// a tangent; w: the whole view's.
    #[uniform(0)]
    state: Vec4,
    #[texture(1)]
    #[sampler(2)]
    picture: Handle<Image>,
}

impl Material for GlassesMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(_: &MaterialPipeline, descriptor: &mut RenderPipelineDescriptor, _: &MeshVertexBufferLayoutRef, _: MaterialPipelineKey<Self>) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        // Over the binoculars' own model and the hand that holds them: they are at the eyes.
        if let Some(d) = descriptor.depth_stencil.as_mut() {
            d.depth_compare = Some(CompareFunction::Always);
            d.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

/// The view's shader and material.
pub struct GlassesPlugin;

impl Plugin for GlassesPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "binoculars.wesl");
        app.add_plugins(MaterialPlugin::<GlassesMaterial>::default());
    }
}

/// What the shader is told of binoculars this far raised ([`GlassesMaterial::state`]).
pub fn glasses_state(raised: f32) -> Vec4 {
    Vec4::new(raised, smoothstep(SETTLED.0, SETTLED.1, raised), EYEPIECE_TANGENT + (APPARENT_TANGENT - EYEPIECE_TANGENT) * raised, APPARENT_TANGENT)
}

/// The square the view is drawn on, one ahead: its corners in radii of the opening.
fn square() -> Mesh {
    let s = SURROUND;
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[-s, -s, -1.0], [s, -s, -1.0], [s, s, -1.0], [-s, s, -1.0]])
        .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
}

/// The binoculars' view while they are raised.
#[allow(clippy::too_many_arguments)]
pub fn binoculars(
    vr: Res<VrInput>,
    state: Res<VrState>,
    (combat, control, zoom): (Option<Res<nvf_play::combat::Combat>>, Option<Res<nvf_play::control::PlayerControl>>, Option<Res<nvf_play::aim_zoom::AimZoom>>),
    main_fog: Query<&DistanceFog, (With<nvf_play::PlayerCamera>, Without<BinocularCamera>)>,
    mut cams: Query<(&mut Camera, &mut Transform, &mut Projection, &mut DistanceFog), With<BinocularCamera>>,
    mut views: Query<(&mut Transform, &mut Visibility), Without<BinocularCamera>>,
    (mut commands, mut images, mut meshes, mut materials): (Commands, ResMut<Assets<Image>>, ResMut<Assets<Mesh>>, ResMut<Assets<GlassesMaterial>>),
    mut g: Local<Glasses>,
) {
    let held = control.as_ref().is_some_and(|c| c.weapon_out) && combat.as_ref().and_then(|c| c.weapon_edid()).is_some_and(|e| e.to_ascii_lowercase().contains("binocular"));
    let head = state.head;
    let hand = vr.frame(1).filter(|_| state.tracking && held);
    let up = match hand {
        Some(h) => {
            let at = h.translation + h.rotation * Vec3::new(0.0, 0.05, 0.0);
            raised(head.translation, head.rotation * Vec3::NEG_Z, at, h.rotation * Vec3::NEG_Z)
        }
        None => 0.0,
    };
    if held && !g.said[0] {
        g.said[0] = true;
        info!("VR: binoculars in the hand: raise them to the eyes to look through them");
    }
    // Made once, on first use.
    if g.camera.is_none() && up > 0.0 {
        let mut image = Image::new_uninit(Extent3d { width: PX, height: PX, depth_or_array_layers: 1 }, TextureDimension::D2, TextureFormat::Rgba16Float, bevy::asset::RenderAssetUsages::default());
        image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
        let image = images.add(image);
        let cam = commands
            .spawn((
                Name::new("VR binoculars camera"),
                BinocularCamera,
                Camera3d::default(),
                Camera { order: -5, is_active: false, ..default() },
                RenderTarget::Image(ImageRenderTarget::from(image.clone())),
                bevy::camera::Hdr,
                Tonemapping::Linear,
                Msaa::Sample4,
                Projection::Perspective(PerspectiveProjection { fov: 0.3, near: 5.0, far: crate::sky::OUTDOOR_FAR, aspect_ratio: 1.0, ..default() }),
                crate::sky::initial_fog(),
                bevy::core_pipeline::prepass::DepthPrepass,
                (
                    bevy::camera::visibility::RenderLayers::from_layers(&[0, crate::reflection::WATER_LAYER, crate::decals::DECAL_LAYER, crate::volumetric_clouds::FLAT_CLOUD_LAYER]),
                    crate::place_layers::SlotAware,
                ),
                (crate::imagespace::ImageSpaceGrade::default(), crate::imagespace::LensGrade),
                Transform::IDENTITY,
            ))
            .id();
        let mat = materials.add(GlassesMaterial { state: glasses_state(0.0), picture: image });
        let view = commands
            .spawn((
                Name::new("VR binoculars view"),
                Mesh3d(meshes.add(square())),
                MeshMaterial3d(mat.clone()),
                Transform::default(),
                Visibility::Hidden,
                // Placed by the shader before each eye: its own bounds say nothing.
                NoFrustumCulling,
                bevy::camera::visibility::RenderLayers::layer(super::stereo::HUD_LAYER),
                bevy::light::NotShadowCaster,
            ))
            .id();
        g.camera = Some(cam);
        g.view = Some((view, mat));
    }
    let (Some(cam), Some((view, mat))) = (g.camera, g.view.clone()) else { return };
    let on = up > 0.0;
    let head_world = state.to_world(&head);
    if let Ok((mut c, mut t, mut proj, mut fog)) = cams.get_mut(cam) {
        if c.is_active != on {
            c.is_active = on;
        }
        if on {
            // Raised, the view looks the head's way: from the eyes.
            *t = head_world.with_scale(Vec3::ONE);
            let magnification = zoom.as_ref().and_then(|z| Some((z.base()? / 2.0).tan() / (z.sight? / 2.0).tan().max(1e-4))).filter(|m| *m > 1.01).unwrap_or(4.0);
            let fov = 2.0 * (APPARENT_TANGENT / magnification).atan();
            if let Projection::Perspective(p) = &mut *proj {
                if (p.fov - fov).abs() > 1e-5 {
                    p.fov = fov;
                }
            }
            if let Ok(f) = main_fog.single() {
                *fog = f.clone();
            }
            if !g.said[1] {
                g.said[1] = true;
                info!("VR: the binoculars are raised to the eyes: one round view, x{magnification:.1}");
            }
        }
    }
    if let Ok((mut t, mut v)) = views.get_mut(view) {
        v.set_if_neq(if on { Visibility::Visible } else { Visibility::Hidden });
        if on {
            // Just ahead of the head, so it is drawn last of what is seen through; the shader
            // takes its turn alone.
            *t = Transform::from_translation(head_world.translation + head_world.rotation * Vec3::NEG_Z).with_rotation(head_world.rotation);
        }
    }
    let told = glasses_state(up);
    if materials.get(&mat).is_some_and(|m| m.state != told) {
        if let Some(mut m) = materials.get_mut(&mat) {
            m.state = told;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_opens_and_brightens_as_they_come_up() {
        assert_eq!(glasses_state(0.0), Vec4::new(0.0, 0.0, EYEPIECE_TANGENT, APPARENT_TANGENT));
        assert!((glasses_state(1.0) - Vec4::new(1.0, 1.0, APPARENT_TANGENT, APPARENT_TANGENT)).length() < 1e-6);
        // Its full light well before they are at the eyes, its whole width only there.
        let near = glasses_state(0.7);
        assert!(near.y == 1.0 && near.z < 0.45, "{near}");
    }

    #[test]
    fn raised_is_near_times_facing() {
        let eyes = Vec3::new(0.0, 1.7, 0.0);
        let ahead = Vec3::NEG_Z;
        // At the eyes, looking the head's way: fully raised.
        assert!((raised(eyes, ahead, eyes + Vec3::new(0.0, 0.0, -0.05), ahead) - 1.0).abs() < 1e-5);
        // At the eyes but turned sideways: not.
        assert_eq!(raised(eyes, ahead, eyes + Vec3::new(0.0, 0.0, -0.05), Vec3::X), 0.0);
        // Facing, at arm's length (50 cm, 70 units): not.
        assert_eq!(raised(eyes, ahead, eyes + Vec3::new(0.0, 0.0, -0.5), ahead), 0.0);
    }
}
