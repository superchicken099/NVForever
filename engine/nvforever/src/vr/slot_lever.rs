//! The slot machine's lever, taken and pulled by a hand, as FNVVR Reborn has it [observed:
//! the user's FNVVR fork, src/d3d9/vr/vr_minigame_space.h `VrSlotLever`]: at the machine (its
//! menu open) a grip closed on the upper part of the lever takes it, and the lever follows
//! the hand's angle about its pivot. Pulled past 0.72 rad it spins (the menu's Spin) and the
//! game's own pull plays out; let go before, it springs back up and bounces a little. A new
//! spin needs the lever back near its rest first; a hand pulled 30 cm off it lets go.
//!
//! The lever is the arm NVForever's slot view drives (slots_view.rs `SlotLever`): upright
//! along its +Z at rest, turning about +X towards the machine's front (-Y). [design: the
//! lever's length is taken as 20 of its model's units; Reborn reads its knob.]

use bevy::prelude::*;

use super::input::VrInput;
use super::{UNITS_PER_METER, VrState};

pub const MAX_ANGLE: f32 = 0.861;
pub const PULL_ANGLE: f32 = 0.72;
pub const RETURN_ANGLE: f32 = 0.2;
pub const REACH: f32 = 0.15;
pub const HOLD_FROM: f32 = 0.35;
pub const BREAK_DISTANCE: f32 = 0.3;
pub const AXIS_DISTANCE: f32 = 0.02;
pub const STIFFNESS: f32 = 140.0;
pub const DAMPING: f32 = 12.0;
pub const BOUNCE: f32 = 0.3;
pub const REST_SPEED: f32 = 0.3;
const LENGTH: f32 = 20.0;
const GRIP_ON: f32 = 0.6;
const GRIP_OFF: f32 = 0.4;

/// The lever between frames.
#[derive(Debug, Clone, Copy)]
pub struct Lever {
    pub angle: f32,
    pub speed: f32,
    pub holder: Option<usize>,
    pub armed: bool,
}

impl Default for Lever {
    fn default() -> Self {
        Self { angle: 0.0, speed: 0.0, holder: None, armed: true }
    }
}

/// The angle of a point of the lever's frame about its pivot, towards the front.
pub fn angle_of(p: Vec3) -> f32 {
    (-p.y).atan2(p.z)
}

/// The lever's point at `along` its length, turned by `angle`.
pub fn turn(along: f32, angle: f32) -> Vec3 {
    Vec3::new(0.0, -angle.sin() * along, angle.cos() * along)
}

impl Lever {
    /// Whether a hand at `p` (lever frame, model units; `reach` in those units) can take it.
    pub fn within(&self, p: Vec3, reach: f32) -> bool {
        let along = p.dot(turn(1.0, self.angle));
        let off = (p - turn(along, self.angle)).length();
        along >= HOLD_FROM * LENGTH && along <= LENGTH + reach && off <= reach
    }

    /// The lever let go: its spring back to rest and the bounce there.
    pub fn spring(&mut self, dt: f32) {
        let acc = -STIFFNESS * self.angle - DAMPING * self.speed;
        self.speed += acc * dt;
        self.angle += self.speed * dt;
        if self.angle <= 0.0 {
            self.angle = 0.0;
            self.speed = -self.speed * BOUNCE;
            if self.speed.abs() < REST_SPEED {
                self.speed = 0.0;
            }
        }
        self.angle = self.angle.min(MAX_ANGLE);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn slot_lever(
    vr: Res<VrInput>,
    state: Res<VrState>,
    lever: Option<ResMut<crate::slots_view::SlotLever>>,
    globals: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    mut out: MessageWriter<nvf_play::slots::SlotsInput>,
    time: Res<Time<Real>>,
    (mut l, mut grips, mut said): (Local<Lever>, Local<[bool; 2]>, Local<[bool; 3]>),
) {
    let Some(mut lever) = lever else { return };
    let dt = time.delta_secs();
    let (Some((arm, rest)), false) = (lever.arm, lever.pulling) else {
        if lever.vr_angle.is_some() {
            lever.vr_angle = None;
        }
        *l = Lever { armed: l.armed || lever.pulling, ..default() };
        return;
    };
    // The lever's frame at rest: its parent's world, then its own place.
    let Some(parent) = parents.get(arm).ok().and_then(|p| globals.get(p.parent()).ok()) else { return };
    let frame = parent.affine() * rest.compute_affine();
    let scale = frame.matrix3.x_axis.length().max(1e-4);
    let to_lever = frame.inverse();
    let reach = REACH * UNITS_PER_METER / scale;
    for i in 0..2 {
        let grip = if i == 0 { vr.grip_l } else { vr.grip_r };
        let was = grips[i];
        grips[i] = if was { grip > GRIP_OFF } else { grip > GRIP_ON };
        let hand = vr.frame(i).filter(|_| state.tracking).map(|p| to_lever.transform_point3(state.to_world(&p).translation));
        match (l.holder, hand) {
            (None, Some(p)) if grips[i] && !was && l.within(p, reach) => {
                l.holder = Some(i);
                if !said[0] {
                    said[0] = true;
                    info!("VR: the {} hand took the slot machine's lever", if i == 0 { "left" } else { "right" });
                }
            }
            (Some(h), Some(p)) if h == i => {
                let along = p.dot(turn(1.0, l.angle)).max(HOLD_FROM * LENGTH);
                let off = (p - turn(along, l.angle)).length();
                if !grips[i] || off > BREAK_DISTANCE * UNITS_PER_METER / scale {
                    l.holder = None;
                } else if Vec2::new(p.y, p.z).length() > AXIS_DISTANCE * UNITS_PER_METER / scale {
                    let a = angle_of(p).clamp(0.0, MAX_ANGLE);
                    l.speed = if dt > 0.0 { (a - l.angle) / dt } else { 0.0 };
                    l.angle = a;
                }
            }
            (Some(h), None) if h == i => l.holder = None,
            _ => {}
        }
    }
    if l.holder.is_none() {
        l.spring(dt);
    }
    if l.angle < RETURN_ANGLE {
        l.armed = true;
    }
    if l.holder.is_some() && l.armed && l.angle >= PULL_ANGLE {
        // Pulled: the menu spins, and the game's own pull plays on from here.
        out.write(nvf_play::slots::SlotsInput::Spin);
        l.armed = false;
        l.holder = None;
        l.angle = 0.0;
        l.speed = 0.0;
        lever.vr_angle = None;
        if !said[1] {
            said[1] = true;
            info!("VR: the slot machine's lever was pulled by hand: it spins");
        }
        return;
    }
    let want = (l.holder.is_some() || l.angle > 0.0).then_some(l.angle);
    if lever.vr_angle != want {
        lever.vr_angle = want;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lever_is_taken_at_its_upper_part_and_follows_the_hand_round_its_pivot() {
        let l = Lever::default();
        assert!(l.within(Vec3::new(0.0, 0.0, 15.0), 5.0));
        assert!(!l.within(Vec3::new(0.0, 0.0, 3.0), 5.0), "near the pivot");
        assert!(!l.within(Vec3::new(0.0, 12.0, 15.0), 5.0), "beside it");
        // Pulled forward and down: the hand towards -Y.
        assert!((angle_of(turn(15.0, 0.5)) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn let_go_it_springs_back_to_rest() {
        let mut l = Lever { angle: 0.6, ..default() };
        for _ in 0..300 {
            l.spring(1.0 / 90.0);
        }
        assert_eq!(l.angle, 0.0);
        assert_eq!(l.speed, 0.0);
    }
}
