//! The hands' fingers follow the controllers, as FNVVR Reborn curls them [observed: the
//! user's FNVVR fork, src/d3d9/vr/vr_hand_fingers.h `vrPoseFingerBone`,
//! vr_openxr_actions.cpp `vrOpenXrTouchFingerCurls`]: each finger turns from the open hand
//! towards a fist by its finger's curl; the index finger by the trigger, the middle, ring
//! and little fingers by the grip, the thumb by the grip or a face button pressed.
//!
//! - The empty hands (vr/input.rs's hand marks, the palm) get fingers of their own, three
//!   joints each and two for the thumb, curled so.
//! - The first-person arms' left hand, while it holds the weapon with both hands, curls its
//!   own finger bones; the right hand holding the weapon keeps the game's grip on it.
//!
//! [design: Reborn turns each bone between two measured poses, the relaxed hand and the
//! game's fist; here each finger joint bends about its bone's own Z axis (the axis the
//! Bip01 fingers bend about) by an angle of a fist, the knuckle 55°, the middle joint 100°,
//! the last 75°, the thumb's 40° and 30°.]

use bevy::prelude::*;
use std::collections::HashMap;

use super::input::VrInput;
use super::VrState;

/// A finger bone's bend at a full curl (radians), by its name's tail, and which curl moves
/// it: 0 thumb, 1 index, 2 the grip's fingers.
pub fn bend(tail: &str) -> Option<(f32, usize)> {
    let deg = |d: f32| d.to_radians();
    Some(match tail {
        "Thumb11" => (deg(40.0), 0),
        "Thumb12" => (deg(30.0), 0),
        "Finger1" => (deg(55.0), 1),
        "Finger11" => (deg(100.0), 1),
        "Finger12" => (deg(75.0), 1),
        "Finger2" | "Finger3" | "Finger4" => (deg(55.0), 2),
        "Finger21" | "Finger31" | "Finger41" => (deg(100.0), 2),
        "Finger22" | "Finger32" | "Finger42" => (deg(75.0), 2),
        _ => return None,
    })
}

const TAILS: [&str; 14] = ["Thumb11", "Thumb12", "Finger1", "Finger11", "Finger12", "Finger2", "Finger21", "Finger22", "Finger3", "Finger31", "Finger32", "Finger4", "Finger41", "Finger42"];

/// The bend's direction about each hand's bones' Z axis: the fingers close into the palm.
/// [observed: rig 2026-12-17, see vr.md]
const SIGN: [f32; 2] = [1.0, 1.0];
/// How fast a curl follows the controller, per second.
const FOLLOW: f32 = 20.0;

#[derive(Default)]
pub struct Curls {
    now: [[f32; 3]; 2],
    /// Each bone's pose before the curl and as written, so a pose the animation did not
    /// write again this frame is not turned twice.
    bones: HashMap<Entity, (Quat, Quat)>,
    said: bool,
}

/// The empty hands' fingers: per finger (thumb, index, middle, ring, little) its knuckle's
/// place on the palm (x across for the right hand, metres), its joints' lengths, and how far
/// each joint bends in a fist.
const BLOCK_FINGERS: [(f32, [f32; 3], [f32; 3], usize); 5] = [
    (-0.040, [0.035, 0.028, 0.0], [40.0, 40.0, 0.0], 0),
    (-0.026, [0.040, 0.025, 0.020], [60.0, 90.0, 60.0], 1),
    (-0.009, [0.045, 0.028, 0.020], [60.0, 90.0, 60.0], 2),
    (0.009, [0.042, 0.026, 0.020], [60.0, 90.0, 60.0], 2),
    (0.026, [0.032, 0.020, 0.018], [60.0, 90.0, 60.0], 2),
];

/// One empty hand's finger joints: (joint entity, its turn open, bend at a full curl in
/// radians, which curl).
#[derive(Component, Default)]
pub struct BlockFingers(Vec<(Entity, Quat, f32, usize)>);

/// Spawns the empty hands' fingers on their palms, and curls them.
#[allow(clippy::too_many_arguments)]
pub fn block_fingers(
    mut commands: Commands,
    palms: Query<(Entity, &super::input::HandMark, Option<&BlockFingers>)>,
    mut transforms: Query<&mut Transform, Without<super::input::HandMark>>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    curls: Res<HandCurls>,
) {
    let upm = super::UNITS_PER_METER;
    for (palm, mark, fingers) in &palms {
        let Some(fingers) = fingers else {
            let layer = bevy::camera::visibility::RenderLayers::layer(super::stereo::HUD_LAYER);
            let mat = materials.add(StandardMaterial { base_color: Color::srgb(0.35, 0.38, 0.42), unlit: true, ..default() });
            let mirror = if mark.0 == 0 { -1.0 } else { 1.0 };
            let mut joints = Vec::new();
            // The hand stands on its side as it holds a controller: the palm faces in (the
            // right hand's to the left), the thumb on top, the index under it and the little
            // finger lowest. The layout below is drawn palm down and turned onto its side.
            let side = commands.spawn((Name::new("VR hand side"), Transform::from_rotation(Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2 * mirror)), Visibility::Inherited)).id();
            commands.entity(palm).add_child(side);
            for (x, lengths, bends, curl) in BLOCK_FINGERS {
                // The thumb leaves the palm's side, turned in; the fingers its front edge.
                let (start, turn) = if curl == 0 { (Vec3::new(x * mirror, -0.005, -0.015), Quat::from_rotation_y(-0.6 * mirror)) } else { (Vec3::new(x * mirror, 0.0, -0.04), Quat::IDENTITY) };
                let mut parent = side;
                let mut at = Transform::from_translation(start * upm).with_rotation(turn);
                for (len, bend) in lengths.iter().zip(bends) {
                    if *len <= 0.0 {
                        continue;
                    }
                    let joint = commands.spawn((Name::new("VR finger joint"), at, Visibility::Inherited)).id();
                    let mesh = meshes.add(Cuboid::new(0.016 * upm, 0.016 * upm, len * upm));
                    let bone = commands
                        .spawn((Name::new("VR finger"), Mesh3d(mesh), MeshMaterial3d(mat.clone()), Transform::from_xyz(0.0, 0.0, -len * 0.5 * upm), Visibility::Inherited, layer.clone(), bevy::light::NotShadowCaster))
                        .id();
                    commands.entity(joint).add_child(bone);
                    commands.entity(parent).add_child(joint);
                    joints.push((joint, at.rotation, bend.to_radians(), curl));
                    parent = joint;
                    at = Transform::from_xyz(0.0, 0.0, -len * upm);
                }
            }
            commands.entity(palm).insert(BlockFingers(joints));
            continue;
        };
        // Curled toward the palm, around the controller's handle.
        for &(joint, open, bend, curl) in &fingers.0 {
            let Ok(mut t) = transforms.get_mut(joint) else { continue };
            let want = open * Quat::from_rotation_x(-bend * curls.0[mark.0][curl]);
            if t.rotation != want {
                t.rotation = want;
            }
        }
    }
}

/// The fingers' curls now, per hand (left, right): thumb, index, the grip's fingers.
#[derive(Resource, Default)]
pub struct HandCurls(pub [[f32; 3]; 2]);

#[allow(clippy::too_many_arguments)]
pub fn finger_curls(
    vr: Res<VrInput>,
    state: Res<VrState>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    (control, held): (Option<Res<nvf_play::control::PlayerControl>>, Res<super::input::RightHandHolds>),
    time: Res<Time<Real>>,
    mut transforms: Query<&mut Transform>,
    mut c: Local<Curls>,
    mut out: ResMut<HandCurls>,
) {
    let dt = time.delta_secs();
    let weapon_out = control.as_ref().is_some_and(|c| c.weapon_out);
    let pressed = |b: bool| if b { 1.0 } else { 0.0 };
    let want = [
        [vr.grip_l.max(pressed(vr.x || vr.y)), vr.trigger_l, vr.grip_l],
        [vr.grip_r.max(pressed(vr.a || vr.b)), vr.trigger_r, vr.grip_r],
    ];
    let k = (FOLLOW * dt).min(1.0);
    for hand in 0..2 {
        for f in 0..3 {
            let target = if state.tracking { want[hand][f] } else { 0.0 };
            c.now[hand][f] += (target - c.now[hand][f]) * k;
        }
    }
    out.0 = c.now;
    let Some(body) = body else { return };
    for hand in 0..2 {
        // The arms' own hands: the left while it holds the weapon with both hands; the
        // weapon's hand keeps the game's grip on it.
        let rig = hand == 0 && held.1.holding && weapon_out;
        let side = if hand == 0 { "L" } else { "R" };
        for tail in TAILS {
            let Some((angle, finger)) = bend(tail) else { continue };
            let Some(e) = body.first_person_node(&format!("Bip01 {side} {tail}")) else { continue };
            let Ok(mut t) = transforms.get_mut(e) else { continue };
            let base = match c.bones.get(&e) {
                Some(&(base, written)) if t.rotation.abs_diff_eq(written, 1e-6) => base,
                _ => t.rotation,
            };
            let curl = if rig { c.now[hand][finger] } else { 0.0 };
            let turned = base * Quat::from_rotation_z(SIGN[hand] * angle * curl);
            if t.rotation != turned {
                t.rotation = turned;
            }
            c.bones.insert(e, (base, turned));
        }
    }
    if !c.said && c.bones.len() >= 2 {
        c.said = true;
        info!("VR: the hands' {} finger bones follow the triggers and grips", c.bones.len());
    }
    if c.bones.len() > 256 {
        c.bones.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_finger_joint_has_its_bend_and_its_curl() {
        for t in TAILS {
            assert!(bend(t).is_some(), "{t}");
        }
        assert_eq!(bend("Finger11").map(|b| b.1), Some(1), "the index follows the trigger");
        assert_eq!(bend("Finger31").map(|b| b.1), Some(2), "the ring finger follows the grip");
        assert_eq!(bend("Thumb12").map(|b| b.1), Some(0));
        assert!(bend("Hand01").is_none(), "the palm's bones stay");
    }
}
