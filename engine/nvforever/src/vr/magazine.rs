//! The weapon's own parts in the reload by hand (vr/reload.rs), as FNVVR Reborn finds and
//! draws them [observed: the fork owner's FNVVR fork, src/d3d9/vr/vr_weapon_parts.h,
//! vr_reload_animation.h and .cpp, vr_weapon_hand.cpp `findAction`, `placeMagazine`,
//! `openAction`, vr_part_highlight.h, vr_manual_reload.cpp `showNoAmmo`]:
//!
//! - **The parts**: the nodes of the weapon's model named "##…" (vr/reload.rs `classify`; a
//!   node before its geometry, one with anything under it before an empty one of the same
//!   name, the nearest the root first). What the hand loads the weapon with is its magazine;
//!   for a weapon loaded round by round (but a revolver) the round its reload clip carries
//!   in; for a break action (a "stock" part and no magazine) its shells; for a revolver (a
//!   pistol with a speed loader, or one loaded round by round with a loading gate) its speed
//!   loader; for a launcher with no magazine its missile or mini-nuke. A rack part (slide, bolt, lever) and a lock over the magazine, but not on an
//!   action that opens; a break action's stock, a revolver's gate or crane, which open.
//! - **Their motion**: read from the weapon's reload clip, without playing it: the tracks on
//!   the part and on its named parents, sampled 60 times a second in the weapon's frame. The
//!   magazine's way out and when it goes out and in (`find_magazine_timing`); a round's or
//!   speed loader's place and way in (`find_round_timing`); the rack part's way back, travel
//!   and poses along it (`find_rack_motion`; 4 cm straight back when no clip pulls it, as a
//!   lever that only turns); the open pose of the action and of the lock (`find_opening`; for
//!   a revolver the speed loader's named parent turned most); the loop that loads one round
//!   (to its `Hit` key, or 0.2 s past the round's place). Without a clip that moves the
//!   magazine it comes straight out under the weapon (the hand's down) [design: Reborn takes
//!   the way away from the model's middle].
//! - **Their sounds**: the clip's `Sound:` keys within 0.4 s of those times (the magazine out
//!   and in, the rack from its start to its return, the action and the lock opening and
//!   shutting; every key of the loading loop, as the loop crosses it), played where the
//!   part is.
//! - **Drawn**: the magazine slides along its well with the hand, is held in the left hand as
//!   it sits in the weapon held like the controller (a round between the fingers, 5 cm ahead
//!   of the grip), and is gone from the weapon while out; the rack part is pulled back along
//!   its poses (all the way while locked back, 30 % while jammed); the lock turns; an open
//!   action takes the clip's open pose; a break action's other shells are gone while it is
//!   emptied. The game's clips hide some loads but for the reload clip, which is not played:
//!   what the hand holds is shown whatever they say, and so is a launcher's round in its tube.
//! - **The parts to work glow** in the HUD's colour, pulsing as the enemy bar's ticks do
//!   (Reborn's "as V.A.T.S. highlights a limb"; here the parts' own surfaces lit [design]).
//! - **No rounds**: reaching behind the back with none left shows the game's
//!   `sVATSMessageNoAmmo` in the corner with `UIPopUpMessageGeneral`, at most every 2 s.
//!
//! Positions are game units in the world (Bevy space); the rig's root is in game space
//! (vr/input.rs `hold_weapon`).

use bevy::math::Affine3A;
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

use nvf_assets::anim_play::Clip;
use nvf_assets::nif_material::NifMaterial;

use super::input::{RightHandHolds, VrInput};
use super::reload::{self, Cue, Geometry, LoopTiming, MagazineState, ManualReload, PartKind, Sample};
use super::VrState;

/// The clip is read this many times a second (Reborn's `SamplesPerSecond`).
const SAMPLES: f32 = 60.0;
/// Sounds within this of a part's time are its (Reborn's `SoundWindow`).
const SOUND_WINDOW: f32 = 0.4;
/// A loop without a `Hit` key after the round's place ends this long after it (Reborn's
/// `LoopAfterPlace`).
const LOOP_AFTER_PLACE: f32 = 0.2;
/// A round held between the fingers sits this far ahead of the grip, metres.
pub const PINCH_AHEAD: f32 = 0.05;
/// The loading port's mouth: this far out of the round's place along its way in, metres.
const PORT_OUT: f32 = 0.03;
/// The no ammo message's sound (Reborn's `NoAmmoSound`).
const NO_AMMO_SOUND: &str = "UIPopUpMessageGeneral";
/// The action's swing open or shut (Reborn's `ActionSwingTime`), seconds.
const ACTION_SWING: f32 = 0.15;
/// The magazine's blend between the well and the hand (Reborn's `MagazineBlendTime`).
const MAGAZINE_BLEND: f32 = 0.12;
const SAD_ICON: &str = "interface\\icons\\message icons\\glow_message_vaultboy_sad.dds";

/// A named part of the model and its rest pose (the parent's frame).
#[derive(Debug, Clone)]
struct Part {
    e: Entity,
    name: String,
    rest: Transform,
    /// What this system last wrote to it: another value means the animator posed it.
    written: Option<Transform>,
    /// Its meshes' centre in its own frame, once measured.
    centre: Option<Vec3>,
}

impl Part {
    fn centre(&self) -> Vec3 {
        self.centre.unwrap_or(Vec3::ZERO)
    }
}

/// The way back in the weapon's frame, and how far (metres), of a rack part the reload clip does
/// not pull (Reborn's `FallbackRackAxis`, `FallbackRackTravel`).
const RACK_FALLBACK: (Vec3, f32) = (Vec3::NEG_X, 0.04);
/// The way in from the port's mouth of a round going in, metres (Reborn's
/// `RoundPortEntrance`).
const ROUND_ENTRANCE: f32 = 0.04;
/// The clip's left hand holds the rack part all the way back when that is this near its
/// bone, metres (Reborn's `RackHeldReach`).
const RACK_HELD_REACH: f32 = 0.15;

/// What the reload clip says about the weapon's parts, in the weapon node's frame (x along
/// the barrel, y up, z right: the arms move it under the root with the game's poses, the
/// parts' places in it stay; metres where said).
#[derive(Debug, Clone, Default)]
struct Read {
    /// Unit way the magazine comes out.
    axis: Option<Vec3>,
    /// The rack's unit way back, travel (metres), and its local poses from home
    /// to all the way back with how far back each is (metres).
    rack: Option<(Vec3, f32, Vec<(f32, Transform)>)>,
    /// The action's (or crane's) part and its open local pose.
    hinge_open: Option<(usize, Transform)>,
    /// The lock over the magazine.
    lock: Option<LockRead>,
    round_loop: Option<LoopTiming>,
    /// Where a round or speed loader comes to rest: its centre, and its node's pose.
    round_place: Option<Vec3>,
    place: Option<Affine3A>,
    /// The side a revolver's cylinder swings out to: 1 right, -1 left (Reborn's
    /// `VrHingeAnimation::flick`).
    flick: Option<f32>,
    sounds: HashMap<CueKey, String>,
    /// How the clip's left hand holds the new magazine (Reborn's `VrReloadAnimation`
    /// `magazineInHand`, `fingers`).
    hold: Option<Hold>,
    /// How it holds the rack part all the way back.
    rack_hold: Option<Hold>,
    loop_sounds: Vec<(f32, String)>,
}

/// The new magazine in the left hand as the reload clip holds it [observed: the fork owner's FNVVR
/// fork, vr_reload_animation.cpp: the clip's left hand bone and magazine part at the time
/// the hand carries it, else the last before it goes in].
#[derive(Debug, Clone, Default)]
struct Hold {
    /// The magazine part's node in the left hand bone's frame.
    in_hand: Affine3A,
    /// The finger bones below the hand the clip turns then, and their local turns.
    fingers: Vec<(String, Quat)>,
}

/// Farther from the hand bone than this (metres) the clip's hand never carries its magazine:
/// it is held between the fingers (Reborn's `MagazineHandReach`: the Gatling laser's stays
/// over 50 cm away).
const MAGAZINE_HAND_REACH: f32 = 0.3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum CueKey {
    Out,
    In,
    Rack,
    HingeOpen,
    HingeClose,
    LockOpen,
    LockClose,
}

/// The lock over a magazine as the reload clip turns it. Shut is how the clip starts with it,
/// which is not always how the model has it: the grenade machinegun's stands open there
/// (Reborn's `readHinge` with `closedAtStart`).
#[derive(Debug, Clone, Copy)]
struct LockRead {
    /// Its local poses.
    shut: Transform,
    open: Transform,
    /// The unit axis it opens about, in the weapon node's frame, and how far (radians).
    axis: Vec3,
    angle: f32,
}

/// The weapon in the hand, its parts and what its clip said.
#[derive(Default)]
pub struct Found {
    hold_said: bool,
    root: Option<Entity>,
    weapon: Option<fnv_sim::FormId>,
    looping: bool,
    clip: Option<usize>,
    parts: Vec<Part>,
    magazine: Option<usize>,
    rack: Option<usize>,
    hinge: Option<usize>,
    lock: Option<usize>,
    /// A break action's other shells, or a revolver's cartridges (not those of its speed
    /// loader), hidden while it is emptied (Reborn's `hideCylinder`).
    others: Vec<usize>,
    fired: bool,
    swing: bool,
    bolt: bool,
    read: Read,
    told: bool,
    tries: u32,
    /// How far the action has swung open, 0 to 1 (Reborn's `m_actionSwing`, 0.15 s).
    action_swing: f32,
    /// The magazine's last drawn pose and the blend from it after a change between seating
    /// and the hand (Reborn's `m_magazineBlend`, 0.12 s).
    mag_drawn: Option<Transform>,
    mag_from: Option<Transform>,
    mag_blend: f32,
    mag_was: MagazineState,
    loading_was: bool,
}

/// The reload's state between frames (vr/reload.rs), what the hands take this frame, and
/// what the parts are to show.
#[derive(Resource, Default)]
pub struct VrReload {
    pub manual: ManualReload,
    geometry: Option<Geometry>,
    /// The left trigger is the reload's until let go: not the game's aim.
    pub left_trigger_taken: bool,
    /// A press of A goes to the weapon (not the game's Activate); X changes the ammunition in
    /// the hand (not the game's Reload).
    pub take_a: bool,
    pub take_x: bool,
    /// While the left hand holds the magazine: its finger bones' turns from the clip
    /// (vr/fingers.rs poses the hand with them).
    pub hold_fingers: Option<Vec<(String, Quat)>>,
    /// The held magazine's centre in the left controller's frame, as drawn in the game's
    /// hand: the gestures measure from it, so the magazine seen goes into the well (Reborn's
    /// `held`, the middle of the magazine in the hand).
    held_in_left: Option<Vec3>,
    cues: Vec<(Cue, Vec3)>,
    looped: Option<(f32, f32)>,
    no_ammo: bool,
    /// The name of the ammunition there is none of, for that message.
    wanted: Option<String>,
    trigger_was: bool,
    /// The left grip as latched here: the reload's, `VrInput::grip_l` is let go of meanwhile.
    grip_was: f32,
    /// The left grip held now is the reload's until it is let go: it holds neither the weapon
    /// nor anything else.
    grip_taken: bool,
    a_was: bool,
    x_was: bool,
    glow: reload::Parts,
    /// The left hand holds ammunition of a weapon that takes several types: its name and the
    /// rounds held, and whether another type is held (the label above the hand, hand_hud.rs).
    pub label: Option<(String, u32, bool)>,
}

impl VrReload {
    /// Where the model's own magazine part sits (Bevy space), when it has one.
    pub fn well(&self) -> Option<Vec3> {
        self.geometry.map(|g| g.well)
    }
}

/// Before the pad is fed (PreUpdate): the left hand's reload gestures (vr/reload.rs).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn reload_hands(
    mut r: ResMut<VrReload>,
    mut vr: ResMut<VrInput>,
    state: Res<VrState>,
    comfort: Res<super::comfort::VrComfort>,
    held: Res<RightHandHolds>,
    mut game: ResMut<nvf_play::HandReload>,
    control: Option<Res<nvf_play::control::PlayerControl>>,
    (play, paused, vats, target): (Option<Res<State<nvf_play::PlayState>>>, Option<Res<nvf_play::pause::Paused>>, Option<Res<nvf_play::vats_mode::VatsMode>>, Option<Res<nvf_play::activate::Target>>),
    time: Res<Time<Real>>,
) {
    let r = &mut *r;
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0) && !vats.is_some_and(|v| v.holds_input());
    let drawn = control.as_ref().is_some_and(|c| c.weapon_out);
    let on = playing && state.tracking && drawn;
    let world = |hand: usize| vr.frame(hand).filter(|_| on).map(|f| state.to_world(&f));
    let (right, left) = (world(1), world(0));
    let head = on.then(|| state.to_world(&state.head));
    let grip = if r.trigger_was { vr.trigger_l > 0.4 } else { vr.trigger_l > 0.55 };
    let pressed = grip && !r.trigger_was;
    r.trigger_was = grip;
    let squeeze = super::input::latch_grip(r.grip_was, vr.squeeze_l);
    let squeezed = squeeze > 0.5 && r.grip_was < 0.5;
    r.grip_was = squeeze;
    let upm = super::UNITS_PER_METER;
    // A round is held between the fingers, a magazine in the palm.
    let rounds = r.manual.kind() == reload::ReloadKind::Rounds;
    let held_at = left.map_or(Vec3::ZERO, |l| match r.held_in_left {
        Some(o) => l.translation + l.rotation * o,
        None if rounds => l.translation + l.rotation * Vec3::NEG_Z * (PINCH_AHEAD * upm),
        None => l.translation,
    });
    let a = vr.a && on;
    let press_a = a && !r.a_was;
    r.a_was = a;
    let nothing_to_use = target.as_ref().is_none_or(|t| t.0.is_none());
    let button = r.manual.button() != reload::WeaponButton::None && nothing_to_use;
    let frame = reload::Frame {
        enabled: comfort.manual_reload,
        head,
        right,
        left,
        held: held_at,
        left_on_weapon: held.1.holding || held.1.braced,
        grip: grip && on,
        squeeze: squeeze > 0.5 && on,
        geometry: r.geometry.filter(|_| on),
        press_button: press_a && button,
        dt: time.delta_secs(),
        rate: 1.0,
    };
    let ev = r.manual.update(&frame, &mut game);
    // The grip that took the magazine, or was holding the weapon the trigger took it from.
    r.grip_taken = squeeze > 0.5 && (r.grip_taken || r.manual.by_grip() || (frame.left_on_weapon && r.manual.left_busy()));
    if r.grip_taken {
        vr.grip_l = 0.0;
    }
    super::test_parts::write(state.to_world(&Transform::IDENTITY), &frame, &r.manual);
    r.take_a = a && button;
    let x = vr.x && on;
    let press_x = x && !r.x_was;
    r.x_was = x;
    r.take_x = r.manual.holds_ammo();
    if press_x && r.take_x {
        r.manual.cycle_ammo(&game);
        super::haptics::pulse(super::haptics::LEFT, 0.24, 12);
    }
    let gesture = ev.worked();
    buzz(&ev);
    // A press of the left trigger that did nothing, or of the left grip while the weapon waits
    // for the hands: where the hand was from the head (the pouch: reload.rs `at_pouch`,
    // `at_belt`) and what the reload waited for, so a player's "cannot take a magazine" can
    // be read from the log.
    let waits = r.manual.magazine_state() == MagazineState::Out || reload::parts_to_work(&r.manual.situation()) != reload::Parts::default();
    if (pressed || (squeezed && waits)) && on && !gesture {
        let s = r.manual.situation();
        let at = head.zip(left).and_then(|(h, l)| reload::pouch_offset(&h, l.translation));
        info!(
            "VR: the left {} took nothing: reload {:?}, magazine {:?}, clip {}, rounds held {}, manual reload {}, parts found {}, left hand on the weapon {}{}",
            if pressed { "trigger" } else { "grip" },
            s.kind,
            s.magazine,
            game.clip,
            game.held,
            comfort.manual_reload,
            r.geometry.is_some(),
            frame.left_on_weapon,
            at.map_or(String::new(), |[b, rt, u, d]| format!("; from the head {b:.2} m behind, {rt:.2} m right, {u:.2} m up, {d:.2} m away"))
        );
    }
    if pressed {
        r.left_trigger_taken = gesture || r.manual.left_busy();
    } else if !grip {
        r.left_trigger_taken = false;
    } else if r.manual.left_busy() {
        r.left_trigger_taken = true;
    }
    r.cues.extend(ev.cues);
    r.looped = ev.looped;
    r.no_ammo |= ev.no_ammo;
    if ev.no_ammo {
        r.wanted = game.ammo.and_then(|a| game.ammo_types.iter().find(|t| t.0 == a)).map(|t| t.1.clone()).filter(|n| !n.is_empty());
    }
    r.glow = if on { reload::parts_to_work(&r.manual.situation()) } else { reload::Parts::default() };
    r.label = None;
    if r.manual.holds_ammo() && game.ammo_types.len() >= 2 {
        if let Some((_, name, n)) = game.ammo_types.iter().find(|(a, _, _)| Some(*a) == r.manual.held_ammo) {
            let more = game.ammo_types.iter().any(|(a, _, k)| Some(*a) != r.manual.held_ammo && *k > 0);
            r.label = Some((name.clone(), *n, more));
        }
    }
}

/// The node's place under the root: the product of its and its parents' transforms up to
/// (not with) the root, each from `local` when it gives one.
pub(super) fn under_root(e: Entity, root: Entity, parents: &Query<&ChildOf>, transforms: &Query<&mut Transform>, local: &dyn Fn(Entity) -> Option<Transform>) -> Option<Affine3A> {
    let mut m = Affine3A::IDENTITY;
    let mut at = e;
    for _ in 0..64 {
        if at == root {
            return Some(m);
        }
        let t = local(at).or_else(|| transforms.get(at).ok().copied())?;
        m = t.compute_affine() * m;
        at = parents.get(at).ok()?.parent();
    }
    None
}

/// A track's pose at `t` over `rest`.
pub(crate) fn pose_at(track: &fnv_nif::anim::TransformTrack, t: f32, rest: Transform) -> Transform {
    let mut p = rest;
    if let Some(v) = track.translation.sample(t) {
        p.translation = Vec3::from_array(v);
    }
    if let Some([w, x, y, z]) = track.rotation_at(t) {
        p.rotation = Quat::from_xyzw(x, y, z, w).normalize();
    }
    if let Some([s]) = track.scale.sample(t) {
        p.scale = Vec3::splat(s);
    }
    p
}

/// The clip's `Sound:` keys (time, editor ID).
pub fn sound_keys(clip: &Clip) -> Vec<(f32, String)> {
    clip.text_keys
        .iter()
        .filter_map(|(t, k)| {
            let (head, rest) = k.split_once(':')?;
            head.trim().eq_ignore_ascii_case("sound").then(|| (*t, rest.trim().to_string()))
        })
        .collect()
}

fn rotation_of(a: &Affine3A) -> Quat {
    a.to_scale_rotation_translation().1
}

/// After the weapon is put in the hand (vr/input.rs `hold_weapon`), before the transforms
/// are propagated: finds the parts, reads the clip, gives the reload its places and draws
/// the parts as the hands left them.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn weapon_parts(
    mut r: ResMut<VrReload>,
    vr: Res<VrInput>,
    state: Res<VrState>,
    (held, free): (Res<RightHandHolds>, Res<super::free_hands::FreeHands>),
    game: Res<nvf_play::HandReload>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    nodes: Query<(Option<&Name>, Option<&Children>)>,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
    mut vis: Query<&mut Visibility>,
    (shapes, globals): (Query<&bevy::camera::primitives::Aabb, With<Mesh3d>>, Query<&GlobalTransform>),
    (mut mats, mut materials, sfx, mut sounds, sim, mut corner): (
        Query<&mut MeshMaterial3d<NifMaterial>>,
        ResMut<Assets<NifMaterial>>,
        Option<Res<nvf_play::sfx::Sfx>>,
        MessageWriter<nvf_play::sfx::PlaySound>,
        Option<Res<nvf_play::sim::SimState>>,
        Option<ResMut<nvf_play::corner_messages::CornerMessages>>,
    ),
    time: Res<Time<Real>>,
    (mut found, mut lit, mut sound_ids): (Local<Found>, Local<HashMap<Entity, (Handle<NifMaterial>, Handle<NifMaterial>)>>, Local<HashMap<String, Option<fnv_sim::FormId>>>),
) {
    let r = &mut *r;
    let f = &mut *found;
    let rig = body.as_ref().filter(|_| held.0.is_some()).and_then(|b| b.first_person_held());
    let to_bevy = crate::world::game_to_bevy().rotation;
    let upm = super::UNITS_PER_METER;
    // The weapon changed or left the hand: its parts go back as the model has them.
    let root_now = rig.as_ref().map(|g| g.root);
    if f.root != root_now || f.weapon != game.weapon || f.looping != game.looping {
        restore(f, &mut transforms, &mut vis);
        unlight(&mut lit, &mut mats);
        *f = Found { root: root_now, weapon: game.weapon, looping: game.looping, ..default() };
    }
    let (Some(rig), Some(_)) = (rig, game.weapon) else {
        r.geometry = None;
        return;
    };
    // The parts, once the model is under the root (a few tries while it loads).
    if f.parts.is_empty() {
        if f.tries > 600 {
            r.geometry = None;
            return;
        }
        f.tries += 1;
        find_parts(f, rig.root, &nodes, &transforms, game.looping, rig.prefix);
        if f.parts.is_empty() {
            r.geometry = None;
            return;
        }
    }
    // The animator may pose a part (the weapon parts' idle clip): that pose is its rest.
    for p in &mut f.parts {
        if let Ok(t) = transforms.get(p.e) {
            if p.written != Some(*t) {
                p.rest = *t;
                p.written = None;
            }
        }
    }
    // The parts' meshes' centres in their own frames (the bounds are there after a frame).
    let mut measured = false;
    for p in &mut f.parts {
        if p.centre.is_none() {
            p.centre = centre_of(p.e, &nodes, &shapes, &globals);
            measured |= p.centre.is_some();
        }
    }
    // The clip: read again when it changes or a centre was measured.
    let (reload_clip, open_clip) = body.as_ref().map(|b| b.reload_clips()).unwrap_or_default();
    let clip = reload_clip.or(open_clip);
    let key = clip.as_ref().map(|c| Arc::as_ptr(c) as usize);
    if key != f.clip || (measured && key.is_some()) {
        f.clip = key;
        if let Some(c) = clip.as_ref() {
            // The rig's bones carry no `Name`: their names are the skeleton's.
            let bones = body.as_ref().and_then(|b| b.first_person_bone_names()).unwrap_or_default();
            let hand = body.as_ref().and_then(|b| b.first_person_node("Bip01 L Hand"));
            let below: Vec<(String, Entity)> = bones.iter().filter(|(_, n)| n.starts_with("Bip01 L Finger") || n.starts_with("Bip01 L Thumb")).map(|(e, n)| (n.clone(), *e)).collect();
            let name_of = |e: Entity| bones.get(&e).cloned().or_else(|| nodes.get(e).ok().and_then(|(n, _)| n.map(|n| n.as_str().to_string())));
            let weapon = body.as_ref().and_then(|b| b.first_person_weapon_node());
            read_clip(f, c, rig.root, weapon, &parents, &transforms, game.looping, hand.map(|h| (h, below)), &name_of);
        }
    }
    let Ok(root) = transforms.get(rig.root).map(|t| t.compute_affine()) else { return };
    let root_scale = root.matrix3.x_axis.length().max(1e-6);
    // A rack part no clip pulls comes straight back along the barrel (Reborn's `placeRack`).
    if let (Some(ri), None, Some(_)) = (f.rack, f.read.rack.as_ref(), f.clip) {
        let parts = &f.parts;
        let rest_of = |e: Entity| parts.iter().find(|p| p.e == e).map(|p| p.rest);
        let at = |e: Entity| under_root(e, rig.root, &parents, &transforms, &rest_of);
        let weapon = body.as_ref().and_then(|b| b.first_person_weapon_node()).and_then(at);
        if let Some((weapon, parent)) = weapon.zip(parents.get(parts[ri].e).ok().and_then(|p| at(p.parent()))) {
            let back = weapon.transform_vector3(RACK_FALLBACK.0).normalize_or_zero() * (RACK_FALLBACK.1 * upm / root_scale);
            let rest = parts[ri].rest;
            let pulled = Transform { translation: rest.translation + parent.inverse().transform_vector3(back), ..rest };
            info!("VR: no clip pulls the rack part {}: it comes {:.0} cm back along the barrel", parts[ri].name, RACK_FALLBACK.1 * 100.0);
            f.read.rack = Some((RACK_FALLBACK.0, RACK_FALLBACK.1, vec![(0.0, rest), (RACK_FALLBACK.1, pulled)]));
        }
    }
    let Some(mi) = f.magazine else {
        r.geometry = None;
        return;
    };
    let parts = f.parts.clone();
    let rest_of = |e: Entity| parts.iter().find(|p| p.e == e).map(|p| p.rest);
    let at_root = |i: usize| under_root(parts[i].e, rig.root, &parents, &transforms, &rest_of);
    let world_point = |p: Vec3| to_bevy * root.transform_point3(p);
    let world_dir = |d: Vec3| (to_bevy * root.transform_vector3(d)).normalize_or_zero();
    let Some(mag_at) = at_root(mi) else { return };
    // The weapon node under the root, as the arms hold it now: the clip's places are in it.
    let weapon_now = body.as_ref().and_then(|b| b.first_person_weapon_node()).and_then(|n| under_root(n, rig.root, &parents, &transforms, &|_| None)).unwrap_or(Affine3A::IDENTITY);
    let from_weapon = |d: Vec3| weapon_now.transform_vector3(d).normalize_or_zero();
    let well_root = f.read.round_place.map_or_else(|| mag_at.transform_point3(parts[mi].centre()), |p| weapon_now.transform_point3(p));
    // The way out: the clip's, else down out of the weapon held in the hand.
    let hand = held.0.unwrap_or_default();
    let axis_root = f.read.axis.map(from_weapon).unwrap_or_else(|| root.inverse().transform_vector3(to_bevy.inverse() * (hand.rotation * Vec3::NEG_Y)).normalize_or_zero());
    let mut g = Geometry { well: world_point(well_root), axis: world_dir(axis_root), fired: f.fired, bolt: f.bolt, round_loop: f.read.round_loop, ..default() };
    if let (Some(ri), Some((axis, travel, _))) = (f.rack, f.read.rack.as_ref()) {
        if let Some(at) = at_root(ri) {
            g.rack = Some((world_point(at.transform_point3(parts[ri].centre())), world_dir(from_weapon(*axis)), *travel));
        }
    }
    if let (Some(li), Some(lock)) = (f.lock, f.read.lock) {
        let parent = parents.get(parts[li].e).ok().and_then(|p| under_root(p.parent(), rig.root, &parents, &transforms, &rest_of));
        if let Some(at) = parent.map(|pa| pa * lock.shut.compute_affine()) {
            let pivot = Vec3::from(at.translation);
            let mid = at.transform_point3(parts[li].centre());
            g.lock = Some((world_point(pivot), world_dir(from_weapon(lock.axis)), to_bevy * root.transform_vector3(mid - pivot), lock.angle));
        }
    }
    // The barrel, from the breech to the muzzle.
    let muzzle_root = rig.muzzle.map(|m| rig.posed_root.compute_affine().inverse().transform_point3(m));
    let barrel_root = muzzle_root.map(|m| (m - well_root).normalize_or_zero()).filter(|d| *d != Vec3::ZERO);
    if f.hinge.is_some() && !f.swing {
        g.barrel = barrel_root.map(world_dir);
    }
    if f.swing {
        // Flicked about the barrel the way that rolls the top towards the side the cylinder
        // swings out to, as the clip swings it (the left where it does not say).
        g.roll = Some(world_dir(from_weapon(Vec3::X)) * f.read.flick.unwrap_or(-1.0));
    }
    if game.looping {
        g.port = Some(world_point(well_root) + g.axis * (PORT_OUT * upm));
    }
    r.geometry = Some(g);
    if !f.told {
        f.told = true;
        info!(
            "VR: {} is reloaded by hand with its part {}{}{}{}{}{}",
            game.weapon.map_or_else(|| "?".to_string(), |w| w.to_string()),
            parts[mi].name,
            f.rack.map_or(String::new(), |i| format!(", rack part {} ({:.1} cm back{})", parts[i].name, f.read.rack.as_ref().map_or(0.0, |r| r.1 * 100.0), if f.bolt { ", a bolt action" } else { "" })),
            f.hinge.map_or(String::new(), |i| format!(", opens about {}", parts[i].name)),
            f.lock.map_or(String::new(), |i| format!(", lock {}", parts[i].name)),
            f.read.round_loop.map_or(String::new(), |l| format!(", one round per {:.2} s loop (in place at {:.2} s)", l.length, l.placed)),
            if f.fired { ", its round leaves with the shot" } else { "" }
        );
    }
    // Draw the parts as the hands left them.
    let m = &r.manual;
    let write = |f: &mut Found, i: usize, t: Transform, transforms: &mut Query<&mut Transform>| {
        if let Ok(mut tr) = transforms.get_mut(f.parts[i].e) {
            tr.set_if_neq(t);
            f.parts[i].written = Some(t);
        }
    };
    let dt = time.delta_secs();
    // The action swings open and shut over 0.15 s, eased (Reborn's `openAction`).
    f.action_swing = if m.action_open() { (f.action_swing + dt / ACTION_SWING).min(1.0) } else { (f.action_swing - dt / ACTION_SWING).max(0.0) };
    let opened = f.read.hinge_open.map(|(hi, open)| {
        let s = f.action_swing;
        let u = s * s * (3.0 - 2.0 * s);
        let rest = parts[hi].rest;
        (hi, Transform { translation: rest.translation.lerp(open.translation, u), rotation: rest.rotation.slerp(open.rotation, u), scale: rest.scale })
    });
    // A part's parent as it is drawn: a speed loader hangs from the crane, which swings out.
    let drawn_of = |e: Entity| opened.filter(|(hi, _)| parts[*hi].e == e).map(|(_, t)| t).or_else(|| rest_of(e));
    let parent_at = |i: usize| parents.get(parts[i].e).ok().and_then(|p| under_root(p.parent(), rig.root, &parents, &transforms, &drawn_of));
    let mag_parent = parent_at(mi);
    let rack_parent = f.rack.and_then(parent_at);
    // The left hand on a part it holds, where the part is drawn (Reborn's `placeOtherHand`
    // with a held part): the part's pose (game space) and how the clip's hand holds it.
    let posed = rig.posed_root.compute_affine();
    let mut on_part: Option<(Affine3A, Hold)> = None;
    // A handful going in: the round leaves the fingers for the port.
    let loading = m.kind() == reload::ReloadKind::Rounds && m.rounds.state() == reload::RoundState::Loading;
    let state_now = m.magazine_state();
    // Between the well and the hand the magazine blends from where it was drawn.
    let moving = matches!((f.mag_was, state_now), (MagazineState::Seating, MagazineState::InHand) | (MagazineState::InHand, MagazineState::Seating)) || (loading != f.loading_was && state_now == MagazineState::InHand);
    f.loading_was = loading;
    if moving && f.mag_drawn.is_some() {
        f.mag_from = f.mag_drawn;
        f.mag_blend = 0.0;
    }
    if !matches!(state_now, MagazineState::Seating | MagazineState::InHand) {
        f.mag_blend = 1.0;
        f.mag_drawn = None;
    }
    f.mag_was = state_now;
    f.mag_blend = (f.mag_blend + dt / MAGAZINE_BLEND).min(1.0);
    let blend = |f: &mut Found, t: Transform| -> Transform {
        let out = match f.mag_from.filter(|_| f.mag_blend < 1.0) {
            Some(from) => {
                let u = f.mag_blend * f.mag_blend * (3.0 - 2.0 * f.mag_blend);
                Transform { translation: from.translation.lerp(t.translation, u), rotation: from.rotation.slerp(t.rotation, u), scale: from.scale.lerp(t.scale, u) }
            }
            None => t,
        };
        f.mag_drawn = Some(out);
        out
    };
    let mut shown = true;
    match state_now {
        MagazineState::InWeapon => {
            if parts[mi].written.is_some() {
                write(f, mi, parts[mi].rest, &mut transforms);
            }
        }
        MagazineState::Seating => {
            if let Some(pa) = mag_parent {
                let along = pa.inverse().transform_vector3(axis_root) * (m.magazine.seat() * upm / root_scale);
                let mut t = parts[mi].rest;
                t.translation += along;
                let t = blend(f, t);
                write(f, mi, t, &mut transforms);
                on_part = f.read.hold.clone().map(|h| (root * pa * t.compute_affine(), h));
            }
        }
        MagazineState::InHand if f.read.hold.is_some() && free.left_hand.is_some() => {
            // In the game's left hand, placed at the controller (vr/free_hands.rs), as the
            // reload clip's hand holds it (Reborn's `placeOtherHand` with the held part).
            if let (Some(pa), Some(hold), Some(hand_game)) = (mag_parent, f.read.hold.as_ref(), free.left_hand) {
                let game_world = hand_game * hold.in_hand;
                let centre = to_bevy * game_world.transform_point3(parts[mi].centre());
                r.held_in_left = vr.frame(0).map(|l| state.to_world(&l)).map(|l| l.rotation.inverse() * (centre - l.translation));
                if !f.hold_said {
                    f.hold_said = true;
                    if let Some(o) = r.held_in_left {
                        info!("VR: the magazine in the left hand has its centre {:.1} cm right, {:.1} cm up, {:.1} cm back of the controller", o.x / upm * 100.0, o.y / upm * 100.0, o.z / upm * 100.0);
                    }
                }
                // Loading: from between the fingers to the port and in, when the loop puts its
                // round there; in the port it is the weapon's until the loop starts again.
                let placed = f.read.round_loop.map_or(0.0, |l| l.placed);
                let along = if !loading { 0.0 } else if placed > 0.0 { m.rounds.time() / placed } else { 1.0 };
                shown = along < 1.0;
                let mut game_world = game_world;
                if let (true, Some(place)) = (loading && shown, f.read.place) {
                    let of = |a: Affine3A| Transform::from_matrix(Mat4::from(a));
                    let out = root.transform_vector3(axis_root).normalize_or_zero() * (ROUND_ENTRANCE * upm);
                    game_world = reload::round_on_its_way(of(game_world), of(root * weapon_now * place), out, along).compute_affine();
                }
                let local = (root * pa).inverse() * game_world;
                let t = blend(f, Transform::from_matrix(Mat4::from(local)));
                write(f, mi, t, &mut transforms);
            }
        }
        MagazineState::InHand => {
            if let (Some(pa), Some(left)) = (mag_parent, vr.frame(0).map(|l| state.to_world(&l))) {
                // Held as it sits in the weapon held like the controller (Reborn's
                // `vrMagazineHeldAsInWeapon`).
                let rig_world = to_bevy * rotation_of(&root);
                let weapon_in_hand = hand.rotation.inverse() * rig_world;
                let rot = left.rotation * weapon_in_hand * rotation_of(&mag_at);
                let scale = root_scale * mag_at.matrix3.x_axis.length();
                let point = if m.kind() == reload::ReloadKind::Rounds { left.translation + left.rotation * Vec3::NEG_Z * (PINCH_AHEAD * upm) } else { left.translation };
                let world = Affine3A::from_scale_rotation_translation(Vec3::splat(scale), rot, point - rot * (parts[mi].centre() * scale));
                let game_world = Affine3A::from_quat(to_bevy.inverse()) * world;
                let local = (root * pa).inverse() * game_world;
                let t = blend(f, Transform::from_matrix(Mat4::from(local)));
                write(f, mi, t, &mut transforms);
            }
        }
        MagazineState::Out => shown = false,
    }
    if let Ok(mut v) = vis.get_mut(parts[mi].e) {
        v.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
    }
    // The game's clips show and hide its shapes: a speed loader but for the reload, a missile
    // from the shot to the reload, which is not played here. In the hand it is seen whatever
    // they say, and a launcher's round is where it was pushed in (Reborn's `placeMagazine`).
    if let Some(b) = body.as_ref() {
        let by_hand = m.kind() != reload::ReloadKind::None && (matches!(state_now, MagazineState::InHand | MagazineState::Seating) || (f.fired && state_now == MagazineState::InWeapon));
        for (e, by_clips, with_part) in b.first_person_shapes_under(&parts[mi].name) {
            if let Ok(mut v) = vis.get_mut(e) {
                v.set_if_neq(if by_hand && with_part || by_clips { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    }
    // The hand holding it takes the clip's fingers.
    let holding = matches!(state_now, MagazineState::InHand | MagazineState::Seating) && free.placed[0];
    r.hold_fingers = f.read.hold.as_ref().filter(|_| holding).map(|h| h.fingers.clone());
    if f.read.hold.is_none() || !free.placed[0] {
        r.held_in_left = None;
    }
    let emptied = if f.swing { state_now != MagazineState::InWeapon } else { state_now == MagazineState::Out && f.hinge.is_some() };
    for &o in &f.others {
        if let Ok(mut v) = vis.get_mut(parts[o].e) {
            v.set_if_neq(if emptied { Visibility::Hidden } else { Visibility::Inherited });
        }
    }
    if let (Some(ri), Some((_, travel, poses))) = (f.rack, f.read.rack.clone()) {
        let back = if m.rack.held() { m.rack.pull() } else { m.rack_rest() };
        if back > 0.0 || parts[ri].written.is_some() {
            let t = pose_along(&poses, back.min(travel), parts[ri].rest);
            write(f, ri, t, &mut transforms);
            if let (true, Some(pa), Some(hold)) = (m.rack.held(), rack_parent, f.read.rack_hold.as_ref()) {
                on_part = Some((root * pa * t.compute_affine(), hold.clone()));
            }
        }
    }
    if let (Some((part, hold)), true, Some(b)) = (on_part, free.placed[0], body.as_ref()) {
        let (_, turn, at) = (part * hold.in_hand.inverse()).to_scale_rotation_translation();
        super::free_hands::place_left_hand(b, &mut transforms, root, posed, Mat3::from_quat(turn), at);
        r.hold_fingers = Some(hold.fingers);
    }
    if let (Some(li), Some(LockRead { shut, open, .. })) = (f.lock, f.read.lock) {
        if m.kind() != reload::ReloadKind::None {
            let turn = m.lock.turn();
            write(f, li, Transform { translation: shut.translation.lerp(open.translation, turn), rotation: shut.rotation.slerp(open.rotation, turn), scale: shut.scale }, &mut transforms);
        } else if parts[li].written.is_some() {
            write(f, li, parts[li].rest, &mut transforms);
        }
    }
    if let Some((hi, t)) = opened {
        if f.action_swing > 0.0 || parts[hi].written.is_some() {
            write(f, hi, t, &mut transforms);
        }
    }
    // Sounds.
    let cues = std::mem::take(&mut r.cues);
    let mut play = |edid: &str, at: Vec3| {
        let Some(sfx) = sfx.as_deref() else { return };
        let id = *sound_ids.entry(edid.to_ascii_lowercase()).or_insert_with(|| sfx.sound_by_edid(edid));
        if let Some(sound) = id {
            sounds.write(nvf_play::sfx::PlaySound { sound, at: Some(nvf_play::space::to_game(at)) });
        }
    };
    for (cue, at) in cues {
        let k = match cue {
            Cue::Out => Some(CueKey::Out),
            Cue::In => Some(CueKey::In),
            Cue::Rack => Some(CueKey::Rack),
            Cue::HingeOpen => Some(CueKey::HingeOpen),
            Cue::HingeClose => Some(CueKey::HingeClose),
            Cue::LockOpen => Some(CueKey::LockOpen),
            Cue::LockClose => Some(CueKey::LockClose),
            Cue::Click | Cue::Loop => None,
        };
        if cue == Cue::Loop {
            if let Some((from, to)) = r.looped {
                for (t, s) in &f.read.loop_sounds {
                    let crossed = if to >= from { *t > from && *t <= to } else { *t > from || *t <= to };
                    if crossed {
                        play(s, at);
                    }
                }
            }
        } else if let Some(s) = k.and_then(|k| f.read.sounds.get(&k)) {
            play(s, at);
        }
    }
    if std::mem::take(&mut r.no_ammo) {
        play(NO_AMMO_SOUND, state.to_world(&state.head).translation);
        // The game's own words where the data has the setting; most installs leave it to
        // the program's default, so the pouch said nothing [observed: rig 2026-12-21].
        let text = sim.as_deref().and_then(|s| match s.forms.settings.get("svatsmessagenoammo") {
            Some(fnv_sim::settings::Setting::Str(t)) if !t.trim().is_empty() => Some(t.trim().to_string()),
            _ => None,
        });
        let text = text.unwrap_or_else(|| "You are out of ammunition.".to_string());
        // With the ammunition's name, so a hand that finds the pouch empty says of what
        // [the fork owner 2026-12-21: "i cannot grab a new ammo magazine"].
        let text = match r.wanted.take() {
            Some(n) => format!("{text} ({n})"),
            None => text,
        };
        if let Some(c) = corner.as_deref_mut() {
            info!("VR: the pouch is empty: {text:?}");
            c.push(nvf_play::script_events::Note { text, icon: Some(SAD_ICON.into()), seconds: Some(reload::NO_AMMO_TIME), source: nvf_play::script_events::Note::setting_source("sVATSMessageNoAmmo"), ..default() });
        }
    }
    // The parts to work glow.
    let glow = r.glow;
    let mut want: Vec<Entity> = Vec::new();
    for (on, i) in [(glow.magazine || glow.port, Some(mi)), (glow.rack, f.rack), (glow.hinge, f.hinge), (glow.lock, f.lock)] {
        if let (true, Some(i)) = (on, i) {
            meshes_under(parts[i].e, &nodes, &mut want);
        }
    }
    want.retain(|e| mats.contains(*e));
    let stale: Vec<Entity> = lit.keys().copied().filter(|e| !want.contains(e)).collect();
    for e in stale {
        if let (Some((own, _)), Ok(mut m)) = (lit.remove(&e), mats.get_mut(e)) {
            m.0 = own;
        }
    }
    if want.is_empty() {
        return;
    }
    let pulse = nvf_play::hud::sight_alpha(time.elapsed_secs());
    let [cr, cg, cb] = nvf_play::interface::hud_rgb().map(|c| f32::from(c) / 255.0);
    let colour = LinearRgba::from(Color::srgb(cr, cg, cb)) * (0.8 * pulse);
    for e in want {
        let Ok(mut m) = mats.get_mut(e) else { continue };
        let (_, glowing) = lit.entry(e).or_insert_with(|| {
            let own = m.0.clone();
            let copy = materials.get(&own).cloned().map_or_else(|| own.clone(), |c| materials.add(c));
            (own, copy)
        });
        if m.0 != *glowing {
            m.0 = glowing.clone();
        }
        if let Some(mut mat) = materials.get_mut(&*glowing) {
            mat.base.emissive = colour;
        }
    }
}

/// A rack pose `back` metres along its poses.
fn pose_along(poses: &[(f32, Transform)], back: f32, rest: Transform) -> Transform {
    if back <= 0.0 || poses.is_empty() {
        return rest;
    }
    let mut prev = (0.0, rest);
    for &(a, t) in poses {
        if a >= back {
            let u = if a > prev.0 { (back - prev.0) / (a - prev.0) } else { 1.0 };
            return Transform { translation: prev.1.translation.lerp(t.translation, u), rotation: prev.1.rotation.slerp(t.rotation, u), scale: rest.scale };
        }
        prev = (a, t);
    }
    Transform { scale: rest.scale, ..prev.1 }
}

/// A node and every node under it.
fn meshes_under(e: Entity, nodes: &Query<(Option<&Name>, Option<&Children>)>, out: &mut Vec<Entity>) {
    let mut stack = vec![e];
    let mut n = 0;
    while let Some(x) = stack.pop() {
        n += 1;
        if n > 512 {
            break;
        }
        out.push(x);
        if let Ok((_, Some(c))) = nodes.get(x) {
            stack.extend(c.iter());
        }
    }
}

/// The centre of the meshes under a node, in its own frame (through last frame's global
/// transforms).
fn centre_of(e: Entity, nodes: &Query<(Option<&Name>, Option<&Children>)>, shapes: &Query<&bevy::camera::primitives::Aabb, With<Mesh3d>>, globals: &Query<&GlobalTransform>) -> Option<Vec3> {
    let mut list = Vec::new();
    meshes_under(e, nodes, &mut list);
    let own = globals.get(e).ok()?.affine().inverse();
    let mut sum = Vec3::ZERO;
    let mut count = 0.0;
    for x in list {
        if let (Ok(aabb), Ok(gt)) = (shapes.get(x), globals.get(x)) {
            sum += own.transform_point3(gt.affine().transform_point3(Vec3::from(aabb.center)));
            count += 1.0;
        }
    }
    (count > 0.0).then(|| sum / count)
}

/// Which of several nodes of one kind is the part, the least first: a node before the geometry
/// under it, one with something to draw before an empty one, the nearest the root. The 9mm
/// pistol's model and the heavy-frame 10mm pistol's have two nodes of the magazine's name, the
/// first of them empty [observed: 9mm.nif, 9mmscp.nif, 9mmunique.nif and the eight
/// 10mmpistol*heavyframe.nif]: the hand held the empty one, and no magazine was seen.
fn part_rank(name: &str, empty: bool, depth: u32) -> (bool, bool, u32) {
    (name.contains(':'), empty, depth)
}

/// The parts of the weapon under `root`, and which is which (module notes).
fn find_parts(f: &mut Found, root: Entity, nodes: &Query<(Option<&Name>, Option<&Children>)>, transforms: &Query<&mut Transform>, looping: bool, prefix: &str) {
    let mut queue = std::collections::VecDeque::from([(root, 0u32)]);
    let mut seen = 0;
    let mut named: Vec<(Entity, String, u32)> = Vec::new();
    // Each node's parent under the root.
    let mut named_parent: Vec<(Entity, Entity)> = Vec::new();
    while let Some((e, depth)) = queue.pop_front() {
        seen += 1;
        if seen > 4096 {
            break;
        }
        let Ok((name, children)) = nodes.get(e) else { continue };
        if let Some(n) = name.filter(|n| n.as_str().starts_with("##")) {
            named.push((e, n.as_str().to_string(), depth));
        }
        for c in children.into_iter().flatten() {
            named_parent.push((*c, e));
            queue.push_back((*c, depth + 1));
        }
    }
    let empty = |e: Entity| nodes.get(e).ok().and_then(|(_, c)| c).is_none_or(|c| c.is_empty());
    let pick = |kind: PartKind| named.iter().filter(|(_, n, _)| reload::classify(n) == kind).min_by_key(|(e, n, d)| part_rank(n, empty(*e), *d)).map(|(e, n, _)| (*e, n.clone()));
    let pistol = prefix == "1hp";
    let has_magazine = pick(PartKind::Magazine).is_some();
    let gate = if pistol && looping { pick(PartKind::Gate) } else { None };
    let loader = if pistol && !looping { pick(PartKind::Loader) } else { None };
    let swing = gate.is_some() || loader.is_some();
    let hinge = if swing { gate.clone() } else if !looping && !has_magazine { pick(PartKind::Hinge) } else { None };
    let action = swing || hinge.is_some();
    let round = action || (looping && !pistol);
    let kind = if swing && !looping { PartKind::Loader } else if round { PartKind::Round } else { PartKind::Magazine };
    let mut magazine = pick(kind);
    let mut fired = false;
    if magazine.is_none() && kind == PartKind::Magazine {
        magazine = pick(PartKind::Projectile);
        fired = magazine.is_some();
    }
    let Some(magazine) = magazine else { return };
    let rack = if action { None } else { pick(PartKind::Rack) };
    let lock = if action { None } else { pick(PartKind::Lock) };
    let add = |f: &mut Found, p: Option<(Entity, String)>| -> Option<usize> {
        let (e, name) = p?;
        if let Some(i) = f.parts.iter().position(|x| x.e == e) {
            return Some(i);
        }
        let rest = transforms.get(e).copied().unwrap_or_default();
        f.parts.push(Part { e, name, rest, written: None, centre: None });
        Some(f.parts.len() - 1)
    };
    f.magazine = add(f, Some(magazine.clone()));
    f.bolt = rack.as_ref().is_some_and(|(_, n)| reload::is_bolt_handle(n));
    f.rack = add(f, rack);
    f.hinge = add(f, hinge);
    f.lock = add(f, lock);
    f.fired = fired;
    f.swing = swing;
    if action && !swing {
        for (e, n, _) in &named {
            if reload::classify(n) == PartKind::Round && *e != magazine.0 && !n.contains(':') {
                if let Some(i) = add(f, Some((*e, n.clone()))) {
                    f.others.push(i);
                }
            }
        }
    }
    if swing {
        // Every cartridge but those under a cartridge or the speed loader (Reborn's
        // `hideCylinder`).
        let parent_of = |e: Entity| named_parent.iter().find(|(c, _)| *c == e).map(|(_, p)| *p);
        for (e, n, _) in &named {
            if !reload::is_cartridge(n) || *e == magazine.0 {
                continue;
            }
            let mut at = parent_of(*e);
            let mut inside = false;
            while let Some(p) = at {
                if let Some((_, pn, _)) = named.iter().find(|(x, _, _)| *x == p) {
                    if reload::is_cartridge(pn) || reload::classify(pn) == PartKind::Loader {
                        inside = true;
                        break;
                    }
                }
                at = parent_of(p);
            }
            if !inside {
                if let Some(i) = add(f, Some((*e, n.clone()))) {
                    f.others.push(i);
                }
            }
        }
    }
    // The other named nodes: the clip's animated parents.
    for (e, n, _) in &named {
        if !n.contains(':') {
            add(f, Some((*e, n.clone())));
        }
    }
}

/// Reads the reload clip (module notes).
#[allow(clippy::too_many_arguments)]
fn read_clip(f: &mut Found, clip: &Clip, root: Entity, weapon: Option<Entity>, parents: &Query<&ChildOf>, transforms: &Query<&mut Transform>, looping: bool, hand: Option<(Entity, Vec<(String, Entity)>)>, name_of: &dyn Fn(Entity) -> Option<String>) {
    let mut read = Read::default();
    let length = clip.length();
    if length <= 0.0 {
        return;
    }
    let count = ((length * SAMPLES) as usize).max(2);
    let times: Vec<f32> = (0..count).map(|i| i as f32 * length / (count - 1) as f32).collect();
    let root_scale = transforms.get(root).map(|t| t.scale.x).unwrap_or(1.0).max(1e-6);
    let m_per_unit = root_scale / super::UNITS_PER_METER;
    let tracks: Vec<(Entity, Arc<fnv_nif::anim::TransformTrack>, Transform)> =
        f.parts.iter().filter_map(|p| clip.tracks.iter().find(|(n, _)| n.eq_ignore_ascii_case(&p.name)).map(|(_, t)| (p.e, t.clone(), p.rest))).collect();
    let parts = f.parts.clone();
    let rest_local = |x: Entity| parts.iter().find(|p| p.e == x).map(|p| p.rest);
    let pose = |e: Entity, t: f32| under_root(e, root, parents, transforms, &|x| tracks.iter().find(|(y, _, _)| *y == x).map(|(_, tr, rest)| pose_at(tr, t, *rest)).or_else(|| rest_local(x)));
    let rest_pose = |e: Entity| under_root(e, root, parents, transforms, &rest_local);
    let samples_of = |i: usize, from_place: bool| -> Vec<Sample> {
        let p = &parts[i];
        // A magazine moves away from where the clip has it at its start, which is not always
        // where the model has it (the grenade machinegun's).
        let place = if from_place { Some(Vec3::ZERO) } else { pose(p.e, times[0]).map(|a| a.transform_point3(p.centre())) };
        times.iter().filter_map(|&t| Some(Sample { time: t, offset: (pose(p.e, t)?.transform_point3(p.centre()) - place?) * m_per_unit })).collect()
    };
    let keys = sound_keys(clip);
    let key_times: Vec<f32> = keys.iter().map(|k| k.0).collect();
    let hit = clip.text_keys.iter().find(|(_, k)| k.trim().eq_ignore_ascii_case("hit")).map(|(t, _)| *t);
    let round = looping || f.hinge.is_some() || f.swing;
    let to_weapon = weapon.and_then(|w| under_root(w, root, parents, transforms, &|_| None)).map_or(Affine3A::IDENTITY, |m| m.inverse());
    let way = |d: Vec3| to_weapon.transform_vector3(d).normalize_or_zero();
    // A revolver that swings its cylinder out is loaded with a speed loader, home at its
    // place in the model.
    let loader = f.swing && !looping;
    let mut mag_times: Option<(f32, f32)> = None;
    let mut grip_at: Option<f32> = None;
    if let Some(mi) = f.magazine {
        if round {
            // Where the clip lays the round (or the speed loader), and the way it came.
            let s = samples_of(mi, true);
            let found = if loader {
                let rest = parts[mi].rest;
                let track = tracks.iter().find(|(e, _, _)| *e == parts[mi].e).map(|x| x.1.clone());
                let from_rest: Vec<f32> = s.iter().map(|x| track.as_ref().map_or(0.0, |tr| (pose_at(tr, x.time, rest).translation - rest.translation).length()) / super::UNITS_PER_METER).collect();
                reload::find_loader_timing(&s, &from_rest)
            } else {
                reload::find_round_timing(&s)
            };
            if let Some((t, place)) = found {
                read.axis = Some(way(t.axis));
                read.round_place = Some(to_weapon.transform_point3(s[place].offset / m_per_unit));
                read.place = pose(parts[mi].e, t.r#in).map(|m| to_weapon * m);
                mag_times = Some((t.out, t.r#in));
                grip_at = Some(t.grip);
                if looping {
                    let placed = t.r#in;
                    let end = match hit {
                        Some(h) if h > placed => h,
                        _ => (placed + LOOP_AFTER_PLACE).min(length),
                    };
                    read.round_loop = Some(LoopTiming { length: end, placed });
                }
            }
        } else {
            let s = samples_of(mi, false);
            if let Some(t) = reload::find_magazine_timing(&s) {
                read.axis = Some(way(t.axis));
                mag_times = Some((t.out, t.r#in));
                grip_at = Some(t.grip);
            }
        }
    }
    // How the clip's left hand holds the new magazine: every node on the way to the root
    // posed by its own track at the time (Reborn's `toAncestor`), the hand bone and the
    // magazine in one frame.
    let by_name: HashMap<String, &Arc<fnv_nif::anim::TransformTrack>> = clip.tracks.iter().map(|(n, t)| (n.to_ascii_lowercase(), t)).collect();
    let track_of = |x: Entity| name_of(x).and_then(|n| by_name.get(&n.to_ascii_lowercase()).copied());
    let full = |e: Entity, t: f32| {
        under_root(e, root, parents, transforms, &|x| {
            let tr = track_of(x)?;
            let base = rest_local(x).or_else(|| transforms.get(x).ok().copied())?;
            Some(pose_at(tr, t, base))
        })
    };
    let fingers_at = |below: &[(String, Entity)], t: f32| -> Vec<(String, Quat)> {
        below
            .iter()
            .filter_map(|(n, e)| {
                let tr = by_name.get(&n.to_ascii_lowercase())?;
                tr.rotation_at(t)?;
                let base = transforms.get(*e).ok().copied()?;
                Some((n.clone(), pose_at(tr, t, base).rotation))
            })
            .collect()
    };
    if let (Some(mi), Some((out, back)), Some(grip), Some((hand_e, below))) = (f.magazine, mag_times, grip_at, hand.as_ref()) {
        let hand_e = *hand_e;
        let centre = parts[mi].centre();
        let at = |t: f32| -> Option<(Affine3A, Affine3A)> { Some((full(hand_e, t)?, full(parts[mi].e, t)?)) };
        let rel = |h: &Affine3A, m: &Affine3A| -> (Vec3, Quat) {
            let hr = rotation_of(h);
            ((hr.inverse() * (m.transform_point3(centre) - Vec3::from(h.translation))) * m_per_unit, hr.inverse() * rotation_of(m))
        };
        let held: Vec<(f32, (Vec3, Quat))> = times.iter().filter(|&&t| t >= out && t < back).filter_map(|&t| at(t).map(|(h, m)| (t, rel(&h, &m)))).collect();
        let poses: Vec<(Vec3, Quat)> = held.iter().map(|x| x.1).collect();
        let carried = reload::find_magazine_hold(&poses);
        let t = carried.map_or(grip, |i| held[i].0);
        if let Some((h, m)) = at(t) {
            let distance = rel(&h, &m).0.length();
            let fingers = fingers_at(below, t);
            let mut in_hand = h.inverse() * m;
            // Between the thumb's and the index finger's tips, as the clip's fingers are then.
            let tip = |n: &str| below.iter().find(|(x, _)| x == n).and_then(|(_, e)| full(*e, t)).map(|b| h.inverse().transform_point3(Vec3::from(b.translation)));
            let pinch = tip("Bip01 L Thumb12").zip(tip("Bip01 L Finger12")).map(|(a, b)| (a + b) * 0.5);
            let (scale, turn) = (in_hand.matrix3.x_axis.length(), rotation_of(&in_hand));
            let about = |turn: Quat, point: Vec3| Affine3A::from_scale_rotation_translation(Vec3::splat(scale), turn, point - turn * (centre * scale));
            // The clips never hold their rounds well in the hand, and some never carry their
            // magazine: those are held between the fingers.
            let pinched = (round && !loader) || distance > MAGAZINE_HAND_REACH;
            let mut how = "as the clip holds it";
            if pinched {
                if let Some(p) = pinch {
                    in_hand = about(turn, p);
                    how = "between the fingers";
                }
            } else if let (false, None, Some(axis), Some(rest)) = (round, carried, read.axis, rest_pose(parts[mi].e)) {
                // A magazine the clip's hand never carries: one swung in from the side comes
                // straight out from under the weapon and is held as it sits in it; one held
                // upside down as the hand pushes it in is turned upright.
                let in_weapon = rotation_of(&(to_weapon * rest));
                let controller = super::free_hands::left_hand_in_controller();
                let middle = in_hand.transform_point3(centre);
                if reload::magazine_swings_in(axis) {
                    read.axis = Some(Vec3::NEG_Y);
                    in_hand = about(controller.inverse() * in_weapon, pinch.unwrap_or(middle));
                    how = "between the fingers as it sits in the weapon: the clip swings it in from the side";
                } else if let Some(up) = reload::upright_turn(controller, turn * (in_weapon.inverse() * -axis)) {
                    in_hand = about(up * turn, middle);
                    how = "turned upright: the clip pushes it in from below";
                }
            }
            info!(
                "VR: the reload clip's left hand holds the new magazine at {t:.2} s ({}), its centre {:.1} cm from the hand bone, with {} finger bone(s){}",
                if carried.is_some() { "where it carries it" } else { "before it goes in: the hand never carries it" },
                distance * 100.0,
                fingers.len(),
                if distance > MAGAZINE_HAND_REACH && pinch.is_none() { "; too far: held at the controller instead".to_string() } else { format!("; held {how}") }
            );
            if distance <= MAGAZINE_HAND_REACH || pinch.is_some() {
                read.hold = Some(Hold { in_hand, fingers });
            }
        }
    }
    let mut rack_times = None;
    if let Some(ri) = f.rack {
        // By its node's own place, not its meshes' centre (Reborn's `readRack`): a lever that
        // only turns (the lever-action shotgun's, open as its clip starts) has no way back.
        let place = pose(parts[ri].e, times[0]).map(|a| a.translation);
        let s: Vec<Sample> = times.iter().filter_map(|&t| Some(Sample { time: t, offset: Vec3::from(pose(parts[ri].e, t)?.translation - place?) * m_per_unit })).collect();
        if let Some(k) = reload::find_rack_motion(&s) {
            let own = tracks.iter().find(|(e, _, _)| *e == parts[ri].e);
            let mut most = 0.0f32;
            let poses: Vec<(f32, Transform)> = (k.start..=k.back)
                .filter_map(|j| {
                    let (_, tr, rest) = own?;
                    most = most.max(s[j].offset.dot(k.axis));
                    Some((most, pose_at(tr, times[j], *rest)))
                })
                .collect();
            rack_times = Some((times[k.start], times[k.home]));
            read.rack = Some((way(k.axis), k.travel, poses));
            // The left hand holds the part all the way back if it is at its centre then; the
            // right hand may rack some weapons.
            if let Some((hand_e, below)) = hand.as_ref() {
                let t = times[k.back];
                if let Some((h, p)) = full(*hand_e, t).zip(full(parts[ri].e, t)) {
                    let distance = (p.transform_point3(parts[ri].centre()) - Vec3::from(h.translation)).length() * m_per_unit;
                    let holds = distance <= RACK_HELD_REACH;
                    info!("VR: the rack part is {:.1} cm from the clip's left hand all the way back: {}", distance * 100.0, if holds { "it holds it" } else { "it does not hold it" });
                    if holds {
                        read.rack_hold = Some(Hold { in_hand: h.inverse() * p, fingers: fingers_at(below, t) });
                    }
                }
            }
        }
    }
    // A part's own poses through the clip, one for each of `times`.
    let local_poses = |e: Entity| -> Option<Vec<Transform>> {
        let (_, tr, rest) = tracks.iter().find(|(x, _, _)| *x == e)?;
        Some(times.iter().map(|&t| pose_at(tr, t, *rest)).collect())
    };
    // The part that opens: a break action's stock, a revolver's gate, or the named parent of
    // its speed loader the clip turns most.
    let mut candidates: Vec<usize> = f.hinge.into_iter().collect();
    if f.swing && f.hinge.is_none() {
        if let Some(mi) = f.magazine {
            let mut at = parents.get(parts[mi].e).ok().map(|p| p.parent());
            while let Some(e) = at.filter(|e| *e != root) {
                if let Some(i) = parts.iter().position(|p| p.e == e) {
                    candidates.push(i);
                }
                at = parents.get(e).ok().map(|p| p.parent());
            }
        }
    }
    let placed = mag_times.map_or(0.0, |t| t.1);
    let mut best: Option<(usize, reload::Opening, Transform)> = None;
    for i in candidates {
        let Some(poses) = local_poses(parts[i].e) else { continue };
        let turns: Vec<Quat> = poses.iter().map(|p| p.rotation).collect();
        if let Some(o) = reload::find_opening(&times, &turns, parts[i].rest.rotation, placed) {
            if best.is_none_or(|b| o.widest > b.1.widest) {
                best = Some((i, o, poses[o.open]));
            }
        }
    }
    let mut hinge_times = None;
    if let Some((i, opening, p)) = best {
        read.hinge_open = Some((i, p));
        if f.swing && f.hinge.is_none() {
            f.hinge = Some(i);
        }
        if f.swing {
            // The side the speed loader is taken to while the cylinder is open, else the
            // crane's own turn, as a loading gate's is (Reborn's `readSwing`): z is right in
            // the weapon, a turn about x rolls the top to the right.
            let mag = f.magazine.map(|mi| parts[mi].e).filter(|_| loader);
            let z = |m: Affine3A| (to_weapon * m).translation.z;
            let side = mag.zip(mag_times).and_then(|(e, (_, placed))| Some(z(pose(e, placed)?) - z(rest_pose(e)?))).filter(|s| s.abs() >= 0.1);
            let own = || {
                let (axis, _) = reload::short_turn(parts[i].rest.rotation, p.rotation);
                let parent = parents.get(parts[i].e).ok().and_then(|x| rest_pose(x.parent()))?;
                Some(way(parent.transform_vector3(axis)).x).filter(|x| x.abs() > 0.1)
            };
            read.flick = side.or_else(own).map(f32::signum);
        }
        hinge_times = Some((opening.from, opening.to));
    }
    let mut lock_times = None;
    if let Some(li) = f.lock {
        let e = parts[li].e;
        let poses = local_poses(e).unwrap_or_default();
        let turns: Vec<Quat> = poses.iter().map(|p| p.rotation).collect();
        if let Some((o, &shut)) = poses.first().and_then(|shut| Some((reload::find_opening(&times, &turns, shut.rotation, placed)?, shut))) {
            let open = poses[o.open];
            let (axis, angle) = reload::short_turn(shut.rotation, open.rotation);
            let parent = parents.get(e).ok().and_then(|x| rest_pose(x.parent()));
            let axis = parent.map_or(axis, |pa| pa.transform_vector3(axis)).normalize_or_zero();
            read.lock = Some(LockRead { shut, open, axis: way(axis), angle });
            lock_times = Some((o.from, o.to));
        }
    }
    // The sounds, each taken once.
    let mut taken: Vec<usize> = Vec::new();
    let give = |read: &mut Read, taken: &mut Vec<usize>, k: CueKey, i: Option<usize>| {
        if let Some(i) = i {
            read.sounds.insert(k, keys[i].1.clone());
            taken.push(i);
        }
    };
    if let Some((out, inn)) = mag_times {
        let o = if round { None } else { reload::sound_during(&key_times, out, out, SOUND_WINDOW, None) };
        let i = reload::sound_during(&key_times, inn, inn, SOUND_WINDOW, o);
        give(&mut read, &mut taken, CueKey::Out, o);
        give(&mut read, &mut taken, CueKey::In, i);
    }
    let others: Vec<f32> = key_times.iter().enumerate().map(|(i, t)| if taken.contains(&i) { f32::MAX } else { *t }).collect();
    if let Some((from, to)) = rack_times {
        give(&mut read, &mut taken, CueKey::Rack, reload::sound_during(&others, from, to, SOUND_WINDOW, None));
    }
    if let Some((from, to)) = hinge_times {
        let o = reload::sound_during(&others, from, from, SOUND_WINDOW, None);
        give(&mut read, &mut taken, CueKey::HingeOpen, o);
        if let Some(to) = to {
            give(&mut read, &mut taken, CueKey::HingeClose, reload::sound_during(&others, to, to, SOUND_WINDOW, o));
        }
    }
    if let Some((from, to)) = lock_times {
        let o = reload::sound_during(&others, from, from, SOUND_WINDOW, None);
        give(&mut read, &mut taken, CueKey::LockOpen, o);
        if let Some(to) = to {
            give(&mut read, &mut taken, CueKey::LockClose, reload::sound_during(&others, to, to, SOUND_WINDOW, o));
        }
    }
    if let Some(l) = read.round_loop {
        read.loop_sounds = keys.iter().filter(|(t, _)| *t < l.length).cloned().collect();
    }
    info!(
        "VR: the reload clip ({length:.2} s, {} sound keys) gives {}{}{}{}{}; sounds {:?}",
        keys.len(),
        if read.axis.is_some() { "the magazine's way out" } else { "no magazine motion (it comes straight down)" },
        if read.rack.is_some() { ", the rack's travel" } else { "" },
        if read.hinge_open.is_some() { ", the action's opening" } else { "" },
        if read.lock.is_some() { ", the lock's turn" } else { "" },
        if read.round_loop.is_some() { ", the loading loop" } else { "" },
        read.sounds.iter().map(|(k, v)| format!("{k:?} {v}")).collect::<Vec<_>>()
    );
    f.read = read;
}

/// The parts as the model has them.
fn restore(f: &mut Found, transforms: &mut Query<&mut Transform>, vis: &mut Query<&mut Visibility>) {
    for p in &f.parts {
        if p.written.is_some() {
            if let Ok(mut t) = transforms.get_mut(p.e) {
                *t = p.rest;
            }
        }
        if let Ok(mut v) = vis.get_mut(p.e) {
            if *v == Visibility::Hidden {
                *v = Visibility::Inherited;
            }
        }
    }
}

fn unlight(lit: &mut HashMap<Entity, (Handle<NifMaterial>, Handle<NifMaterial>)>, mats: &mut Query<&mut MeshMaterial3d<NifMaterial>>) {
    for (e, (own, _)) in lit.drain() {
        if let Ok(mut m) = mats.get_mut(e) {
            m.0 = own;
        }
    }
}

/// Reborn's pulses for what the hands did with the weapon's parts.
fn buzz(ev: &reload::Events) {
    use super::haptics::{both, pulse, LEFT, RIGHT};
    use reload::{BreakEvent, LockEvent, MagazineEvent, RackEvent, RoundEvent};
    const TAKEN: f32 = 0.4;
    const INSERTED: f32 = 0.7;
    const FAINT: f32 = 0.15;
    const MS: u32 = 25;
    let empty = || pulse(LEFT, 0.3, 150);
    match ev.magazine {
        MagazineEvent::Ejected | MagazineEvent::Taken => pulse(LEFT, TAKEN, MS),
        MagazineEvent::Released => pulse(RIGHT, TAKEN, MS),
        MagazineEvent::Inserted => both(INSERTED, MS),
        MagazineEvent::NoRounds => empty(),
        MagazineEvent::Cleared | MagazineEvent::Engaged => pulse(LEFT, FAINT, MS),
        MagazineEvent::Dropped | MagazineEvent::None => {}
    }
    match ev.round {
        RoundEvent::Taken => pulse(LEFT, TAKEN, MS),
        RoundEvent::Placed => pulse(LEFT, INSERTED, MS),
        RoundEvent::NoRounds => empty(),
        RoundEvent::Started | RoundEvent::Full => pulse(LEFT, FAINT, MS),
        RoundEvent::Stopped | RoundEvent::Dropped | RoundEvent::None => {}
    }
    match ev.rack {
        RackEvent::Grabbed => pulse(LEFT, FAINT, MS),
        RackEvent::Racked => both(INSERTED, MS),
        RackEvent::Released | RackEvent::None => {}
    }
    if ev.action != BreakEvent::None {
        both(INSERTED, MS);
    }
    match ev.lock {
        LockEvent::Grabbed => pulse(LEFT, FAINT, MS),
        LockEvent::Opened | LockEvent::Shut => pulse(LEFT, INSERTED, MS),
        LockEvent::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_magazine_with_something_to_draw_is_the_part_not_an_empty_node_of_its_name() {
        // (name, empty, depth) as 9mm.nif lists them under its root.
        let parts = [("##nmClip", true, 1), ("##nmClip", false, 1), ("##nmClip:0", true, 2)];
        let first = (0..parts.len()).min_by_key(|&i| part_rank(parts[i].0, parts[i].1, parts[i].2));
        assert_eq!(first, Some(1));
        // The node nearest the root, else, and geometry only where no node has the name.
        assert!(part_rank("##Clip", false, 1) < part_rank("##Clip", false, 2));
        assert!(part_rank("##SpeedLoader", true, 3) < part_rank("##SpeedLoader:0", true, 4));
    }

    #[test]
    fn a_rack_part_moves_along_its_poses_by_how_far_back_it_is() {
        let rest = Transform::from_xyz(0.0, 0.0, 0.0);
        let poses = [(0.0, rest), (0.02, Transform::from_xyz(0.0, 0.0, -2.0)), (0.04, Transform::from_xyz(0.0, 0.0, -4.0))];
        assert_eq!(pose_along(&poses, 0.0, rest).translation, Vec3::ZERO);
        assert!((pose_along(&poses, 0.03, rest).translation.z + 3.0).abs() < 1e-4);
        assert!((pose_along(&poses, 0.1, rest).translation.z + 4.0).abs() < 1e-4);
    }
}
