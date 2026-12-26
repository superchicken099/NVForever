//! The slot machine's lever, taken and pulled by a hand, as FNVVR Reborn has it [observed:
//! the fork owner's FNVVR fork, src/d3d9/vr/vr_minigame_space.h `VrSlotLever`, vr_minigames.cpp
//! `updateSlotMachine`, `handShift`]: at the machine (its menu open) a grip closing within
//! 15 cm of the lever's upper part takes it, the other hand's too, and the lever follows the
//! hand's turn about its pivot from where it was taken. Pulled past 0.72 rad it plays (as the
//! menu's own button does, between spins); let go it springs back up and bounces a little,
//! and it plays again only once it was back near its rest. A hand pulled 30 cm off it lets
//! go. The holding hand is drawn on the lever, feels its notches and its stop, and a trigger
//! closed at the lever changes no bet and clicks nothing.
//!
//! The lever is the arm NVForever's slot view drives (slots_view.rs `SlotLever`): upright
//! along its +Z at rest, turning about +X towards the machine's front (-Y).

use bevy::prelude::*;

use super::input::VrInput;
use super::{haptics, UNITS_PER_METER, VrState};

/// The lever's knob in its own frame, at rest (model units).
pub const TOP: Vec3 = Vec3::new(2.84, 0.0, 21.6);
/// The angle of the game's pull at its lowest, that a held lever plays at, and under which it
/// can play again; and between two notches felt (radians).
pub const MAX_ANGLE: f32 = 0.861;
pub const PULL_ANGLE: f32 = 0.72;
pub const RETURN_ANGLE: f32 = 0.2;
pub const NOTCH_ANGLE: f32 = 0.12;
/// How near a grip takes it, from which part of its length on, how far off it the hand lets
/// go, and how near its axis the hand's angle says nothing (metres, a share, metres, metres).
pub const REACH: f32 = 0.15;
pub const HOLD_FROM: f32 = 0.35;
pub const BREAK_DISTANCE: f32 = 0.3;
pub const AXIS_DISTANCE: f32 = 0.02;
/// The spring back: stiffness and damping per second, the speed a bounce keeps, and the speed
/// under which it rests.
pub const STIFFNESS: f32 = 140.0;
pub const DAMPING: f32 = 12.0;
pub const BOUNCE: f32 = 0.3;
pub const REST_SPEED: f32 = 0.3;
/// The lever stays the hand's this long after a pull, the length of the game's own animation.
pub const SPIN_TIME: f32 = 0.9;
/// Seconds to bring the drawn hand onto the lever or back.
const GLUE_TIME: f32 = 0.1;
const GRIP_ON: f32 = 0.6;
const GRIP_OFF: f32 = 0.4;

/// What happened to the lever this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Events {
    pub taken: Option<usize>,
    pub released: bool,
    pub notch: bool,
    pub stop: bool,
    pub pulled: bool,
}

/// A hand at the lever: its place in the lever's frame at rest, and its grip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LeverHand {
    pub at: Vec3,
    pub grip: bool,
}

/// The lever between frames.
#[derive(Debug, Clone, Copy)]
pub struct Lever {
    pub angle: f32,
    speed: f32,
    pub holder: Option<usize>,
    armed: bool,
    spin_time: f32,
    /// Where the hand took it (at rest), the hand's angle and the lever's then.
    held_at: Vec3,
    taken_hand: f32,
    taken_angle: f32,
    grips: [bool; 2],
}

impl Default for Lever {
    fn default() -> Self {
        Self { angle: 0.0, speed: 0.0, holder: None, armed: true, spin_time: 0.0, held_at: Vec3::ZERO, taken_hand: 0.0, taken_angle: 0.0, grips: [false; 2] }
    }
}

/// The angle of a point of the lever's frame about its pivot, towards the front.
pub fn angle_of(p: Vec3) -> f32 {
    (-p.y).atan2(p.z)
}

/// A point of the lever at rest, turned with it by `angle`.
pub fn turn(p: Vec3, angle: f32) -> Vec3 {
    Quat::from_rotation_x(angle) * p
}

impl Lever {
    /// Whether its angle is the hand's or the spring's rather than the game's.
    pub fn driven(&self) -> bool {
        self.holder.is_some() || self.angle > 0.0 || self.speed != 0.0 || self.spin_time > 0.0
    }

    /// Takes the angle the game's own pull gives it: a hand taking it then starts there.
    pub fn follow(&mut self, angle: f32) {
        if !self.driven() {
            self.angle = angle.clamp(0.0, MAX_ANGLE);
        }
    }

    /// How far a point of its frame is from the part a hand can close on, and the nearest
    /// place on it, at rest.
    pub fn distance(&self, p: Vec3) -> (f32, Vec3) {
        let local = turn(p, -self.angle);
        let from = TOP * HOLD_FROM;
        let along = TOP - from;
        let t = ((local - from).dot(along) / along.length_squared()).clamp(0.0, 1.0);
        let closest = from + along * t;
        (local.distance(closest), closest)
    }

    /// Where the hand holds it, at its angle.
    pub fn held_point(&self) -> Vec3 {
        turn(self.held_at, self.angle)
    }

    /// `units`: the lever's own units a metre.
    pub fn update(&mut self, hands: [Option<LeverHand>; 2], units: f32, dt: f32) -> Events {
        let mut events = Events::default();
        if self.holder.is_some_and(|h| !hands[h].is_some_and(|h| h.grip)) {
            self.holder = None;
            events.released = true;
        }
        let mut nearest = REACH * units;
        let mut taker = None;
        for (i, hand) in hands.iter().enumerate() {
            let grip = hand.is_some_and(|h| h.grip);
            if let Some(h) = hand.filter(|_| grip && !self.grips[i] && self.holder != Some(i)) {
                let (far, at) = self.distance(h.at);
                if far <= nearest {
                    nearest = far;
                    taker = Some((i, h, at));
                }
            }
            self.grips[i] = grip;
        }
        if let Some((i, h, at)) = taker {
            self.holder = Some(i);
            self.held_at = at;
            self.taken_hand = angle_of(h.at);
            self.taken_angle = self.angle;
            self.speed = 0.0;
            events.taken = Some(i);
        }
        let before = self.angle;
        if let Some(h) = self.holder.and_then(|h| hands[h]) {
            if Vec2::new(h.at.y, h.at.z).length() > AXIS_DISTANCE * units {
                use std::f32::consts::{PI, TAU};
                let turned = (angle_of(h.at) - self.taken_hand + PI).rem_euclid(TAU) - PI;
                self.angle = (self.taken_angle + turned).clamp(0.0, MAX_ANGLE);
            }
            if h.at.distance(self.held_point()) > BREAK_DISTANCE * units {
                self.holder = None;
                events.released = true;
            }
            events.stop = self.angle >= MAX_ANGLE && before < MAX_ANGLE;
            events.notch = (self.angle / NOTCH_ANGLE).floor() != (before / NOTCH_ANGLE).floor();
        } else if self.angle > 0.0 || self.speed != 0.0 {
            self.speed += (-STIFFNESS * self.angle - DAMPING * self.speed) * dt;
            self.angle += self.speed * dt;
            if self.angle > MAX_ANGLE {
                (self.angle, self.speed) = (MAX_ANGLE, 0.0);
            }
            if self.angle <= 0.0 {
                self.angle = 0.0;
                self.speed *= -BOUNCE;
                if self.speed < REST_SPEED {
                    self.speed = 0.0;
                }
            }
        }
        self.spin_time = (self.spin_time - dt).max(0.0);
        if self.angle <= RETURN_ANGLE {
            self.armed = true;
        }
        if self.holder.is_some() && self.armed && self.angle >= PULL_ANGLE {
            self.armed = false;
            self.spin_time = SPIN_TIME;
            events.pulled = true;
        }
        events
    }
}

/// The hands at the lever, for the laser, the pad (vr/laser.rs, vr/input.rs) and the drawn
/// hands (vr/free_hands.rs).
#[derive(Resource, Default)]
pub struct LeverHands {
    /// On the lever or within reach of it (left, right).
    pub near: [bool; 2],
    /// How far the drawn hands are moved to stay on it (Bevy space, game units).
    pub shift: [Vec3; 2],
    onto: [f32; 2],
    moved: [Vec3; 2],
}

/// Whether a pull plays now: between spins, not under the help.
fn plays(s: &nvf_play::slots::Session) -> bool {
    s.help.is_none() && !matches!(s.phase, nvf_play::slots::Phase::Spinning { .. })
}

#[allow(clippy::too_many_arguments)]
pub fn slot_lever(
    vr: Res<VrInput>,
    state: Res<VrState>,
    (lever, screen): (Option<ResMut<crate::slots_view::SlotLever>>, Option<Res<nvf_play::slots::SlotsScreen>>),
    globals: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    mut out: MessageWriter<nvf_play::slots::SlotsInput>,
    time: Res<Time<Real>>,
    mut at_hands: ResMut<LeverHands>,
    (mut l, mut said): (Local<Lever>, Local<bool>),
) {
    let Some(mut lever) = lever else { return };
    let dt = time.delta_secs();
    let session = screen.as_ref().and_then(|s| s.0.as_ref());
    let frame = lever.arm.filter(|_| session.is_some()).and_then(|(arm, rest)| {
        // The lever's frame at rest: its parent's world, then its own place.
        let parent = parents.get(arm).ok().and_then(|p| globals.get(p.parent()).ok())?;
        Some(parent.affine() * rest.compute_affine())
    });
    let (Some(session), Some(frame)) = (session, frame) else {
        if session.is_some() && !*said && lever.arm.is_none() {
            *said = true;
            info!("VR: this slot machine has no lever, it is played with A");
        }
        if lever.vr_angle.is_some() {
            lever.vr_angle = None;
        }
        *l = Lever::default();
        *at_hands = LeverHands::default();
        return;
    };
    l.follow(lever.game_angle);
    let to_lever = frame.inverse();
    let units = UNITS_PER_METER / frame.matrix3.x_axis.length().max(1e-4);
    let palms = [vr.palm_l.or(vr.hand_l), vr.palm_r.or(vr.hand_r)].map(|p| p.filter(|_| state.tracking).map(|p| state.to_world(&p).translation));
    let hands: [Option<LeverHand>; 2] = std::array::from_fn(|i| {
        let squeeze = if i == 0 { vr.grip_l } else { vr.grip_r };
        let grip = squeeze > if l.grips[i] { GRIP_OFF } else { GRIP_ON };
        palms[i].map(|p| LeverHand { at: to_lever.transform_point3(p), grip })
    });
    let events = l.update(hands, units, dt);
    if let Some(i) = events.taken {
        haptics::pulse(i, 0.35, 30);
        info!("VR: the {} hand takes the slot machine's lever", if i == 0 { "left" } else { "right" });
    }
    if events.released {
        info!("VR: the slot machine's lever is let go");
    }
    if let Some(h) = l.holder {
        if events.notch {
            haptics::pulse(h, 0.15, 30);
        }
        if events.stop {
            haptics::pulse(h, 0.5, 30);
        }
        if events.pulled {
            haptics::pulse(h, 0.9, 50);
            if plays(session) {
                out.write(nvf_play::slots::SlotsInput::Spin);
                info!("VR: the slot machine's lever is pulled: it plays");
            }
        }
    }
    let want = l.driven().then_some(l.angle);
    if lever.vr_angle != want {
        lever.vr_angle = want;
    }
    let held = frame.transform_point3(l.held_point());
    for i in 0..2 {
        let holds = l.holder == Some(i);
        at_hands.near[i] = holds || hands[i].is_some_and(|h| l.distance(h.at).0 <= REACH * units);
        if let Some(p) = palms[i].filter(|_| holds) {
            at_hands.moved[i] = held - p;
        }
        let step = dt / GLUE_TIME;
        at_hands.onto[i] = (at_hands.onto[i] + if holds { step } else { -step }).clamp(0.0, 1.0);
        at_hands.shift[i] = at_hands.moved[i] * at_hands.onto[i];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lever's units a metre, as in the machine's model at its own size.
    const UNITS: f32 = 70.0;
    const DT: f32 = 1.0 / 90.0;

    fn right(at: Vec3, grip: bool) -> [Option<LeverHand>; 2] {
        [None, Some(LeverHand { at, grip })]
    }

    #[test]
    fn a_grip_near_its_upper_part_takes_it_and_it_follows_from_there() {
        let mut l = Lever::default();
        assert!(l.distance(TOP * 0.7).0 < 1e-3);
        assert!(l.distance(Vec3::ZERO).0 > 5.0, "not at the pivot");
        // A hand that comes with its grip closed takes nothing.
        l.update(right(Vec3::new(2.0, 40.0, 15.0), true), UNITS, DT);
        assert_eq!(l.update(right(TOP * 0.8, true), UNITS, DT).taken, None);
        l.update(right(TOP * 0.8, false), UNITS, DT);
        // Taken a little in front of it: the lever does not jump to the hand.
        let hand = turn(TOP * 0.8, 0.2);
        assert_eq!(l.update(right(hand, true), UNITS, DT).taken, Some(1));
        assert!(l.angle.abs() < 1e-5);
        let e = l.update(right(turn(TOP * 0.8, 0.5), true), UNITS, DT);
        assert!((l.angle - 0.3).abs() < 1e-3 && e.notch && !e.pulled, "{}", l.angle);
    }

    #[test]
    fn pulled_it_plays_once_until_it_is_back_and_springs_to_its_rest() {
        let mut l = Lever::default();
        l.update(right(TOP * 0.8, false), UNITS, DT);
        l.update(right(TOP * 0.8, true), UNITS, DT);
        let mut pulls = 0;
        for a in [0.4, 0.75, 0.9, 0.6, 0.8, 0.1, 0.8] {
            pulls += u32::from(l.update(right(turn(TOP * 0.8, a), true), UNITS, DT).pulled);
        }
        assert_eq!(pulls, 2, "again only once it was back near its rest");
        // Off it by more than 30 cm: it lets go.
        assert!(l.update(right(Vec3::new(30.0, -20.0, 10.0), true), UNITS, DT).released);
        for _ in 0..300 {
            l.update([None; 2], UNITS, DT);
        }
        assert_eq!((l.angle, l.speed, l.driven()), (0.0, 0.0, false));
    }

    #[test]
    fn the_other_hand_takes_it_over() {
        let mut l = Lever::default();
        l.update(right(TOP * 0.8, false), UNITS, DT);
        l.update(right(TOP * 0.8, true), UNITS, DT);
        let both = |grip| [Some(LeverHand { at: TOP * 0.9, grip }), Some(LeverHand { at: TOP * 0.8, grip: true })];
        l.update(both(false), UNITS, DT);
        assert_eq!(l.update(both(true), UNITS, DT).taken, Some(0));
        assert_eq!(l.holder, Some(0));
    }
}
