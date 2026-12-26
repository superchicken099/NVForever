//! A menu's own 3D scene standing in the room before the player, over the world, as FNVVR
//! Reborn puts the lock and a terminal without a screen in the world [observed: the fork owner's
//! FNVVR fork, vr_minigame_space.cpp `vrSceneSpaceInFront`, vr_minigames.cpp `LockTarget`,
//! `placeRenderedMenu`]: one point of the scene stands so far ahead of the head and so far
//! under the eyes, level, in the direction the player faced as the menu opened, at a scale of
//! its own, and stays there in the room while the head and the hands move about it.
//!
//! The scene's holder gets [`RoomScene`]; its children are in the scene's own space with
//! Bevy's axes (the way its camera looks is −Z). Its shapes are dressed with [`dress`]: seen
//! by the eyes only, in front of the world (`NifSurface::over_world`), without fog.

use bevy::camera::visibility::RenderLayers;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use nvf_assets::NifMaterial;

use super::{VrState, UNITS_PER_METER};

/// Where a scene stands: the point of it that is put before the head, how far ahead and how
/// far under the eyes (metres), and how many of its units make a metre.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[require(Transform, Visibility)]
pub struct RoomScene {
    pub target: Vec3,
    pub ahead: f32,
    pub drop: f32,
    pub units_per_meter: f32,
}

/// The place its point has in the room (stage, metres), turned as the player faced when it
/// opened: taken once, at the first frame with a head.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct RoomAnchor(pub Transform);

/// Ahead of a head (stage), level.
pub fn ahead_of(head: &Transform, ahead: f32, drop: f32) -> Transform {
    let (yaw, _, _) = head.rotation.to_euler(EulerRot::YXZ);
    let rotation = Quat::from_rotation_y(yaw);
    Transform { translation: head.translation + rotation * Vec3::new(0.0, -drop, -ahead), rotation, scale: Vec3::ONE }
}

/// The holder's place in the world for the anchor's (`at`, world).
pub fn holder_place(scene: &RoomScene, at: &Transform) -> Transform {
    let scale = UNITS_PER_METER / scene.units_per_meter;
    Transform { translation: at.translation - at.rotation * (scene.target * scale), rotation: at.rotation, scale: Vec3::splat(scale) }
}

/// Every scene at its place in the world, once the head is placed for the frame; hidden until
/// it has one.
pub fn place_scenes(mut commands: Commands, state: Res<VrState>, mut scenes: Query<(Entity, &RoomScene, Option<&RoomAnchor>, &mut Transform, &mut Visibility)>) {
    for (e, scene, anchor, mut t, mut v) in &mut scenes {
        let anchor = match anchor {
            Some(a) => a.0,
            None if state.tracking => {
                let a = ahead_of(&state.head, scene.ahead, scene.drop);
                commands.entity(e).insert(RoomAnchor(a));
                info!("VR: a menu's scene stands in the room, {:.2} m ahead and {:.2} m under your eyes, {:.0} of its units to the metre", scene.ahead, scene.drop, scene.units_per_meter);
                a
            }
            None => {
                v.set_if_neq(Visibility::Hidden);
                continue;
            }
        };
        t.set_if_neq(holder_place(scene, &state.to_world(&anchor)));
        v.set_if_neq(Visibility::Inherited);
    }
}

/// What the eyes alone see: no desktop camera, no shadows.
pub fn eyes_only() -> (RenderLayers, NotShadowCaster, NotShadowReceiver) {
    (RenderLayers::layer(super::stereo::HUD_LAYER), NotShadowCaster, NotShadowReceiver)
}

/// A shape's material drawn over the world, changed by `edit`.
pub fn over_the_world(materials: &mut Assets<NifMaterial>, source: &Handle<NifMaterial>, edit: impl FnOnce(&mut NifMaterial)) -> Handle<NifMaterial> {
    let mut m = materials.get(source).cloned().unwrap_or_default();
    m.extension.first_person = true;
    m.extension.over_world = true;
    m.base.fog_enabled = false;
    edit(&mut m);
    materials.add(m)
}

/// A shape of the scene as the eyes see it.
pub fn dress(commands: &mut Commands, materials: &mut Assets<NifMaterial>, shape: Entity, source: &Handle<NifMaterial>) {
    let material = over_the_world(materials, source, |_| {});
    commands.entity(shape).insert((MeshMaterial3d(material), eyes_only()));
}

/// A lamp of the scene at `at` (the space below `parent`), near and short so that the room stays as it
/// is: `reach` in game units, `brightness` as a placed light's fade.
pub fn lamp(commands: &mut Commands, parent: Entity, at: Vec3, brightness: f32, reach: f32) {
    let intensity = crate::lights::lumens(brightness, crate::sky::light_unit());
    commands.spawn((
        Name::new("Room scene lamp"),
        PointLight { color: Color::WHITE, intensity, range: reach, shadow_maps_enabled: false, ..default() },
        Transform::from_translation(at),
        RenderLayers::layer(super::stereo::HUD_LAYER),
        ChildOf(parent),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scenes_point_stands_ahead_of_the_eyes_level_and_at_its_scale() {
        let head = Transform::from_xyz(0.3, 1.7, -0.2).with_rotation(Quat::from_euler(EulerRot::YXZ, 1.1, -0.7, 0.3));
        let a = ahead_of(&head, 0.55, 0.12);
        let flat = Vec2::new(a.translation.x - 0.3, a.translation.z + 0.2);
        assert!((flat.length() - 0.55).abs() < 1e-5 && (a.translation.y - 1.58).abs() < 1e-5);
        let scene = RoomScene { target: Vec3::new(141.0, 0.6, 3.0), ahead: 0.55, drop: 0.12, units_per_meter: 120.0 };
        // In a world where the stage stands at the origin, a game unit to 1/70 m.
        let at = Transform { translation: a.translation * UNITS_PER_METER, ..a };
        let h = holder_place(&scene, &at);
        assert!(h.transform_point(scene.target).abs_diff_eq(at.translation, 1e-2));
        // 120 of its units are a metre of the room, to the right of the way the player faces.
        let right = h.transform_point(scene.target + Vec3::X * 120.0) - at.translation;
        assert!((right.length() - UNITS_PER_METER).abs() < 1e-2 && right.normalize().abs_diff_eq(a.rotation * Vec3::X, 1e-4));
    }
}
