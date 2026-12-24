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
//! - **Melee** [observed: vr_melee.h, vr_melee_swing.h, vr_power_attack.h, vr_stereo_renderer.cpp
//!   `updateMeleeSwing`, `updatePunches`]: the blade of a melee weapon, from the hand to the
//!   far side of the model (vr/input.rs measures it), hits what it touches while its tip moves
//!   at 2 m/s or more ([`nvf_play::hand_melee`]). The trigger does not attack; held, it
//!   charges a power attack, which the next blow that lands on someone spends. The blade held
//!   level across the front of the face blocks ([`guard_pose`]). A closed fist punches what
//!   its knuckles touch: the right one unarmed, with a hand-to-hand weapon, or with the weapon
//!   put away, the left one always; not a hand that is busy or holds something, nor in the
//!   water. Fists make no power attacks: the trigger is a fist's index.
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

/// Fewest seconds between two swings' attacks.
pub const SWING_EVERY: f32 = 1.0 / 3.0;
/// Slowest hand that throws along its motion, m/s.
pub const THROW_SPEED: f32 = 2.0;
/// Seconds before the release the fastest motion is looked for, and the span it is taken
/// over.
pub const THROW_LOOKBACK: f32 = 0.15;
pub const THROW_WINDOW: f32 = 0.05;

/// A fist's knuckles from its grip, metres along the hand's pointing (Reborn's `FistReach`).
pub const FIST_REACH: f32 = 0.10;
/// A finger curled this far is closed (Reborn's `FistCurl`).
pub const FIST_CURL: f32 = 0.6;
/// After a punch a hand takes hold of nothing for this long, seconds: a fist closing as it
/// lands is a punch, not a grab (Reborn's `PunchGrace`).
pub const PUNCH_GRACE: f32 = 0.3;

/// The tip of a melee weapon whose model is not measured yet, metres along the hand's
/// pointing: a one-handed blade's or a two-handed one's typical length [design].
pub fn blade_guess(prefix: &str) -> f32 {
    if prefix == "2hm" { 1.0 } else { 0.60 }
}

/// Whether a hand's fingers make a fist: all but the thumb closed (Reborn's `vrIsFist`).
pub fn is_fist(curls: &[f32; 5]) -> bool {
    curls[1..].iter().all(|c| *c >= FIST_CURL)
}

/// Whether a blade (stage space, metres: the hand end and the tip) is held as a guard before
/// the head: at most 35° from level, at most 50° from straight across, its middle 10 to 75 cm
/// ahead of the head, 60 cm below to 30 cm above it and within 40 cm to either side (Reborn's
/// `vrIsGuardPose`).
pub fn guard_pose(head: &Transform, blade: (Vec3, Vec3)) -> bool {
    let Some(along) = (blade.1 - blade.0).try_normalize() else { return false };
    let f = head.rotation * Vec3::NEG_Z;
    let Some(forward) = Vec3::new(f.x, 0.0, f.z).try_normalize() else { return false };
    let right = forward.cross(Vec3::Y);
    if along.y.abs() > 0.57 || along.dot(right).abs() < 0.64 {
        return false;
    }
    let o = (blade.0 + blade.1) * 0.5 - head.translation;
    (0.10..=0.75).contains(&o.dot(forward)) && (-0.60..=0.30).contains(&o.y) && o.dot(right).abs() <= 0.40
}

/// The guard, held while the blade stays in its pose (Reborn's `VrGuardTracker`): it starts
/// at once, ends at once with a swing, and [`Guard::RELEASE`] after the pose is left.
#[derive(Debug, Clone, Copy, Default)]
pub struct Guard {
    pub on: bool,
    out: f32,
}

impl Guard {
    /// Seconds out of the pose that end the guard.
    pub const RELEASE: f32 = 0.15;

    pub fn update(&mut self, pose: bool, swinging: bool, dt: f32) {
        if swinging {
            *self = Guard::default();
        } else if pose {
            *self = Guard { on: true, out: 0.0 };
        } else {
            self.out += dt;
            if self.out >= Guard::RELEASE {
                *self = Guard::default();
            }
        }
    }
}

/// The power attack's charge while the trigger is held (Reborn's `VrPowerCharge` and
/// `VrPowerRefusal`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Charge {
    held: bool,
    rule: nvf_play::hand_melee::PowerRule,
    time: f32,
    /// Held without the action points for it, seconds, and whether the player was told in
    /// this hold.
    lacking: f32,
    told: bool,
}

impl Charge {
    /// A frame of the trigger `held` with a weapon that charges; whether to tell the player
    /// now that the action points are short.
    pub fn update(&mut self, held: bool, rule: nvf_play::hand_melee::PowerRule, dt: f32, hold: f32) -> bool {
        use nvf_play::hand_melee::PowerRule;
        if !held {
            *self = Charge::default();
            return false;
        }
        // The press starts it, the frames it stays held add to it; allowed again, it starts
        // over as from a press.
        let on = |c: &Charge, r: PowerRule| c.held && c.rule == r && rule == r;
        self.time = if on(self, PowerRule::Allowed) { self.time + dt } else { 0.0 };
        self.lacking = if on(self, PowerRule::LacksPoints) { self.lacking + dt } else { 0.0 };
        self.held = true;
        self.rule = rule;
        let tell = !self.told && self.lacking > hold;
        self.told |= tell;
        tell
    }

    /// A blow took it: it starts again from nothing while the trigger stays held.
    pub fn spend(&mut self) {
        self.time = 0.0;
    }

    pub fn full(&self, hold: f32) -> bool {
        self.held && self.time > hold
    }

    /// How full, while it builds.
    pub fn fill(&self, hold: f32) -> Option<(f32, bool)> {
        (self.held && self.rule == nvf_play::hand_melee::PowerRule::Allowed).then(|| ((self.time / hold.max(1e-3)).min(1.0), self.full(hold)))
    }
}

/// Whether the weapon's blade lies in the hand as it did last frame, to a centimetre at its
/// ends: turned in the hand, its tip would seem to swing.
pub fn held_still(before: Option<(Vec3, Vec3)>, now: Option<(Vec3, Vec3)>) -> bool {
    match (before, now) {
        (Some(a), Some(b)) => a.0.distance(b.0).max(a.1.distance(b.1)) < 0.01,
        (None, None) => true,
        _ => false,
    }
}

/// The hand speed (m/s) that gives the game's full throw.
pub const FULL_THROW_SPEED: f32 = 6.0;

/// The share of the game's throw speed a hand at `speed` (m/s) gives: none under
/// [`THROW_SPEED`], full at [`FULL_THROW_SPEED`] (Reborn's `vrComputeThrowShare`).
pub fn throw_share(speed: f32) -> f32 {
    if speed < THROW_SPEED { 0.0 } else { (speed / FULL_THROW_SPEED).min(1.0) }
}

/// The slowest hand whose motion gives a placed mine its direction, m/s (Reborn's
/// `VrThrowConfig::placeDirectionSpeed`).
pub const PLACE_DIRECTION_SPEED: f32 = 0.3;

/// The hand's velocity over the last `window` seconds (Reborn's `m_tracker.velocity`).
pub fn hand_velocity(samples: &[(f32, Vec3)], window: f32) -> Option<Vec3> {
    let &(t1, p1) = samples.last()?;
    let &(t0, p0) = samples.iter().rev().find(|(t0, _)| t1 - t0 >= window)?;
    Some((p1 - p0) / (t1 - t0))
}

/// The fastest velocity over `window` seconds among `samples` (time, position) taken within
/// `lookback` of the last one.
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
    /// The right trigger held with a melee weapon: the power attack's charge.
    charge: Charge,
    /// The charge drawn beside the hand (vr/charge_ring.rs): how full, 0 to 1, and whether
    /// the next swing is a power attack; none while nothing charges.
    pub charge_fill: Option<(f32, bool)>,
    /// What strikes in each hand last frame (stage, metres: the hand end and the tip), left
    /// and right: the weapon's blade or a fist's knuckles, which of the two, and its swings.
    blade_last: [Option<(Vec3, Vec3)>; 2],
    blade_was: [Strikes; 2],
    /// The weapon's blade in the hand last frame ([`held_still`]).
    blade_held: Option<(Vec3, Vec3)>,
    swings: [nvf_play::hand_melee::SwingTracker; 2],
    guard: Guard,
    /// Seconds since each hand last punched, and which did within [`PUNCH_GRACE`] (bits).
    since_punch: [f32; 2],
    punches: u8,
    takes: [bool; 2],
    holds: [bool; 2],
    living: bool,
    since_swing: f32,
    /// Seconds since the last swing or guard (vr/input.rs `hold_weapon`: the weapon's rest).
    pub since_melee: f32,
    /// The right hand's recent positions (real time, stage) for the throw.
    samples: Vec<(f32, Vec3)>,
    clock: f32,
    trigger_r_was: bool,
    trigger_r_pressed_was: bool,
    throw: Option<(Vec3, f32)>,
    aid: super::aid::UseClock,
}

/// Whether a hand may take hold of what it touches, or keep it (Reborn's
/// `updatePhysicsGrab`): never while it is on a weapon; while it is busy otherwise, or its
/// fist just landed a punch, only what it holds already.
pub fn may_take(holds: bool, on_weapon: bool, busy: bool, punched: bool) -> bool {
    !on_weapon && (holds || !(busy || punched))
}

impl VrHands {
    /// The hand may take hold of what it touches or keep it ([`may_take`]): a thing, a
    /// corpse, a living person's limb. The right one also with bare fists raised or a weapon
    /// worn on the fist.
    pub fn takes(&self, hand: usize) -> bool {
        self.takes[hand]
    }

    /// The hand holds a thing or a limb.
    pub fn holds(&self, hand: usize) -> bool {
        self.holds[hand]
    }

    /// The living may be held and shoved: not while a script keeps the player from fighting
    /// (Reborn's `setLivingAllowed`).
    pub fn living(&self) -> bool {
        self.living
    }

    /// The hand punched just now: a grip closing on someone is the fist's, not a grab.
    pub fn punched(&self, hand: usize) -> bool {
        self.punches & (1 << hand) != 0
    }
}

/// What strikes in a hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Strikes {
    #[default]
    Nothing,
    /// The melee weapon's blade.
    Blade,
    /// A fist with the drawn weapon's blow: unarmed, or wearing a hand-to-hand weapon.
    Fist,
    /// A fist with the Fists' blow beside another weapon (`HandAim::bare`).
    Bare,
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
    (locks, phys, wrist, curls, grabs, limbs, reload): (
        Option<Res<nvf_play::control::ControlLocks>>,
        Option<Res<nvf_play::phys::PhysState>>,
        Res<super::pipboy::VrPipBoy>,
        Res<super::fingers::HandCurls>,
        Option<Res<nvf_play::hand_grab::HandGrabs>>,
        Res<super::limb_hold::Hold>,
        Res<super::magazine::VrReload>,
    ),
    mut commands: Commands,
    (mut prop, consume): (ResMut<super::aid::AidProp>, Res<super::consume::ConsumeByHand>),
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
    // Not while an item is consumed: the right grip is for its cap.
    let item = wheel.as_deref().is_some_and(|w| w.in_hand.is_some());
    let at = !item && right.is_some_and(|r| at_holster(&head, r.translation, holster_for(prefix)));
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
        // With Quick Loot's list at the right hand the stick moves through it (vr/input.rs).
        let list = nvf_play::quick_loot::holds_input() && !nvf_play::activate::prompt_at_left() && !w.held;
        // Nor opens it while an item with its own clip is consumed (Reborn's `updateQuickWheel`).
        let busy = !w.held && w.in_hand.is_some() && consume.drives.is_some();
        match (down && playing && !list && !busy, right) {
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
    // Which hands strike, and with what (Reborn's `updatePunches`): no fist while a script
    // holds the player from fighting, nor in the water. Only the right fist wears a
    // hand-to-hand weapon; beside any weapon, drawn or not, the left one hits bare.
    let fights = playing && !locks.as_ref().is_some_and(|l| l.fighting) && !phys.as_ref().and_then(|p| p.player.as_ref()).is_some_and(|c| c.swimming);
    let equipped = combat.as_ref().is_some_and(|c| c.has_weapon());
    let consuming = wheel.as_ref().is_some_and(|w| w.in_hand.is_some());
    let busy = [
        consuming || throwable || reload.manual.left_busy() || held.1.holding || held.1.braced,
        consuming || wrist.right_at_wrist || h.holster.at || wheel.as_ref().is_some_and(|w| w.held),
    ];
    let holds = |i: usize| grabs.as_ref().is_some_and(|g| g.held[i].is_some()) || limbs.holding(i).is_some();
    h.holds = [holds(0), holds(1)];
    h.living = !locks.as_ref().is_some_and(|l| l.fighting);
    h.takes = [
        may_take(h.holds[0], throwable || reload.manual.left_busy() || held.1.holding || held.1.braced, consuming, h.punched(0)),
        may_take(h.holds[1], drawn && !fists, busy[1], h.punched(1)),
    ];
    let fist = |i: usize| fights && !busy[i] && !holds(i) && is_fist(&curls.0[i]);
    let strikes = [
        match (fist(0), melee && fists && !equipped) {
            (false, _) => Strikes::Nothing,
            (true, true) => Strikes::Fist,
            (true, false) => Strikes::Bare,
        },
        match (melee, fists) {
            (true, false) => Strikes::Blade,
            (true, true) if fist(1) => Strikes::Fist,
            _ if !drawn && fist(1) => Strikes::Bare,
            _ => Strikes::Nothing,
        },
    ];
    // What strikes is swept from last frame's place to this frame's, both through this
    // frame's stage-to-world (the hand's own motion alone sweeps); what it touches takes the
    // blow (nvf_play `hand_melee`, `combat::melee`).
    let mut blades = [None, None];
    let mut bare = [None, None];
    let mut starts = [false; 2];
    for (i, pose) in [left, right].into_iter().enumerate() {
        let pose = pose.filter(|_| strikes[i] != Strikes::Nothing);
        let seg = pose.map(|p| match (strikes[i], held.1.blade) {
            (Strikes::Blade, Some((base, tip))) => (p.translation + p.rotation * base, p.translation + p.rotation * tip),
            (Strikes::Blade, None) => (p.translation, p.translation + p.rotation * Vec3::NEG_Z * blade_guess(prefix)),
            _ => (p.translation, p.translation + p.rotation * Vec3::NEG_Z * FIST_REACH),
        });
        // The game's clip that brings the weapon out turns it in the hand: no swing.
        let still = strikes[i] != Strikes::Blade || held_still(h.blade_held, held.1.blade);
        let before = h.blade_last[i].filter(|_| still && strikes[i] == h.blade_was[i]);
        match (seg, before) {
            (Some(now), Some(before)) if dt > 0.0 => {
                starts[i] = h.swings[i].update((now.1 - before.1).length() / dt);
                let w = |p: Vec3| nvf_play::space::to_game(state.to_world(&Transform::from_translation(p)).translation);
                let sweep = nvf_play::hand_melee::BladeSweep {
                    from: [w(before.0), w(before.1)],
                    to: [w(now.0), w(now.1)],
                    speed: h.swings[i].speed,
                    fist: strikes[i] != Strikes::Blade,
                    swing: h.swings[i].swing,
                };
                if strikes[i] == Strikes::Bare { bare[i] = Some(sweep) } else { blades[i] = Some(sweep) }
            }
            _ => h.swings[i].reset(),
        }
        h.blade_last[i] = seg;
        h.blade_was[i] = strikes[i];
        let punches = h.swings[i].swinging() && matches!(strikes[i], Strikes::Fist | Strikes::Bare);
        h.since_punch[i] = if punches { 0.0 } else { (h.since_punch[i] + dt).min(10.0) };
        let bit = 1 << i;
        // A hand that has not punched since the start has nothing to wait for.
        if punches {
            h.punches |= bit;
        } else if h.since_punch[i] >= PUNCH_GRACE || strikes[i] == Strikes::Nothing && holds(i) {
            h.punches &= !bit;
        }
    }
    h.blade_held = held.1.blade;
    aim.blades = blades;
    aim.bare = bare;
    if starts[0] && strikes[0] == Strikes::Bare || starts[1] && strikes[1] == Strikes::Bare {
        say(&mut h.said, 17, "a bare fist strikes as the unarmed attack");
    }
    if starts[1] && strikes[1] == Strikes::Blade {
        say(&mut h.said, 13, "the blade hits what it touches");
    }
    // The game's own attack goes with the swing, for its voice, sound and count; its strike
    // lands nowhere (`combat::melee`), and the weapon stays as the hand holds it
    // (vr/input.rs `hold_weapon`).
    h.since_swing += dt;
    let swung = melee && !automatic && (0..2).any(|i| starts[i] && matches!(strikes[i], Strikes::Blade | Strikes::Fist)) && h.since_swing >= SWING_EVERY;
    if swung {
        h.since_swing = 0.0;
        h.attack_tap = 0.1;
        say(&mut h.said, 6, if fists { "a fist punched: the game's unarmed attack" } else { "the melee weapon was swung by the hand: the game's attack" });
    } else {
        h.attack_tap -= dt;
    }
    h.press_attack = h.attack_tap > 0.0;
    // A guard: the weapon's blade across the front of the face, still.
    let pose = h.blade_last[1].filter(|_| strikes[1] == Strikes::Blade);
    if pose.is_none() {
        h.guard = Guard::default();
    } else {
        let swinging = h.swings[1].swinging();
        h.guard.update(pose.is_some_and(|b| guard_pose(&head, b)), swinging, dt);
    }
    h.hold_block = h.guard.on;
    if h.hold_block {
        say(&mut h.said, 7, "the blade held across the front of the face blocks");
    }
    h.since_melee = if h.hold_block || h.press_attack { 0.0 } else { h.since_melee + dt };
    // Throwing: the trigger let go while the hand moves fast throws now (Reborn's throw on
    // the release; the game's wind-up is skipped, nvf_play `combat`).
    let trigger_r = if h.trigger_r_was { vr.trigger_r > 0.4 } else { vr.trigger_r > 0.55 };
    let released = h.trigger_r_was && !trigger_r;
    h.trigger_r_was = trigger_r;
    // A melee weapon swung by the hand: the trigger held charges a power attack for the
    // game's time a held attack takes to be one (`CombatTuning::power_hold`, the game's
    // fPowerAttackDelay as Reborn reads it); the blow that lands spends it.
    let power_hold = combat.as_ref().map_or(0.4, |c| c.tuning.power_hold);
    let spent = std::mem::take(&mut aim.power_spent);
    if spent {
        h.charge.spend();
        say(&mut h.said, 11, "the charged swing hit: a power attack (the trigger held, then the hand swung)");
    }
    let charges = trigger_r && strikes[1] == Strikes::Blade && !automatic;
    if h.charge.update(charges, aim.power_rule, if spent { 0.0 } else { dt }, power_hold) {
        aim.power_refused = true;
    }
    let full = h.charge.full(power_hold);
    if full {
        say(&mut h.said, 10, "a power attack is charged: the trigger held with a melee weapon");
    }
    if aim.power_charged != full {
        aim.power_charged = full;
    }
    h.charge_fill = h.charge.fill(power_hold);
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
            } else if consume.drives.is_some() && consume.drives == w.in_hand_item {
                // Its own clip and prop (vr/consume.rs).
                h.aid = default();
            } else if let Some(l) = left {
                shown_item = Some(state.to_world(&l));
                let other = right.map(|r| r.translation);
                if h.aid.step(gesture, |m| super::aid::where_used(gesture, &head, l.translation, super::aid::ITEM_RADIUS, other, m), dt) {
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
    fn a_blade_across_the_face_guards_and_one_pointing_away_does_not() {
        let h = head();
        let across = (Vec3::new(0.2, 1.5, -0.35), Vec3::new(-0.4, 1.6, -0.35));
        assert!(guard_pose(&h, across));
        assert!(!guard_pose(&h, (Vec3::new(0.2, 1.5, -0.3), Vec3::new(0.2, 1.5, -0.9))), "pointing ahead");
        assert!(!guard_pose(&h, (Vec3::new(0.0, 1.2, -0.35), Vec3::new(0.0, 1.8, -0.35))), "upright");
        assert!(!guard_pose(&h, (Vec3::new(0.2, 0.9, -0.35), Vec3::new(-0.4, 0.9, -0.35))), "at the hips");
        // Turned right about: the same blade is behind the head.
        assert!(!guard_pose(&h.with_rotation(Quat::from_rotation_y(std::f32::consts::PI)), across));
        // Held through a shake, ended by a swing at once.
        let mut g = Guard::default();
        g.update(true, false, 0.01);
        assert!(g.on);
        g.update(false, false, 0.1);
        assert!(g.on);
        g.update(false, false, 0.06);
        assert!(!g.on);
        g.update(true, false, 0.01);
        g.update(true, true, 0.01);
        assert!(!g.on);
    }

    #[test]
    fn only_closed_fingers_make_a_fist() {
        assert!(is_fist(&[0.0, 0.7, 0.9, 1.0, 0.6]), "the thumb may rest anywhere");
        assert!(!is_fist(&[1.0, 0.3, 1.0, 1.0, 1.0]), "the index only resting on the trigger");
        assert!(!is_fist(&[0.0; 5]));
    }

    #[test]
    fn a_hand_on_a_weapon_takes_nothing_and_a_busy_one_keeps_what_it_holds() {
        assert!(may_take(false, false, false, false), "empty");
        assert!(!may_take(false, true, false, false), "on the weapon");
        assert!(!may_take(true, true, false, false), "the weapon drawn lets go");
        assert!(!may_take(false, false, true, false), "at the holster");
        assert!(may_take(true, false, true, false), "carried past the holster");
        assert!(!may_take(false, false, false, true), "a punch");
        assert!(may_take(true, false, false, true));
    }

    #[test]
    fn a_blade_the_drawing_clip_turns_in_the_hand_does_not_swing() {
        let at = |tip: Vec3| Some((Vec3::ZERO, tip));
        assert!(held_still(at(Vec3::Y * 0.8), at(Vec3::new(0.005, 0.8, 0.0))), "the idle's sway");
        assert!(!held_still(at(Vec3::Y * 0.8), at(Vec3::X * 0.8)));
        assert!(!held_still(None, at(Vec3::X * 0.8)), "just measured");
        assert!(held_still(None, None), "a fist");
    }

    #[test]
    fn the_charge_builds_while_allowed_and_a_refusal_is_told_once_a_hold() {
        use nvf_play::hand_melee::PowerRule::{Allowed, LacksPoints, Never};
        let mut c = Charge::default();
        for _ in 0..5 {
            assert!(!c.update(true, Allowed, 0.1, 0.35));
        }
        assert!(c.full(0.35) && c.fill(0.35) == Some((1.0, true)));
        c.spend();
        assert!(!c.full(0.35));
        // Short of points: nothing builds, told once.
        let told = (0..20).filter(|_| c.update(true, LacksPoints, 0.1, 0.35)).count();
        assert_eq!((told, c.fill(0.35)), (1, None));
        c.update(false, LacksPoints, 0.1, 0.35);
        assert_eq!((0..20).filter(|_| c.update(true, LacksPoints, 0.1, 0.35)).count(), 1, "a new hold");
        assert!(!(0..20).any(|_| c.update(true, Never, 0.1, 0.35)), "swimming says nothing");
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
        assert_eq!(throw_share(1.9), 0.0);
        assert!((throw_share(3.0) - 0.5).abs() < 1e-6);
        assert_eq!(throw_share(9.0), 1.0);
    }

}
