//! The lock picked with both hands, as in FNVVR Reborn [observed: the fork owner's FNVVR fork,
//! vr_minigames.cpp `updateLock`, vr_minigame_space.cpp `vrLockPinAngle`, `VrLockTension`]:
//!
//! - The lock stands before the player (vr/room_scene.rs, lockpick_view.rs). The **right hand**
//!   holds the pin: the pin points from the keyhole to the hand, a quarter turn to either side
//!   of upright at most; a hand on the keyhole's axis keeps the angle, one over 70 cm away
//!   holds nothing.
//! - The **left hand** holds the screwdriver: its trigger turns the lock with full force; with
//!   its grip held, the wrist's twist since the grip closed turns it, gently at first and with
//!   full force from 0.8 rad. Turned gently the lock goes round slower and strains the pin
//!   less.
//! - The sticks keep the gamepad's use: the left one pushed sideways turns the pin and takes it
//!   over from the hand until the hand has moved 5 cm; the right one turns the lock.
//! - Both hands feel it: the left one a tremble while the lock turns, both a strong one while
//!   the pin bends.
//!
//! The triggers are the lasers' and the hands' alone here, never the gamepad's.

use bevy::prelude::*;
use nvf_play::lockpick::{HandLock, LockpickInput, LockpickScreen};

use super::haptics;
use super::input::VrInput;
use super::room_scene::RoomAnchor;
use super::VrState;

/// The lock's holder: its [`RoomAnchor`] is the keyhole.
#[derive(Component)]
pub struct RoomLock;

/// How far from the keyhole a hand still holds the pin, and how near its axis it turns nothing
/// (metres).
const PIN_REACH: f32 = 0.7;
const PIN_LEAST: f32 = 0.03;
/// A stick takes the pin over past this, until the hand has moved this far (metres).
const STICK_TAKES: f32 = 0.25;
const HAND_TAKES: f32 = 0.05;
/// The wrist's twist that starts to turn the lock and the one that turns it fully, radians.
const TWIST_DEAD: f32 = 0.15;
const TWIST_FULL: f32 = 0.8;
/// The triggers and the grip: pressed past the first, let go under the second.
const PRESS: f32 = 0.55;
const RELEASE: f32 = 0.4;
/// The right stick turns the lock past this.
const TENSION_STICK: f32 = 0.27;
/// How often the hands are shaken (seconds), and how long each time (ms).
const SHAKE_EVERY: f32 = 0.06;
const SHAKE_MS: u32 = 50;

/// The pin's angle (degrees from upright, to the right) for a hand at `hand` (stage) about the
/// keyhole; the one before when the hand is on its axis.
pub fn pin_angle(keyhole: &Transform, hand: Vec3, before: f32) -> f32 {
    let p = keyhole.rotation.inverse() * (hand - keyhole.translation);
    if p.x.hypot(p.y) < PIN_LEAST {
        return before;
    }
    p.x.atan2(p.y).to_degrees().clamp(-90.0, 90.0)
}

/// The left hand on the screwdriver.
#[derive(Debug, Default, Clone, Copy)]
pub struct Tension {
    trigger: bool,
    /// The hand as the grip closed.
    taken: Option<Quat>,
}

impl Tension {
    /// How hard the lock is turned, 0 to 1.
    pub fn update(&mut self, trigger: f32, grip: bool, hand: Option<Quat>) -> f32 {
        self.trigger = if self.trigger { trigger > RELEASE } else { trigger > PRESS };
        self.taken = match (grip, hand) {
            (true, Some(h)) => Some(self.taken.unwrap_or(h)),
            _ => None,
        };
        if self.trigger {
            return 1.0;
        }
        let (Some(taken), Some(now)) = (self.taken, hand) else { return 0.0 };
        let twist = (taken.inverse() * now).angle_between(Quat::IDENTITY);
        ((twist - TWIST_DEAD) / (TWIST_FULL - TWIST_DEAD)).clamp(0.0, 1.0)
    }
}

/// What the hands do between frames.
#[derive(Default)]
pub struct Hands {
    /// The menu they are in (when it opened).
    session: Option<u32>,
    tension: Tension,
    angle: f32,
    /// The stick has the pin: where the hand was then.
    stick_at: Option<Vec3>,
    shake_in: f32,
    /// A trigger held as the menu came up turns nothing until it is let go.
    armed: bool,
    said: [bool; 2],
}

/// Before the lockpicking menu reads its input.
pub fn lock_hands(
    (vr, state, time): (Res<VrInput>, Res<VrState>, Res<Time<Real>>),
    locks: Query<&RoomAnchor, With<RoomLock>>,
    screen: Option<Res<LockpickScreen>>,
    mut hand: ResMut<HandLock>,
    mut out: MessageWriter<LockpickInput>,
    mut h: Local<Hands>,
) {
    let session = screen.as_ref().and_then(|s| s.0.as_ref());
    let anchor = locks.iter().next().filter(|_| state.tracking);
    let (Some(s), Some(RoomAnchor(keyhole))) = (session, anchor) else {
        hand.set_if_neq(HandLock::default());
        if session.is_none() {
            h.session = None;
        }
        return;
    };
    if h.session != Some(s.opened.to_bits()) {
        *h = Hands { session: Some(s.opened.to_bits()), said: h.said, ..default() };
    }
    let picking = s.help.is_none() && s.leaving.is_none() && s.ended.is_none();
    if !picking {
        hand.set_if_neq(HandLock { on: true, tension: 0.0 });
        h.armed = false;
        return;
    }
    // The left hand and the right stick.
    let free = vr.trigger_l < RELEASE && vr.grip_l < 0.5;
    h.armed |= free;
    let mut tension = if h.armed { h.tension.update(vr.trigger_l, vr.grip_l > 0.5, vr.palm_l.map(|p| p.rotation)) } else { 0.0 };
    let push = vr.turn_stick.x.abs();
    if push > TENSION_STICK {
        tension = tension.max(push.min(1.0));
    }
    hand.set_if_neq(HandLock { on: true, tension });
    if tension > 0.0 && !h.said[1] {
        h.said[1] = true;
        info!("VR: the left hand turns the lock ({tension:.2})");
    }
    // The pin: the stick, or the right hand.
    let right = vr.palm_r.map(|p| p.translation);
    let dt = time.delta_secs();
    if vr.move_stick.x.abs() >= STICK_TAKES {
        h.stick_at = right.or(Some(Vec3::INFINITY));
        let turn = nvf_play::lockpick::stick::pin_turn(vr.move_stick.x, dt);
        out.write(LockpickInput::Turn(turn));
    } else if h.stick_at.zip(right).is_some_and(|(was, now)| !was.is_finite() || now.distance(was) >= HAND_TAKES) {
        h.stick_at = None;
    }
    if let (Some(at), None) = (right.filter(|p| p.distance(keyhole.translation) <= PIN_REACH), h.stick_at) {
        h.angle = pin_angle(keyhole, at, h.angle);
        let turn = h.angle + fnv_game::lockpick::PIN_RANGE / 2.0 - s.game.pin;
        if turn.abs() > 0.05 {
            out.write(LockpickInput::Turn(turn));
        }
        if !h.said[0] {
            h.said[0] = true;
            info!("VR: the right hand holds the pin ({:.0}° from upright)", h.angle);
        }
    } else {
        h.angle = s.game.pin - fnv_game::lockpick::PIN_RANGE / 2.0;
    }
    // What the hands feel.
    h.shake_in -= dt;
    if s.game.torque && h.shake_in <= 0.0 {
        h.shake_in = SHAKE_EVERY;
        if s.game.stopped {
            haptics::both(0.6, SHAKE_MS);
        } else {
            haptics::pulse(haptics::LEFT, 0.15, SHAKE_MS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pin_points_from_the_keyhole_to_the_hand() {
        let k = Transform::from_xyz(0.0, 1.5, -0.55).with_rotation(Quat::from_rotation_y(0.4));
        let at = |x: f32, y: f32| k.translation + k.rotation * Vec3::new(x, y, 0.1);
        assert!((pin_angle(&k, at(0.0, 0.2), 9.0)).abs() < 1e-3, "over it: upright");
        assert!((pin_angle(&k, at(0.2, 0.2), 9.0) - 45.0).abs() < 1e-3, "to the right");
        assert!((pin_angle(&k, at(-0.2, 0.0), 9.0) + 90.0).abs() < 1e-3);
        assert_eq!(pin_angle(&k, at(0.1, -0.3), 9.0), 90.0, "never under it");
        assert_eq!(pin_angle(&k, at(0.01, 0.01), 9.0), 9.0, "on the axis it stays");
    }

    #[test]
    fn the_trigger_turns_fully_and_the_wrist_by_its_twist() {
        let mut t = Tension::default();
        let rest = Quat::from_rotation_y(0.3);
        assert_eq!(t.update(0.0, false, Some(rest)), 0.0);
        assert_eq!(t.update(0.9, false, Some(rest)), 1.0);
        assert_eq!(t.update(0.5, false, Some(rest)), 1.0, "held until it is let go");
        assert_eq!(t.update(0.2, false, Some(rest)), 0.0);
        assert_eq!(t.update(0.0, true, Some(rest)), 0.0, "the grip closes: nothing yet");
        let turned = |a: f32| rest * Quat::from_rotation_z(a);
        assert_eq!(t.update(0.0, true, Some(turned(0.1))), 0.0);
        let half = t.update(0.0, true, Some(turned(-(TWIST_DEAD + TWIST_FULL) / 2.0)));
        assert!((half - 0.5).abs() < 1e-3, "{half}");
        assert_eq!(t.update(0.0, true, Some(turned(1.2))), 1.0);
        assert_eq!(t.update(0.0, false, Some(turned(1.2))), 0.0, "let go");
        assert_eq!(t.update(0.0, true, Some(turned(1.2))), 0.0, "taken anew where it is");
    }
}
