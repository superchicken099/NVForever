//! Amber shapes over the places the hands work, a VR tab row, off by default [the fork owner
//! 2026-12-21: "a setting under the VR category to highlight interactable spaces with three
//! options. One for off. Another for ammo pouch and gun holster only. A third for the former
//! plus loaded ammo clip and gun grip", "semi-transparent amber; same tone as UI elements"].
//!
//! - The holster (the hip's or the shoulder's, by the weapon) and the ammunition pouch behind
//!   the left shoulder are boxes of about the space that takes the hand (vr/hands.rs
//!   `at_holster`, vr/reload.rs `at_pouch`). They follow the head's heading, so the ones
//!   behind it show only looking down past the shoulders.
//! - The magazine in the weapon and the left hand's grip on a long gun are small balls at
//!   their middles: balls of the whole reach (12 and 15 cm) would hide the gun.
//! - A shape brightens while its hand is where a press would take it.

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::hands::{Holster, at_holster, holster_for};
use super::input::{RightHandHolds, TWO_HANDED_REACH, VrInput, two_handed};
use super::reload::{self, MagazineState, Pouch};
use super::{UNITS_PER_METER, VrState};

/// The alpha of a shape, and of one with its hand in it: a box is large and faint.
const BOX_ALPHA: [f32; 2] = [0.06, 0.18];
const BALL_ALPHA: [f32; 2] = [0.14, 0.40];
/// The balls' radius, and how near the hand takes the magazine, metres.
const BALL: f32 = 0.05;
const CLIP_REACH: f32 = 0.12;

/// A box before a head: its middle and size in the head's level frame, metres (right, up,
/// behind).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    pub middle: Vec3,
    pub size: Vec3,
}

/// The hip holster's box (`at_holster`'s own extents).
pub const HIP: Zone = Zone { middle: Vec3::new(0.29, -0.70, 0.0), size: Vec3::new(0.42, 0.60, 0.60) };
/// Over the right shoulder.
pub const SHOULDER: Zone = Zone { middle: Vec3::new(0.16, -0.12, 0.23), size: Vec3::new(0.40, 0.44, 0.34) };
/// The ammunition pouch, behind the left shoulder.
pub const POUCH: Zone = Zone { middle: Vec3::new(-0.16, -0.12, 0.23), size: Vec3::new(0.40, 0.44, 0.34) };

/// A zone's pose in the stage (metres) for a head there.
pub fn zone_pose(head: &Transform, zone: Zone) -> Option<Transform> {
    let f = head.rotation * Vec3::NEG_Z;
    let up = head.rotation * Vec3::Y;
    let forward = Vec3::new(f.x - f.y * up.x, 0.0, f.z - f.y * up.z).try_normalize()?;
    let rotation = Transform::default().looking_to(forward, Vec3::Y).rotation;
    Some(Transform::from_translation(head.translation + rotation * zone.middle).with_rotation(rotation))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Spot {
    Holster,
    Pouch,
    Clip,
    Grip,
}

const SPOTS: [Spot; 4] = [Spot::Holster, Spot::Pouch, Spot::Clip, Spot::Grip];

#[derive(Component)]
pub struct Highlight(Spot);

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn highlights(
    mut commands: Commands,
    (state, vr, comfort): (Res<VrState>, Res<VrInput>, Res<super::comfort::VrComfort>),
    held: Res<RightHandHolds>,
    reload: Res<super::magazine::VrReload>,
    (body, control): (Option<Res<crate::player_body::PlayerBody>>, Option<Res<nvf_play::control::PlayerControl>>),
    (play, paused, vats, pip): (Option<Res<State<nvf_play::PlayState>>>, Option<Res<nvf_play::pause::Paused>>, Option<Res<nvf_play::vats_mode::VatsMode>>, Option<Res<nvf_play::pipboy::PipBoy>>),
    mut shapes: Query<(&Highlight, &mut Transform, &mut Visibility, &MeshMaterial3d<StandardMaterial>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut made: Local<bool>,
) {
    let upm = UNITS_PER_METER;
    if !*made {
        if comfort.highlight == super::comfort::Highlights::Off {
            return;
        }
        *made = true;
        let cube = meshes.add(Cuboid::from_length(1.0));
        let ball = meshes.add(Sphere::new(1.0));
        for spot in SPOTS {
            let mesh = if matches!(spot, Spot::Holster | Spot::Pouch) { cube.clone() } else { ball.clone() };
            // Both sides, so a hand or an eye inside a box still sees it.
            let material = materials.add(StandardMaterial { unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() });
            commands.spawn((Name::new("VR highlight"), Highlight(spot), Mesh3d(mesh), MeshMaterial3d(material), Transform::default(), Visibility::Hidden, RenderLayers::layer(super::stereo::HUD_LAYER), NotShadowCaster));
        }
        return;
    }
    let playing = state.tracking
        && play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing)
        && !paused.is_some_and(|p| p.0)
        && !vats.is_some_and(|v| v.holds_input())
        && !pip.is_some_and(|p| p.phase != nvf_play::pipboy::Phase::Down);
    let hands = [vr.frame(0), vr.frame(1)];
    let drawn = control.as_ref().is_some_and(|c| c.weapon_out);
    let prefix = body.as_ref().map_or("h2h", |b| b.weapon_prefix());
    let holster = holster_for(prefix);
    let situation = reload.manual.situation();
    // A gun fed by a magazine or rounds, reloaded by hand.
    let reloads = comfort.manual_reload && drawn && held.1.well.is_some();
    for (mark, mut t, mut v, material) in &mut shapes {
        let level = comfort.highlight;
        let near = level != super::comfort::Highlights::Off;
        let all = level == super::comfort::Highlights::All;
        // Where it is in the world, its size in metres, and whether its hand is in it.
        let shown: Option<(Transform, Vec3, bool)> = match mark.0 {
            Spot::Holster => {
                let zone = match holster {
                    Holster::Hip => Some(HIP),
                    Holster::Back => Some(SHOULDER),
                    Holster::None => None,
                };
                zone.filter(|_| near).and_then(|z| Some((state.to_world(&zone_pose(&state.head, z)?), z.size, hands[1].is_some_and(|h| at_holster(&state.head, h.translation, holster)))))
            }
            Spot::Pouch => zone_pose(&state.head, POUCH).filter(|_| near && reloads).map(|p| {
                let head = state.to_world(&state.head);
                let inside = hands[0].is_some_and(|h| reload::at_pouch(&head, state.to_world(&h).translation, Pouch::default()));
                (state.to_world(&p), POUCH.size, inside)
            }),
            Spot::Clip => reload.well().or(held.1.well).filter(|_| all && reloads && situation.magazine == MagazineState::InWeapon).map(|at| {
                let inside = hands[0].is_some_and(|h| state.to_world(&h).translation.distance(at) <= CLIP_REACH * upm);
                (Transform::from_translation(at), Vec3::splat(BALL), inside)
            }),
            Spot::Grip => held.1.support.filter(|_| all && drawn && two_handed(held.1.prefix) && !held.1.holding).map(|at| {
                let inside = hands[0].is_some_and(|h| state.to_world(&h).translation.distance(at) <= TWO_HANDED_REACH * upm);
                (Transform::from_translation(at), Vec3::splat(BALL), inside)
            }),
        };
        let Some((pose, size, inside)) = shown.filter(|_| playing) else {
            v.set_if_neq(Visibility::Hidden);
            continue;
        };
        v.set_if_neq(Visibility::Inherited);
        *t = pose.with_scale(size * upm);
        let alpha = if matches!(mark.0, Spot::Holster | Spot::Pouch) { BOX_ALPHA } else { BALL_ALPHA };
        let colour = nvf_play::interface::amber(255.0).with_alpha(alpha[usize::from(inside)]);
        if materials.get(&material.0).is_some_and(|m| m.base_color != colour) {
            if let Some(mut m) = materials.get_mut(&material.0) {
                m.base_color = colour;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_zone_is_where_a_press_takes_the_hand() {
        for yaw in [0.0, 1.9] {
            let head = Transform::from_translation(Vec3::new(0.3, 1.6, -0.2)).with_rotation(Quat::from_rotation_y(yaw));
            let at = |z: Zone| zone_pose(&head, z).unwrap().translation;
            assert!(at_holster(&head, at(HIP), Holster::Hip));
            assert!(at_holster(&head, at(SHOULDER), Holster::Back));
            let world = Transform::from_translation(head.translation * UNITS_PER_METER).with_rotation(head.rotation);
            assert!(reload::at_pouch(&world, at(POUCH) * UNITS_PER_METER, Pouch::default()));
        }
    }
}
