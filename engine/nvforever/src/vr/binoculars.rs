//! Binoculars brought to the eyes, as FNVVR Reborn has them [observed: the user's FNVVR
//! fork, README "Binoculars: raise them to your eyes"; src/d3d9/vr/vr_binoculars.h
//! `vrBinocularsRaised`, `BinocularsApparentTangent` 0.55]: held in the right hand and
//! brought up to the eyes, their two eyepieces merge into one round magnified view about
//! 58° across that follows the head. How raised they are is how near (the eyepieces within
//! 9 to 20 game units of the head) times how much they face the way the head looks (the
//! cosine from 0.766 to 0.94, smoothed); raised, the view looks the head's way, and as
//! they come up it fades in.
//!
//! The view is a camera of its own on the world, at the head, magnified as the weapon's
//! sights zoom (nvf_play `AimZoom`), drawn into an image shown on a disc in front of the
//! eyes on the headset's overlay layer. [design: the eyepieces are taken at the right
//! controller's grip, 5 cm up; with no sight zoom known the magnification is 4.]

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};

use super::input::VrInput;
use super::{UNITS_PER_METER, VrState};

/// The view's angular radius as a tangent (58° across).
pub const APPARENT_TANGENT: f32 = 0.55;
/// Near: the eyepieces this close to the head (game units), fully; none past the second.
pub const NEAR: (f32, f32) = (9.0, 20.0);
/// Facing: the cosine between their forward and the head's, from none to fully.
pub const FACING: (f32, f32) = (0.766, 0.94);
/// The disc's distance in front of the eyes, metres.
const DISC_AT: f32 = 0.5;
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
    disc: Option<(Entity, Handle<StandardMaterial>)>,
    said: [bool; 2],
    /// The first-person rig hidden while the binoculars are at the eyes.
    hid: Option<Entity>,
}

/// How raised the binoculars must be before their view shows, and before the arms and the
/// binoculars' own model are hidden behind it [design].
const SHOW_FROM: f32 = 0.3;
const HIDE_ARMS_FROM: f32 = 0.5;

/// The binoculars' view while they are raised.
#[allow(clippy::too_many_arguments)]
pub fn binoculars(
    vr: Res<VrInput>,
    state: Res<VrState>,
    (combat, control, zoom): (Option<Res<nvf_play::combat::Combat>>, Option<Res<nvf_play::control::PlayerControl>>, Option<Res<nvf_play::aim_zoom::AimZoom>>),
    body: Option<Res<crate::player_body::PlayerBody>>,
    main_fog: Query<&DistanceFog, (With<nvf_play::PlayerCamera>, Without<BinocularCamera>)>,
    mut cams: Query<(&mut Camera, &mut Transform, &mut Projection, &mut DistanceFog), With<BinocularCamera>>,
    mut discs: Query<(&mut Transform, &mut Visibility), Without<BinocularCamera>>,
    (mut commands, mut images, mut meshes, mut materials): (Commands, ResMut<Assets<Image>>, ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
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
        // Opaque: the picture's own alpha is not coverage (the sky can leave it 0); the
        // view fades in from black instead, as an eyepiece's dark rim [design].
        let mat = materials.add(StandardMaterial { base_color: Color::BLACK, base_color_texture: Some(image), unlit: true, fog_enabled: false, alpha_mode: AlphaMode::Opaque, cull_mode: None, ..default() });
        let disc = commands
            .spawn((
                Name::new("VR binoculars view"),
                Mesh3d(meshes.add(Circle::new(DISC_AT * APPARENT_TANGENT * UNITS_PER_METER))),
                MeshMaterial3d(mat.clone()),
                Transform::default(),
                Visibility::Hidden,
                bevy::camera::visibility::RenderLayers::layer(super::stereo::HUD_LAYER),
                bevy::light::NotShadowCaster,
            ))
            .id();
        g.camera = Some(cam);
        g.disc = Some((disc, mat));
    }
    let (Some(cam), Some((disc, mat))) = (g.camera, g.disc.clone()) else { return };
    let on = up > SHOW_FROM;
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
    if let Ok((mut t, mut v)) = discs.get_mut(disc) {
        if on {
            *t = Transform::from_translation(head_world.translation + head_world.rotation * Vec3::new(0.0, 0.0, -DISC_AT * UNITS_PER_METER)).with_rotation(head_world.rotation);
            *v = Visibility::Visible;
        } else {
            *v = Visibility::Hidden;
        }
    }
    if let Some(mut m) = materials.get_mut(&mat) {
        let a = smoothstep(SHOW_FROM, 1.0, up);
        if (m.base_color.to_linear().red - a).abs() > 0.01 {
            m.base_color = Color::linear_rgb(a, a, a);
        }
    }
    // At the eyes the arms and the binoculars' model would stand in front of the view (it is
    // farther than they are): they are hidden then, as Reborn's eyepiece covers them.
    let arms = body.as_ref().and_then(|b| b.first_person_held()).map(|r| r.root);
    let hide = up > HIDE_ARMS_FROM;
    match (hide, arms, g.hid) {
        (true, Some(root), _) => {
            if let Ok((_, mut v)) = discs.get_mut(root) {
                v.set_if_neq(Visibility::Hidden);
                g.hid = Some(root);
            }
        }
        (_, _, Some(root)) if !hide || arms != Some(root) => {
            if let Ok((_, mut v)) = discs.get_mut(root) {
                v.set_if_neq(Visibility::Inherited);
            }
            g.hid = None;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
