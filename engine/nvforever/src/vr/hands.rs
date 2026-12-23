//! What the hands do with the weapon and the hotkeys, as FNVVR Reborn has them [observed: the
//! user's FNVVR fork, docs/FRAME_CONTROLS.md; src/d3d9/vr/vr_holster.h and .cpp,
//! vr_quick_wheel.h, vr_manual_reload.h]:
//!
//! - **Holsters**: the right grip pressed with the right hand at the equipped weapon's
//!   holster puts the weapon away, or draws it. Pistols, one-handed melee weapons, grenades,
//!   mines and thrown weapons at the right hip (8 to 50 cm right of the head, 40 cm to 1 m
//!   below it, 30 cm ahead to 30 cm behind); rifles, heavy weapons and two-handed melee
//!   weapons behind the back, over the right shoulder (5 cm behind the head or more, at most
//!   5 cm left of it, 35 cm below it, within 60 cm). Fists have none. A grip already held
//!   when the hand comes there does nothing until pressed again; a grip pressed there is
//!   the holster's, not Grab's.
//! - **The quick wheel**: the right stick held down opens the game's weapon wheel (nvf_play
//!   `weapon_wheel`) where the right hand is; moving the hand towards a slice picks it (15 cm
//!   is the wheel's full reach) and letting the stick go uses it. Letting go with nothing
//!   picked uses nothing. The stick does not turn meanwhile (vr/input.rs `follow_head`).
//! - **Manual reload** (the VR tab's row, on by default as Reborn's): vr/reload.rs and
//!   vr/magazine.rs, with the weapon's own parts.
//! - **Melee**: with a melee weapon or fists drawn the hand swings: the right hand moving
//!   at 2 m/s or more (Reborn's `vrMeleeHitSpeed`) attacks, at most 3 times a second
//!   (`vrMeleeHitsPerSecond`); with fists either hand punches. The trigger does not attack
//!   with them (Reborn holds the game's attack back while the hand swings). The hand held
//!   still in front of the face blocks. [design: the game's own attack plays and hits what
//!   it hits along the hand's line (nvf_play `HandAim`); Reborn sweeps the blade against the
//!   actors' bones and deals the hit where it touches, and charges power attacks.]
//! - **Throwing**: with a grenade or thrown weapon the trigger is the hand's, not the game's
//!   attack (its wind-up clip never plays); letting it go while the hand moves at 2 m/s or
//!   more throws at once, along the fastest the hand moved in the last 0.15 s over 0.05 s
//!   spans, at the hand's speed's share of the game's throw, full at 6 m/s (Reborn's
//!   `VrThrowConfig`, `vrComputeThrowShare`; nvf_play `HandAim::throw`). Let go slower, it
//!   stays in the hand. A mine leaves at a press of the trigger instead, as fast as the hand
//!   moved over the last 0.05 s however slowly, along that motion, or straight ahead of the
//!   hand (level) when it moves slower than 0.3 m/s (Reborn's `vrThrowIsPlaced`,
//!   `placeDirectionSpeed`). The left hand arms them first (vr/throw_arm.rs).
//! - **Aid by hand**: an aid item chosen on the quick wheel is held in the left hand (nvf_play
//!   `weapon_wheel::HandWheel::in_hand`) and used where its kind is used (vr/aid.rs: food and
//!   chems at the mouth, a Stimpak against the body or the right arm, a magazine read in
//!   front of the eyes, the Doctor's Bag at once); opening a menu or the wheel puts it back.

use bevy::prelude::*;

use super::VrState;
use super::input::VrInput;

/// Where a weapon is holstered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holster {
    None,
    Hip,
    Back,
}

/// The holster for a weapon's animation prefix (`AnimType::prefix`).
pub fn holster_for(prefix: &str) -> Holster {
    match prefix {
        "1hm" | "1hp" | "1gt" | "1lm" | "1md" => Holster::Hip,
        "2hr" | "2ha" | "2hh" | "2hl" | "2hm" => Holster::Back,
        _ => Holster::None,
    }
}

/// The head's heading frame in the stage (Y up): forward and right, level.
fn heading(head: &Transform) -> Option<(Vec3, Vec3)> {
    let f = head.rotation * Vec3::NEG_Z;
    let u = head.rotation * Vec3::Y;
    // Defined when looking straight up or down too, from the up axis (Reborn's way).
    let flat = Vec3::new(f.x - f.y * u.x, 0.0, f.z - f.y * u.z).try_normalize()?;
    Some((flat, flat.cross(Vec3::Y)))
}

/// The hand (stage, metres) at the holster.
pub fn at_holster(head: &Transform, hand: Vec3, kind: Holster) -> bool {
    let Some((forward, right)) = heading(head) else { return false };
    let o = hand - head.translation;
    let (ahead, side, below) = (o.dot(forward), o.dot(right), -o.y);
    match kind {
        Holster::None => false,
        Holster::Hip => (0.08..=0.50).contains(&side) && (0.40..=1.00).contains(&below) && ahead <= 0.30 && -ahead <= 0.30,
        Holster::Back => -ahead >= 0.05 && -side <= 0.05 && below <= 0.35 && o.length() <= 0.60,
    }
}

/// What a press at the holster does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolsterEvent {
    None,
    Entered,
    Holstered,
    Drawn,
}

/// The right hand at the holster (Reborn's `VrHolsterHand`).
#[derive(Debug, Clone, Copy, Default)]
pub struct HolsterHand {
    pub at: bool,
    grip_down: bool,
}

impl HolsterHand {
    pub fn update(&mut self, at: bool, grip: bool, drawn: bool) -> HolsterEvent {
        let pressed = grip && !self.grip_down;
        self.grip_down = grip;
        let was = self.at;
        self.at = at;
        if !at {
            return HolsterEvent::None;
        }
        if pressed {
            return if drawn { HolsterEvent::Holstered } else { HolsterEvent::Drawn };
        }
        if was { HolsterEvent::None } else { HolsterEvent::Entered }
    }
}

/// How far towards a slot the hand picks it (a share of the wheel's reach), for its tick.
const WHEEL_PICK: f32 = 0.35;
/// The wheel's full reach of the hand, metres.
pub const WHEEL_REACH: f32 = 0.15;

/// The hand moving this fast swings a melee weapon, m/s.
pub const SWING_SPEED: f32 = 2.0;
/// Fewest seconds between two swings' attacks.
pub const SWING_EVERY: f32 = 1.0 / 3.0;
/// Slowest hand that throws along its motion, m/s.
pub const THROW_SPEED: f32 = 2.0;
/// Seconds before the release the fastest motion is looked for, and the span it is taken
/// over.
pub const THROW_LOOKBACK: f32 = 0.15;
pub const THROW_WINDOW: f32 = 0.05;
/// The mouth from the eyes (metres below, ahead) and the reach to it.
pub const MOUTH: (f32, f32) = (0.08, 0.06);
pub const MOUTH_REACH: f32 = 0.10;
/// Seconds at the mouth to use an aid item.
pub const MOUTH_TIME: f32 = 0.5;

/// The blade along the hand's pointing (metres from the grip: the hand end and the tip) for
/// the weapon kind: a fist's knuckles, a one-handed blade, a two-handed one.
/// [design: Reborn takes the held model's bounds; these are typical lengths.]
pub fn blade_reach(prefix: &str) -> (f32, f32) {
    match prefix {
        "h2h" => (0.0, 0.10),
        "2hm" => (0.10, 1.0),
        _ => (0.05, 0.60),
    }
}

/// The hand speed (m/s) that gives the game's full throw.
pub const FULL_THROW_SPEED: f32 = 6.0;

/// The share of the game's throw speed a hand at `speed` (m/s) gives: none under
/// [`THROW_SPEED`], full at [`FULL_THROW_SPEED`] (Reborn's `vrComputeThrowShare`).
pub fn throw_share(speed: f32) -> f32 {
    if speed < THROW_SPEED { 0.0 } else { (speed / FULL_THROW_SPEED).min(1.0) }
}

/// The mouth (stage) for a head pose.
pub fn mouth(head: &Transform) -> Vec3 {
    head.translation + head.rotation * Vec3::new(0.0, -MOUTH.0, -MOUTH.1)
}

/// The fastest velocity over `window` seconds among `samples` (time, position) taken within
/// `lookback` of the last one.
/// The slowest hand whose motion gives a placed mine its direction, m/s (Reborn's
/// `VrThrowConfig::placeDirectionSpeed`).
pub const PLACE_DIRECTION_SPEED: f32 = 0.3;

/// The hand's velocity over the last `window` seconds (Reborn's `m_tracker.velocity`).
pub fn hand_velocity(samples: &[(f32, Vec3)], window: f32) -> Option<Vec3> {
    let &(t1, p1) = samples.last()?;
    let &(t0, p0) = samples.iter().rev().find(|(t0, _)| t1 - t0 >= window)?;
    Some((p1 - p0) / (t1 - t0))
}

pub fn peak_velocity(samples: &[(f32, Vec3)], lookback: f32, window: f32) -> Option<Vec3> {
    let &(end, _) = samples.last()?;
    let mut best: Option<Vec3> = None;
    for (i, &(t1, p1)) in samples.iter().enumerate() {
        if end - t1 > lookback {
            continue;
        }
        // The sample about `window` before this one.
        let Some(&(t0, p0)) = samples[..i].iter().rev().find(|(t0, _)| t1 - t0 >= window) else { continue };
        let v = (p1 - p0) / (t1 - t0);
        if best.is_none_or(|b| v.length() > b.length()) {
            best = Some(v);
        }
    }
    best
}

/// The hands' state between frames, and what they press this frame.
#[derive(Resource, Default)]
pub struct VrHands {
    pub holster: HolsterHand,
    /// The wheel's centre (stage, metres) and the head's right there, while held.
    pub wheel_at: Option<(Vec3, Vec3)>,
    /// The wheel's slot the hand has picked (of eight).
    wheel_slot: Option<u8>,
    item: Option<Entity>,
    said: [bool; 24],
    /// Attack this frame (a swing or a punch), and block while held.
    pub press_attack: bool,
    pub hold_block: bool,
    /// The trigger is the hand's (melee weapons and fists swing): not the game's attack.
    pub trigger_held_back: bool,
    attack_tap: f32,
    /// The right trigger held with a melee weapon or fists: the power attack's charge,
    /// seconds held (Reborn's `VrPowerCharge`), and whether it is building.
    charge: f32,
    charging: bool,
    /// This swing is a charged one: a power attack (`HandAim::power_swing`).
    power_tap: bool,
    /// The charge drawn beside the hand (vr/charge_ring.rs): how full, 0 to 1, and whether
    /// the next swing is a power attack; none while nothing charges.
    pub charge_fill: Option<(f32, bool)>,
    /// The blades' places last frame (stage, metres: the hand end and the tip), left and right.
    blade_last: [Option<(Vec3, Vec3)>; 2],
    /// The bare fists' knuckles last frame (stage), left and right.
    bare_last: [Option<(Vec3, Vec3)>; 2],
    since_swing: f32,
    fast: [u8; 2],
    last: [Option<Vec3>; 2],
    /// The right hand's recent positions (real time, stage) for the throw.
    samples: Vec<(f32, Vec3)>,
    clock: f32,
    trigger_r_was: bool,
    trigger_r_pressed_was: bool,
    throw: Option<(Vec3, f32)>,
    aid: super::aid::UseClock,
}

fn say(said: &mut [bool; 24], i: usize, text: &str) {
    if !said[i] {
        said[i] = true;
        info!("VR: {text}");
    }
}

/// Before the pad is fed: the holsters, the quick wheel, the swings, throws and aid.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn hands(
    mut hands: ResMut<VrHands>,
    vr: Res<VrInput>,
    state: Res<VrState>,
    held: Res<super::input::RightHandHolds>,
    (body, mut control, mut wheel): (
        Option<Res<crate::player_body::PlayerBody>>,
        Option<ResMut<nvf_play::control::PlayerControl>>,
        Option<ResMut<nvf_play::weapon_wheel::HandWheel>>,
    ),
    (play, paused, vats, combat): (
        Option<Res<State<nvf_play::PlayState>>>,
        Option<Res<nvf_play::pause::Paused>>,
        Option<Res<nvf_play::vats_mode::VatsMode>>,
        Option<Res<nvf_play::combat::Combat>>,
    ),
    mut commands: Commands,
    mut prop: ResMut<super::aid::AidProp>,
    (mut meshes, mut materials, mut marks): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>, Query<(&mut Transform, &mut Visibility)>),
    time: Res<Time<Real>>,
    mut aim: ResMut<nvf_play::HandAim>,
    mut kept: ResMut<super::weapon_drawn::WeaponDrawn>,
    mut armed: ResMut<super::throw_arm::ThrowArm>,
) {
    let h = &mut *hands;
    let dt = time.delta_secs();
    aim.throw = None;
    let eyes = state.tracking.then(|| nvf_play::space::to_game(state.to_world(&state.head).translation));
    if aim.head != eyes {
        aim.head = eyes;
    }
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0) && !vats.is_some_and(|v| v.holds_input());
    let head = state.head;
    let right = vr.frame(1).filter(|_| state.tracking && playing);
    let left = vr.frame(0).filter(|_| state.tracking && playing);
    // Holsters.
    let prefix = body.as_ref().map_or("h2h", |b| b.weapon_prefix());
    let drawn = control.as_ref().is_some_and(|c| c.weapon_out);
    let at = right.is_some_and(|r| at_holster(&head, r.translation, holster_for(prefix)));
    match h.holster.update(at, vr.grip_r > 0.6, drawn) {
        HolsterEvent::Holstered => {
            if let Some(c) = control.as_deref_mut() {
                c.weapon_out = false;
            }
            kept.by_hand = true;
            super::haptics::pulse(super::haptics::RIGHT, 0.6, 25);
            say(&mut h.said, 0, "the right hand put the weapon in its holster");
        }
        HolsterEvent::Drawn => {
            if let Some(c) = control.as_deref_mut() {
                c.weapon_out = true;
            }
            kept.by_hand = false;
            super::haptics::pulse(super::haptics::RIGHT, 0.6, 25);
            say(&mut h.said, 1, "the right hand drew the weapon from its holster");
        }
        HolsterEvent::Entered => super::haptics::pulse(super::haptics::RIGHT, 0.15, 25),
        HolsterEvent::None => {}
    }
    // The quick wheel: the right stick held down.
    if let Some(w) = wheel.as_deref_mut() {
        let down = if w.held { vr.turn_stick.y < -0.5 } else { vr.turn_stick.y < -0.7 && vr.turn_stick.x.abs() < 0.5 };
        match (down && playing, right) {
            (true, Some(r)) => {
                let (c, side) = *h.wheel_at.get_or_insert_with(|| (r.translation, heading(&head).map_or(Vec3::X, |(_, rt)| rt)));
                let o = (r.translation - c) / WHEEL_REACH;
                w.point = Vec2::new(o.dot(side), -o.y);
                // Reborn's ticks: the wheel opening, and each slot the hand picks.
                let slot = (w.point.length() > WHEEL_PICK).then(|| (w.point.y.atan2(w.point.x) / (std::f32::consts::TAU / 8.0)).round().rem_euclid(8.0) as u8);
                if !w.held || (slot.is_some() && slot != h.wheel_slot) {
                    super::haptics::pulse(super::haptics::RIGHT, 0.12, 12);
                }
                h.wheel_slot = slot;
                if !w.held {
                    say(&mut h.said, 2, "the right stick held down opens the quick wheel at the right hand");
                }
                w.held = true;
            }
            _ => {
                if w.held && h.wheel_slot.take().is_some() {
                    super::haptics::pulse(super::haptics::RIGHT, 0.5, 30);
                }
                w.held = false;
                h.wheel_at = None;
            }
        }
    }
    // The manual reload is vr/magazine.rs `reload_hands` (vr/reload.rs).
    let upm = super::UNITS_PER_METER;
    // The hands' motion (stage space: the stick's turns move the world, not the stage).
    h.clock += dt;
    let speeds = [left, right].map(|p| p.map(|p| p.translation));
    let mut fast = [false; 2];
    for i in 0..2 {
        if let (Some(now), Some(before)) = (speeds[i], h.last[i]) {
            fast[i] = dt > 0.0 && (now - before).length() / dt >= SWING_SPEED;
        }
        h.last[i] = speeds[i];
        h.fast[i] = if fast[i] { h.fast[i].saturating_add(1) } else { 0 };
    }
    if let Some(r) = right {
        h.samples.push((h.clock, r.translation));
    }
    let keep = h.clock - THROW_LOOKBACK - THROW_WINDOW - 0.05;
    h.samples.retain(|(t, _)| *t >= keep);
    // Melee and fists: the hand swings.
    let melee = drawn && matches!(prefix, "1hm" | "2hm" | "h2h") && playing;
    let fists = prefix == "h2h";
    let placed = drawn && matches!(prefix, "1md" | "1lm") && playing;
    let throwable = drawn && (prefix == "1gt" || placed) && playing;
    // An automatic melee weapon (the chainsaw, the thermic lance) keeps the trigger: its
    // blows land where the blade is (nvf_play `hand_melee`).
    let automatic = melee && aim.melee_auto;
    // With the weapon put away by hand the trigger does not bring it out or attack (Reborn
    // releases Attack while `handsFree`).
    h.trigger_held_back = (melee && !automatic) || throwable || (kept.by_hand && !drawn);
    // The blades: swept from last frame's place to this frame's, both through this frame's
    // stage-to-world (the hand's own motion alone sweeps), what they touch takes the blow
    // (nvf_play `hand_melee`, `combat::melee`). Fists' knuckles, both hands.
    let blade = |p: &Transform| {
        let f = p.rotation * Vec3::NEG_Z;
        let (from, to) = blade_reach(prefix);
        (p.translation + f * from, p.translation + f * to)
    };
    let mut blades = [None, None];
    for (i, pose) in [left, right].into_iter().enumerate() {
        let seg = pose.filter(|_| melee && (i == 1 || fists)).map(|p| blade(&p));
        if let (Some(now), Some(before)) = (seg, h.blade_last[i]) {
            if dt > 0.0 {
                let w = |p: Vec3| nvf_play::space::to_game(state.to_world(&Transform::from_translation(p)).translation);
                blades[i] = Some(nvf_play::hand_melee::BladeSweep { from: [w(before.0), w(before.1)], to: [w(now.0), w(now.1)], speed: (now.1 - before.1).length() / dt, fist: fists });
            }
        }
        h.blade_last[i] = seg;
    }
    aim.blades = blades;
    // Bare fists (FNVVR Reborn's `VrBareHand`): the left one while the right hand holds a gun
    // or a thrown weapon (not while it supports a two-handed one), either one holstered.
    // Their touches take the Fists' blow (nvf_play `combat::melee`).
    let bare_hand = |i: usize| playing && !fists && !matches!(prefix, "1hm" | "2hm") && (!drawn || (i == 0 && !held.1.holding && !held.1.braced));
    let mut bare = [None, None];
    for (i, pose) in [left, right].into_iter().enumerate() {
        let seg = pose.filter(|_| bare_hand(i)).map(|p| {
            let f = p.rotation * Vec3::NEG_Z;
            let (from, to) = blade_reach("h2h");
            (p.translation + f * from, p.translation + f * to)
        });
        if let (Some(now), Some(before)) = (seg, h.bare_last[i]) {
            if dt > 0.0 {
                let w = |p: Vec3| nvf_play::space::to_game(state.to_world(&Transform::from_translation(p)).translation);
                bare[i] = Some(nvf_play::hand_melee::BladeSweep { from: [w(before.0), w(before.1)], to: [w(now.0), w(now.1)], speed: (now.1 - before.1).length() / dt, fist: true });
            }
        }
        h.bare_last[i] = seg;
    }
    aim.bare = bare;
    if bare.iter().flatten().any(|b| b.speed >= nvf_play::hand_melee::HIT_SPEED) {
        say(&mut h.said, 17, "a bare fist strikes as the unarmed attack");
    }
    if blades.iter().flatten().any(|b| b.speed >= nvf_play::hand_melee::HIT_SPEED) {
        say(&mut h.said, 13, if fists { "the fists' knuckles hit what they touch" } else { "the blade hits what it touches" });
    }
    h.since_swing += dt;
    let swung = melee && !automatic && (h.fast[1] >= 2 || (fists && h.fast[0] >= 2)) && h.since_swing >= SWING_EVERY;
    // The game's time a held attack takes to be a power attack (`CombatTuning::power_hold`,
    // the game's fPowerAttackDelay as Reborn reads it).
    let power_hold = combat.as_ref().map_or(0.4, |c| c.tuning.power_hold);
    if swung {
        h.since_swing = 0.0;
        h.attack_tap = 0.1;
        // A swing with the charge full is a power attack; the charge starts again from
        // nothing while the trigger stays held (Reborn's `VrPowerCharge::spend`).
        h.power_tap = h.charging && h.charge > power_hold;
        if h.power_tap {
            h.charge = 0.0;
            say(&mut h.said, 11, "the charged swing is a power attack (the trigger held, then the hand swung)");
        }
        say(&mut h.said, 6, if fists { "a fist punched: the game's unarmed attack" } else { "the melee weapon was swung by the hand: the game's attack" });
    } else {
        h.attack_tap -= dt;
    }
    h.press_attack = h.attack_tap > 0.0;
    h.power_tap &= h.press_attack;
    aim.power_swing = h.power_tap;
    // A guard: the right hand still, in front of the face.
    h.hold_block = melee
        && right.is_some_and(|r| {
            let o = r.translation - head.translation;
            let ahead = o.dot(heading(&head).map_or(Vec3::NEG_Z, |(f, _)| f));
            (0.1..=0.4).contains(&ahead) && o.length() <= 0.45 && o.y > -0.3
        })
        && h.fast[1] == 0
        && !swung;
    if h.hold_block {
        say(&mut h.said, 7, "the hand held in front of the face blocks");
    }
    // Throwing: the trigger let go while the hand moves fast throws now (Reborn's throw on
    // the release; the game's wind-up is skipped, nvf_play `combat`).
    let trigger_r = if h.trigger_r_was { vr.trigger_r > 0.4 } else { vr.trigger_r > 0.55 };
    let released = h.trigger_r_was && !trigger_r;
    h.trigger_r_was = trigger_r;
    // Melee: the trigger held charges a power attack (Reborn's `VrPowerCharge`: the press
    // starts it at nothing, each frame held adds its time, charged past `power_hold`).
    if melee && trigger_r {
        let was = h.charge > power_hold;
        h.charge = if h.charging { h.charge + dt } else { 0.0 };
        h.charging = true;
        if !was && h.charge > power_hold {
            say(&mut h.said, 10, "a power attack is charged: the trigger held with a melee weapon");
        }
    } else {
        h.charge = 0.0;
        h.charging = false;
    }
    h.charge_fill = h.charging.then(|| ((h.charge / power_hold.max(1e-3)).min(1.0), h.charge > power_hold));
    armed.thrown = false;
    aim.throw_max = None;
    let pressed = trigger_r && !h.trigger_r_pressed_was;
    h.trigger_r_pressed_was = trigger_r;
    if placed {
        if pressed && right.is_some() && !armed.armed {
            say(&mut h.said, 18, "the trigger pressed with the mine not armed: kept in the hand (the left hand arms it)");
        } else if let (true, Some(r)) = (pressed, right) {
            let v = hand_velocity(&h.samples, THROW_WINDOW).unwrap_or(Vec3::ZERO);
            let speed = v.length();
            let level = Vec3::new((r.rotation * Vec3::NEG_Z).x, 0.0, (r.rotation * Vec3::NEG_Z).z).try_normalize().unwrap_or(Vec3::NEG_Z);
            let dir = if speed >= PLACE_DIRECTION_SPEED { v / speed } else { level };
            armed.thrown = true;
            h.throw = Some((dir, 0.3));
            aim.throw = Some(1.0);
            aim.throw_max = Some(speed * upm);
            say(&mut h.said, 19, "the trigger pressed with a mine: placed as fast as the hand moved");
        }
    } else if released && throwable && right.is_some() && !armed.armed {
        say(&mut h.said, 18, "the trigger let go with the grenade not armed: kept in the hand (the left hand arms it)");
    } else if released && throwable && right.is_some() {
        match peak_velocity(&h.samples, THROW_LOOKBACK, THROW_WINDOW).filter(|v| v.length() >= THROW_SPEED) {
            Some(v) => {
                armed.thrown = true;
                h.throw = Some((v.normalize(), 0.3));
                aim.throw = Some(throw_share(v.length()));
                say(&mut h.said, 8, "the trigger let go as the hand threw: thrown along its motion");
            }
            None => say(&mut h.said, 12, "the trigger let go with the hand too slow to throw: kept in the hand"),
        }
    }
    if let Some((dir, left_s)) = h.throw {
        match right {
            Some(r) if left_s > 0.0 => {
                let w = state.to_world(&Transform::from_translation(r.translation).with_rotation(Quat::from_rotation_arc(Vec3::NEG_Z, dir)));
                aim.line = Some((nvf_play::space::to_game(w.translation), nvf_play::space::to_game(w.rotation * Vec3::NEG_Z)));
                h.throw = Some((dir, left_s - dt));
            }
            _ => h.throw = None,
        }
    }
    // An aid item in the left hand, used where its kind is (vr/aid.rs).
    let mut shown_item = None;
    let mut gesture = super::aid::AidGesture::Mouth;
    if let Some(w) = wheel.as_deref_mut() {
        if w.in_hand.is_some() {
            gesture = super::aid::gesture_of(w.in_hand_edid.as_deref());
            if !playing || w.held {
                w.drop = true;
                h.aid = default();
            } else if let Some(l) = left {
                shown_item = Some(state.to_world(&l));
                let other = right.map(|r| r.translation);
                if h.aid.step(gesture, |m| super::aid::where_used(gesture, &head, l.translation, other, m), dt) {
                    w.consume = true;
                    super::haptics::pulse(super::haptics::LEFT, 0.5, 30);
                    say(
                        &mut h.said,
                        9,
                        match gesture {
                            super::aid::AidGesture::Mouth => "the aid item reached the mouth: used",
                            super::aid::AidGesture::Body => "the aid item was held to the body: used",
                            super::aid::AidGesture::Read => "the magazine was read in front of the eyes: used",
                            super::aid::AidGesture::Instant => "the aid item was used at once",
                        },
                    );
                }
            }
        } else {
            h.aid = default();
        }
    }
    prop.wanted = shown_item.and_then(|at| wheel.as_deref().and_then(|w| w.in_hand_item).map(|i| (i, at)));
    if prop.drawn {
        shown_item = None;
    }
    let item = *h.item.get_or_insert_with(|| {
        let mesh = meshes.add(Cylinder::new(0.025 * upm, 0.11 * upm));
        let mat = materials.add(StandardMaterial { base_color: Color::srgb(0.55, 0.35, 0.2), perceptual_roughness: 0.3, ..default() });
        let layer = bevy::camera::visibility::RenderLayers::layer(super::stereo::HUD_LAYER);
        commands.spawn((Name::new("VR aid item"), Mesh3d(mesh), MeshMaterial3d(mat), Transform::default(), Visibility::Hidden, layer, bevy::light::NotShadowCaster)).id()
    });
    if let Ok((mut t, mut v)) = marks.get_mut(item) {
        match shown_item {
            Some(w) => {
                // Its kind's shape: a bottle, a syringe, a magazine's flat page, a bag.
                let scale = match gesture {
                    super::aid::AidGesture::Mouth => Vec3::ONE,
                    super::aid::AidGesture::Body => Vec3::new(0.35, 1.3, 0.35),
                    super::aid::AidGesture::Read => Vec3::new(3.6, 2.4, 0.15),
                    super::aid::AidGesture::Instant => Vec3::new(3.0, 1.6, 3.0),
                };
                *t = w.with_scale(scale);
                *v = Visibility::Visible;
            }
            None => *v = Visibility::Hidden,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> Transform {
        // 1.7 m up, looking down -Z.
        Transform::from_translation(Vec3::new(0.0, 1.7, 0.0))
    }

    #[test]
    fn pistols_go_to_the_hip_and_rifles_over_the_shoulder() {
        assert_eq!(holster_for("1hp"), Holster::Hip);
        assert_eq!(holster_for("2hr"), Holster::Back);
        assert_eq!(holster_for("2hm"), Holster::Back);
        assert_eq!(holster_for("h2h"), Holster::None);
        let h = head();
        // Right is +X looking down -Z.
        assert!(at_holster(&h, Vec3::new(0.25, 0.9, 0.0), Holster::Hip));
        assert!(!at_holster(&h, Vec3::new(-0.25, 0.9, 0.0), Holster::Hip), "the left hip");
        assert!(!at_holster(&h, Vec3::new(0.25, 1.5, 0.0), Holster::Hip), "too high");
        assert!(at_holster(&h, Vec3::new(0.15, 1.6, 0.2), Holster::Back));
        assert!(!at_holster(&h, Vec3::new(0.15, 1.6, -0.2), Holster::Back), "in front");
        assert!(!at_holster(&h, Vec3::new(0.25, 0.9, 0.0), Holster::None));
    }

    #[test]
    fn a_grip_pressed_at_the_holster_puts_away_or_draws() {
        let mut hand = HolsterHand::default();
        assert_eq!(hand.update(false, false, true), HolsterEvent::None);
        assert_eq!(hand.update(true, false, true), HolsterEvent::Entered);
        assert_eq!(hand.update(true, true, true), HolsterEvent::Holstered);
        assert_eq!(hand.update(true, true, false), HolsterEvent::None, "still held");
        assert_eq!(hand.update(true, false, false), HolsterEvent::None);
        assert_eq!(hand.update(true, true, false), HolsterEvent::Drawn);
        // Held on the way there: nothing until pressed again.
        let mut hand = HolsterHand::default();
        hand.update(false, true, true);
        assert_eq!(hand.update(true, true, true), HolsterEvent::Entered);
    }

    #[test]
    fn the_throw_takes_the_fastest_recent_motion() {
        // 90 Hz: still, then 3 m/s forward for 0.1 s, then slowing to 1 m/s.
        let mut s = Vec::new();
        let mut p = Vec3::ZERO;
        for i in 0..40 {
            let t = i as f32 / 90.0;
            let v = if i < 20 { 0.0 } else if i < 29 { 3.0 } else { 1.0 };
            p += Vec3::NEG_Z * v / 90.0;
            s.push((t, p));
        }
        let v = peak_velocity(&s, THROW_LOOKBACK, THROW_WINDOW).unwrap();
        assert!(v.length() > 2.5 && v.z < 0.0, "{v}");
        assert!(peak_velocity(&s[..10], THROW_LOOKBACK, THROW_WINDOW).unwrap().length() < 0.01);
        assert!(peak_velocity(&s[..2], THROW_LOOKBACK, THROW_WINDOW).is_none());
        let head = Transform::from_translation(Vec3::new(0.0, 1.7, 0.0));
        assert!((mouth(&head) - Vec3::new(0.0, 1.62, -0.06)).length() < 1e-5);
        assert_eq!(throw_share(1.9), 0.0);
        assert!((throw_share(3.0) - 0.5).abs() < 1e-6);
        assert_eq!(throw_share(9.0), 1.0);
    }

}
