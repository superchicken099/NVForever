//! The camera's back screen, as Reborn has it [observed: the user's FNVVR fork, README
//! "Real scopes ..., binoculars and the camera"; src/d3d9/vr/vr_scope_table.cpp
//! `cameraPlacement`, measured on the model's vertices]: held in the hand, a small screen
//! on the back of its body shows what the taking lens sees, live, in one colour.
//! [design: Reborn's tube picture (scanlines, static, the recording light) is left out.]

use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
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

#[derive(Default)]
pub struct Made {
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
    mut lenses: Query<&mut DistanceFog, With<CameraLens>>,
    alive: Query<Entity>,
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
    let Some((under, root)) = node else { return };
    if let Some((_, lens, _)) = made.on {
        if let (Ok(mut fog), Ok(f)) = (lenses.get_mut(lens), main_fog.single()) {
            *fog = f.clone();
        }
        return;
    }
    let image = made
        .image
        .get_or_insert_with(|| {
            let mut image = Image::new_uninit(Extent3d { width: PX.0, height: PX.1, depth_or_array_layers: 1 }, TextureDimension::D2, TextureFormat::Rgba16Float, bevy::asset::RenderAssetUsages::default());
            image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
            images.add(image)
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
        base: StandardMaterial { base_color_texture: Some(image), unlit: true, fog_enabled: false, ..default() },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_faces_back_and_the_lens_looks_along_the_view() {
        let t = screen_turn();
        assert!((t * Vec3::Z - Vec3::NEG_X).length() < 1e-5, "the screen faces back");
        assert!((t * Vec3::Y - Vec3::Z).length() < 1e-5, "its top is up");
        assert!((t * Vec3::NEG_Z - Vec3::X).length() < 1e-5, "the lens looks ahead");
    }
}
