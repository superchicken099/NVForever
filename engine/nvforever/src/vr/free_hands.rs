//! The game's own first-person hands at the controllers, as FNVVR Reborn draws them [observed:
//! the fork owner's FNVVR fork, src/d3d9/vr/vr_weapon_hand.h `VrFirstPersonMode::FreeHands`,
//! vr_weapon_hand.cpp `placeFreeHands`, `placeOtherHand`, `hideArms`, `FreeHandPose`]:
//!
//! - **Weapon holstered**: both hands are free. The first-person arms' rig is moved so that
//!   the right forearm carries the right hand onto its controller, in the free hand's pose
//!   (Reborn's measured pose of the left hand, mirrored), and the left forearm is placed so
//!   the left hand lands on its controller in that pose. The holstered weapon is hidden.
//! - **Weapon drawn**: the right hand holds it (vr/input.rs `hold_weapon`); the left hand,
//!   when it is not on the weapon with both hands, takes the free pose at its controller.
//! - **The arms** (the meshes skinned above the forearms: upper arms, shoulders, the body)
//!   are not drawn: what is weighted to the upper arms, shoulders and body is gathered at
//!   the elbow, and the sleeves are cut across the forearms just inside the far edge of the
//!   Pip-Boy's band, the same distance from the wrist on both arms; without a Pip-Boy they
//!   are cut at the wrists and only the hands are drawn [observed: `vr_sleeve_cut.h`,
//!   `placeSleeveCuts`; Reborn cuts with a clip plane, here the triangles beyond the cut,
//!   as posed when the shapes appear, are left out of a copy of the mesh].
//! - The fingers of a free hand curl with the triggers and grips (vr/fingers.rs).
//! - **A hand that holds something** (nvf_play `hand_grab`) is drawn on it (Reborn's
//!   `vrGrabHandCorrection`, `VrGrabHandGlue`): turned by the rotation from its own to the
//!   one it has on the body, then moved so the held point is where it is on the body; only
//!   what goes beyond 3 cm and 0.15 rad (the springs settling) moves it. Taken by touch, the
//!   palm also turns towards the point touched, up to 0.6 rad, about the held point (Reborn's
//!   `vrPalmTurn`; the palm faces the controller's -X on the right hand and +X on the left,
//!   OpenXR's grip pose [design: Reborn takes it from the finger bones]). It blends on and
//!   off over 0.12 s.
//!
//! In menus the lasers point and the arms and the weapon are not drawn, but for V.A.T.S., the
//! Caravan table and the slot machine, whose cards and lever the hands hold; nor while a
//! script holds the player still, moving and fighting both locked (Reborn's
//! `VrFirstPersonMode::Hidden`, `playerHeldStill`). While the Pip-Boy
//! is up both hands stay at their controllers, free, its device on the left wrist
//! (vr/pipboy.rs).

use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::math::Affine3A;
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

use super::input::{RightHandHolds, VrInput};
use super::VrState;

/// The free left hand's bone in its controller's frame (rows of the rotation: forward, up,
/// right; the offset in game units), Reborn's `FreeHandPose`, measured in game with the 9mm
/// pistol [observed: vr_weapon_hand.cpp].
const POSE_ROT: [[f32; 3]; 3] = [[0.995157, 0.0949835, 0.0253174], [0.0288025, -0.035501, -0.998955], [-0.0939852, 0.994846, -0.0380647]];
const POSE_AT: [f32; 3] = [-8.81553, -1.23918, -1.42719];
/// The left hand's and the forearm twist bone's local rotations in the forearm, Reborn's
/// `FreeHandWrist` and `FreeHandTwist`.
const WRIST: [[f32; 3]; 3] = [[0.992455, 0.114828, -0.0429711], [0.0934869, -0.481991, 0.871174], [0.0793239, -0.868619, -0.48909]];
const TWIST: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 0.850957, 0.525236], [0.0, -0.525236, 0.850957]];

/// A rotation given by rows (Gamebryo's `NiMatrix3`, which turns a column vector).
fn rows(m: [[f32; 3]; 3]) -> Mat3 {
    Mat3::from_cols_array_2d(&m).transpose()
}

/// The right hand's rotation from the left's: mirrored across the controller's right axis
/// (Reborn's `vrMirrorHandRotation`).
fn mirror(m: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut r = m;
    for i in 0..2 {
        r[i][2] = -m[i][2];
        r[2][i] = -m[2][i];
    }
    r
}

pub(crate) fn side(m: [[f32; 3]; 3], right: bool) -> Mat3 {
    rows(if right { mirror(m) } else { m })
}

/// The hand bone's pose (game space) for a controller turned `rot` (game space, its own
/// axes OpenXR's: -Z forward, +Y up, +X right) at `at`.
pub fn hand_target(rot: Quat, at: Vec3, right: bool) -> (Mat3, Vec3) {
    let frame = Mat3::from_cols(rot * Vec3::NEG_Z, rot * Vec3::Y, rot * Vec3::X);
    let offset = Vec3::new(POSE_AT[0], POSE_AT[1], if right { -POSE_AT[2] } else { POSE_AT[2] });
    (frame * side(POSE_ROT, right), at + frame * offset)
}

/// Which hands were placed on their controllers this frame (left, right): their fingers
/// curl (vr/fingers.rs).
#[derive(Resource, Default)]
pub struct FreeHands {
    pub placed: [bool; 2],
    /// The game's first-person body is drawn this frame: its own hands are on screen
    /// (placed here, on the weapon, at the Pip-Boy), so the stand-in blocks stay hidden
    /// (vr/input.rs `place_hands`; Reborn draws no hands of its own).
    pub body_drawn: bool,
    /// The body's hands are left out on purpose: a menu the lasers point at ([`arms_away`]), or
    /// the view from behind while the player eats, or the body on furniture, seen with its own.
    /// The stand-in blocks stay hidden then too [observed: rig 2026-12-24, grey blocks before
    /// the Reflectron, beside the meal and over a chair].
    pub none_wanted: bool,
    /// The left hand bone placed at its controller this frame (game space, the rig's
    /// parent's frame): a magazine it holds is drawn in it (vr/magazine.rs).
    pub left_hand: Option<Affine3A>,
}

/// The bones of a side, by Bip01 name.
fn names(right: bool) -> [String; 3] {
    let s = if right { "R" } else { "L" };
    [format!("Bip01 {s} Forearm"), format!("Bip01 {s} Hand"), format!("Bip01 {s} ForeTwist")]
}

/// Without its scale: the rotation of an affine.
fn rotation(a: &Affine3A) -> Quat {
    a.to_scale_rotation_translation().1
}

/// Whether the arms and the weapon are left out this frame: the lasers point at a menu
/// (`menu`), except where the hands are drawn in one (`shown`: the Pip-Boy, V.A.T.S., the
/// Caravan table, the slot machine), or a script holds the player still. Never while the game
/// loads (`loading`): the headset shows the loading panel alone then, and what is not drawn
/// behind it has its shaders built only once it is seen. The Pip-Boy was a grey shape at the
/// first look after a new build [observed: rig 2026-12-24, an empty shader store].
fn away(menu: bool, loading: bool, shown: bool, locks: Option<&nvf_play::control::ControlLocks>) -> bool {
    !loading && !shown && (menu || locks.is_some_and(|l| l.movement && l.fighting))
}

/// Before the arms are drawn: whether they are ([`away`]).
#[allow(clippy::type_complexity)]
pub fn arms_away(
    state: Res<VrState>,
    body: Option<ResMut<crate::player_body::PlayerBody>>,
    (play, pip, vats): (Option<Res<State<nvf_play::PlayState>>>, Option<Res<nvf_play::pipboy::PipBoy>>, Option<Res<nvf_play::vats_mode::VatsMode>>),
    (table, seat, locks): (Res<super::caravan_table::RoomTable>, Res<super::minigame_seat::MinigameSeat>, Option<Res<nvf_play::control::ControlLocks>>),
    paused: Option<Res<nvf_play::pause::Paused>>,
    (control, time): (Option<Res<nvf_play::control::PlayerControl>>, Res<Time>),
    (mut said, mut settle): (Local<Option<bool>>, Local<super::weapon_drawn::Settle>),
) {
    let Some(mut body) = body else { return };
    // A weapon just drawn that the game has not yet brought into the hand; one worn on the
    // fist, or none, is where the hand is.
    let held = body.first_person_held().filter(|h| h.prefix != "h2h" && control.is_some_and(|c| c.weapon_out)).zip(body.first_person_bone("Bip01 R Hand"));
    let weapon = held.as_ref().and_then(|_| body.first_person_placed()).and_then(|p| p.3);
    let hand = held.map_or(Vec3::ZERO, |(rig, (_, bone, _))| Vec3::from(rig.weapon.inverse().transform_point3a((rig.posed_root.compute_affine() * bone).translation)) / super::UNITS_PER_METER);
    if settle.update(weapon, hand, time.delta_secs()) && settle.away_time > 0.0 {
        info!("VR: the weapon just drawn was hidden for {:.2} s, while the game held the right hand up to {:.2} m from it", settle.away_time, settle.farthest);
    }
    let loading = play.as_ref().is_some_and(|s| *s.get() == nvf_play::PlayState::Loading);
    let menu = play.is_some_and(|s| *s.get() != nvf_play::PlayState::Playing) || paused.is_some_and(|p| p.0);
    let shown = pip.is_some_and(|p| p.phase != nvf_play::pipboy::Phase::Down)
        || vats.is_some_and(|v| v.active())
        || table.stands()
        || seat.game() == Some(super::minigame_seat::Game::Slots);
    let by_menu = away(menu, loading, shown, locks.as_deref());
    let hide = state.tracking && (by_menu || (settle.away() && !loading));
    if body.hands_away != hide {
        body.hands_away = hide;
        if by_menu && hide && *said != Some(menu) {
            *said = Some(menu);
            info!("VR: the arms and the weapon are not drawn while {}", if menu { "the lasers point at a menu" } else { "a script holds the player still" });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn free_hands(
    state: Res<VrState>,
    vr: Res<VrInput>,
    held: Res<RightHandHolds>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    (control, play, pip, table, seat, lever, furniture, combat): (
        Option<Res<nvf_play::control::PlayerControl>>,
        Option<Res<State<nvf_play::PlayState>>>,
        Option<Res<nvf_play::pipboy::PipBoy>>,
        Res<super::caravan_table::RoomTable>,
        Res<super::minigame_seat::MinigameSeat>,
        Res<super::slot_lever::LeverHands>,
        Option<Res<nvf_play::furniture::PlayerSeat>>,
        Option<Res<nvf_play::combat::Combat>>,
    ),
    mut out: ResMut<FreeHands>,
    mut transforms: Query<&mut Transform>,
    mut visibility: Query<&mut Visibility>,
    (mut said, mut hidden_weapon): (Local<[bool; 2]>, Local<Option<Entity>>),
    (grabs, time, mut glue): (Option<Res<nvf_play::hand_grab::HandGrabs>>, Res<Time<Real>>, Local<[Glue; 2]>),
    mut pip_told: Local<Option<(bool, bool, bool)>>,
) {
    out.placed = [false; 2];
    out.left_hand = None;
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing);
    // The Pip-Boy up, the arms stay at the controllers too, free (the game hides the weapon
    // and vr/input.rs `hold_weapon` holds none): it is on the left wrist, as Reborn's
    // (vr/pipboy.rs).
    let pip_up = pip.is_some_and(|p| p.phase != nvf_play::pipboy::Phase::Down);
    // At the Caravan table the hands hold cards and point, at the slot machine they pull its
    // lever: the arms follow them, no weapon.
    let at_table = table.stands() || seat.game() == Some(super::minigame_seat::Game::Slots);
    let weapon_out = control.as_ref().is_some_and(|c| c.weapon_out) && !pip_up && !at_table;
    let placed = body.as_ref().filter(|b| b.first_person_drawn()).and_then(|b| b.first_person_placed());
    out.body_drawn = placed.is_some();
    // On furniture the body is seen with its own hands (player_body.rs `Seen::on_furniture`).
    let on_furniture = furniture.is_some_and(|f| f.hold.is_some());
    out.none_wanted = !playing || on_furniture || state.behind.is_some() || body.as_ref().is_some_and(|b| b.hands_away);
    // What holds the arms while the Pip-Boy is up, told as it changes.
    let now = pip_up.then(|| (body.as_ref().is_some_and(|b| b.first_person_drawn()), placed.is_some(), state.tracking && playing));
    if now != *pip_told {
        *pip_told = now;
        if let Some((drawn, placed, on)) = now {
            info!("VR: the Pip-Boy up: the first-person arms drawn {drawn}, placed {placed}, the game playing {on} (the arms follow the controllers either way)");
        }
    }
    // The Pip-Boy is a menu (`PlayState::Menu`) but stays on the wrist: the arms keep to the
    // controllers [observed: rig 2026-12-20, in the Menu state the arms played the game's
    // raise clip and the device stood still in front of the eyes].
    let on = state.tracking && (playing || pip_up || at_table);
    // The holstered weapon comes back as soon as the hands are not free.
    let keep_hidden = on && !weapon_out && placed.is_some();
    if !keep_hidden {
        if let Some(e) = hidden_weapon.take() {
            if let Ok(mut v) = visibility.get_mut(e) {
                *v = Visibility::Inherited;
            }
        }
    }
    let (Some(body), Some((root, lens, posed_root, weapon_model))) = (body, placed) else { return };
    if !on {
        return;
    }
    let to_game = crate::world::game_to_bevy().rotation.inverse();
    // The hands kept on what they hold.
    let dt = time.delta_secs();
    for i in 0..2 {
        let (aim, palm) = if i == 0 { (vr.hand_l, vr.palm_l) } else { (vr.hand_r, vr.palm_r) };
        let held = grabs.as_ref().and_then(|g| g.held[i]).filter(|h| !h.pulled);
        let target = match (held, aim) {
            (Some(h), Some(aim)) => {
                let aim = state.to_world(&aim);
                let palm = palm.map_or(aim, |p| state.to_world(&p));
                if h.fresh || glue[i].palm.is_none_or(|(id, _)| id != h.on.form_id()) {
                    // Only towards a thing it touched [observed: rig 2026-12-24, a bottle pulled
                    // in turned the drawn fist 12 cm away from it].
                    let facing = aim.rotation * if i == 0 { Vec3::X } else { Vec3::NEG_X };
                    let turn = h.touched.map_or(Vec3::ZERO, |t| palm_turn(facing, palm.translation, to_game.inverse() * Vec3::from_array(t), MAX_PALM_TURN));
                    glue[i].palm = Some((h.on.form_id(), aim.rotation.inverse() * turn));
                }
                Some(correction(&h, aim.rotation, palm, glue[i].palm.map_or(Vec3::ZERO, |p| p.1), super::UNITS_PER_METER))
            }
            _ => {
                glue[i].palm = None;
                None
            }
        };
        glue[i].update(target, dt);
    }
    let controller = |i: usize, aim: Option<Transform>, palm: Option<Transform>| -> Option<(Quat, Vec3)> {
        let aim = state.to_world(&aim?);
        let at = palm.map_or(aim.translation, |p| state.to_world(&p).translation) + lever.shift[i];
        let (rot, at) = correct_hand(aim.rotation, at, &glue[i].last);
        Some((to_game * rot, to_game * at))
    };
    let right_c = controller(1, vr.hand_r, vr.palm_r);
    let left_c = controller(0, vr.hand_l, vr.palm_l);
    let posed = Affine3A::from_scale_rotation_translation(posed_root.scale, posed_root.rotation, posed_root.translation);
    // The rig's root as it stands now (game space): where hold_weapon put it with a weapon.
    let mut root_now = match transforms.get(root) {
        Ok(t) if weapon_out => Affine3A::from_scale_rotation_translation(t.scale, t.rotation, t.translation),
        _ => posed,
    };
    // Bare fists raised, or a weapon worn on the fist: the hand itself takes the free pose at
    // its controller, the rest of the rig with it as the game holds it (Reborn's `fist` in
    // `placeModel`); the weapon's node, which vr/input.rs `hold_weapon` put there, is not
    // where the hand is [observed: rig 2026-12-24, 10 cm above it].
    if weapon_out && held.0.is_some() && body.weapon_prefix() == "h2h" {
        let hand = body.first_person_bone(&names(true)[1]).map(|(_, h, _)| posed * h);
        if let (Some((rot, at)), Some(h)) = (right_c, hand) {
            root_now = rig_to_hand(&h, hand_target(rot, at, true)) * posed;
            if let Ok(mut t) = transforms.get_mut(root) {
                let (s, r, p) = root_now.to_scale_rotation_translation();
                *t = Transform { translation: p, rotation: r, scale: s };
            }
            // With no weapon at all the fingers are the player's, else the game's on its grip.
            out.placed[1] = !combat.is_some_and(|c| c.has_weapon());
        }
    }
    let wrist_m = |right: bool| side(WRIST, right);
    // The right hand, the weapon holstered: the rig moved so the right forearm carries the hand
    // onto its target at the free wrist's rotation (Reborn's `placeFreeHands`).
    if !weapon_out {
        let [fa, hd, tw] = names(true);
        if let (Some((rot, at)), Some((_, f, _)), Some((hand_e, h, _))) = (right_c, body.first_person_bone(&fa), body.first_person_bone(&hd)) {
            let (target_rot, target_at) = hand_target(rot, at, true);
            let f_world = posed * f;
            let h_world = posed * h;
            let f_rot = Mat3::from_quat(rotation(&f_world));
            let wrist = f_rot.transpose() * (Vec3::from(h_world.translation) - Vec3::from(f_world.translation));
            let target_forearm = target_rot * wrist_m(true).transpose();
            let rig_rot = target_forearm * f_rot.transpose();
            let rig_at = target_at - target_forearm * wrist - rig_rot * Vec3::from(f_world.translation);
            let rig = Affine3A::from_mat3_translation(rig_rot, rig_at);
            root_now = rig * posed;
            if let Some([outer, inner]) = lens {
                for e in [outer, inner] {
                    if let Ok(mut t) = transforms.get_mut(e) {
                        *t = Transform::IDENTITY;
                    }
                }
            }
            if let Ok(mut t) = transforms.get_mut(root) {
                let (s, r, p) = root_now.to_scale_rotation_translation();
                *t = Transform { translation: p, rotation: r, scale: s };
            }
            if let Ok(mut t) = transforms.get_mut(hand_e) {
                t.rotation = Quat::from_mat3(&wrist_m(true));
            }
            if let Some((twist_e, _, _)) = body.first_person_bone(&tw) {
                if let Ok(mut t) = transforms.get_mut(twist_e) {
                    t.rotation = Quat::from_mat3(&side(TWIST, true));
                }
            }
            out.placed[1] = true;
            if let Some(w) = weapon_model {
                if let Ok(mut v) = visibility.get_mut(w) {
                    if *v != Visibility::Hidden {
                        *v = Visibility::Hidden;
                    }
                    *hidden_weapon = Some(w);
                }
            }
            if !said[1] {
                said[1] = true;
                info!("VR: the weapon is holstered, both hands take the free pose around their controllers");
            }
        }
    }
    // The left hand, when it is not on the weapon (Reborn's `placeOtherHand`): its forearm
    // placed so the hand, at the free wrist's rotation, lands on its target.
    let on_weapon = weapon_out && (held.1.holding || held.1.braced);
    if !on_weapon && (!weapon_out || held.0.is_some()) {
        let [fa, hd, _] = names(false);
        if let Some((rot, at)) = left_c.filter(|_| body.first_person_bone(&fa).is_some() && body.first_person_bone(&hd).is_some()) {
            let (target_rot, target_at) = hand_target(rot, at, false);
            out.left_hand = place_left_hand(&body, &mut transforms, root_now, posed, target_rot, target_at);
            out.placed[0] = true;
            if !said[0] {
                said[0] = true;
                info!("VR: the left hand takes its free pose around its controller");
            }
        }
    }
}

/// The move of the whole rig that brings its hand bone, now at `hand`, to a target's turn and
/// place.
pub fn rig_to_hand(hand: &Affine3A, (rot, at): (Mat3, Vec3)) -> Affine3A {
    let turn = rot * Mat3::from_quat(rotation(hand)).transpose();
    Affine3A::from_mat3_translation(turn, at - turn * Vec3::from(hand.translation))
}

/// The left forearm placed so the hand bone, at the free wrist's rotation, lands at
/// `target_at` turned `target_rot` (game space), the rig's root standing at `root_now` and
/// the bones as posed under `posed`; the hand bone's place.
pub fn place_left_hand(body: &crate::player_body::PlayerBody, transforms: &mut Query<&mut Transform>, root_now: Affine3A, posed: Affine3A, target_rot: Mat3, target_at: Vec3) -> Option<Affine3A> {
    let [fa, hd, tw] = names(false);
    let ((fa_e, f, parent), (hand_e, h, _)) = body.first_person_bone(&fa).zip(body.first_person_bone(&hd))?;
    let wrist_m = side(WRIST, false);
    let (f_scale, f_q, f_at) = (posed * f).to_scale_rotation_translation();
    let h_world = posed * h;
    let wrist = Mat3::from_quat(f_q).transpose() * (Vec3::from(h_world.translation) - f_at);
    let world_rot = target_rot * wrist_m.transpose();
    let world_at = target_at - world_rot * wrist;
    let desired = Affine3A::from_scale_rotation_translation(f_scale, Quat::from_mat3(&world_rot), world_at);
    let local = (root_now * parent).inverse() * desired;
    if let Ok(mut t) = transforms.get_mut(fa_e) {
        let (s, r, p) = local.to_scale_rotation_translation();
        *t = Transform { translation: p, rotation: r, scale: s };
    }
    if let Some((twist_e, _, _)) = body.first_person_bone(&tw) {
        if let Ok(mut t) = transforms.get_mut(twist_e) {
            t.rotation = Quat::from_mat3(&side(TWIST, false));
        }
    }
    let mut t = transforms.get_mut(hand_e).ok()?;
    t.rotation = Quat::from_mat3(&wrist_m);
    Some(Affine3A::from_scale_rotation_translation(f_scale * t.scale, Quat::from_mat3(&target_rot), target_at))
}

/// The free left hand's turn in its controller's frame (x ahead, y up, z right).
pub fn left_hand_in_controller() -> Quat {
    Quat::from_mat3(&side(POSE_ROT, false))
}

/// The bones whose vertices stay drawn on the first-person arms: the forearms down.
fn kept_bone(name: &str) -> bool {
    ["Forearm", "ForeTwist", "Hand", "Finger", "Thumb", "Weapon"].iter().any(|k| name.contains(k))
}

/// Whether a mesh skinned to bones of these names lies on the body's bones alone, none of
/// them a forearm's or a hand's (nor the weapon's).
fn above_forearms<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    let mut any = false;
    for n in names {
        if !n.starts_with("Bip01") || kept_bone(n) {
            return false;
        }
        any = true;
    }
    any
}

/// Game units per metre [observed: the fork owner's FNVVR fork, vr_game_space.h
/// `VrGameUnitsPerMetre`].
const UNITS_PER_METRE: f32 = 69.99126;
/// The left sleeve is cut this far inside the Pip-Boy's band, metres [observed:
/// vr_weapon_hand.cpp `PipBoyBandOverlap`].
const BAND_OVERLAP: f32 = 0.015;
/// Frames a new set of first-person shapes is left to be posed before it is measured.
const SETTLE_FRAMES: u32 = 3;

/// Distance of `point` from the wrist towards the elbow, along the forearm (negative beyond
/// the wrist) [observed: vr_forearm_cut.h `vrDistanceTowardsElbow`].
pub fn towards_elbow(elbow: Vec3, wrist: Vec3, point: Vec3) -> f32 {
    let axis = wrist - elbow;
    let len = axis.length();
    if len <= 0.0 { 0.0 } else { (wrist - point).dot(axis) / len }
}

/// Where the sleeves are cut, from the wrist towards the elbow: just inside the far edge of
/// the Pip-Boy's band (its vertex furthest towards the elbow), the same on both arms; at the
/// wrist without a Pip-Boy, so that only the hands are drawn [observed: vr_weapon_hand.cpp
/// `placeSleeveCuts`, `measurePipBoyCut`]. `units_per_metre`: the scale of the space
/// measured in.
pub fn sleeve_cut(band_furthest: Option<f32>, units_per_metre: f32) -> f32 {
    band_furthest.map_or(0.0, |f| (f - BAND_OVERLAP * units_per_metre).max(0.0))
}

/// A sleeve's triangles cut at a plane, as Reborn's clip plane cuts them (dropping whole
/// triangles left a jagged end with flaps, the arm open to see through [the fork owner 2026-12-22]).
/// `value`: how far inside the cut each vertex is (negative outside). Returns the triangles
/// kept, the vertices made where edges cross the plane (`(inside, outside, share of the
/// way)`, numbered after the mesh's own) and the cut's rim, the edge each cut triangle
/// left on the plane, in the triangle's own direction.
pub fn clip_triangles(indices: impl Iterator<Item = u32>, value: &[f32]) -> (Vec<u32>, Vec<(u32, u32, f32)>, Vec<[u32; 2]>) {
    let all: Vec<u32> = indices.collect();
    let inside = |i: u32| value.get(i as usize).is_some_and(|v| *v >= 0.0);
    let (mut out, mut made, mut rim) = (Vec::with_capacity(all.len()), Vec::new(), Vec::new());
    let mut seen: HashMap<(u32, u32), u32> = HashMap::default();
    for t in all.as_chunks::<3>().0 {
        let n = t.iter().filter(|&&i| inside(i)).count();
        if n == 3 {
            out.extend_from_slice(t);
            continue;
        }
        if n == 0 || t.iter().any(|&i| i as usize >= value.len()) {
            continue;
        }
        // The kept part, walking the triangle's edges: a triangle or a quadrilateral.
        let mut poly = Vec::with_capacity(4);
        let mut on_plane = Vec::with_capacity(2);
        for k in 0..3 {
            let (p, q) = (t[k], t[(k + 1) % 3]);
            if inside(p) {
                poly.push(p);
            }
            if inside(p) != inside(q) {
                let (a, b) = if inside(p) { (p, q) } else { (q, p) };
                let new = *seen.entry((a, b)).or_insert_with(|| {
                    let (va, vb) = (value[a as usize], value[b as usize]);
                    made.push((a, b, (va / (va - vb)).clamp(0.0, 1.0)));
                    (value.len() + made.len() - 1) as u32
                });
                // Leaving the kept side starts the rim's edge, coming back ends it.
                on_plane.push((inside(p), new));
                poly.push(new);
            }
        }
        for k in 1..poly.len().saturating_sub(1) {
            out.extend_from_slice(&[poly[0], poly[k], poly[k + 1]]);
        }
        if let [(first_leaves, x), (_, y)] = on_plane[..] {
            rim.push(if first_leaves { [x, y] } else { [y, x] });
        }
    }
    (out, made, rim)
}

/// The sleeve's mesh cut at the plane and its end closed: the rim joined to its middle, one
/// for each arm (`arm` of a vertex: 0 or 1). None when nothing is left.
pub fn cut_sleeve(mesh: &Mesh, value: &[f32], arm: &[usize]) -> Option<Mesh> {
    use bevy::mesh::VertexAttributeValues as V;
    let indices = mesh.indices()?;
    let (mut tris, made, rim) = clip_triangles(indices.iter().map(|i| i as u32), value);
    if tris.is_empty() {
        return None;
    }
    let mut out = mesh.clone();
    // A middle vertex for each arm's rim, after the made ones.
    let sides: Vec<usize> = (0..2).filter(|s| rim.iter().any(|e| arm_of(e[0], value, &made, arm) == *s)).collect();
    let middle: Vec<(usize, Vec<u32>)> = sides.iter().map(|s| (*s, rim.iter().filter(|e| arm_of(e[0], value, &made, arm) == *s).map(|e| e[0]).collect())).collect();
    // The cap has vertices of its own (copies of the rim's), to be lit as a flat end.
    let first_middle = (value.len() + made.len()) as u32;
    let first_cap = first_middle + middle.len() as u32;
    let mut caps: Vec<[u32; 3]> = Vec::with_capacity(rim.len());
    for (n, (s, _)) in middle.iter().enumerate() {
        for e in rim.iter().filter(|e| arm_of(e[0], value, &made, arm) == *s) {
            // Against the rim's direction, so the cap faces out of the arm's end.
            let at = first_cap + 3 * caps.len() as u32;
            tris.extend_from_slice(&[at, at + 1, at + 2]);
            caps.push([e[1], e[0], first_middle + n as u32]);
        }
    }
    for (_, values) in out.attributes_mut() {
        macro_rules! grow {
            ($v:ident, $mix:expr) => {{
                for &(a, b, t) in &made {
                    let x = $mix($v[a as usize], $v[b as usize], t);
                    $v.push(x);
                }
                for (_, around) in &middle {
                    // The mean of the rim, a step at a time.
                    let mut mean = $v[around[0] as usize];
                    for (k, &i) in around.iter().enumerate().skip(1) {
                        mean = $mix(mean, $v[i as usize], 1.0 / (k as f32 + 1.0));
                    }
                    $v.push(mean);
                }
                for &i in caps.iter().flatten() {
                    let x = $v[i as usize];
                    $v.push(x);
                }
            }};
        }
        match values {
            V::Float32x2(v) => grow!(v, |a: [f32; 2], b: [f32; 2], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)),
            V::Float32x3(v) => grow!(v, |a: [f32; 3], b: [f32; 3], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)),
            // Tangents and joint weights: the inside end's (mixed weights would belong to
            // two different sets of joints).
            V::Float32x4(v) => grow!(v, |a: [f32; 4], _: [f32; 4], _: f32| a),
            V::Uint16x4(v) => grow!(v, |a: [u16; 4], _: [u16; 4], _: f32| a),
            V::Uint8x4(v) => grow!(v, |a: [u8; 4], _: [u8; 4], _: f32| a),
            V::Unorm8x4(v) => grow!(v, |a: [u8; 4], _: [u8; 4], _: f32| a),
            V::Float32(v) => grow!(v, |a: f32, b: f32, t: f32| a + (b - a) * t),
            V::Uint32(v) => grow!(v, |a: u32, _: u32, _: f32| a),
            _ => return None,
        }
    }
    light_the_caps(&mut out, first_cap as usize, caps.len());
    out.insert_indices(bevy::mesh::Indices::U32(tris));
    Some(out)
}

/// The normals of the caps' vertices (three for each of `count` triangles from `first`): the
/// way the whole cap of their arm faces (the rim's own normals point sideways and lit the
/// end wrongly).
fn light_the_caps(mesh: &mut Mesh, first: usize, count: usize) {
    use bevy::mesh::VertexAttributeValues as V;
    let Some(V::Float32x3(p)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { return };
    // The triangles of one cap share their middle point.
    let mut facing: HashMap<[u32; 3], Vec3> = HashMap::default();
    let key = |v: [f32; 3]| v.map(f32::to_bits);
    for t in (0..count).map(|k| first + 3 * k) {
        let [a, b, m] = [t, t + 1, t + 2].map(|i| Vec3::from(p[i]));
        *facing.entry(key(p[t + 2])).or_default() += (a - m).cross(b - m);
    }
    let normals: Vec<[f32; 3]> = (0..count).map(|k| facing[&key(p[first + 3 * k + 2])].normalize_or_zero().to_array()).collect();
    if let Some(V::Float32x3(n)) = mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL) {
        for (k, normal) in normals.into_iter().enumerate() {
            n[first + 3 * k..first + 3 * k + 3].fill(normal);
        }
    }
}

/// The arm of a vertex of [`clip_triangles`], a made one's that of its inside end.
fn arm_of(i: u32, value: &[f32], made: &[(u32, u32, f32)], arm: &[usize]) -> usize {
    let own = if (i as usize) < value.len() { i } else { made[i as usize - value.len()].0 };
    arm.get(own as usize).copied().unwrap_or(0)
}

/// The points the arms' other vertices are gathered at, per side (left, right): at each
/// elbow, of no size; and the shapes the sleeves were cut for.
#[derive(Default)]
pub struct Gather {
    points: Option<(Entity, [Entity; 2])>,
    done: HashSet<Entity>,
    /// The first-person shapes the cut was made for, and the frames they have been seen.
    shapes: Vec<Entity>,
    seen: u32,
    cut_for: Vec<Entity>,
    logged: bool,
    said_cut: Option<bool>,
}

/// A skinned shape's vertices where its joints put them now.
fn posed_positions(cpu: &Mesh, joints: &[Entity], inverse: &[Mat4], globals: &Query<&GlobalTransform>) -> Option<(Vec<Vec3>, Vec<[u16; 4]>, Vec<[f32; 4]>)> {
    use bevy::mesh::VertexAttributeValues as V;
    let Some(V::Float32x3(pos)) = cpu.attribute(Mesh::ATTRIBUTE_POSITION) else { return None };
    let Some(V::Uint16x4(idx)) = cpu.attribute(Mesh::ATTRIBUTE_JOINT_INDEX) else { return None };
    let Some(V::Float32x4(w)) = cpu.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT) else { return None };
    let mats: Vec<Mat4> = joints
        .iter()
        .zip(inverse)
        .map(|(j, inv)| globals.get(*j).map_or(Mat4::IDENTITY, |g| g.to_matrix()) * *inv)
        .collect();
    let posed = pos
        .iter()
        .zip(idx)
        .zip(w)
        .map(|((p, i), w)| {
            let p = Vec3::from(*p).extend(1.0);
            let mut out = Vec3::ZERO;
            for k in 0..4 {
                if w[k] > 0.0 {
                    if let Some(m) = mats.get(i[k] as usize) {
                        out += (*m * p).truncate() * w[k];
                    }
                }
            }
            out
        })
        .collect();
    Some((posed, idx.clone(), w.clone()))
}

/// The first-person arms' meshes drawn without their upper arms, shoulders and body (see the
/// module's doc): their joints above the forearms are pointed at a point of no size at the
/// elbow, once per mesh; and the sleeves are cut across the forearms, as Reborn's clip
/// plane cuts them: what lies further from the wrist than the cut, or belongs to no
/// forearm, is not drawn. Hands, the Pip-Boy and the weapon are not cut.
#[allow(clippy::too_many_arguments)]
pub fn gather_arms(
    mut commands: Commands,
    state: Res<VrState>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    mut meshes: Query<(Entity, &mut SkinnedMesh)>,
    names: Query<&Name>,
    shapes: Query<(Entity, &crate::player_body::FirstPersonShape, Has<crate::flashlight::PipBoyLightGlow>)>,
    globals: Query<&GlobalTransform>,
    binds: Res<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>,
    (mut mesh_assets, mut drawn): (ResMut<Assets<Mesh>>, Query<(&mut Mesh3d, &mut Visibility)>),
    mut g: Local<Gather>,
) {
    if !state.tracking {
        return;
    }
    let Some(body) = body else { return };
    let Some((root, ..)) = body.first_person_placed() else { return };
    let forearms = [body.first_person_bone("Bip01 L Forearm"), body.first_person_bone("Bip01 R Forearm")];
    let hands = [body.first_person_bone("Bip01 L Hand"), body.first_person_bone("Bip01 R Hand")];
    let ([Some((l, ..)), Some((r, ..))], [Some((lh, lh_model, _)), Some((hand, ..))]) = (forearms, hands) else { return };
    // A new rig (another outfit, a load) gets new points.
    if g.points.is_none_or(|(at, _)| at != root) {
        let point = |commands: &mut Commands, parent: Entity| commands.spawn((Name::new("VR elbow"), Transform::from_scale(Vec3::splat(1e-4)), Visibility::default(), ChildOf(parent))).id();
        g.points = Some((root, [point(&mut commands, l), point(&mut commands, r)]));
        g.done.clear();
    }
    let Some((_, points)) = g.points else { return };
    let Some(bones) = body.first_person_bone_names() else { return };
    let name_of = |j: Entity| -> Option<&str> { bones.get(&j).map(String::as_str).or_else(|| names.get(j).ok().map(Name::as_str)) };
    let mut gathered = 0;
    let mut meshes_cut = 0;
    let ours: HashMap<Entity, ()> = [l, r, hand].into_iter().map(|e| (e, ())).collect();
    for (e, mut skin) in &mut meshes {
        if g.done.contains(&e) {
            continue;
        }
        // The first-person rig's meshes: skinned to its forearms or right hand.
        if !skin.joints.iter().any(|j| ours.contains_key(j)) {
            continue;
        }
        g.done.insert(e);
        let mut changed = false;
        let joints: Vec<Entity> = skin
            .joints
            .iter()
            .map(|&j| {
                let Some(n) = name_of(j) else { return j };
                if kept_bone(n) || !n.starts_with("Bip01") {
                    return j;
                }
                changed = true;
                gathered += 1;
                if n.contains(" L ") { points[0] } else { points[1] }
            })
            .collect();
        if changed {
            skin.joints = joints;
            meshes_cut += 1;
        }
        // Placed away from where the game animates them, the hands are not culled by the
        // bounds of the game's pose.
        commands.entity(e).insert(NoFrustumCulling);
    }
    if meshes_cut > 0 && !g.logged {
        g.logged = true;
        info!("VR: the first-person arms are drawn from the forearms down ({gathered} joint(s) of {meshes_cut} mesh(es) gathered at the elbows)");
    }

    // The sleeve cut, made again whenever the first-person shapes change (an outfit, the
    // Pip-Boy put on), once they have been posed.
    let mut now: Vec<Entity> = shapes.iter().map(|(e, ..)| e).collect();
    now.sort();
    if now != g.shapes {
        g.shapes = now;
        g.seen = 0;
        return;
    }
    g.seen = g.seen.saturating_add(1);
    if g.seen < SETTLE_FRAMES || g.cut_for == g.shapes {
        return;
    }
    let pos = |e: Entity| globals.get(e).ok().map(|t| t.translation());
    let (Some(el), Some(wl), Some(er), Some(wr)) = (pos(l), pos(lh), pos(r), pos(hand)) else { return };
    // The space's scale: the forearm's world length over its length in the model.
    let model_len = forearms[0].map_or(0.0, |(_, m, _)| (lh_model.translation - m.translation).length());
    if model_len <= 1e-4 || (wl - el).length() <= 1e-6 {
        return;
    }
    let units = UNITS_PER_METRE * (wl - el).length() / model_len;
    // The Pip-Boy's band: its vertex furthest from the left wrist towards the elbow.
    let mut furthest: Option<f32> = None;
    let mut posed = HashMap::new();
    for (e, shape, light) in &shapes {
        // The light's sheet reaches far out of the band (Reborn measures only what is drawn).
        if light {
            continue;
        }
        let skinned = meshes.get(e).ok().and_then(|(_, skin)| posed_positions(&shape.cpu, &skin.joints, binds.get(&skin.inverse_bindposes)?, &globals));
        let p = match skinned {
            Some(p) => p,
            // A rigid shape (the Pip-Boy's parts): where its own transform puts it.
            None => {
                use bevy::mesh::VertexAttributeValues as V;
                let (Ok(gt), Some(V::Float32x3(pos))) = (globals.get(e), shape.cpu.attribute(Mesh::ATTRIBUTE_POSITION)) else { continue };
                (pos.iter().map(|p| gt.transform_point(Vec3::from(*p))).collect(), Vec::new(), Vec::new())
            }
        };
        if shape.pipboy {
            for v in &p.0 {
                let d = towards_elbow(el, wl, *v);
                furthest = Some(furthest.map_or(d, |f: f32| f.max(d)));
            }
        }
        posed.insert(e, p);
    }
    let cut = sleeve_cut(furthest, units);
    let (mut cut_meshes, mut hidden) = (0, 0);
    for (e, shape, _) in &shapes {
        // Sleeves: the shapes with joints above the forearms (gathered above), not the
        // Pip-Boy.
        if shape.pipboy {
            continue;
        }
        let Ok((_, skin)) = meshes.get(e) else { continue };
        // A short sleeve, a shoulder: nothing of it is on a forearm or a hand (Reborn's
        // `isArmMesh`, `isBodyMesh`). Left alone it hung in the air where the moved arm's
        // upper part would be [observed: rig 2026-12-23].
        if above_forearms(skin.joints.iter().filter_map(|j| name_of(*j))) {
            if let Ok((_, mut vis)) = drawn.get_mut(e) {
                *vis = Visibility::Hidden;
                hidden += 1;
            }
            continue;
        }
        if !skin.joints.iter().any(|j| *j == points[0] || *j == points[1]) {
            continue;
        }
        let Some((p, idx, w)) = posed.get(&e) else { continue };
        let side = |i: u16| -> Option<usize> {
            let j = *skin.joints.get(i as usize)?;
            if j == points[0] || j == points[1] {
                return None;
            }
            let n = name_of(j)?;
            if !kept_bone(n) {
                return None;
            }
            if n.contains(" L ") { Some(0) } else if n.contains(" R ") { Some(1) } else { None }
        };
        // How far inside its arm's cut each vertex is; what is not forearm's is outside.
        let (value, arm): (Vec<f32>, Vec<usize>) = p
            .iter()
            .zip(idx)
            .zip(w)
            .map(|((v, i), w)| {
                // The vertex's arm: that of its heaviest joint, else of the nearer wrist.
                let k = (0..4).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap_or(0);
                let own = side(i[k]);
                let arm = own.unwrap_or(if v.distance_squared(wl) <= v.distance_squared(wr) { 0 } else { 1 });
                let (elbow, wrist) = if arm == 0 { (el, wl) } else { (er, wr) };
                let inside = cut - towards_elbow(elbow, wrist, *v);
                (if own.is_some() { inside } else { inside.min(-1e-3) }, arm)
            })
            .unzip();
        let Ok((mut mesh3d, mut vis)) = drawn.get_mut(e) else { continue };
        match cut_sleeve(&shape.cpu, &value, &arm) {
            Some(m) => mesh3d.0 = mesh_assets.add(m),
            None => *vis = Visibility::Hidden,
        }
        cut_meshes += 1;
    }
    g.cut_for = g.shapes.clone();
    if hidden > 0 {
        info!("VR: {hidden} first-person mesh(es) of the upper arms and the body are not drawn");
    }
    let under = furthest.is_some();
    let pipboy_shapes = shapes.iter().filter(|(_, s, _)| s.pipboy).count();
    debug!("VR: sleeve cut over {} first-person shape(s), {pipboy_shapes} of the Pip-Boy, {} posed", g.shapes.len(), posed.len());
    if g.said_cut != Some(under) {
        g.said_cut = Some(under);
        if under {
            info!("VR: sleeves are cut {:.1} cm from the wrists, under the Pip-Boy's band ({cut_meshes} mesh(es))", cut / units * 100.0);
        } else {
            info!("VR: no Pip-Boy on the left forearm, the sleeves are cut at the wrists and only the hands are drawn ({cut_meshes} mesh(es))");
        }
    }
}

/// What the physics a frame earlier leaves out (Reborn's `SettleDistance`, metres, and
/// `SettleAngle`).
const SETTLE_DISTANCE: f32 = 0.03;
const SETTLE_ANGLE: f32 = 0.15;
/// The largest turn of the palm towards the point touched (Reborn's `MaxPalmTurn`).
const MAX_PALM_TURN: f32 = 0.6;
/// Seconds to blend the hand onto or off what it holds (Reborn's `VrGrabHandGlue::BlendTime`).
const GLUE_BLEND: f32 = 0.12;

/// How far a drawn hand is moved from its controller to stay on what it holds (Reborn's
/// `VrGrabCorrection`): a turn (axis × angle, world), a move after it, the palm's turn
/// (axis × angle in the hand's frame) and the held point (the hand's frame).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Correction {
    pub rot: Vec3,
    pub shift: Vec3,
    pub palm: Vec3,
    pub pivot: Vec3,
}

impl Correction {
    fn lerp(&self, o: &Correction, t: f32) -> Correction {
        Correction { rot: self.rot.lerp(o.rot, t), shift: self.shift.lerp(o.shift, t), palm: self.palm.lerp(o.palm, t), pivot: self.pivot.lerp(o.pivot, t) }
    }
}

/// Brings the drawn hand onto what it holds and back smoothly (Reborn's `VrGrabHandGlue`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Glue {
    from: Correction,
    pub last: Correction,
    blend: f32,
    holding: bool,
    /// The palm's turn taken when the hand touched it (the reference, the hand's frame).
    palm: Option<(u32, Vec3)>,
}

impl Glue {
    pub fn update(&mut self, target: Option<Correction>, dt: f32) -> Correction {
        let holding = target.is_some();
        if holding != self.holding {
            self.from = self.last;
            self.blend = 0.0;
            self.holding = holding;
        }
        self.blend = (self.blend + dt / GLUE_BLEND).min(1.0);
        self.last = self.from.lerp(&target.unwrap_or_default(), self.blend);
        self.last
    }
}

/// The part of `v` beyond `settle`.
fn beyond(v: Vec3, settle: f32) -> Vec3 {
    let l = v.length();
    if l > settle { v * ((l - settle) / l) } else { Vec3::ZERO }
}

/// Reborn's `vrPalmTurn`: the turn (axis × angle, world) that brings the palm's facing
/// towards a point the hand touches, at most `max`.
pub fn palm_turn(palm: Vec3, centre: Vec3, point: Vec3, max: f32) -> Vec3 {
    let towards = point - centre;
    let d = towards.length();
    if d <= 1e-3 || palm.length() <= 0.5 {
        return Vec3::ZERO;
    }
    let towards = towards / d;
    let axis = palm.cross(towards);
    let sine = axis.length();
    if sine <= 1e-4 {
        return Vec3::ZERO;
    }
    let angle = sine.atan2(palm.dot(towards)).min(max);
    axis * (angle / sine)
}

/// Reborn's `vrGrabHandCorrection` for a hand (Bevy world): `aim` the hand's drawn
/// rotation, `palm` the controller's palm (where the grab measured the held point from).
fn correction(h: &nvf_play::hand_grab::HandHeld, aim: Quat, palm: Transform, palm_turn_local: Vec3, upm: f32) -> Correction {
    // Game space to Bevy: the frame the grab measured the offset in is the palm's own turned
    // into game space (nvf_play `hand_grab::HandInput::rot`).
    let to_bevy = crate::world::game_to_bevy().rotation;
    let conj = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    let off = palm.rotation * (conj.inverse() * Vec3::from_array(h.offset));
    let point = to_bevy * Vec3::from_array(h.point);
    let rot = h.on_body.map_or(Vec3::ZERO, |[x, y, z, w]| {
        let on_body = conj.inverse() * Quat::from_xyzw(x, y, z, w).normalize() * conj;
        let mut d = on_body * palm.rotation.inverse();
        if d.w < 0.0 {
            d = -d;
        }
        beyond(d.to_scaled_axis(), SETTLE_ANGLE)
    });
    let turned = Quat::from_scaled_axis(rot) * off;
    let shift = beyond(point - turned - palm.translation, SETTLE_DISTANCE * upm);
    Correction { rot, shift, palm: palm_turn_local, pivot: aim.inverse() * off }
}

/// Reborn's `vrGrabCorrectHand`: the hand moved and turned onto what it holds, then its palm
/// turned about the held point.
pub fn correct_hand(rot: Quat, at: Vec3, c: &Correction) -> (Quat, Vec3) {
    let mut q = Quat::from_scaled_axis(c.rot) * rot;
    let mut p = at + c.shift;
    let palm = q * c.palm;
    if palm.length() > 1e-6 {
        let pivot = p + q * c.pivot;
        let r = Quat::from_scaled_axis(palm);
        q = r * q;
        p = pivot + r * (p - pivot);
    }
    (q, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arms_leave_a_menu_but_not_the_loading_screen() {
        let still = nvf_play::control::ControlLocks { movement: true, fighting: true, ..Default::default() };
        assert!(away(true, false, false, None), "the lasers work a menu");
        assert!(!away(true, false, true, None), "the Pip-Boy is on the arm");
        assert!(away(false, false, false, Some(&still)), "a script holds the player still");
        assert!(!away(false, false, false, None));
        // Loading counts as a menu too; the arms are drawn behind it, for their shaders.
        assert!(!away(true, true, false, Some(&still)));
    }

    #[test]
    fn meshes_of_the_upper_arms_alone_are_told_from_sleeves() {
        let above = |n: &[&str]| above_forearms(n.iter().copied());
        assert!(above(&["Bip01 L UpperArm", "Bip01 L UpArmTwist", "Bip01 Spine2"]), "a short sleeve");
        assert!(!above(&["Bip01 R UpperArm", "Bip01 R Forearm"]), "a long sleeve is cut");
        assert!(!above(&["Bip01 L Hand"]) && !above(&["Weapon"]) && !above(&["VR elbow", "Bip01 L UpperArm"]));
        assert!(!above(&[]), "nothing known of it: left alone");
    }

    #[test]
    fn a_fist_brings_the_rig_so_that_the_hand_not_the_weapon_s_node_is_at_the_controller() {
        let posed = Affine3A::from_scale_rotation_translation(Vec3::ONE, Quat::from_rotation_z(0.7), Vec3::new(30.0, -4.0, 110.0));
        let bone = Affine3A::from_scale_rotation_translation(Vec3::ONE, Quat::from_rotation_x(1.1), Vec3::new(3.0, 12.0, -9.0));
        let controller = (Quat::from_rotation_y(0.4), Vec3::new(5.0, 6.0, 7.0));
        let (rot, at) = hand_target(controller.0, controller.1, true);
        let hand = rig_to_hand(&(posed * bone), (rot, at)) * posed * bone;
        assert!((Vec3::from(hand.translation) - at).length() < 1e-3);
        assert!((rotation(&hand) * Vec3::X - rot * Vec3::X).length() < 1e-4);
        // Reborn's free hand: 8.8 units behind the controller, 1.2 under it.
        let local = controller.0.inverse() * (at - controller.1);
        assert!((local.z - 8.81553).abs() < 1e-3 && (local.y + 1.23918).abs() < 1e-3, "{local}");
    }

    #[test]
    fn the_sleeves_are_cut_inside_the_band_or_at_the_wrists() {
        let (elbow, wrist) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -10.0));
        assert!((towards_elbow(elbow, wrist, Vec3::new(1.0, 0.0, -7.0)) - 3.0).abs() < 1e-5);
        assert!(towards_elbow(elbow, wrist, Vec3::new(0.0, 0.0, -12.0)) < 0.0, "beyond the wrist");
        // A band reaching 7 units up the forearm: the cut 1.5 cm inside it.
        assert!((sleeve_cut(Some(7.0), UNITS_PER_METRE) - (7.0 - 0.015 * UNITS_PER_METRE)).abs() < 1e-4);
        assert_eq!(sleeve_cut(None, UNITS_PER_METRE), 0.0, "no Pip-Boy: only the hands");
        // A triangle with one corner beyond the cut keeps its part inside (a quadrilateral,
        // two triangles) and leaves its edge on the plane.
        let value = [1.0, 1.0, 1.0, -1.0];
        let (tris, made, rim) = clip_triangles([0, 1, 2, 1, 3, 2].into_iter(), &value);
        assert_eq!(made, vec![(1, 3, 0.5), (2, 3, 0.5)]);
        assert_eq!(tris, vec![0, 1, 2, 1, 4, 5, 1, 5, 2]);
        assert_eq!(rim, vec![[4, 5]]);
        // With two beyond it, the corner left is a triangle; with all, nothing.
        let (tris, _, rim) = clip_triangles([0, 3, 4].into_iter(), &[1.0, 0.0, 0.0, -1.0, -3.0]);
        assert_eq!((tris.len(), rim.len()), (3, 1));
        assert!(clip_triangles([3, 3, 3].into_iter(), &value).0.is_empty());
    }

    #[test]
    fn reborns_rotations_are_rotations_and_the_mirror_keeps_them_so() {
        for m in [POSE_ROT, WRIST, TWIST] {
            for r in [rows(m), rows(mirror(m))] {
                assert!((r.determinant() - 1.0).abs() < 1e-3, "{r:?}");
                assert!((r * r.transpose()).abs_diff_eq(Mat3::IDENTITY, 1e-3));
            }
        }
    }

    #[test]
    fn the_free_hand_sits_behind_the_controller_and_the_right_one_is_the_left_mirrored() {
        // A controller pointing north (game +Y), up +Z: OpenXR's -Z forward is north.
        let rot = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        assert!((rot * Vec3::NEG_Z).abs_diff_eq(Vec3::Y, 1e-6) && (rot * Vec3::Y).abs_diff_eq(Vec3::Z, 1e-6));
        let (_, l) = hand_target(rot, Vec3::ZERO, false);
        let (_, r) = hand_target(rot, Vec3::ZERO, true);
        assert!(l.y < -8.0 && r.y < -8.0, "about 8.8 units behind the controller: {l} {r}");
        assert!((l.x + r.x).abs() < 1e-3, "mirrored across the right axis: {l} {r}");
    }

    #[test]
    fn the_hands_and_forearms_stay_and_the_rest_is_gathered() {
        assert!(kept_bone("Bip01 L Forearm") && kept_bone("Bip01 R ForeTwist") && kept_bone("Bip01 R Finger21") && kept_bone("Bip01 L Thumb12"));
        assert!(!kept_bone("Bip01 L UpperArm") && !kept_bone("Bip01 R Clavicle") && !kept_bone("Bip01 Spine2") && !kept_bone("Bip01 L UpArmTwistBone01"));
    }

    #[test]
    fn a_held_hand_is_drawn_on_the_object_and_blends_back_off() {
        let c = Correction { shift: Vec3::new(0.0, 2.0, 0.0), ..default() };
        let (q, p) = correct_hand(Quat::IDENTITY, Vec3::ZERO, &c);
        assert_eq!((q, p), (Quat::IDENTITY, Vec3::new(0.0, 2.0, 0.0)));
        // The palm turned about the held point keeps that point where it is.
        let c = Correction { palm: Vec3::new(0.0, 0.0, 0.5), pivot: Vec3::new(1.0, 0.0, 0.0), ..default() };
        let (q, p) = correct_hand(Quat::IDENTITY, Vec3::ZERO, &c);
        assert!(((p + q * Vec3::X) - Vec3::X).length() < 1e-5);
        assert!(palm_turn(Vec3::X, Vec3::ZERO, Vec3::Y * 5.0, 0.6).length() - 0.6 < 1e-5);
        assert_eq!(palm_turn(Vec3::X, Vec3::ZERO, Vec3::X * 5.0, 0.6), Vec3::ZERO, "already facing it");
        assert_eq!(beyond(Vec3::new(0.02, 0.0, 0.0), 0.03), Vec3::ZERO, "the springs settling move nothing");
        let mut g = Glue::default();
        let on = Correction { shift: Vec3::X, ..default() };
        g.update(Some(on), 0.06);
        assert!((g.last.shift.x - 0.5).abs() < 1e-5, "halfway after half the blend");
        g.update(Some(on), 0.06);
        assert_eq!(g.last.shift, Vec3::X);
        g.update(None, 0.06);
        assert!((g.last.shift.x - 0.5).abs() < 1e-5, "and back off");
    }
}
