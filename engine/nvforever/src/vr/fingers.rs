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
//! - **On a held object** (FNVVR Reborn's vr_grab_fingers.h `vrFitFingers`,
//!   `VrGrabFingerBlend`): when a hand takes something (nvf_play `hand_grab`), each finger
//!   closes from open in 8 steps; at each step its three segments and the way its tip went
//!   since the step before are cast as rays, and it stops halfway into the first step that
//!   meets something (one that meets nothing closes all the way). The player's own curls are
//!   kept up to those: a finger raised stays raised, a closed one rests on the object. The
//!   change blends over 0.1 s as the hand takes or lets go.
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

/// Which finger a bone moves: 0 thumb, 1 index, 2 middle, 3 ring, 4 little.
pub fn finger_of(tail: &str) -> Option<usize> {
    if tail.starts_with("Thumb") {
        return Some(0);
    }
    let d = tail.strip_prefix("Finger")?.chars().next()?.to_digit(10)? as usize;
    (1..=4).contains(&d).then_some(d)
}

/// Each finger's bones from the hand out (the thumb's first one does not bend).
const CHAINS: [[&str; 3]; 5] = [["Thumb1", "Thumb11", "Thumb12"], ["Finger1", "Finger11", "Finger12"], ["Finger2", "Finger21", "Finger22"], ["Finger3", "Finger31", "Finger32"], ["Finger4", "Finger41", "Finger42"]];
/// Steps of a finger closing (Reborn's `FitSteps`).
const FIT_STEPS: u32 = 8;
/// The tip lies past the last joint by this share of the last segment (Reborn's `TipLength`).
const TIP_LENGTH: f32 = 0.8;
/// Seconds to blend the fingers onto or off an object (Reborn's `BlendTime`).
const GRAB_BLEND: f32 = 0.1;

/// Reborn's `VrGrabFingerBlend::update` for one finger: the player's curl kept up to the
/// fitted one, by the blend's weight.
pub fn grab_blend(own: f32, fitted: f32, weight: f32) -> f32 {
    own + (own.min(fitted) - own) * weight
}

/// Reborn's `vrFitFingers` for one finger: `joints(curl)` gives its three joints and tip,
/// `ray` whether a segment meets something. Returns how far it closes.
pub fn fit_finger(joints: &dyn Fn(f32) -> Option<[Vec3; 4]>, ray: &mut dyn FnMut(Vec3, Vec3) -> bool) -> f32 {
    let Some(mut previous) = joints(0.0) else { return 1.0 };
    for step in 0..=FIT_STEPS {
        let c = step as f32 / FIT_STEPS as f32;
        let j = if step == 0 { previous } else { joints(c).unwrap_or(previous) };
        let hit = ray(j[0], j[1]) || ray(j[1], j[2]) || ray(j[2], j[3]) || (step > 0 && ray(previous[3], j[3]));
        if hit {
            return (c - 0.5 / FIT_STEPS as f32).max(0.0);
        }
        previous = j;
    }
    1.0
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
    /// The curls that fit what each hand holds, the blend's weight, and what they were fitted
    /// to (the reference, and whether still pulled in).
    fitted: [[f32; 5]; 2],
    weight: [f32; 2],
    fit_for: [Option<(u32, bool)>; 2],
    fits_said: u32,
    /// Each bone's pose before the curl and as written, so a pose the animation did not
    /// write again this frame is not turned twice.
    bones: HashMap<Entity, (Quat, Quat)>,
    said: bool,
    /// How far the left hand's fingers are into the reload clip's hold on a magazine.
    hold_weight: f32,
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
    (control, held, free): (Option<Res<nvf_play::control::PlayerControl>>, Res<super::input::RightHandHolds>, Res<super::free_hands::FreeHands>),
    time: Res<Time<Real>>,
    mut transforms: Query<&mut Transform>,
    mut c: Local<Curls>,
    mut out: ResMut<HandCurls>,
    (grabs, mut phys, globals): (Option<Res<nvf_play::hand_grab::HandGrabs>>, Option<ResMut<nvf_play::phys::PhysState>>, Query<&GlobalTransform>),
    reload: Option<Res<super::magazine::VrReload>>,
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
    // Fit the fingers to what a hand took, once it is in the hand.
    for hand in 0..2 {
        let held = grabs.as_ref().and_then(|g| g.held[hand]);
        let key = held.map(|h| (h.on.form_id(), h.pulled));
        let fit = held.is_some_and(|h| !h.pulled) && (key != c.fit_for[hand] || held.is_some_and(|h| h.fresh));
        if fit {
            if let Some(phys) = phys.as_deref_mut() {
                let side = if hand == 0 { "L" } else { "R" };
                let bone = |tail: &str| body.first_person_node(&format!("Bip01 {side} {tail}"));
                let hand_at = bone("Hand").and_then(|e| globals.get(e).ok()).map(|g| g.affine());
                if let Some(hand_at) = hand_at {
                    let mut rays = 0;
                    let mut ray = |a: Vec3, b: Vec3| {
                        rays += 1;
                        let (ga, gb) = (Vec3::from_array(nvf_play::space::to_game(a)), Vec3::from_array(nvf_play::space::to_game(b)));
                        let d = gb - ga;
                        let len = d.length();
                        if len < 1e-3 {
                            return false;
                        }
                        let mut filter = fnv_phys::Filter::default();
                        filter.exclude_layers.insert(fnv_phys::layers::TRIGGER);
                        filter.exclude_layers.insert(fnv_phys::layers::NON_COLLIDABLE);
                        phys.ray(ga.to_array(), (d / len).to_array(), len, filter).is_some()
                    };
                    let mut fitted = [1.0; 5];
                    for (f, chain) in CHAINS.iter().enumerate() {
                        let joints = |curl: f32| -> Option<[Vec3; 4]> {
                            let mut world = hand_at;
                            let mut out = [Vec3::ZERO; 4];
                            let mut last_local = Vec3::ZERO;
                            for (k, tail) in chain.iter().enumerate() {
                                let e = bone(tail)?;
                                let t = *transforms.get(e).ok()?;
                                let base = c.bones.get(&e).filter(|(_, w)| t.rotation.abs_diff_eq(*w, 1e-6)).map_or(t.rotation, |(b, _)| *b);
                                let turn = bend(tail).map_or(Quat::IDENTITY, |(angle, _)| Quat::from_rotation_z(SIGN[hand] * angle * curl));
                                let local = Transform { rotation: base * turn, ..t };
                                world = world * local.compute_affine();
                                out[k] = Vec3::from(world.translation);
                                last_local = t.translation;
                            }
                            out[3] = world.transform_point3(last_local * TIP_LENGTH);
                            Some(out)
                        };
                        fitted[f] = fit_finger(&joints, &mut ray);
                    }
                    c.fitted[hand] = fitted;
                    if c.fits_said < 20 {
                        c.fits_said += 1;
                        info!(
                            "VR: the {} hand's fingers close on {:08X} to {:.2} {:.2} {:.2} {:.2} {:.2} (thumb to little finger) with {rays} rays",
                            if hand == 0 { "left" } else { "right" },
                            key.map_or(0, |k| k.0),
                            fitted[0],
                            fitted[1],
                            fitted[2],
                            fitted[3],
                            fitted[4]
                        );
                    }
                }
            }
        }
        c.fit_for[hand] = key;
        let on = held.is_some_and(|h| !h.pulled);
        let change = dt / GRAB_BLEND;
        c.weight[hand] = if on { (c.weight[hand] + change).min(1.0) } else { (c.weight[hand] - change).max(0.0) };
    }
    for hand in 0..2 {
        // The arms' own hands: the left while it holds the weapon with both hands, either one
        // placed free at its controller (vr/free_hands.rs); the weapon's hand keeps the game's
        // grip on it.
        let rig = (hand == 0 && held.1.holding && weapon_out) || free.placed[hand];
        let side = if hand == 0 { "L" } else { "R" };
        for tail in TAILS {
            let Some((angle, group)) = bend(tail) else { continue };
            let finger = finger_of(tail).unwrap_or(group);
            let Some(e) = body.first_person_node(&format!("Bip01 {side} {tail}")) else { continue };
            let Ok(mut t) = transforms.get_mut(e) else { continue };
            let base = match c.bones.get(&e) {
                Some(&(base, written)) if t.rotation.abs_diff_eq(written, 1e-6) => base,
                _ => t.rotation,
            };
            let own = c.now[hand][group];
            let curl = if rig { grab_blend(own, c.fitted[hand][finger], c.weight[hand]) } else { 0.0 };
            let turned = base * Quat::from_rotation_z(SIGN[hand] * angle * curl);
            if t.rotation != turned {
                t.rotation = turned;
            }
            c.bones.insert(e, (base, turned));
        }
    }
    // A magazine in the left hand: its fingers as the reload clip holds it (Reborn's
    // `placeOtherHand` with the held part's fingers), blended in over the grab's time.
    let hold = reload.as_ref().and_then(|r| r.hold_fingers.as_ref());
    let change = dt / GRAB_BLEND;
    c.hold_weight = if hold.is_some() { (c.hold_weight + change).min(1.0) } else { 0.0 };
    if let Some(fingers) = hold {
        for (name, turn) in fingers {
            let Some(e) = body.first_person_node(name) else { continue };
            let Ok(mut t) = transforms.get_mut(e) else { continue };
            let base = match c.bones.get(&e) {
                Some(&(base, written)) if t.rotation.abs_diff_eq(written, 1e-6) => base,
                _ => t.rotation,
            };
            let turned = t.rotation.slerp(*turn, c.hold_weight);
            t.rotation = turned;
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
    fn a_finger_stops_halfway_into_the_step_that_meets_the_object() {
        // A finger along -Z from the knuckle, bending down about X; a wall 3 cm under the hand.
        let joints = |c: f32| -> Option<[Vec3; 4]> {
            let a = c * std::f32::consts::FRAC_PI_2;
            let d = Vec3::new(0.0, -a.sin(), -a.cos());
            Some([Vec3::ZERO, d * 0.04, d * 0.07, d * 0.09])
        };
        let mut wall = |a: Vec3, b: Vec3| a.y.min(b.y) <= -0.03;
        let c = fit_finger(&joints, &mut wall);
        assert!(c > 0.0 && c < 1.0, "{c}");
        assert_eq!((c * 16.0).fract(), 0.0, "halfway into a step of an eighth");
        let mut nothing = |_: Vec3, _: Vec3| false;
        assert_eq!(fit_finger(&joints, &mut nothing), 1.0, "meeting nothing it closes");
        let mut touching = |_: Vec3, _: Vec3| true;
        assert_eq!(fit_finger(&joints, &mut touching), 0.0);
        assert!((grab_blend(1.0, 0.4, 1.0) - 0.4).abs() < 1e-6, "a closed finger rests on the object");
        assert_eq!(grab_blend(0.1, 0.4, 1.0), 0.1, "a raised one stays raised");
        assert!((grab_blend(1.0, 0.4, 0.5) - 0.7).abs() < 1e-6);
        assert_eq!((finger_of("Thumb11"), finger_of("Finger21"), finger_of("Finger42")), (Some(0), Some(2), Some(4)));
    }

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
