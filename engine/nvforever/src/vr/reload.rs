//! FNVVR Reborn's manual reload, its hands' logic [observed: the fork owner's FNVVR fork,
//! src/d3d9/vr/vr_magazine.h and .cpp, vr_manual_reload.h and .cpp]: the weapon's own
//! parts worked by the left hand. What happens to the weapon goes to the game through
//! `nvf_play::HandReload` (`nvf_play::combat` does it); where the parts are and how the
//! reload clip moves them comes from vr/magazine.rs.
//!
//! - **The left trigger** works every part. The left grip works what the weapon needs next (the
//!   parts that glow, [`parts_to_work`], and the pouch), and holds the weapon else
//!   ([`ManualReload::by_grip`]).
//! - **Magazines** ([`MagazineHand`]): the left trigger pressed near the magazine, or below it
//!   along the way it comes out (12 cm, 15 cm down), takes it out: it slides along its well
//!   with the hand and comes free 5 cm out or when the hand moves 6 cm across. Held while the
//!   trigger is; let go of, it is gone. With none in the weapon, the trigger pressed behind
//!   the back over the left shoulder, or at the belt ([`at_belt`]), takes a new one if rounds
//!   are left. Brought within 6 cm of the way into the well, from below or from the side, it
//!   enters at the mouth, waits there while the hand stays within 8 cm of that way, and goes
//!   in once pushed home. Taking it out empties the magazine (the rounds stay in the inventory); a weapon with a rack part
//!   keeps a chambered round. Pushed in with nothing chambered, the weapon is racked to fill.
//! - **Rack parts** ([`RackHand`]): the trigger pressed within 10 cm of the slide, bolt or
//!   lever, or along its way back, takes it; pulled back 85 % of its travel and let go of, it
//!   chambers a round and clears a jam. With nothing chambered it rests locked back.
//! - **Jams**: a jam of a weapon reloaded by hand waits for the hands (no jam clip): racking
//!   clears it, or without a rack part taking the magazine out. The rack part rests 30 % back.
//! - **Round by round** ([`RoundLoader`]): a handful of rounds taken behind the back, brought
//!   within 8 cm of the loading port, goes in one round per loop of the game's loading clip,
//!   until the weapon is full; 15 cm away or the trigger let go, it stops. A lever action that
//!   fired its last round must be worked once rounds are in.
//! - **Break actions** ([`BreakHand`]): the trigger pressed within 10 cm of the barrel, up to
//!   35 cm from the breech, opens or closes it; opening throws the shells out (the magazine
//!   emptied, no round lost, a jam cleared). New shells go in as a magazine does.
//! - **Revolvers** ([`FlickHand`]): a flick of the right wrist about the barrel, 60° within
//!   0.15 s and more than the barrel itself turns, swings the cylinder out (the other way
//!   closes it); its speed loader goes in as a magazine does. A revolver loaded round by round
//!   opens its loading gate instead.
//! - **Locks** ([`LockHand`]): the minigun's and grenade machineguns' lock over the box is
//!   taken within 8 cm and turned open (80 % of its turn) before the box comes out, and shut
//!   (20 %) over a loaded one; open, the weapon does not fire.
//! - **Launchers**: the round is the magazine; once it is fired the tube is empty, and a new
//!   missile or mini-nuke taken behind the back is pushed in. Their jams stay the game's.
//! - **A** works the weapon while it would activate nothing ([`WeaponButton`]).
//! - **The parts that need working glow** ([`parts_to_work`]).

use bevy::prelude::*;

/// Metres in a game unit's world (the stage's scale): `super::UNITS_PER_METER`.
const M: f32 = super::UNITS_PER_METER;

/// What a named part of a weapon's model is for the manual reload (Reborn's
/// `VrWeaponPartKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    None,
    Magazine,
    Rack,
    Round,
    Hinge,
    Loader,
    Gate,
    Projectile,
    Lock,
}

const MAGAZINE_WORDS: [&str; 7] = ["clip", "magazine", "drum", "cell", "battery", "ammo", "canister"];
const NOT_MAGAZINE_WORDS: [&str; 8] = ["release", "latch", "lock", "spring", "peg", "bay", "assembly", "moon"];
const RACK_WORDS: [&str; 5] = ["slide", "bolt", "charginghandle", "lever", "bar"];
const BOLT_HANDLES: [&str; 4] = ["hrbolt", "vrbolt", "srlever", "turnlever"];
const NOT_RACK_WORDS: [&str; 5] = ["barrel", "lock", "pin", "release", "trigger"];
const ROUND_WORDS: [&str; 3] = ["shell", "bullet", "round"];
const NOT_ROUND_WORDS: [&str; 2] = ["empty", "casing"];
const CARTRIDGE_WORDS: [&str; 3] = ["shell", "bullet", "casing"];

fn any_of(name: &str, words: &[&str]) -> bool {
    words.iter().any(|w| name.contains(w))
}

/// The part's name without its "##" and ":n", in lower case; none if not a part.
pub fn part_name(name: &str) -> Option<String> {
    let rest = name.strip_prefix("##")?;
    Some(rest.split(':').next().unwrap_or("").to_ascii_lowercase())
}

/// What a part of a weapon's model is, from its name (Reborn's `vrClassifyWeaponPart`).
pub fn classify(name: &str) -> PartKind {
    let Some(p) = part_name(name) else { return PartKind::None };
    match p.as_str() {
        "" => return PartKind::None,
        "srcliphigh" | "tcclip" => return PartKind::None,
        "nifround" => return PartKind::Projectile,
        _ => {}
    }
    if p.contains("speedloader") {
        PartKind::Loader
    } else if any_of(&p, &MAGAZINE_WORDS) && p.contains("lock") {
        PartKind::Lock
    } else if any_of(&p, &MAGAZINE_WORDS) && !any_of(&p, &NOT_MAGAZINE_WORDS) {
        PartKind::Magazine
    } else if any_of(&p, &RACK_WORDS) && !any_of(&p, &NOT_RACK_WORDS) {
        PartKind::Rack
    } else if any_of(&p, &ROUND_WORDS) && !any_of(&p, &NOT_ROUND_WORDS) {
        PartKind::Round
    } else if p.contains("stock") {
        PartKind::Hinge
    } else if p.contains("gate") || p.contains("reloadcap") {
        PartKind::Gate
    } else {
        PartKind::None
    }
}

/// A bolt action's bolt handle, worked by hand only (Reborn's `vrIsBoltHandle`).
pub fn is_bolt_handle(name: &str) -> bool {
    part_name(name).is_some_and(|p| BOLT_HANDLES.contains(&p.as_str()))
}

/// A cartridge, live or spent: what a revolver's cylinder holds (Reborn's `vrIsCartridgePart`).
pub fn is_cartridge(name: &str) -> bool {
    match classify(name) {
        PartKind::Round => true,
        PartKind::None => part_name(name).is_some_and(|p| any_of(&p, &CARTRIDGE_WORDS)),
        _ => false,
    }
}

/// Distance from a point to a segment from `start` along unit `axis` for `length`.
pub fn distance_to_segment(point: Vec3, start: Vec3, axis: Vec3, length: f32) -> f32 {
    let along = (point - start).dot(axis).clamp(0.0, length.max(0.0));
    (point - (start + axis * along)).length()
}

/// Where new magazines and rounds are taken: behind the back, over the left shoulder
/// (Reborn's `VrMagazinePouch`, metres in the head's level frame).
#[derive(Debug, Clone, Copy)]
pub struct Pouch {
    pub behind: f32,
    pub right: f32,
    pub below: f32,
    pub reach: f32,
}

impl Default for Pouch {
    fn default() -> Self {
        // Reborn's 0.05 behind, 0.05 right, 0.35 below, 0.6 away, each a little wider
        // [design: the fork owner 2026-12-22, the pouch was often missed].
        Pouch { behind: -0.03, right: 0.08, below: 0.40, reach: 0.65 }
    }
}

/// Whether the hand (world, Bevy space) is at the pouch of the head (world pose)
/// (Reborn's `vrIsAtMagazinePouch`): the head's heading from its forward and up axes, so
/// it stays defined looking straight up or down.
pub fn at_pouch(head: &Transform, hand: Vec3, pouch: Pouch) -> bool {
    let f = head.rotation * Vec3::NEG_Z;
    let up = head.rotation * Vec3::Y;
    let level = Vec3::new(f.x - f.y * up.x, 0.0, f.z - f.y * up.z);
    let Some(forward) = level.try_normalize() else { return false };
    let right = forward.cross(Vec3::Y);
    let o = (hand - head.translation) / M;
    -o.dot(forward) >= pouch.behind && o.dot(right) <= pouch.right && o.y >= -pouch.below && o.length() <= pouch.reach
}

/// Whether the hand is at the belt or the chest's left: a second place a new magazine or
/// rounds are taken from, only while the weapon wants some (it lies where the left hand rests
/// or holds other things) [design: in the first playtest in a headset, 2026-12-25, the hand
/// went there in four of five presses that found nothing; Reborn has the shoulder alone].
pub fn at_belt(head: &Transform, hand: Vec3) -> bool {
    pouch_offset(head, hand).is_some_and(|[behind, right, up, _]| (-BELT.ahead..=BELT.behind).contains(&behind) && (-BELT.left..=BELT.right).contains(&right) && (-BELT.lowest..=-BELT.highest).contains(&up))
}

/// The belt's box from the head, metres in its level frame ([`at_belt`]).
struct Belt {
    ahead: f32,
    behind: f32,
    left: f32,
    right: f32,
    highest: f32,
    lowest: f32,
}

const BELT: Belt = Belt { ahead: 0.27, behind: 0.20, left: 0.42, right: 0.08, highest: 0.38, lowest: 1.0 };

/// Where the hand is from the head, metres in the head's level frame: behind, to the right,
/// up, and away (the measures [`at_pouch`] tests; for the log of a press that took nothing).
pub fn pouch_offset(head: &Transform, hand: Vec3) -> Option<[f32; 4]> {
    let f = head.rotation * Vec3::NEG_Z;
    let up = head.rotation * Vec3::Y;
    let forward = Vec3::new(f.x - f.y * up.x, 0.0, f.z - f.y * up.z).try_normalize()?;
    let right = forward.cross(Vec3::Y);
    let o = (hand - head.translation) / M;
    Some([-o.dot(forward), o.dot(right), o.y, o.length()])
}

/// Where the weapon's magazine is (Reborn's `VrMagazineState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MagazineState {
    #[default]
    InWeapon,
    Seating,
    InHand,
    Out,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MagazineEvent {
    #[default]
    None,
    Ejected,
    Cleared,
    Engaged,
    Taken,
    NoRounds,
    Dropped,
    Released,
    Inserted,
}

/// What the magazine logic sees in a frame (world positions, Bevy space, game units).
#[derive(Debug, Clone, Copy, Default)]
pub struct MagazineInput {
    pub active: bool,
    pub grip: bool,
    pub blocked: bool,
    pub hand: Vec3,
    pub held: Vec3,
    pub well: Vec3,
    pub axis: Vec3,
    pub head: Transform,
    pub rounds_held: bool,
    pub closed: bool,
}

/// Distances of the magazine gestures, metres (Reborn's `VrMagazineReach`).
#[derive(Debug, Clone, Copy)]
pub struct MagazineReach {
    pub eject: f32,
    pub below: f32,
    pub depth: f32,
    pub slack: f32,
    pub capture: f32,
    pub approach: f32,
    pub leave: f32,
    pub armed: f32,
    pub rearm: f32,
    pub pouch: Pouch,
}

impl Default for MagazineReach {
    fn default() -> Self {
        // The eject and its reach below are Reborn's 0.12 and 0.15 widened the same way.
        MagazineReach { eject: 0.16, below: 0.18, depth: 0.03, slack: 0.02, capture: 0.06, approach: 0.10, leave: 0.06, armed: 0.01, rearm: 0.02, pouch: Pouch::default() }
    }
}

/// The magazine of the weapon in the right hand (Reborn's `VrMagazineHand`).
#[derive(Debug, Clone, Default)]
pub struct MagazineHand {
    reach: MagazineReach,
    state: MagazineState,
    grip_down: bool,
    can_insert: bool,
    can_enter: bool,
    /// The magazine in the well came there in the hand, not out of the weapon.
    entered: bool,
    seat: f32,
    along_start: f32,
    across_start: Vec3,
}

impl MagazineHand {
    pub fn update(&mut self, i: &MagazineInput) -> MagazineEvent {
        let pressed = i.grip && !self.grip_down;
        self.grip_down = i.grip;
        let r = self.reach;
        let from_well = (i.held - i.well) / M;
        let along = from_well.dot(i.axis);
        let mouth = i.well + i.axis * (r.depth * M);
        let to_way = distance_to_segment(i.held, mouth, i.axis, r.approach * M) / M;
        match self.state {
            MagazineState::InWeapon => {
                if i.active && pressed && !i.blocked && self.eject_distance(i) <= r.eject {
                    self.seat_at(i, along);
                    self.entered = false;
                    self.can_insert = false;
                    return MagazineEvent::Ejected;
                }
            }
            MagazineState::Seating => {
                if !i.grip || !i.active {
                    return self.drop();
                }
                // One the hand brought waits at the mouth while the hand finds the way in: it
                // follows a hand that goes farther down and goes only with one that leaves the
                // way in [design; Reborn, and this until 2026-12-25, held it to the place it
                // entered at: one brought from the side was out again as it came into line, and
                // would not enter until the hand had been away].
                if self.entered {
                    self.along_start = self.along_start.max(along - r.depth);
                    if to_way > r.capture + r.rearm {
                        self.state = MagazineState::InHand;
                        self.can_enter = true;
                        return MagazineEvent::Cleared;
                    }
                }
                let across = from_well - i.axis * along;
                let slide = along - self.along_start;
                self.seat = slide.max(0.0);
                if self.seat >= r.armed {
                    self.can_insert = true;
                }
                if !self.entered && (self.seat > r.depth + r.slack || (across - self.across_start).length() > r.leave) {
                    self.state = MagazineState::InHand;
                    self.can_enter = false;
                    return MagazineEvent::Cleared;
                }
                if self.can_insert && slide <= 0.0 {
                    self.state = MagazineState::InWeapon;
                    return MagazineEvent::Inserted;
                }
            }
            MagazineState::InHand => {
                if !i.grip || !i.active {
                    return self.drop();
                }
                if to_way > r.capture + r.rearm {
                    self.can_enter = true;
                }
                if self.can_enter && !i.closed && to_way <= r.capture {
                    self.seat_at(i, (along - r.depth).max(0.0));
                    self.entered = true;
                    self.can_insert = true;
                    return MagazineEvent::Engaged;
                }
            }
            MagazineState::Out => {
                if !i.active || !pressed || !(at_pouch(&i.head, i.hand, r.pouch) || at_belt(&i.head, i.hand)) {
                    return MagazineEvent::None;
                }
                if !i.rounds_held {
                    return MagazineEvent::NoRounds;
                }
                self.state = MagazineState::InHand;
                self.can_enter = to_way > r.capture + r.rearm;
                return MagazineEvent::Taken;
            }
        }
        MagazineEvent::None
    }

    fn drop(&mut self) -> MagazineEvent {
        self.state = MagazineState::Out;
        MagazineEvent::Dropped
    }

    fn seat_at(&mut self, i: &MagazineInput, start: f32) {
        let from_well = (i.held - i.well) / M;
        let along = from_well.dot(i.axis);
        self.state = MagazineState::Seating;
        self.along_start = start;
        self.across_start = from_well - i.axis * along;
        self.seat = (along - start).max(0.0);
    }

    /// Back in the weapon (the weapon changed, the game filled the magazine).
    pub fn reset(&mut self) {
        self.state = MagazineState::InWeapon;
        self.can_insert = false;
        self.can_enter = false;
        self.seat = 0.0;
    }

    /// Nothing left in the weapon (a break action opened, a launcher fired).
    pub fn empty(&mut self) {
        self.reset();
        self.state = MagazineState::Out;
    }

    pub fn eject_distance(&self, i: &MagazineInput) -> f32 {
        distance_to_segment(i.hand, i.well, i.axis, self.reach.below * M) / M
    }

    pub fn state(&self) -> MagazineState {
        self.state
    }

    /// How far out of its place along its well, metres, while seating.
    pub fn seat(&self) -> f32 {
        self.seat
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoundEvent {
    #[default]
    None,
    Taken,
    NoRounds,
    Started,
    Placed,
    Stopped,
    Dropped,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoundState {
    #[default]
    Empty,
    Holding,
    Loading,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RoundInput {
    /// Not full: the belt gives rounds too ([`at_belt`]).
    pub short: bool,
    pub active: bool,
    pub grip: bool,
    pub closed: bool,
    pub rounds_held: bool,
    pub hand: Vec3,
    pub round: Vec3,
    pub port: Vec3,
    pub head: Transform,
    pub dt: f32,
}

/// One loop of the game's loading clip: its length (to its `Hit` key) and when the round
/// comes to its place, seconds of the clip.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LoopTiming {
    pub length: f32,
    pub placed: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct RoundReach {
    pub capture: f32,
    pub leave: f32,
    pub rearm: f32,
    pub pouch: Pouch,
}

impl Default for RoundReach {
    fn default() -> Self {
        RoundReach { capture: 0.08, leave: 0.15, rearm: 0.03, pouch: Pouch::default() }
    }
}

/// The left hand loading a weapon round by round (Reborn's `VrRoundLoader`).
#[derive(Debug, Clone, Default)]
pub struct RoundLoader {
    reach: RoundReach,
    state: RoundState,
    grip_down: bool,
    can_start: bool,
    placed: bool,
    time: f32,
    last_time: f32,
}

impl RoundLoader {
    pub fn update(&mut self, i: &RoundInput, l: LoopTiming) -> RoundEvent {
        let pressed = i.grip && !self.grip_down;
        self.grip_down = i.grip;
        let to_port = (i.round - i.port).length() / M;
        let r = self.reach;
        match self.state {
            RoundState::Empty => {
                if !i.active || !pressed || !(at_pouch(&i.head, i.hand, r.pouch) || (i.short && at_belt(&i.head, i.hand))) {
                    return RoundEvent::None;
                }
                if !i.rounds_held {
                    return RoundEvent::NoRounds;
                }
                self.state = RoundState::Holding;
                self.can_start = to_port > r.capture + r.rearm;
                RoundEvent::Taken
            }
            RoundState::Holding => {
                if !i.grip || !i.active {
                    self.state = RoundState::Empty;
                    return RoundEvent::Dropped;
                }
                if to_port > r.capture + r.rearm {
                    self.can_start = true;
                }
                if self.can_start && !i.closed && to_port <= r.capture && l.length > 0.0 {
                    self.state = RoundState::Loading;
                    self.placed = false;
                    self.time = 0.0;
                    self.last_time = 0.0;
                    return RoundEvent::Started;
                }
                RoundEvent::None
            }
            RoundState::Loading => {
                if !i.grip || !i.active {
                    self.state = RoundState::Empty;
                    return RoundEvent::Dropped;
                }
                if i.closed || to_port > r.leave {
                    self.state = RoundState::Holding;
                    self.can_start = to_port > r.capture + r.rearm;
                    return RoundEvent::Stopped;
                }
                self.last_time = self.time;
                self.time += i.dt.max(0.0);
                if self.time >= l.length {
                    self.time %= l.length;
                    self.placed = false;
                }
                if !self.placed && self.time >= l.placed {
                    self.placed = true;
                    return RoundEvent::Placed;
                }
                RoundEvent::None
            }
        }
    }

    /// The weapon took no more: the hand keeps the handful, away from the port first.
    pub fn refuse(&mut self) {
        self.state = RoundState::Holding;
        self.can_start = false;
    }

    pub fn reset(&mut self) {
        *self = RoundLoader { reach: self.reach, ..Default::default() };
    }

    pub fn state(&self) -> RoundState {
        self.state
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    pub fn last_time(&self) -> f32 {
        self.last_time
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RackEvent {
    #[default]
    None,
    Grabbed,
    Released,
    Racked,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RackInput {
    pub active: bool,
    pub grip: bool,
    pub blocked: bool,
    /// How far back it rests, metres.
    pub rest: f32,
    pub hand: Vec3,
    pub rack: Vec3,
    pub axis: Vec3,
    /// Its travel, metres.
    pub travel: f32,
}

/// The rack part (Reborn's `VrRackHand`; reach 10 cm, leave 10 cm, full at 85 %).
#[derive(Debug, Clone, Default)]
pub struct RackHand {
    grip_down: bool,
    held: bool,
    full: bool,
    pull: f32,
    along_start: f32,
    pull_start: f32,
    across_start: Vec3,
}

pub const RACK_GRAB: f32 = 0.10;
pub const RACK_LEAVE: f32 = 0.10;
pub const RACK_FULL: f32 = 0.85;

impl RackHand {
    pub fn update(&mut self, i: &RackInput) -> RackEvent {
        let pressed = i.grip && !self.grip_down;
        self.grip_down = i.grip;
        let o = (i.hand - i.rack) / M;
        let along = o.dot(i.axis);
        let across = o - i.axis * along;
        if !self.held {
            if !i.active || !pressed || i.blocked || self.grab_distance(i) > RACK_GRAB {
                return RackEvent::None;
            }
            self.held = true;
            self.pull_start = i.rest.clamp(0.0, i.travel);
            self.full = self.pull_start >= RACK_FULL * i.travel;
            self.pull = self.pull_start;
            self.along_start = along;
            self.across_start = across;
            return RackEvent::Grabbed;
        }
        if !i.grip || !i.active || (across - self.across_start).length() > RACK_LEAVE {
            let racked = self.full;
            self.reset();
            return if racked { RackEvent::Racked } else { RackEvent::Released };
        }
        self.pull = (self.pull_start + along - self.along_start).clamp(0.0, i.travel);
        if self.pull >= RACK_FULL * i.travel {
            self.full = true;
        }
        RackEvent::None
    }

    pub fn reset(&mut self) {
        self.held = false;
        self.full = false;
        self.pull = 0.0;
    }

    pub fn grab_distance(&self, i: &RackInput) -> f32 {
        distance_to_segment(i.hand, i.rack, i.axis, i.travel * M) / M
    }

    pub fn held(&self) -> bool {
        self.held
    }

    pub fn pull(&self) -> f32 {
        self.pull
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BreakEvent {
    #[default]
    None,
    Opened,
    Closed,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BreakInput {
    pub active: bool,
    pub grip: bool,
    pub blocked: bool,
    pub hand: Vec3,
    pub breech: Vec3,
    pub barrel: Vec3,
}

pub const BREAK_REACH: f32 = 0.10;
pub const BREAK_LENGTH: f32 = 0.35;

/// A break action's action (Reborn's `VrBreakHand`).
#[derive(Debug, Clone, Default)]
pub struct BreakHand {
    grip_down: bool,
    open: bool,
}

impl BreakHand {
    pub fn update(&mut self, i: &BreakInput) -> BreakEvent {
        let pressed = i.grip && !self.grip_down;
        self.grip_down = i.grip;
        if !i.active || !pressed || i.blocked || self.work_distance(i) > BREAK_REACH {
            return BreakEvent::None;
        }
        self.open = !self.open;
        if self.open { BreakEvent::Opened } else { BreakEvent::Closed }
    }

    pub fn reset(&mut self) {
        self.open = false;
    }

    pub fn work_distance(&self, i: &BreakInput) -> f32 {
        distance_to_segment(i.hand, i.breech, i.barrel, BREAK_LENGTH * M) / M
    }

    pub fn open(&self) -> bool {
        self.open
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LockEvent {
    #[default]
    None,
    Grabbed,
    Opened,
    Shut,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct LockInput {
    pub active: bool,
    pub grip: bool,
    pub blocked: bool,
    pub hand: Vec3,
    pub pivot: Vec3,
    pub axis: Vec3,
    /// From the pivot to the lock's middle, shut (world units).
    pub arm: Vec3,
    pub angle: f32,
}

pub const LOCK_GRAB: f32 = 0.08;
pub const LOCK_OPEN: f32 = 0.8;
pub const LOCK_SHUT: f32 = 0.2;

/// The lock over a magazine (Reborn's `VrLockHand`).
#[derive(Debug, Clone, Default)]
pub struct LockHand {
    grip_down: bool,
    held: bool,
    open: bool,
    turn: f32,
}

impl LockHand {
    pub fn update(&mut self, i: &LockInput) -> LockEvent {
        let pressed = i.grip && !self.grip_down;
        self.grip_down = i.grip;
        if !self.held {
            if !i.active || !pressed || i.blocked || self.grab_distance(i) > LOCK_GRAB {
                return LockEvent::None;
            }
            self.held = true;
            return LockEvent::Grabbed;
        }
        if !i.grip || !i.active {
            self.held = false;
            self.turn = if self.open { 1.0 } else { 0.0 };
            return LockEvent::None;
        }
        let offset = i.hand - i.pivot;
        let shut = i.arm - i.axis * i.arm.dot(i.axis);
        let (Some(shut), true) = (shut.try_normalize(), i.angle > 0.0) else { return LockEvent::None };
        let side = i.axis.cross(shut);
        let angle = offset.dot(side).atan2(offset.dot(shut));
        self.turn = (angle / i.angle).clamp(0.0, 1.0);
        if !self.open && self.turn >= LOCK_OPEN {
            self.open = true;
            return LockEvent::Opened;
        }
        if self.open && self.turn <= LOCK_SHUT {
            self.open = false;
            return LockEvent::Shut;
        }
        LockEvent::None
    }

    pub fn reset(&mut self) {
        *self = LockHand::default();
    }

    pub fn grab_distance(&self, i: &LockInput) -> f32 {
        let length = i.arm.length();
        if length <= 0.0 {
            return f32::MAX;
        }
        let arm = Quat::from_axis_angle(i.axis.normalize_or_zero(), self.turn * i.angle) * i.arm;
        distance_to_segment(i.hand, i.pivot, arm / length, 2.0 * length) / M
    }

    pub fn held(&self) -> bool {
        self.held
    }

    pub fn open(&self) -> bool {
        self.open
    }

    pub fn turn(&self) -> f32 {
        self.turn
    }
}

/// How fast a hand turns between two rotations over `dt` (Reborn's `vrTurnVelocity`): the
/// axis by the right-hand rule, its length radians a second.
pub fn turn_velocity(from: Quat, to: Quat, dt: f32) -> Vec3 {
    if dt <= 0.0 {
        return Vec3::ZERO;
    }
    let turn = (from * Vec3::NEG_Z).cross(to * Vec3::NEG_Z) + (from * Vec3::Y).cross(to * Vec3::Y) + (from * Vec3::X).cross(to * Vec3::X);
    let s = (0.5 * turn.length()).clamp(0.0, 1.0);
    if s <= 0.0 {
        return Vec3::ZERO;
    }
    turn * (s.asin() / (2.0 * s * dt))
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FlickInput {
    pub active: bool,
    pub blocked: bool,
    pub roll: f32,
    pub sweep: f32,
    pub dt: f32,
}

/// How far the wrist rolls for a flick, radians (60°; Reborn's `vrRevolverFlickAngle`).
pub const FLICK_ANGLE: f32 = 1.05;
/// The time it has for that, seconds.
pub const FLICK_WINDOW: f32 = 0.15;
pub const FLICK_SWEEP: f32 = 1.0;
pub const FLICK_REST: f32 = 0.5;

/// A revolver's cylinder, flicked open and shut (Reborn's `VrFlickHand`).
#[derive(Debug, Clone, Default)]
pub struct FlickHand {
    open: bool,
    wait: f32,
    /// The latest turns (roll, sweep, dt), oldest first.
    turns: std::collections::VecDeque<(f32, f32, f32)>,
}

impl FlickHand {
    pub fn update(&mut self, i: &FlickInput) -> BreakEvent {
        self.wait = (self.wait - i.dt).max(0.0);
        // Nor is a turn over a frame longer than the window a flick: the hand was not seen
        // meanwhile (a hitch), and any slow turn would count.
        if !i.active || i.blocked || self.wait > 0.0 || i.dt > FLICK_WINDOW {
            self.turns.clear();
            return BreakEvent::None;
        }
        self.turns.push_back((i.roll * i.dt, i.sweep * i.dt, i.dt));
        if self.turns.len() > 64 {
            self.turns.pop_front();
        }
        let (mut roll, mut sweep, mut time) = (0.0, 0.0, 0.0);
        for &(r, s, d) in self.turns.iter().rev() {
            if time >= FLICK_WINDOW {
                break;
            }
            roll += r;
            sweep += s;
            time += d;
        }
        let toward = if self.open { -roll } else { roll };
        if toward < FLICK_ANGLE || sweep > FLICK_SWEEP * toward {
            return BreakEvent::None;
        }
        self.toggle()
    }

    pub fn toggle(&mut self) -> BreakEvent {
        self.open = !self.open;
        self.wait = FLICK_REST;
        self.turns.clear();
        if self.open { BreakEvent::Opened } else { BreakEvent::Closed }
    }

    pub fn reset(&mut self) {
        *self = FlickHand::default();
    }

    pub fn open(&self) -> bool {
        self.open
    }
}

/// A sampled offset of a part from its place, metres, in the weapon's frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sample {
    pub time: f32,
    pub offset: Vec3,
}

/// When the reload clip moves the magazine (Reborn's `VrMagazineTiming`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MagazineTiming {
    pub out: f32,
    pub r#in: f32,
    pub grip: f32,
    /// Unit, the way it comes out, the weapon's frame.
    pub axis: Vec3,
}

/// Reborn's `vrFindMagazineHold`: of the magazine's poses in the left hand bone's frame
/// (where its centre is, metres, and its turn) through the reload clip, the one nearest the
/// hand among those that move with the hand (under 3 mm and 2 degrees from the samples on
/// either side); `None` if the hand never carries it.
pub fn find_magazine_hold(in_hand: &[(Vec3, Quat)]) -> Option<usize> {
    const MAX_STEP: f32 = 0.003;
    const MAX_TURN: f32 = 0.035;
    let carried = |a: usize, b: usize| (in_hand[b].0 - in_hand[a].0).length() <= MAX_STEP && in_hand[a].1.angle_between(in_hand[b].1) <= MAX_TURN;
    let mut best: Option<usize> = None;
    for i in 1..in_hand.len().saturating_sub(1) {
        if !carried(i - 1, i) || !carried(i, i + 1) {
            continue;
        }
        if best.is_none_or(|b| in_hand[i].0.length() < in_hand[b].0.length()) {
            best = Some(i);
        }
    }
    best
}

/// Reborn's `vrFindMagazineTiming`: leaves when it first moves over a centimetre, is back
/// when it last comes within one; the hand holds the new one the last time before that it
/// was about 4 cm out (less if it never went that far).
pub fn find_magazine_timing(s: &[Sample]) -> Option<MagazineTiming> {
    const MOVED: f32 = 0.01;
    const HELD: f32 = 0.04;
    let (mut first, mut last, mut far) = (None, None, 0.0f32);
    for (i, x) in s.iter().enumerate() {
        let d = x.offset.length();
        if d > MOVED {
            first.get_or_insert(i);
            last = Some(i);
            far = far.max(d);
        }
    }
    let (first, last) = (first?, last?);
    if last + 1 >= s.len() {
        return None;
    }
    let reach = HELD.min(far * 0.75);
    let mut grip = last;
    while grip > first && s[grip].offset.length() < reach {
        grip -= 1;
    }
    let axis = s[grip].offset.try_normalize()?;
    Some(MagazineTiming { out: s[first].time, r#in: s[last + 1].time, grip: s[grip].time, axis })
}

/// The turn that brings `from` to `to` the short way round: its unit axis and its angle, at most
/// half a turn. (A quaternion and its negative are the same turn; read as it stands, one of the
/// two gives the long way round about the other axis.)
pub fn short_turn(from: Quat, to: Quat) -> (Vec3, f32) {
    let turn = to * from.inverse();
    (if turn.w < 0.0 { -turn } else { turn }).to_axis_angle()
}

/// How a reload clip opens a part: an action, a crane, a gate, the lock over a magazine
/// ([`find_opening`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opening {
    /// The sample it stands open in, and how far it is turned then (radians).
    pub open: usize,
    pub angle: f32,
    /// How far it turns at most.
    pub widest: f32,
    /// When it starts to turn, and when it is closed again (none: it stays open).
    pub from: f32,
    pub to: Option<f32>,
}

/// Reborn's `readHinge`: how the part turned by `turns` at `times` opens, away from `closed`.
/// Open is how it stands when the magazine or the shells are in their place (`placed`), or as
/// far as it goes if it is not open then.
pub fn find_opening(times: &[f32], turns: &[Quat], closed: Quat, placed: f32) -> Option<Opening> {
    /// The least it turns (10 degrees), and the share of its turn past which it has moved.
    const LEAST: f32 = 0.1745;
    const MOVED: f32 = 0.1;
    let angles: Vec<f32> = turns.iter().map(|&t| short_turn(closed, t).1).collect();
    let widest = angles.iter().copied().fold(0.0, f32::max);
    if widest < LEAST {
        return None;
    }
    let (mut widest_at, mut placed_at, mut from, mut to) = (0, 0, None, None);
    for (i, (&angle, &time)) in angles.iter().zip(times).enumerate() {
        if from.is_none() && angle > MOVED * widest {
            from = Some(time);
        }
        if angle > angles[widest_at] {
            widest_at = i;
        }
        if time <= placed {
            placed_at = i;
        }
        if to.is_none() && time > placed && from.is_some() && angle <= MOVED * widest {
            to = Some(time);
        }
    }
    let open = if angles[placed_at] >= 0.5 * widest { placed_at } else { widest_at };
    Some(Opening { open, angle: angles[open], widest, from: from?, to })
}

/// Reborn's `vrFindRoundTiming`: where a round comes to rest (within 3 mm for 0.1 s) after
/// being 3 cm away; the way it came from. Returns the timing and the sample of its place.
pub fn find_round_timing(s: &[Sample]) -> Option<(MagazineTiming, usize)> {
    const STILL: f32 = 0.003;
    const STILL_TIME: f32 = 0.1;
    for i in 1..s.len() {
        let at = s[i].offset;
        let mut end = i;
        while end + 1 < s.len() && (s[end + 1].offset - at).length() <= STILL {
            end += 1;
        }
        if s[end].time - s[i].time < STILL_TIME {
            continue;
        }
        let far = s[..i].iter().map(|x| (x.offset - at).length()).fold(0.0, f32::max);
        if let Some(t) = time_from_place(s, i, far) {
            return Some((t, i));
        }
    }
    None
}

/// Reborn's `vrFindLoaderTiming`: a revolver's speed loader is home at its place in the
/// model, which `from_rest` measures (metres, for each sample), neither at the clip's start
/// nor at its end: it is brought in and taken away. The round's way of [`find_round_timing`]
/// took the loader lying still in the hand for its place.
pub fn find_loader_timing(s: &[Sample], from_rest: &[f32]) -> Option<(MagazineTiming, usize)> {
    const SEATED: f32 = 0.01;
    let last = s.len().min(from_rest.len()).checked_sub(1)?;
    let nearest = (1..last).min_by(|&a, &b| from_rest[a].total_cmp(&from_rest[b]))?;
    if from_rest[nearest] > SEATED {
        return None;
    }
    let far = s[..nearest].iter().map(|x| (x.offset - s[nearest].offset).length()).fold(0.0, f32::max);
    time_from_place(s, nearest, far).map(|t| (t, nearest))
}

/// Whether the clip swings the magazine in from the side (its way out in the weapon's
/// frame, x along the barrel, y up): in the hand it comes straight down instead (Reborn's
/// `vrMagazineSwingsIn`).
pub fn magazine_swings_in(axis: Vec3) -> bool {
    axis.y < 0.0 && axis.y > -0.85 * axis.length()
}

/// A magazine the clip's hand never carries is held as the hand pushes it in, which may be
/// upside down: the turn in the hand bone's frame that brings the end that goes in
/// (`insertion`, that frame) up in the controller's, when it points down (Reborn's
/// `vrUprightMagazineHold`). `hand` is the hand bone's turn in the controller's frame (y up).
pub fn upright_turn(hand: Quat, insertion: Vec3) -> Option<Quat> {
    let top = (hand * insertion).try_normalize()?;
    (top.y < 0.0).then(|| hand.inverse() * Quat::from_rotation_arc(top, Vec3::Y) * hand)
}

/// A round on its way from the fingers into its place, `along` 0 to 1 of the way to the time
/// the loading loop puts it there: first to the port's mouth (`out` before the place), eased,
/// then straight in (Reborn's `RoundEntranceShare`).
pub fn round_on_its_way(held: Transform, place: Transform, out: Vec3, along: f32) -> Transform {
    const ENTRANCE: f32 = 0.5;
    if along < ENTRANCE {
        let t = (along / ENTRANCE).max(0.0);
        let t = t * t * (3.0 - 2.0 * t);
        Transform { translation: held.translation.lerp(place.translation + out, t), rotation: held.rotation.slerp(place.rotation, t), scale: held.scale.lerp(place.scale, t) }
    } else {
        let t = ((along - ENTRANCE) / (1.0 - ENTRANCE)).min(1.0);
        Transform { translation: place.translation + out * (1.0 - t), ..place }
    }
}

fn time_from_place(s: &[Sample], place: usize, far: f32) -> Option<MagazineTiming> {
    const MOVED: f32 = 0.03;
    const HELD: f32 = 0.04;
    if far < MOVED || place == 0 {
        return None;
    }
    let at = s[place].offset;
    let reach = HELD.min(far * 0.75);
    let mut grip = place - 1;
    while grip > 0 && (s[grip].offset - at).length() < reach {
        grip -= 1;
    }
    let axis = (s[grip].offset - at).try_normalize()?;
    Some(MagazineTiming { out: s[0].time, r#in: s[place].time, grip: s[grip].time, axis })
}

/// How the reload clip racks the weapon (Reborn's `VrRackMotion`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RackMotion {
    pub start: usize,
    pub back: usize,
    pub home: usize,
    pub axis: Vec3,
    /// Metres.
    pub travel: f32,
}

/// Reborn's `vrFindRackMotion`: furthest back over a centimetre from its place; it starts
/// the last time before within 3 mm, and is home the first time after.
pub fn find_rack_motion(s: &[Sample]) -> Option<RackMotion> {
    const MOVED: f32 = 0.01;
    const HOME: f32 = 0.003;
    let mut back = None;
    let mut far = MOVED;
    for (i, x) in s.iter().enumerate() {
        let d = x.offset.length();
        if d > far {
            back = Some(i);
            far = d;
        }
    }
    let back = back?;
    let mut start = back;
    while start > 0 && s[start - 1].offset.length() > HOME {
        start -= 1;
    }
    let mut home = back;
    while home + 1 < s.len() && s[home].offset.length() > HOME {
        home += 1;
    }
    Some(RackMotion { start, back, home, axis: s[back].offset / far, travel: far })
}

/// The sound key nearest a stretch of time, within `window` (Reborn's `vrFindSoundDuring`).
pub fn sound_during(times: &[f32], from: f32, to: f32, window: f32, exclude: Option<usize>) -> Option<usize> {
    let mut best = window;
    let mut nearest = None;
    for (i, &t) in times.iter().enumerate() {
        let d = (from - t).max(t - to).max(0.0);
        if Some(i) != exclude && d <= best {
            nearest = Some(i);
            best = d;
        }
    }
    nearest
}

/// How the weapon in the hand is reloaded by hand (Reborn's `VrReloadKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReloadKind {
    #[default]
    None,
    Magazine,
    Rounds,
    BreakAction,
    Cylinder,
}

/// Where the reload stands (Reborn's `VrReloadSituation`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Situation {
    pub kind: ReloadKind,
    pub has_rack: bool,
    pub magazine: MagazineState,
    pub rounds: RoundState,
    pub clip: i32,
    pub full: bool,
    pub pending_fill: bool,
    pub jammed: bool,
    pub unchambered: bool,
    pub action_open: bool,
    pub has_lock: bool,
    pub lock_open: bool,
}

/// The parts the next gesture works, which glow (Reborn's `VrReloadParts`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Parts {
    pub magazine: bool,
    pub rack: bool,
    pub hinge: bool,
    pub port: bool,
    pub lock: bool,
}

/// Reborn's `vrPartsToWork`: whenever the weapon needs it, wherever the left hand is.
pub fn parts_to_work(s: &Situation) -> Parts {
    let mut p = Parts::default();
    let hand_busy = matches!(s.magazine, MagazineState::InHand | MagazineState::Seating);
    let empty = s.clip <= 0;
    match s.kind {
        ReloadKind::Magazine => {
            if s.magazine == MagazineState::InWeapon {
                p.rack = s.has_rack && (s.jammed || s.pending_fill);
                let take_out = !p.rack && (empty || (s.jammed && !s.has_rack));
                let locked = s.has_lock && !s.lock_open;
                p.magazine = take_out && !locked;
                p.lock = s.has_lock && !p.rack && if take_out { locked } else { s.lock_open };
            }
        }
        ReloadKind::Rounds => {
            let holding = s.rounds != RoundState::Empty;
            p.port = holding && !s.full;
            p.rack = !holding && s.has_rack && (s.jammed || (s.unchambered && !empty));
        }
        ReloadKind::BreakAction => {
            p.hinge = if s.action_open { s.magazine == MagazineState::InWeapon && !empty } else { !hand_busy && (empty || s.jammed) };
        }
        ReloadKind::Cylinder | ReloadKind::None => {}
    }
    p
}

/// What a press of A does to the weapon while it would activate nothing (Reborn's
/// `VrWeaponButton`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeaponButton {
    #[default]
    None,
    ReleaseSlide,
    DropMagazine,
    OpenCylinder,
    CloseCylinder,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_opens_the_short_way_round_from_where_it_is_shut() {
        // The grenade machinegun's lock: shut at the clip's start, 145 degrees open while the
        // box is changed, some of the poses written as their negatives.
        let full = 145f32.to_radians();
        let times: Vec<f32> = (0..=40).map(|i| i as f32 * 0.1).collect();
        let share = |t: f32| if t < 1.0 { 0.0 } else if t < 1.5 { (t - 1.0) * 2.0 } else if t < 3.0 { 1.0 } else { (1.0 - (t - 3.0) * 2.0).max(0.0) };
        let shut = Quat::from_rotation_x(2.0);
        let turns: Vec<Quat> = times.iter().enumerate().map(|(i, &t)| (Quat::from_axis_angle(Vec3::NEG_Y, full * share(t)) * shut) * if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
        let o = find_opening(&times, &turns, shut, 2.5).unwrap();
        assert!((o.angle - full).abs() < 1e-3 && (o.widest - full).abs() < 1e-3, "{o:?}");
        assert!((1.0..1.2).contains(&o.from) && o.to.is_some_and(|t| (3.4..3.6).contains(&t)), "{o:?}");
        let (axis, angle) = short_turn(shut, -turns[o.open]);
        assert!((axis - Vec3::NEG_Y).length() < 1e-3 && (angle - full).abs() < 1e-3, "{axis} {angle}");
        // Nearly shut again when the box is in its place: open is as far as it goes.
        assert!((find_opening(&times, &turns, shut, 3.9).unwrap().angle - full).abs() < 1e-3);
        // Hardly moved: it does not open.
        assert_eq!(find_opening(&times, &vec![Quat::from_rotation_y(0.1); times.len()], Quat::IDENTITY, 2.0), None);
    }

    #[test]
    fn a_speed_loader_is_home_where_the_model_has_it_not_where_the_hand_holds_it_still() {
        // Held still 20 cm away for 0.3 s, then brought home at 0.5 s and taken away.
        let at = |t: f32| if t < 0.3 { 0.2 } else if t < 0.5 { 0.2 * (0.5 - t) / 0.2 } else { (t - 0.5) * 0.4 };
        let s: Vec<Sample> = (0..60).map(|i| i as f32 / 60.0).map(|t| Sample { time: t, offset: Vec3::new(-at(t), 0.0, 0.0) }).collect();
        let rest: Vec<f32> = s.iter().map(|x| x.offset.length()).collect();
        let (t, place) = find_loader_timing(&s, &rest).unwrap();
        assert!((t.r#in - 0.5).abs() < 0.02 && s[place].offset.length() < 0.01, "{t:?}");
        assert!((t.axis - Vec3::NEG_X).length() < 1e-4);
        assert!(find_loader_timing(&s, &vec![0.05; 60]).is_none(), "never home");
    }

    #[test]
    fn a_magazine_swung_in_from_the_side_and_one_held_upside_down() {
        assert!(magazine_swings_in(Vec3::new(0.7, -0.7, 0.0)) && !magazine_swings_in(Vec3::new(0.1, -0.99, 0.0)));
        assert!(!magazine_swings_in(Vec3::new(1.0, 0.1, 0.0)), "it comes out upwards");
        let hand = Quat::from_rotation_x(0.7);
        assert!(upright_turn(hand, hand.inverse() * Vec3::new(0.2, 0.9, 0.0)).is_none());
        let down = hand.inverse() * Vec3::new(0.2, -0.9, 0.1);
        let turn = upright_turn(hand, down).unwrap();
        assert!((hand * (turn * down)).normalize().abs_diff_eq(Vec3::Y, 1e-4));
    }

    #[test]
    fn a_round_goes_to_the_ports_mouth_and_then_straight_in() {
        let held = Transform::from_xyz(-10.0, 0.0, 0.0);
        let place = Transform::from_xyz(5.0, 1.0, 0.0).with_rotation(Quat::from_rotation_y(1.0));
        let out = Vec3::new(0.0, -3.0, 0.0);
        assert_eq!(round_on_its_way(held, place, out, 0.0).translation, held.translation);
        let mouth = round_on_its_way(held, place, out, 0.5);
        assert!((mouth.translation - Vec3::new(5.0, -2.0, 0.0)).length() < 1e-5 && mouth.rotation == place.rotation);
        assert!((round_on_its_way(held, place, out, 0.75).translation - Vec3::new(5.0, -0.5, 0.0)).length() < 1e-5);
        assert_eq!(round_on_its_way(held, place, out, 1.0).translation, place.translation);
    }

    #[test]
    fn parts_are_told_by_name_as_reborn_tells_them() {
        for (n, k) in [
            ("##Clip", PartKind::Magazine),
            ("##10mmClip:0", PartKind::Magazine),
            ("##MinigunAmmoLock", PartKind::Lock),
            ("##NifRound", PartKind::Projectile),
            ("##SRClipHigh", PartKind::None),
            ("##TCClip", PartKind::None),
            ("##Slide", PartKind::Rack),
            ("##HRBolt", PartKind::Rack),
            ("##BoltRelease", PartKind::None),
            ("##Shell01", PartKind::Round),
            ("##ShellEmpty", PartKind::None),
            ("##Stock", PartKind::Hinge),
            ("##SpeedLoader", PartKind::Loader),
            ("##LoadingGate", PartKind::Gate),
            ("##ReloadCap", PartKind::Gate),
            ("##MoonClip", PartKind::None),
            ("Clip", PartKind::None),
        ] {
            assert_eq!(classify(n), k, "{n}");
        }
        assert!(is_bolt_handle("##SRLever:1"));
        assert!(!is_bolt_handle("##Lever"));
        assert!(is_cartridge("##Casing01") && is_cartridge("##Bullet") && !is_cartridge("##SpeedLoaderBullets"));
    }

    fn input(hand: Vec3) -> MagazineInput {
        MagazineInput { active: true, grip: true, hand, held: hand, well: Vec3::ZERO, axis: Vec3::NEG_Y, head: Transform::from_xyz(0.0, 20.0 * M, 0.0), rounds_held: true, ..default() }
    }

    #[test]
    fn a_magazine_comes_out_slides_free_and_goes_back_in() {
        let mut m = MagazineHand::default();
        // Pressed beside the well: out, seating.
        assert_eq!(m.update(&input(Vec3::new(0.0, -0.02 * M, 0.0))), MagazineEvent::Ejected);
        assert_eq!(m.state(), MagazineState::Seating);
        // Pulled 6 cm down the well's way: free in the hand.
        assert_eq!(m.update(&input(Vec3::new(0.0, -0.08 * M, 0.0))), MagazineEvent::Cleared);
        // Moved away and back to the mouth: it enters, then pushed home it is in.
        m.update(&input(Vec3::new(0.0, -0.4 * M, 0.0)));
        assert_eq!(m.update(&input(Vec3::new(0.0, -0.05 * M, 0.0))), MagazineEvent::Engaged);
        assert_eq!(m.update(&input(Vec3::new(0.0, 0.0, 0.0))), MagazineEvent::Inserted);
        assert_eq!(m.state(), MagazineState::InWeapon);
        // Let go of while out: dropped, the weapon has none.
        m.update(&MagazineInput { grip: false, ..input(Vec3::ZERO) });
        m.update(&input(Vec3::new(0.0, -0.02 * M, 0.0)));
        assert_eq!(m.update(&MagazineInput { grip: false, ..input(Vec3::ZERO) }), MagazineEvent::Dropped);
        assert_eq!(m.state(), MagazineState::Out);
    }

    #[test]
    fn a_magazine_goes_in_from_the_side_and_from_above_too() {
        // The left hand with a new magazine, from one place to the next (metres from the well,
        // up is +Y: the way in is from below), a centimetre a frame.
        let bring = |path: &[[f32; 2]]| {
            let mut m = MagazineHand::default();
            m.empty();
            m.state = MagazineState::InHand;
            m.can_enter = true;
            let mut events = Vec::new();
            for leg in path.windows(2) {
                let (a, b) = (Vec2::from(leg[0]), Vec2::from(leg[1]));
                let steps = ((b - a).length() / 0.01).ceil() as usize;
                for k in 1..=steps {
                    let at = a.lerp(b, k as f32 / steps as f32);
                    let event = m.update(&input(at.extend(0.0) * M));
                    if event != MagazineEvent::None {
                        events.push(event);
                    }
                }
            }
            events
        };
        use MagazineEvent::{Cleared, Engaged, Inserted};
        // From straight below, as before.
        assert_eq!(bring(&[[0.0, -0.3], [0.0, 0.0]]), [Engaged, Inserted]);
        // From the left under the grip, a little past it, then up [observed: the rig,
        // 2026-12-25, the 9mm pistol: out again as it came into line].
        assert_eq!(bring(&[[-0.25, -0.12], [0.02, -0.12], [0.0, 0.0]]), [Engaged, Inserted]);
        // From the shoulder: down beside the pistol, under it, up.
        assert_eq!(bring(&[[-0.07, 0.2], [-0.05, -0.16], [0.0, -0.14], [0.0, 0.0]]), [Engaged, Inserted]);
        // Held at the mouth without a push it is not in; taken away it comes along, and goes in
        // the next time without a detour.
        assert_eq!(bring(&[[-0.25, -0.12], [0.0, -0.12], [-0.12, -0.12], [0.0, -0.12], [0.0, 0.0]]), [Engaged, Cleared, Engaged, Inserted]);
    }

    #[test]
    fn a_new_magazine_is_taken_behind_the_left_shoulder_and_pushed_in() {
        // A pistol in the right hand, the well 1 m up in front; the head at 1.6 m facing -Z.
        let mut m = ManualReload::default();
        let mut game = nvf_play::HandReload { weapon: Some(fnv_sim::FormId(0x0000_434F)), clip: 12, clip_size: 12, held: 40, ammo: Some(fnv_sim::FormId(0x0000_4241)), ..default() };
        let head = Transform::from_xyz(0.0, 1.6 * M, 0.0);
        let well = Vec3::new(0.2 * M, 1.0 * M, -0.4 * M);
        let geometry = Geometry { well, axis: Vec3::NEG_Y, ..default() };
        let right = Transform::from_translation(well + Vec3::Y * (0.05 * M));
        let frame = |hand: Vec3, grip: bool| Frame { enabled: true, head: Some(head), right: Some(right), left: Some(Transform::from_translation(hand)), held: hand, left_on_weapon: false, grip, squeeze: false, geometry: Some(geometry), press_button: false, dt: 1.0 / 90.0, rate: 1.0 };
        let step = |m: &mut ManualReload, game: &mut nvf_play::HandReload, hand: Vec3, grip: bool| {
            let ev = m.update(&frame(hand, grip), game);
            if let Some(n) = game.empty_to.take() {
                game.clip = n;
            }
            if std::mem::take(&mut game.fill) {
                game.clip = game.clip_size;
            }
            ev.magazine
        };
        step(&mut m, &mut game, Vec3::new(-0.3 * M, 1.0 * M, -0.3 * M), false);
        // Out at the well, pulled free, let go of.
        assert_eq!(step(&mut m, &mut game, well - Vec3::Y * (0.02 * M), true), MagazineEvent::Ejected);
        assert_eq!(step(&mut m, &mut game, well - Vec3::Y * (0.09 * M), true), MagazineEvent::Cleared);
        assert_eq!(step(&mut m, &mut game, well - Vec3::Y * (0.4 * M), false), MagazineEvent::Dropped);
        assert_eq!(m.magazine_state(), MagazineState::Out);
        assert_eq!(game.clip, 0, "the magazine went with its rounds");
        // The left hand behind the left shoulder: the trigger takes a new one.
        let pouch = head.translation + Vec3::new(-0.1 * M, -0.1 * M, 0.15 * M);
        step(&mut m, &mut game, pouch, false);
        assert_eq!(step(&mut m, &mut game, pouch, true), MagazineEvent::Taken);
        // Brought to the well's mouth and pushed home.
        step(&mut m, &mut game, well - Vec3::Y * (0.4 * M), true);
        let mut events = Vec::new();
        for i in 0..=20 {
            let d = 0.2 - 0.01 * i as f32;
            events.push(step(&mut m, &mut game, well - Vec3::Y * (d.max(0.0) * M), true));
        }
        assert!(events.contains(&MagazineEvent::Engaged), "{events:?}");
        assert!(events.contains(&MagazineEvent::Inserted), "{events:?}");
        for _ in 0..5 {
            step(&mut m, &mut game, well, false);
        }
        assert_eq!(m.magazine_state(), MagazineState::InWeapon);
        assert_eq!(game.clip, 12, "filled");
    }

    /// A pistol in the right hand, its well 1 m up in front; the head at 1.6 m facing -Z.
    struct Range {
        m: ManualReload,
        game: nvf_play::HandReload,
        left_on_weapon: bool,
        rack: bool,
    }

    const HEAD: Vec3 = Vec3::new(0.0, 1.6, 0.0);
    const WELL: Vec3 = Vec3::new(0.2, 1.0, -0.4);

    impl Range {
        fn new(clip: u32, rack: bool) -> Self {
            let id = |n| Some(fnv_sim::FormId(n));
            Range { m: ManualReload::default(), game: nvf_play::HandReload { weapon: id(0x000E_3778), clip, clip_size: 13, held: 40, ammo: id(0x0000_4241), ..default() }, left_on_weapon: false, rack }
        }

        /// A frame with the left hand at `hand` (metres), its trigger and its grip.
        fn step(&mut self, hand: Vec3, trigger: bool, squeeze: bool) -> Events {
            let geometry = Geometry { well: WELL * M, axis: Vec3::NEG_Y, rack: self.rack.then_some(((WELL + Vec3::Y * 0.09) * M, Vec3::Z, 0.04)), ..default() };
            let at = |p: Vec3| Some(Transform::from_translation(p * M));
            let frame = Frame { enabled: true, head: at(HEAD), right: at(WELL), left: at(hand), held: hand * M, left_on_weapon: self.left_on_weapon, grip: trigger, squeeze, geometry: Some(geometry), dt: 1.0 / 90.0, rate: 1.0, ..default() };
            let ev = self.m.update(&frame, &mut self.game);
            if let Some(n) = self.game.empty_to.take() {
                self.game.clip = n;
            }
            if std::mem::take(&mut self.game.fill) {
                self.game.clip = self.game.clip_size;
            }
            ev
        }
    }

    #[test]
    fn the_grip_alone_reloads_an_empty_pistol_and_holds_a_loaded_one() {
        // Loaded: the grip at the magazine is a hold on the pistol, the trigger takes it out.
        let below = WELL - Vec3::Y * 0.03;
        let mut r = Range::new(7, false);
        r.step(below, false, false);
        assert_eq!(r.step(below, false, true).magazine, MagazineEvent::None);
        assert!(!r.m.by_grip(), "the grip is not the reload's");
        r.step(below, false, false);
        assert_eq!(r.step(below, true, false).magazine, MagazineEvent::Ejected);
        // Empty: the grip takes it out, a new one from the belt, and pushes it in.
        let mut r = Range::new(0, false);
        r.step(below, false, false);
        assert_eq!(r.step(below, false, true).magazine, MagazineEvent::Ejected);
        assert!(r.m.by_grip());
        assert_eq!(r.step(WELL - Vec3::Y * 0.2, false, true).magazine, MagazineEvent::Cleared);
        assert_eq!(r.step(WELL - Vec3::Y * 0.4, false, false).magazine, MagazineEvent::Dropped);
        assert!(!r.m.by_grip(), "let go of");
        let belt = HEAD + Vec3::new(-0.2, -0.7, -0.1);
        r.step(belt, false, false);
        assert_eq!(r.step(belt, false, true).magazine, MagazineEvent::Taken);
        let mut events = Vec::new();
        for i in 0..=40 {
            events.push(r.step(WELL - Vec3::Y * (0.4 - 0.01 * i as f32), false, true).magazine);
        }
        assert!(events.contains(&MagazineEvent::Engaged) && events.contains(&MagazineEvent::Inserted), "{events:?}");
        assert!(r.m.by_grip(), "still the reload's: it does not grab the pistol as the magazine goes in");
        r.step(WELL, false, false);
        r.step(WELL, false, false);
        assert_eq!((r.m.magazine_state(), r.game.clip), (MagazineState::InWeapon, 13));
        // Loaded again: the grip holds the pistol.
        assert_eq!(r.step(below, false, true).magazine, MagazineEvent::None);
        assert!(!r.m.by_grip());
    }

    #[test]
    fn an_empty_pistol_s_magazine_comes_out_with_the_slide_near_and_the_hand_on_the_weapon() {
        // The hand between the magazine and the slide, nearer the slide.
        let hand = WELL + Vec3::Y * 0.06;
        for by_grip in [false, true] {
            let mut r = Range::new(0, true);
            r.left_on_weapon = true;
            r.step(hand, false, false);
            let ev = r.step(hand, !by_grip, by_grip);
            assert_eq!((ev.magazine, ev.rack), (MagazineEvent::Ejected, RackEvent::None), "by the grip: {by_grip}");
            // The hold on the weapon ends a frame later: the magazine stays in the hand.
            assert_eq!(r.step(WELL - Vec3::Y * 0.2, !by_grip, by_grip).magazine, MagazineEvent::Cleared);
            assert_eq!(r.m.magazine_state(), MagazineState::InHand);
        }
        // With rounds in it the slide is nearer, and a hand holding the pistol takes nothing.
        let mut r = Range::new(5, true);
        r.step(hand, false, false);
        assert_eq!(r.step(hand, true, false).rack, RackEvent::Grabbed);
        let mut r = Range::new(5, true);
        r.left_on_weapon = true;
        r.step(hand, false, false);
        assert!(!r.step(hand, true, false).worked());
    }

    #[test]
    fn a_new_magazine_is_at_the_belt_and_the_chest_too_while_there_is_none_in_the_weapon() {
        let mut r = Range::new(3, false);
        // Where the hand was in the first playtest's presses that found nothing (metres from
        // the head: ahead, right, up), and at the left hip.
        for [ahead, right, up] in [[0.17, -0.01, -0.47], [0.15, -0.03, -0.45], [0.14, 0.01, -0.44], [0.13, -0.03, -0.44], [0.08, -0.21, -0.87]] {
            let hand = HEAD + Vec3::new(right, up, -ahead);
            assert!(at_belt(&Transform::from_translation(HEAD * M), hand * M), "{hand}");
            r.step(hand, false, false);
            assert!(!r.step(hand, true, false).worked(), "the magazine is in the weapon");
            r.step(hand, false, false);
        }
        // Not where the weapon is held, nor at the right hip's holster.
        let head = Transform::from_translation(HEAD * M);
        assert!(!at_belt(&head, WELL * M));
        assert!(!at_belt(&head, (HEAD + Vec3::new(0.29, -0.70, 0.0)) * M));
        assert!(!at_belt(&head, (HEAD + Vec3::new(-0.1, -0.3, -0.45)) * M));
    }

    #[test]
    fn the_hand_carries_the_magazine_where_it_moves_with_it_nearest() {
        let q = Quat::IDENTITY;
        // Pulled away (moving in the hand), then carried still 8 cm off, then 5 cm off.
        let poses = [(Vec3::new(0.3, 0.0, 0.0), q), (Vec3::new(0.2, 0.0, 0.0), q), (Vec3::new(0.08, 0.0, 0.0), q), (Vec3::new(0.081, 0.0, 0.0), q), (Vec3::new(0.082, 0.0, 0.0), q), (Vec3::new(0.05, 0.0, 0.0), q), (Vec3::new(0.051, 0.0, 0.0), q), (Vec3::new(0.052, 0.0, 0.0), q), (Vec3::new(0.2, 0.0, 0.0), q)];
        assert_eq!(find_magazine_hold(&poses), Some(6));
        // Turning in the hand all along: never carried.
        let turning: Vec<(Vec3, Quat)> = (0..6).map(|i| (Vec3::new(0.05, 0.0, 0.0), Quat::from_rotation_z(i as f32 * 0.1))).collect();
        assert_eq!(find_magazine_hold(&turning), None);
    }

    #[test]
    fn the_pouch_is_behind_the_left_shoulder() {
        let head = Transform::from_xyz(0.0, 1.6 * M, 0.0);
        let p = Pouch::default();
        // Facing -Z: behind is +Z, left is -X.
        assert!(at_pouch(&head, Vec3::new(-0.1 * M, 1.5 * M, 0.15 * M), p));
        assert!(!at_pouch(&head, Vec3::new(-0.1 * M, 1.5 * M, -0.15 * M), p), "in front");
        assert!(!at_pouch(&head, Vec3::new(0.3 * M, 1.5 * M, 0.15 * M), p), "behind the right shoulder");
    }

    #[test]
    fn a_rack_pulled_most_of_its_way_racks_on_release() {
        let mut r = RackHand::default();
        let i = |x: f32, grip: bool| RackInput { active: true, grip, hand: Vec3::new(0.0, 0.0, x * M), rack: Vec3::ZERO, axis: Vec3::Z, travel: 0.05, ..default() };
        assert_eq!(r.update(&i(0.0, true)), RackEvent::Grabbed);
        r.update(&i(0.03, true));
        assert_eq!(r.update(&i(0.0, false)), RackEvent::Released, "pulled 3 of 5 cm");
        r.update(&i(0.0, true));
        r.update(&i(0.045, true));
        assert_eq!(r.update(&i(0.0, false)), RackEvent::Racked);
        // Locked back: taken and let go of racks.
        let mut i2 = i(0.05, true);
        i2.rest = 0.05;
        r.update(&RackInput { grip: false, ..i2 });
        assert_eq!(r.update(&i2), RackEvent::Grabbed);
        assert_eq!(r.update(&RackInput { grip: false, ..i2 }), RackEvent::Racked);
    }

    #[test]
    fn a_flick_about_the_barrel_opens_and_the_other_way_closes() {
        let mut f = FlickHand::default();
        let dt = 1.0 / 90.0;
        let mut opened = false;
        for _ in 0..18 {
            if f.update(&FlickInput { active: true, roll: 8.0, sweep: 0.5, dt, ..default() }) == BreakEvent::Opened {
                opened = true;
            }
        }
        assert!(opened && f.open());
        // An arm swung (the barrel turns as much) is no flick.
        let mut g = FlickHand::default();
        for _ in 0..18 {
            assert_eq!(g.update(&FlickInput { active: true, roll: 8.0, sweep: 9.0, dt, ..default() }), BreakEvent::None);
        }
    }

    #[test]
    fn the_glowing_parts_follow_the_weapon_s_needs() {
        let s = Situation { kind: ReloadKind::Magazine, has_rack: true, clip: 0, ..default() };
        assert_eq!(parts_to_work(&s), Parts { magazine: true, ..default() });
        let s = Situation { pending_fill: true, ..s };
        assert_eq!(parts_to_work(&s), Parts { rack: true, ..default() });
        let s = Situation { kind: ReloadKind::Magazine, has_lock: true, clip: 0, ..default() };
        assert_eq!(parts_to_work(&s), Parts { lock: true, ..default() });
        let s = Situation { lock_open: true, ..s };
        assert_eq!(parts_to_work(&s), Parts { magazine: true, ..default() });
        let s = Situation { kind: ReloadKind::BreakAction, clip: 0, ..default() };
        assert_eq!(parts_to_work(&s), Parts { hinge: true, ..default() });
        let s = Situation { kind: ReloadKind::Rounds, rounds: RoundState::Holding, clip: 3, ..default() };
        assert_eq!(parts_to_work(&s), Parts { port: true, ..default() });
    }

    #[test]
    fn the_clip_s_motion_gives_the_way_out_and_the_rack_s_travel() {
        let s: Vec<Sample> = (0..60)
            .map(|i| {
                let t = i as f32 / 30.0;
                let d = if (10..40).contains(&i) { 0.08 } else { 0.0 };
                Sample { time: t, offset: Vec3::new(0.0, -d, 0.0) }
            })
            .collect();
        let m = find_magazine_timing(&s).unwrap();
        assert!((m.axis - Vec3::NEG_Y).length() < 1e-4);
        assert!((m.out - 10.0 / 30.0).abs() < 1e-4 && (m.r#in - 40.0 / 30.0).abs() < 1e-4);
        let r: Vec<Sample> = (0..30).map(|i| Sample { time: i as f32 / 30.0, offset: Vec3::new(0.0, 0.0, if i == 15 { 0.04 } else if (12..18).contains(&i) { 0.02 } else { 0.0 }) }).collect();
        let k = find_rack_motion(&r).unwrap();
        assert_eq!((k.start, k.back, k.home), (12, 15, 18));
        assert!((k.travel - 0.04).abs() < 1e-5);
    }
}

// ---- The reload by hand of the weapon in the right hand (Reborn's `VrManualReload`) ----

/// Where the weapon's reload parts are this frame (world, Bevy space, game units), from
/// vr/magazine.rs; Reborn's `VrManualReloadInput` geometry.
#[derive(Debug, Clone, Copy, Default)]
pub struct Geometry {
    /// Where the magazine (shells, speed loader, round) sits, and the unit way it comes out.
    pub well: Vec3,
    pub axis: Vec3,
    /// The magazine is the round the weapon fires (a launcher's missile or mini-nuke).
    pub fired: bool,
    /// The rack part's centre at home, the unit way back and its travel (metres); a bolt
    /// action's bolt.
    pub rack: Option<(Vec3, Vec3, f32)>,
    pub bolt: bool,
    /// A break action: the barrel's unit way from the breech (the well).
    pub barrel: Option<Vec3>,
    /// Loaded round by round: where a round enters the loading port, and the loading loop.
    pub port: Option<Vec3>,
    pub round_loop: Option<LoopTiming>,
    /// The lock over the magazine: pivot, unit axis it opens about, arm to its middle (world
    /// units), angle (radians).
    pub lock: Option<(Vec3, Vec3, Vec3, f32)>,
    /// A revolver: the unit axis it is flicked open about (the barrel, rolled toward the
    /// side the cylinder swings to).
    pub roll: Option<Vec3>,
}

/// One frame of the hands, for [`ManualReload::update`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Frame {
    pub enabled: bool,
    pub head: Option<Transform>,
    /// The right controller's grip pose (world) and the left one's.
    pub right: Option<Transform>,
    pub left: Option<Transform>,
    /// Where a magazine or round held by the left hand has its centre (world).
    pub held: Vec3,
    /// The left hand holds or supports the weapon.
    pub left_on_weapon: bool,
    /// The left trigger (the magazine action) is held.
    pub grip: bool,
    /// The left grip is held: it does the same where the weapon needs it ([`parts_to_work`])
    /// and behind the back ([`ManualReload::by_grip`]).
    pub squeeze: bool,
    pub geometry: Option<Geometry>,
    /// A press of A on the weapon (it would activate nothing).
    pub press_button: bool,
    pub dt: f32,
    /// The loading loop's clip pace (the player's reload rate).
    pub rate: f32,
}

/// A sound of the reload clip played by the hands (vr/magazine.rs finds it in the clip).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Out,
    In,
    Rack,
    HingeOpen,
    HingeClose,
    LockOpen,
    LockClose,
    Click,
    /// The loading loop's sounds crossed between these loop times.
    Loop,
}

/// What the hands did in a frame.
#[derive(Debug, Clone, Default)]
pub struct Events {
    pub magazine: MagazineEvent,
    pub rack: RackEvent,
    pub action: BreakEvent,
    pub round: RoundEvent,
    pub lock: LockEvent,
    /// Sounds and where.
    pub cues: Vec<(Cue, Vec3)>,
    /// The loading loop's times (last, now) while it plays.
    pub looped: Option<(f32, f32)>,
    /// The game's no ammo message should show.
    pub no_ammo: bool,
}

impl Events {
    /// The left hand's press did something.
    pub fn worked(&self) -> bool {
        self.magazine != MagazineEvent::None || self.rack != RackEvent::None || self.action != BreakEvent::None || self.lock != LockEvent::None || self.round != RoundEvent::None
    }
}

/// The rack part rests this share of its travel back while jammed (Reborn's `JamRest`).
pub const JAM_REST: f32 = 0.3;
/// The no ammo message's seconds (Reborn's `NoAmmoMessageTime`).
pub const NO_AMMO_TIME: f32 = 2.0;

/// The reload by hand (Reborn's `VrManualReload::updateHands`).
#[derive(Debug, Clone, Default)]
pub struct ManualReload {
    pub magazine: MagazineHand,
    pub rounds: RoundLoader,
    pub rack: RackHand,
    pub action: BreakHand,
    pub flick: FlickHand,
    pub lock: LockHand,
    last_weapon: Option<fnv_sim::FormId>,
    well_weapon: Option<fnv_sim::FormId>,
    loads_rounds: bool,
    has_rack: bool,
    has_lock: bool,
    kind: ReloadKind,
    last_right: Option<Quat>,
    pending_fill: bool,
    last_clip: i32,
    locked_back: bool,
    button: WeaponButton,
    fill_frames: u32,
    jammed: bool,
    holds_jam: bool,
    unchambered: bool,
    action_open: bool,
    rack_rest: f32,
    refused_clip: i32,
    no_ammo_time: f32,
    /// The ammunition of the magazine or rounds taken behind the back.
    pub held_ammo: Option<fnv_sim::FormId>,
    /// Rounds the hands asked for and the clip they expect, until the game answers.
    asked_round: bool,
    said: u32,
    squeeze_was: bool,
    by_grip: bool,
}

fn name(w: Option<fnv_sim::FormId>) -> String {
    w.map_or_else(|| "?".into(), |w| w.to_string())
}

impl ManualReload {
    fn forget(&mut self) {
        self.magazine.reset();
        self.rounds.reset();
        self.rack.reset();
        self.action.reset();
        self.flick.reset();
        self.lock.reset();
        self.pending_fill = false;
        self.fill_frames = 0;
        self.jammed = false;
        self.unchambered = false;
        self.refused_clip = -1;
        self.held_ammo = None;
        self.asked_round = false;
    }

    /// The ammunition a hand reaching behind the back takes: the loaded type while rounds of
    /// it are left (beyond the magazine's, for rounds), else another type with rounds.
    fn ammo_to_take(game: &nvf_play::HandReload, beyond_clip: bool) -> Option<fnv_sim::FormId> {
        let spare = |a: fnv_sim::FormId, n: u32| if beyond_clip && Some(a) == game.ammo { n.saturating_sub(game.clip) } else { n };
        game.ammo
            .filter(|a| spare(*a, game.held) > 0)
            .or_else(|| game.ammo_types.iter().find(|(a, _, n)| spare(*a, *n) > 0).map(|(a, _, _)| *a))
    }

    /// The hand holds a magazine or rounds taken behind the back (X then changes the type).
    pub fn holds_ammo(&self) -> bool {
        let held = if self.loads_rounds {
            self.rounds.state() == RoundState::Holding
        } else {
            matches!(self.magazine.state(), MagazineState::InHand | MagazineState::Seating)
        };
        held && self.held_ammo.is_some()
    }

    /// The hand's ammunition becomes the next type with rounds left (Reborn's `cycleAmmo`).
    pub fn cycle_ammo(&mut self, game: &nvf_play::HandReload) -> bool {
        if !self.holds_ammo() {
            return false;
        }
        let types = &game.ammo_types;
        let at = types.iter().position(|(a, _, _)| Some(*a) == self.held_ammo).unwrap_or(0);
        for step in 1..types.len() {
            let (a, label, n) = &types[(at + step) % types.len()];
            if *n > 0 && Some(*a) != self.held_ammo {
                self.held_ammo = Some(*a);
                info!("VR: the left hand now holds {label}");
                return true;
            }
        }
        false
    }

    pub fn kind(&self) -> ReloadKind {
        self.kind
    }

    pub fn button(&self) -> WeaponButton {
        self.button
    }

    pub fn rack_rest(&self) -> f32 {
        self.rack_rest
    }

    pub fn action_open(&self) -> bool {
        self.action.open() || self.flick.open()
    }

    /// Where the magazine is drawn: a weapon loaded round by round draws its round in the
    /// hand while it holds rounds.
    pub fn magazine_state(&self) -> MagazineState {
        if self.loads_rounds {
            if self.rounds.state() == RoundState::Empty { MagazineState::InWeapon } else { MagazineState::InHand }
        } else {
            self.magazine.state()
        }
    }

    /// The left grip held now took a magazine or rounds or worked a part: it is the reload's
    /// until it is let go, not a hold on the weapon. The trigger works every part; the grip
    /// only what the weapon needs next, or it could not hold the weapon beside its magazine
    /// [design: in the first playtest in a headset, 2026-12-25, the grip was tried for the
    /// magazine and braced the pistol].
    pub fn by_grip(&self) -> bool {
        self.by_grip
    }

    /// The left hand holds a magazine or rounds, or works the rack part or the lock.
    pub fn left_busy(&self) -> bool {
        matches!(self.magazine.state(), MagazineState::InHand | MagazineState::Seating) || self.rounds.state() != RoundState::Empty || self.rack.held() || self.lock.held()
    }

    pub fn situation(&self) -> Situation {
        Situation {
            kind: self.kind,
            has_rack: self.has_rack,
            magazine: self.magazine.state(),
            rounds: self.rounds.state(),
            clip: self.last_clip,
            full: self.refused_clip >= 0 && self.last_clip >= self.refused_clip,
            pending_fill: self.pending_fill,
            jammed: self.jammed,
            unchambered: self.unchambered,
            action_open: self.action_open(),
            has_lock: self.has_lock,
            lock_open: self.lock.open(),
        }
    }

    fn clear_jam(&mut self, game: &mut nvf_play::HandReload, how: &str) {
        game.clear_jam = true;
        if std::mem::take(&mut self.jammed) {
            info!("VR: {} is no longer jammed: {how}", name(game.weapon));
        }
    }

    /// One frame (module notes). Writes the requests for the game into `game`.
    pub fn update(&mut self, i: &Frame, game: &mut nvf_play::HandReload) -> Events {
        let squeezed = i.squeeze && !self.squeeze_was && !i.grip && !self.left_busy();
        self.squeeze_was = i.squeeze;
        self.by_grip = i.squeeze && (self.by_grip || squeezed);
        let ev = self.hands(&Frame { grip: i.grip || self.by_grip, ..*i }, squeezed, game);
        if squeezed && !ev.worked() {
            self.by_grip = false;
        }
        ev
    }

    /// [`Self::update`] with the hand's hold in `i.grip`; `squeezed`: it is the grip's, pressed
    /// this frame.
    fn hands(&mut self, i: &Frame, squeezed: bool, game: &mut nvf_play::HandReload) -> Events {
        let mut ev = Events::default();
        let weapon = game.weapon;
        let clip = game.clip as i32;
        if weapon != self.last_weapon {
            self.forget();
            self.last_weapon = weapon;
            self.last_clip = clip;
        }
        // Reloaded by hand once its magazine or round was found in the hand, until another
        // weapon is equipped.
        if weapon.is_some() && i.geometry.is_some() {
            self.well_weapon = weapon;
        }
        let handled = i.enabled && weapon.is_some() && weapon == self.well_weapon;
        let g = i.geometry.unwrap_or_default();
        let looping = handled && game.looping;
        let hinged = handled && !looping && g.barrel.is_some();
        let swung = handled && g.roll.is_some();
        let opening = hinged || swung;
        self.holds_jam = handled && (g.rack.is_some() || !looping) && !g.fired;
        let last_right = self.last_right;
        self.last_right = i.right.map(|r| r.rotation);
        self.loads_rounds = looping;
        self.has_rack = handled && g.rack.is_some();
        self.has_lock = handled && g.lock.is_some();
        self.kind = if !handled {
            ReloadKind::None
        } else if looping {
            ReloadKind::Rounds
        } else if hinged {
            ReloadKind::BreakAction
        } else if swung {
            ReloadKind::Cylinder
        } else {
            ReloadKind::Magazine
        };
        game.by_hand = if handled { weapon } else { None };
        game.hold_jam = self.holds_jam;
        if !handled {
            self.forget();
            self.action_open = false;
            self.locked_back = false;
            self.button = WeaponButton::None;
            self.rack_rest = 0.0;
            self.last_clip = clip;
            game.hold_fire = false;
            return ev;
        }
        if game.jam_started {
            self.jammed = true;
            info!("VR: {} jammed: it must be racked (or its magazine changed), no jam clip plays", name(weapon));
            if let Some(r) = i.right {
                ev.cues.push((Cue::Click, g.rack.map_or(r.translation, |r| r.0)));
            }
        }
        if !game.jammed && self.jammed && !game.jam_started {
            // Cleared by the game (VATS mode, a script).
            self.jammed = false;
        }
        // The game filled the magazine itself (VATS mode, an ammo swap): the magazine is back.
        if !looping && game.game_filled && (self.magazine.state() != MagazineState::InWeapon || self.pending_fill) {
            info!("VR: the game filled the magazine of {}: it is back in the weapon", name(weapon));
            self.magazine.reset();
            self.action.reset();
            self.flick.reset();
            self.lock.reset();
            self.pending_fill = false;
            self.clear_jam(game, "the game reloaded it");
        }
        if game.game_filled {
            self.unchambered = false;
        }
        // A launcher's round left with the shot: the tube is empty.
        if g.fired && clip == 0 && self.magazine.state() == MagazineState::InWeapon {
            self.magazine.empty();
            info!("VR: the tube of {} is empty", name(weapon));
        }
        // A round the game refused (the weapon is full or nothing is left).
        if std::mem::take(&mut self.asked_round) && game.refused {
            self.refused_clip = clip;
            self.rounds.refuse();
            ev.round = RoundEvent::Full;
            info!("VR: {} takes no more rounds (clip {clip}): the loading loop stops, the hand keeps its rounds", name(weapon));
        }
        let (Some(head), Some(right), Some(left)) = (i.head, i.right, i.left) else {
            self.finish(i, game, &g, looping, hinged, swung);
            return ev;
        };
        // An empty or jammed weapon takes the hand from holding it to what must be worked
        // [design: with the pistol braced, no press of the trigger got its empty magazine].
        let needs = parts_to_work(&self.situation());
        let active = !i.left_on_weapon || self.left_busy() || needs != Parts::default();
        let action_was_open = self.action_open();
        let mut mag = MagazineInput {
            active,
            grip: i.grip,
            hand: left.translation,
            held: i.held,
            well: g.well,
            axis: g.axis,
            head,
            rounds_held: self.magazine.state() != MagazineState::Out || Self::ammo_to_take(game, false).is_some(),
            closed: opening && !action_was_open,
            ..default()
        };
        let hand_empty = if looping { self.rounds.state() == RoundState::Empty } else { matches!(self.magazine.state(), MagazineState::InWeapon | MagazineState::Out) };
        let mut rack = RackInput { active: active && g.rack.is_some() && hand_empty, grip: i.grip, rest: self.rack_rest, hand: left.translation, ..default() };
        if let Some((at, axis, travel)) = g.rack {
            (rack.rack, rack.axis, rack.travel) = (at, axis, travel);
        }
        let mut lock = LockInput { active: active && g.lock.is_some() && !looping, grip: i.grip, hand: left.translation, ..default() };
        if let Some((pivot, axis, arm, angle)) = g.lock {
            (lock.pivot, lock.axis, lock.arm, lock.angle) = (pivot, axis, arm, angle);
        }
        let locked = g.lock.is_some() && !self.lock.open();
        let to_eject = if active && !looping && !locked && self.magazine.state() == MagazineState::InWeapon { self.magazine.eject_distance(&mag) } else { f32::MAX };
        let to_rack = if rack.active { self.rack.grab_distance(&rack) } else { f32::MAX };
        let to_lock = if lock.active { self.lock.grab_distance(&lock) } else { f32::MAX };
        // An empty weapon wants its magazine out: racking it does nothing, so the slide beside
        // the magazine does not keep the hand from it [design].
        let rack_nearer = to_rack < to_eject && !(needs.magazine && to_eject <= MagazineReach::default().eject);
        mag.blocked = opening || g.fired || rack_nearer || locked || to_lock < to_eject;
        mag.closed = mag.closed || locked;
        rack.blocked = !(opening || g.fired || rack_nearer);
        lock.blocked = self.magazine.state() != MagazineState::InWeapon || to_eject <= to_lock;
        if squeezed {
            mag.blocked |= !needs.magazine;
            rack.blocked |= !needs.rack;
            lock.blocked |= !needs.lock;
        }
        let action_in = BreakInput {
            active: active && hinged,
            grip: i.grip,
            blocked: matches!(self.magazine.state(), MagazineState::InHand | MagazineState::Seating) || (squeezed && !needs.hinge),
            hand: left.translation,
            breech: g.well,
            barrel: g.barrel.unwrap_or(Vec3::X),
        };
        let button = if i.press_button { self.button } else { WeaponButton::None };
        let mut flick = FlickInput {
            active: active && swung,
            blocked: self.magazine.state() == MagazineState::Seating || self.rounds.state() == RoundState::Loading,
            dt: i.dt,
            ..default()
        };
        if let (true, Some(was), Some(axis)) = (flick.active, last_right, g.roll) {
            let turn = turn_velocity(was, right.rotation, i.dt);
            flick.roll = turn.dot(axis);
            flick.sweep = (turn - axis * flick.roll).length();
        }
        ev.rack = self.rack.update(&rack);
        ev.action = self.action.update(&action_in);
        let released = ev.rack == RackEvent::None && button == WeaponButton::ReleaseSlide && g.rack.is_some() && !self.rack.held();
        if released {
            ev.rack = RackEvent::Racked;
        }
        let toggled = swung && ((button == WeaponButton::OpenCylinder && !self.flick.open()) || (button == WeaponButton::CloseCylinder && self.flick.open()));
        let flicked = if toggled { self.flick.toggle() } else { self.flick.update(&flick) };
        if flicked != BreakEvent::None {
            ev.action = flicked;
        }
        let opened = if swung { if looping { "loading gate" } else { "cylinder" } } else { "action" };
        let breech = g.well;
        match ev.action {
            BreakEvent::Opened => {
                ev.cues.push((Cue::HingeOpen, breech));
                if looping {
                    info!("VR: the loading gate of {} is opened, clip {clip}", name(weapon));
                } else {
                    // The shells or cases are thrown out; the rounds stay in the inventory.
                    game.empty_to = Some(0);
                    if self.magazine.state() != MagazineState::InHand {
                        self.magazine.empty();
                    }
                    info!("VR: the {opened} of {} is opened, its {} thrown out (clip {clip} before; the rounds stay in the inventory)", name(weapon), if swung { "cases are" } else { "shells are" });
                    self.clear_jam(game, if swung { "its cylinder was swung out" } else { "its action was opened" });
                }
            }
            BreakEvent::Closed => {
                ev.cues.push((Cue::HingeClose, breech));
                info!("VR: the {opened} of {} is closed, clip {clip}", name(weapon));
            }
            BreakEvent::None => {}
        }
        ev.lock = self.lock.update(&lock);
        if matches!(ev.lock, LockEvent::Opened | LockEvent::Shut) {
            let open = ev.lock == LockEvent::Opened;
            ev.cues.push((if open { Cue::LockOpen } else { Cue::LockClose }, lock.pivot));
            info!("VR: the lock over the magazine of {} is {}, clip {clip}", name(weapon), if open { "open" } else { "shut" });
        }
        self.action_open = self.action_open() || (g.lock.is_some() && self.lock.open());
        if self.lock.held() || ev.lock != LockEvent::None || self.rack.held() || ev.rack != RackEvent::None {
            mag.active = false;
        }
        let dropped = button == WeaponButton::DropMagazine && !looping && self.magazine.state() == MagazineState::InWeapon;
        if looping {
            ev.round = self.update_rounds(i, game, &g, mag.active, mag.closed, head, left, &mut ev.cues, &mut ev.looped);
        } else if dropped {
            self.magazine.empty();
            ev.magazine = MagazineEvent::Released;
        } else {
            ev.magazine = self.magazine.update(&mag);
        }
        let load = if hinged { "shells" } else if swung { "speed loader" } else if g.fired { "round" } else { "magazine" };
        match ev.magazine {
            MagazineEvent::Ejected | MagazineEvent::Released => {
                self.held_ammo = None;
                let chamber = g.rack.is_some() && clip > 0;
                game.empty_to = Some(u32::from(chamber));
                self.pending_fill = false;
                ev.cues.push((Cue::Out, g.well));
                if ev.magazine == MagazineEvent::Released {
                    info!("VR: the magazine release of {} is pressed", name(weapon));
                }
                info!("VR: the magazine of {} is taken out with {clip} round(s), they stay in the inventory{}", name(weapon), if chamber { "; one stays chambered" } else { "" });
                if g.rack.is_none() {
                    self.clear_jam(game, "its magazine was taken out");
                }
            }
            MagazineEvent::Inserted => {
                game.select_ammo = self.held_ammo.take();
                ev.cues.push((Cue::In, g.well));
                if g.rack.is_none() || clip > 0 {
                    game.fill = true;
                    info!("VR: the {load} is pushed home into {}: the magazine is filled", name(weapon));
                } else {
                    self.pending_fill = true;
                    info!("VR: a magazine is pushed into {} with nothing chambered, the weapon must be racked", name(weapon));
                }
            }
            MagazineEvent::Cleared => info!("VR: the {load} of {} is out of its well", name(weapon)),
            MagazineEvent::Engaged => info!("VR: a {load} enters the well of {}", name(weapon)),
            MagazineEvent::Taken => {
                self.held_ammo = Self::ammo_to_take(game, false);
                info!("VR: a new {load} for {} is taken from the pouch", name(weapon));
            }
            MagazineEvent::NoRounds => info!("VR: no rounds left for {}, no {load} is taken", name(weapon)),
            MagazineEvent::Dropped => {
                self.held_ammo = None;
                info!("VR: the {load} of {} is let go of", name(weapon));
            }
            MagazineEvent::None => {}
        }
        match ev.rack {
            RackEvent::Grabbed => info!("VR: the rack part of {} is taken{}", name(weapon), if self.locked_back { ", locked back" } else if self.jammed { ", jammed" } else { "" }),
            RackEvent::Released => info!("VR: the rack part of {} is let go of before it was all the way back", name(weapon)),
            RackEvent::Racked => {
                ev.cues.push((Cue::Rack, rack.rack));
                if released {
                    info!("VR: the slide release of {} is pressed", name(weapon));
                }
                if looping {
                    if clip <= 0 {
                        info!("VR: the action of {} is worked with no round loaded", name(weapon));
                    } else if std::mem::take(&mut self.unchambered) {
                        info!("VR: the action of {} is worked, a round is chambered, clip {clip}", name(weapon));
                    }
                } else if self.magazine.state() == MagazineState::InWeapon && self.pending_fill {
                    self.pending_fill = false;
                    game.fill = true;
                    game.select_ammo = game.select_ammo.or(self.held_ammo.take());
                    self.fill_frames = 4;
                    info!("VR: {} is racked, a round is chambered", name(weapon));
                } else if self.magazine.state() == MagazineState::InWeapon {
                    info!("VR: {} is racked, clip {clip}{}", name(weapon), if clip > 0 { ": a round was already chambered, none is lost" } else { ": the magazine is empty" });
                } else if clip > 0 {
                    game.empty_to = Some(0);
                    info!("VR: {} is racked with no magazine, the chambered round is taken out (it stays in the inventory)", name(weapon));
                }
                self.clear_jam(game, "it was racked");
            }
            RackEvent::None => {}
        }
        if matches!(ev.magazine, MagazineEvent::NoRounds) || matches!(ev.round, RoundEvent::NoRounds) {
            ev.no_ammo = self.no_ammo_time <= 0.0;
            if ev.no_ammo {
                self.no_ammo_time = NO_AMMO_TIME;
            }
        }
        self.finish(i, game, &g, looping, hinged, swung);
        ev
    }

    #[allow(clippy::too_many_arguments)]
    fn update_rounds(&mut self, i: &Frame, game: &mut nvf_play::HandReload, g: &Geometry, active: bool, closed: bool, head: Transform, left: Transform, cues: &mut Vec<(Cue, Vec3)>, looped: &mut Option<(f32, f32)>) -> RoundEvent {
        let l = g.round_loop.unwrap_or_default();
        let ri = RoundInput {
            active: active && g.round_loop.is_some() && g.port.is_some(),
            grip: i.grip,
            closed,
            rounds_held: Self::ammo_to_take(game, true).is_some(),
            short: game.clip < game.clip_size,
            hand: left.translation,
            round: i.held,
            port: g.port.unwrap_or(g.well),
            head,
            dt: i.dt * i.rate.max(0.01),
        };
        let mut e = self.rounds.update(&ri, l);
        if self.rounds.state() == RoundState::Loading {
            *looped = Some((self.rounds.last_time(), self.rounds.time()));
            cues.push((Cue::Loop, ri.port));
        }
        let w = name(game.weapon);
        match e {
            RoundEvent::Taken => {
                self.held_ammo = Self::ammo_to_take(game, true);
                info!("VR: a handful of rounds for {w} is taken from the pouch");
            }
            RoundEvent::NoRounds => info!("VR: no rounds left for {w} beyond those loaded, none are taken"),
            RoundEvent::Started => info!("VR: the rounds reach the loading port of {w}: one goes in per loop of the game's loading clip, clip {}", game.clip),
            RoundEvent::Placed => {
                // Refused at once when the weapon is surely full; else the game answers next frame.
                let same = self.held_ammo.is_none() || self.held_ammo == game.ammo;
                if game.clip >= game.clip_size || (same && game.held <= game.clip) {
                    self.refused_clip = game.clip as i32;
                    self.rounds.refuse();
                    e = RoundEvent::Full;
                    info!("VR: {w} takes no more rounds, clip {}: the loading loop stops, the hand keeps its rounds", game.clip);
                } else {
                    game.select_ammo = self.held_ammo;
                    game.add_round = true;
                    self.asked_round = true;
                    info!("VR: a round is loaded into {w}, clip {} before{}", game.clip, if self.unchambered { ", nothing is chambered" } else { "" });
                }
            }
            RoundEvent::Stopped => info!("VR: the left hand leaves the loading port of {w}{}, it keeps its rounds, clip {}", if closed { ", which closed" } else { "" }, game.clip),
            RoundEvent::Dropped => {
                self.held_ammo = None;
                info!("VR: the rounds of {w} are let go of, clip {}", game.clip);
            }
            RoundEvent::Full | RoundEvent::None => {}
        }
        e
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(&mut self, i: &Frame, game: &mut nvf_play::HandReload, g: &Geometry, looping: bool, hinged: bool, swung: bool) {
        self.fill_frames = self.fill_frames.saturating_sub(1);
        let last = self.last_clip;
        self.last_clip = game.clip as i32;
        if looping && g.rack.is_some() && last > 0 && game.clip == 0 && !self.unchambered {
            self.unchambered = true;
            info!("VR: {} fired its last round: its action must be worked once rounds are loaded", name(game.weapon));
        }
        self.locked_back = g.rack.is_some() && !looping && self.last_clip == 0 && self.fill_frames == 0;
        self.button = self.offered_button(i, g, looping, hinged, swung);
        self.rack_rest = match g.rack {
            None => 0.0,
            Some((_, _, travel)) if self.locked_back => travel,
            Some((_, _, travel)) if self.jammed => JAM_REST * travel,
            Some(_) => 0.0,
        };
        self.no_ammo_time = (self.no_ammo_time - i.dt).max(0.0);
        game.hold_fire = self.unchambered || self.action_open;
        if self.said < 1 {
            self.said = 1;
            info!("VR: weapons with a magazine, those loaded round by round, break actions, revolvers and launchers are reloaded with the hands");
        }
    }

    /// Reborn's `offeredButton`.
    fn offered_button(&self, i: &Frame, g: &Geometry, looping: bool, hinged: bool, swung: bool) -> WeaponButton {
        if i.right.is_none() || self.rack.held() || self.lock.held() {
            return WeaponButton::None;
        }
        if self.locked_back && self.pending_fill && self.magazine.state() == MagazineState::InWeapon {
            return if g.bolt { WeaponButton::None } else { WeaponButton::ReleaseSlide };
        }
        if swung {
            if !self.flick.open() {
                return if self.last_clip <= 0 { WeaponButton::OpenCylinder } else { WeaponButton::None };
            }
            let loading = self.magazine.state() == MagazineState::Seating || self.rounds.state() == RoundState::Loading;
            return if loading { WeaponButton::None } else { WeaponButton::CloseCylinder };
        }
        let empty = self.last_clip <= i32::from(g.rack.is_some());
        let shut = g.lock.is_some() && !self.lock.open();
        let drops = !looping && !hinged && !g.fired && !shut && !self.pending_fill && empty && self.magazine.state() == MagazineState::InWeapon;
        if drops { WeaponButton::DropMagazine } else { WeaponButton::None }
    }
}
