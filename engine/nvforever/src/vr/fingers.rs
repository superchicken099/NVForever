//! The hands' fingers follow the player's, as FNVVR Reborn poses them [observed: the
//! user's FNVVR fork, src/d3d9/vr/vr_hand_fingers.cpp `vrPoseFingerBone`,
//! vr_openxr_actions.cpp `vrOpenXrTouchFingerCurls`]: each finger bone turns from Reborn's
//! measured open pose to the game's own fist (vr/finger_poses.rs) by its finger's curl, so a
//! finger is never bent further than the fist. The curls come from the hand the runtime
//! tracks (`XR_EXT_hand_tracking`, which the Steam Frame controllers feed finger by finger);
//! without it, from what the fingers rest on: the thumb down on a button, pad or stick, the
//! index by the trigger, the other three by the grip.
//!
//! - The empty hands (vr/input.rs's hand marks, the palm) get fingers of their own, three
//!   joints each and two for the thumb, curled so.
//! - The first-person arms' hands placed free at their controllers (vr/free_hands.rs) take
//!   these poses; the hands on a weapon keep the game's grip on it (Reborn does not pose
//!   them: turning the fingers further from the grip's pose drove them into the palm).
//!   While the Pip-Boy is up the right hand points (Reborn's `PointingCurls`).
//!
//! - **On a held object** (FNVVR Reborn's vr_grab_fingers.h `vrFitFingers`,
//!   `VrGrabFingerBlend`): when a hand takes something (nvf_play `hand_grab`), each finger
//!   closes from open in 8 steps; at each step its three segments and the way its tip went
//!   since the step before are cast as rays, and it stops halfway into the first step that
//!   meets something (one that meets nothing closes all the way). The player's own curls are
//!   kept up to those: a finger raised stays raised, a closed one rests on the object. The
//!   change blends over 0.1 s as the hand takes or lets go.

use bevy::prelude::*;
use std::collections::HashMap;

use super::input::VrInput;
use super::{finger_poses, VrState};

/// How far a resting index finger is curled on its trigger, and a thumb down on a button
/// (Reborn's `IndexRestCurl`, `ThumbDownCurl`).
const INDEX_REST: f32 = 0.3;
const THUMB_DOWN: f32 = 0.8;
/// The right hand's curls while the Pip-Boy is up: the index straight (Reborn's
/// `PointingCurls`).
pub const POINTING: [f32; 5] = [0.8, 0.0, 1.0, 1.0, 1.0];
/// The bend of a tracked finger's three joints together (degrees) read as open and as closed
/// [design: a straight finger still reads a little bent], and the thumb's two.
const FINGER_BEND: (f32, f32) = (25.0, 200.0);
const THUMB_BEND: (f32, f32) = (20.0, 90.0);

/// A finger bone by its name's tail: its place in [`finger_poses::FINGER_BONES`].
fn bone(tail: &str) -> Option<&'static finger_poses::FingerBone> {
    finger_poses::FINGER_BONES.iter().find(|b| b.name == tail)
}

/// A finger bone's local rotation at `curl` (0 open, 1 the fist): the left hand's poses, the
/// right's mirrored (vr/free_hands.rs).
pub fn bone_pose(tail: &str, right: bool, curl: f32) -> Option<Quat> {
    let b = bone(tail)?;
    let q = |m| Quat::from_mat3(&super::free_hands::side(m, right)).normalize();
    Some(q(b.open).slerp(q(b.closed), curl.clamp(0.0, 1.0)))
}

/// The curls of a tracked hand from its joints (OpenXR's `XrHandJointEXT` numbering): how
/// far each finger's segments turn from one another.
pub fn joint_curls(at: &dyn Fn(usize) -> Option<Vec3>) -> Option<[f32; 5]> {
    // The joints of each finger from the wrist out: the thumb has one fewer.
    let chains: [&[usize]; 5] = [&[2, 3, 4, 5], &[6, 7, 8, 9, 10], &[11, 12, 13, 14, 15], &[16, 17, 18, 19, 20], &[21, 22, 23, 24, 25]];
    let mut out = [0.0; 5];
    for (f, chain) in chains.iter().enumerate() {
        let points: Vec<Vec3> = chain.iter().map(|j| at(*j)).collect::<Option<_>>()?;
        let bend: f32 = points
            .windows(3)
            .map(|p| (p[1] - p[0]).angle_between(p[2] - p[1]))
            .filter(|a| a.is_finite())
            .sum::<f32>()
            .to_degrees();
        let (open, closed) = if f == 0 { THUMB_BEND } else { FINGER_BEND };
        out[f] = ((bend - open) / (closed - open)).clamp(0.0, 1.0);
    }
    Some(out)
}

/// A hand's curls without tracking, from what its fingers rest on (Reborn's
/// `vrOpenXrTouchFingerCurls`).
pub fn touch_curls(thumb_down: bool, index_on: bool, trigger: f32, squeeze: f32) -> [f32; 5] {
    let index = if index_on || trigger > 0.0 { INDEX_REST + (1.0 - INDEX_REST) * trigger.clamp(0.0, 1.0) } else { 0.0 };
    let s = squeeze.clamp(0.0, 1.0);
    [if thumb_down { THUMB_DOWN } else { 0.0 }, index, s, s, s]
}

/// Each finger's bones from the hand out: the fingers' metacarpals are in the hand (the
/// thumb has none).
const CHAINS: [[&str; 4]; 5] = [["", "Thumb1", "Thumb11", "Thumb12"], ["Hand01", "Finger1", "Finger11", "Finger12"], ["Hand02", "Finger2", "Finger21", "Finger22"], ["Hand03", "Finger3", "Finger31", "Finger32"], ["Hand04", "Finger4", "Finger41", "Finger42"]];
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

/// How fast a curl follows the controller, per second.
const FOLLOW: f32 = 20.0;

#[derive(Default)]
pub struct Curls {
    now: [[f32; 5]; 2],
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
    (0.009, [0.042, 0.026, 0.020], [60.0, 90.0, 60.0], 3),
    (0.026, [0.032, 0.020, 0.018], [60.0, 90.0, 60.0], 4),
];

/// One empty hand's finger joints: (joint entity, its turn open, bend at a full curl in
/// radians, which finger).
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

/// The fingers' curls now, per hand (left, right): thumb to little finger.
#[derive(Resource, Default)]
pub struct HandCurls(pub [[f32; 5]; 2]);

#[allow(clippy::too_many_arguments)]
pub fn finger_curls(
    vr: Res<VrInput>,
    state: Res<VrState>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    (pip, free): (Option<Res<nvf_play::pipboy::PipBoy>>, Res<super::free_hands::FreeHands>),
    time: Res<Time<Real>>,
    mut transforms: Query<&mut Transform>,
    mut c: Local<Curls>,
    mut out: ResMut<HandCurls>,
    (grabs, mut phys, globals): (Option<Res<nvf_play::hand_grab::HandGrabs>>, Option<ResMut<nvf_play::phys::PhysState>>, Query<&GlobalTransform>),
    (reload, throw, consume): (Option<Res<super::magazine::VrReload>>, Res<super::throw_arm::ThrowArm>, Res<super::consume::ConsumeByHand>),
) {
    let dt = time.delta_secs();
    let pip_up = pip.is_some_and(|p| p.phase != nvf_play::pipboy::Phase::Down);
    let trigger = [vr.trigger_l, vr.trigger_r];
    let squeeze = [vr.squeeze_l, vr.squeeze_r];
    let pressed = [vr.x_left(), vr.a || vr.b || vr.x || vr.y];
    let k = (FOLLOW * dt).min(1.0);
    for hand in 0..2 {
        let want = if pip_up && hand == 1 {
            POINTING
        } else {
            vr.tracked[hand].unwrap_or_else(|| touch_curls(vr.thumb_touch[hand] || pressed[hand], vr.index_touch[hand], trigger[hand], squeeze[hand]))
        };
        for f in 0..5 {
            let target = if state.tracking { want[f] } else { 0.0 };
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
                let node = |tail: &str| if tail.is_empty() { None } else { body.first_person_node(&format!("Bip01 {side} {tail}")) };
                let hand_at = node("Hand").and_then(|e| globals.get(e).ok()).map(|g| g.affine());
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
                                let Some(e) = node(tail) else {
                                    // The thumb has no metacarpal, nor may a rig's fingers.
                                    if k == 0 {
                                        continue;
                                    }
                                    return None;
                                };
                                let t = *transforms.get(e).ok()?;
                                let local = Transform { rotation: bone_pose(tail, hand == 1, curl).unwrap_or(t.rotation), ..t };
                                world = world * local.compute_affine();
                                if k > 0 {
                                    out[k - 1] = Vec3::from(world.translation);
                                }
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
        // The arms' own hands placed free at their controllers (vr/free_hands.rs): posed
        // by the player's fingers; elsewhere the game's animation has them.
        let rig = free.placed[hand];
        let side = if hand == 0 { "L" } else { "R" };
        for b in &finger_poses::FINGER_BONES {
            let Some(e) = body.first_person_node(&format!("Bip01 {side} {}", b.name)) else { continue };
            let Ok(mut t) = transforms.get_mut(e) else { continue };
            let base = match c.bones.get(&e) {
                Some(&(base, written)) if t.rotation.abs_diff_eq(written, 1e-6) => base,
                _ => t.rotation,
            };
            let curl = grab_blend(c.now[hand][b.finger], c.fitted[hand][b.finger], c.weight[hand]);
            let turned = if rig { bone_pose(b.name, hand == 1, curl).unwrap_or(base) } else { base };
            if t.rotation != turned {
                t.rotation = turned;
            }
            c.bones.insert(e, (base, turned));
        }
    }
    // A magazine in the left hand: its fingers as the reload clip holds it (Reborn's
    // `placeOtherHand` with the held part's fingers), blended in over the grab's time; so is
    // the lighter or a grenade's pin (vr/throw_parts.rs), and an item consumed (vr/consume.rs).
    let hold = reload.as_ref().and_then(|r| r.hold_fingers.as_ref()).or(throw.hold_fingers.as_ref()).or(consume.hold_fingers.as_ref());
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
    }

    #[test]
    fn every_finger_bone_has_its_poses() {
        for b in &finger_poses::FINGER_BONES {
            for m in [b.open, b.closed] {
                for right in [false, true] {
                    let r = super::super::free_hands::side(m, right);
                    assert!((r.determinant() - 1.0).abs() < 1e-3 && (r * r.transpose()).abs_diff_eq(Mat3::IDENTITY, 1e-3), "{}", b.name);
                }
            }
        }
        assert_eq!(bone("Finger31").unwrap().finger, 3);
        assert!(bone("Hand").is_none());
        // Open, the index stands nearly straight on its knuckle; closed it is bent well over.
        let open = bone_pose("Finger11", false, 0.0).unwrap();
        let fist = bone_pose("Finger11", false, 1.0).unwrap();
        assert!(open.angle_between(Quat::IDENTITY) < 0.2 && fist.angle_between(Quat::IDENTITY) > 1.5);
        assert_eq!(bone_pose("Finger11", false, 2.0), Some(fist), "never past the fist");
    }

    #[test]
    fn a_tracked_finger_curls_by_its_own_joints() {
        // Straight fingers along -Z; the index alone bent 70 degrees at each of three joints.
        let at = |bent: usize| {
            move |j: usize| {
                let chain_start = [2usize, 6, 11, 16, 21];
                let f = chain_start.iter().rposition(|s| j >= *s)?;
                let k = j - chain_start[f];
                let mut p = Vec3::new(f as f32 * 0.02, 0.0, 0.0);
                let mut a = 0.0f32;
                for _ in 0..k {
                    p += Vec3::new(0.0, -a.sin(), -a.cos()) * 0.03;
                    a += if f == bent { 70f32.to_radians() } else { 0.0 };
                }
                Some(p)
            }
        };
        let c = joint_curls(&at(1)).unwrap();
        assert!(c[1] > 0.8 && c[0] == 0.0 && c[2] == 0.0 && c[4] == 0.0, "{c:?}");
        assert!(joint_curls(&|_| None).is_none());
        assert_eq!(touch_curls(false, false, 0.0, 0.0), [0.0; 5], "nothing touched: the hand open");
        assert_eq!(touch_curls(true, true, 1.0, 1.0), [0.8, 1.0, 1.0, 1.0, 1.0]);
        assert_eq!(touch_curls(false, true, 0.0, 0.0)[1], 0.3);
    }
}
