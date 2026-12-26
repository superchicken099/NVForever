//! Holding a body: the player's grab (docs/spec-notes/grab.md).
//!
//! One body at a time is held by a point on it ([`Grip`]): a loose object's dynamic body
//! (a placed or dropped reference whose collision is one dynamic body) or one body of a
//! corpse's ragdoll. Before every fixed step ([`PhysWorld::step`]) the held body's
//! velocity is set so that the grip point closes on the target the game gives
//! ([`PhysWorld::set_grip_target`]) at [`HoldParams::stiffness`] of the gap a second,
//! no faster than [`HoldParams::max_speed`], with the step's fall given back and the
//! change of velocity bounded by [`HoldParams::max_force`] over the body's mass; its spin
//! dies away by [`HoldParams::spin_kept`] a second. It stays a dynamic body throughout,
//! so walls and floors stop it and it pushes other loose objects [hypothesis: the
//! original holds the object with a spring (its settings `fZKeySpringElasticity`,
//! `fZKeySpringDamping`, `fZKeyMaxForce`); the velocity form here is an engineering
//! choice that needs no tuning per mass].
//!
//! The grip names its body by the reference and the body's index, not by a rapier
//! handle: a ragdoll held at rest is built anew when it is roused, and a reference's
//! collision can be rebuilt; a grip whose body is gone is dropped at the next step
//! ([`PhysWorld::holding`] then answers `None`).

use crate::convert::{arr3, vec3};
use crate::world::PhysWorld;
use rapier3d::prelude::*;

/// What a grip holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GripOn {
    /// A reference's dynamic body (loose clutter, a dropped item).
    Ref(u32),
    /// A body of the ragdoll of the actor with this reference (a corpse).
    Ragdoll(u32),
}

impl GripOn {
    pub fn form_id(self) -> u32 {
        match self {
            GripOn::Ref(id) | GripOn::Ragdoll(id) => id,
        }
    }

    /// The query key of what it names: a reference's colliders, or the actor's (a
    /// ragdoll's bodies are the actor's, [`crate::Owner::Actor`]), for a [`crate::Filter`]
    /// that passes the held body (#6943).
    pub fn key(self) -> crate::Key {
        match self {
            GripOn::Ref(id) => crate::Key::Ref(id),
            GripOn::Ragdoll(id) => crate::Key::Actor(id),
        }
    }
}

/// How a held body follows its target. Every value is [hypothesis] (grab.md §3).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct HoldParams {
    /// Share of the gap between the grip point and the target closed a second (1/s).
    pub stiffness: f32,
    /// Fastest the held body is moved, game units a second.
    pub max_speed: f32,
    /// Largest force the hold applies, mass (kg) × game units / s²: the change of
    /// velocity in a step is at most this ÷ mass × the step.
    pub max_force: f32,
    /// Share of the held body's spin kept after a second.
    pub spin_kept: f32,
}

impl Default for HoldParams {
    fn default() -> Self {
        HoldParams { stiffness: 12.0, max_speed: 700.0, max_force: 100_000.0, spin_kept: 0.05 }
    }
}

/// A held body.
#[derive(Debug, Clone, PartialEq)]
pub struct Grip {
    pub on: GripOn,
    /// The body's index among the reference's or the ragdoll's bodies.
    pub body: usize,
    /// The grip point in the body's frame, metres (rapier's unit).
    local: [f32; 3],
    /// The body's mass (kg, as the model stores it).
    pub mass: f32,
    /// Where the grip point is wanted, game units.
    pub target: [f32; 3],
    pub params: HoldParams,
}

impl PhysWorld {
    /// The body `on` would be held by at `at` (game units): the reference's dynamic body
    /// nearest to it, or the ragdoll body nearest to it; its index and handle.
    fn grip_body(&self, on: GripOn, at: [f32; 3]) -> Option<(usize, RigidBodyHandle)> {
        let p = vec3(at) * self.k;
        let handles: Vec<Option<RigidBodyHandle>> = match on {
            GripOn::Ref(id) => self.refs.get(&id)?.iter().map(|&b| Some(b)).collect(),
            GripOn::Ragdoll(id) => self.ragdolls.get(&id)?.bodies.clone(),
        };
        handles
            .iter()
            .enumerate()
            .filter_map(|(i, b)| {
                let b = (*b)?;
                let body = self.w.bodies.get(b).filter(|x| x.is_dynamic() || matches!(on, GripOn::Ragdoll(_)))?;
                Some((i, b, (body.center_of_mass() - p).length_squared()))
            })
            .min_by(|x, y| x.2.total_cmp(&y.2))
            .map(|(i, b, _)| (i, b))
    }

    /// The body at index `body` of what `on` names, now.
    pub(crate) fn grip_handle(&self, on: GripOn, body: usize) -> Option<RigidBodyHandle> {
        match on {
            GripOn::Ref(id) => self.refs.get(&id)?.get(body).copied(),
            GripOn::Ragdoll(id) => *self.ragdolls.get(&id)?.bodies.get(body)?,
        }
    }

    /// The centre of mass (game units) of the body a grab of `on` at `at` would hold: where a
    /// thing pulled into a hand is held. Its origin may lie at its edge, as a bottle's does at
    /// its foot.
    pub fn grip_centre(&self, on: GripOn, at: [f32; 3]) -> Option<[f32; 3]> {
        let (_, b) = self.grip_body(on, at)?;
        Some(arr3(self.w.bodies.get(b)?.center_of_mass() / self.k))
    }

    /// The mass (kg) of the body a grab of `on` at `at` would hold, `None` when there is
    /// nothing to hold (no dynamic body, no ragdoll). A ragdoll held at rest answers with
    /// its fixed bodies' stored mass.
    pub fn grip_mass(&self, on: GripOn, at: [f32; 3]) -> Option<f32> {
        let (i, b) = self.grip_body(on, at)?;
        let m = self.w.bodies.get(b)?.mass();
        if m.is_finite() && m > 0.0 {
            return Some(m);
        }
        // A ragdoll at rest has fixed bodies: the mass stored for the body.
        match on {
            GripOn::Ragdoll(id) => self.ragdolls.get(&id)?.data.bodies.get(i).map(|d| d.object.mass),
            GripOn::Ref(_) => None,
        }
    }

    /// Hold `on` by the point `at` (game units, on or in its body), replacing any grip.
    /// A ragdoll held at rest moves again. Returns the held body's mass, `None` when there
    /// is nothing to hold.
    pub fn grab(&mut self, on: GripOn, at: [f32; 3], params: HoldParams) -> Option<f32> {
        self.grip = None;
        if let GripOn::Ragdoll(id) = on {
            self.rouse_ragdoll(id);
        }
        let (i, b) = self.grip_body(on, at)?;
        let body = self.w.bodies.get_mut(b)?;
        let m = body.mass();
        if !(m.is_finite() && m > 0.0) {
            return None;
        }
        let pose = *body.position();
        let local = pose.rotation.inverse() * (vec3(at) * self.k - pose.translation);
        body.wake_up(true);
        // A query before the next step must not lose the wake-up (`update_queries`).
        self.struck.push(b);
        self.grip = Some(Grip { on, body: i, local: arr3(local), mass: m, target: at, params });
        Some(m)
    }

    /// Where the held body's grip point is wanted now (game units).
    pub fn set_grip_target(&mut self, target: [f32; 3]) {
        if let Some(g) = self.grip.as_mut() {
            g.target = target;
        }
    }

    /// The grip, while a body is held and still there.
    pub fn holding(&self) -> Option<&Grip> {
        let g = self.grip.as_ref()?;
        self.grip_handle(g.on, g.body)?;
        Some(g)
    }

    /// The query key of what is held while a grip is set, whether or not its body is
    /// still there: the player's own shots and crosshair pass it (#6943).
    pub fn held_key(&self) -> Option<crate::Key> {
        self.grip.as_ref().map(|g| g.on.key())
    }

    /// The held body's grip point now (game units).
    pub fn grip_point(&self) -> Option<[f32; 3]> {
        let g = self.grip.as_ref()?;
        let body = self.w.bodies.get(self.grip_handle(g.on, g.body)?)?;
        let pose = body.position();
        Some(arr3((pose.rotation * vec3(g.local) + pose.translation) / self.k))
    }

    /// The held body's velocity now (game units a second).
    pub fn grip_velocity(&self) -> Option<[f32; 3]> {
        let g = self.grip.as_ref()?;
        let body = self.w.bodies.get(self.grip_handle(g.on, g.body)?)?;
        Some(arr3(body.linvel() / self.k))
    }

    /// Let go of the held body; with `throw`, its velocity becomes that (game units a
    /// second). Returns the grip that was let go.
    pub fn release_grip(&mut self, throw: Option<[f32; 3]>) -> Option<Grip> {
        let g = self.grip.take()?;
        if let Some(b) = self.grip_handle(g.on, g.body) {
            if let Some(body) = self.w.bodies.get_mut(b) {
                if let Some(v) = throw {
                    body.set_linvel(vec3(v) * self.k, true);
                }
                body.wake_up(true);
                self.struck.push(b);
            }
        }
        Some(g)
    }

    /// Set the held body's velocity for the next step (see the module notes). A grip
    /// whose body is gone is dropped.
    pub(crate) fn drive_grip(&mut self) {
        let Some(g) = self.grip.clone() else { return };
        let Some(b) = self.grip_handle(g.on, g.body) else {
            self.grip = None;
            return;
        };
        let (k, dt) = (self.k, self.params.dt);
        let up = -self.w.gravity * dt;
        let Some(body) = self.w.bodies.get_mut(b) else {
            self.grip = None;
            return;
        };
        if !body.is_dynamic() {
            return;
        }
        let pose = *body.position();
        let at = pose.rotation * vec3(g.local) + pose.translation;
        let gap = vec3(g.target) * k - at;
        let p = g.params;
        let want = (gap * p.stiffness).clamp_length_max(p.max_speed * k);
        let now = body.linvel();
        let max_dv = p.max_force / g.mass.max(1e-3) * dt * k;
        let v = now + (want - now).clamp_length_max(max_dv) + up;
        body.set_linvel(v, true);
        let spin = body.angvel() * p.spin_kept.clamp(0.0, 1.0).powf(dt);
        body.set_angvel(spin, true);
    }
}

/// The colliders of bodies a VR hand holds, or held a moment ago, with their own groups
/// ([`PhysWorld::hand_grab`]): `crate::character` leaves them out of the characters' way.
/// By handle, not by a group: a collider of the default groups is a member of every group.
pub(crate) type HandHeldColliders = std::collections::HashMap<ColliderHandle, (InteractionGroups, InteractionGroups)>;

/// Whether collider `c` belongs to a body a VR hand holds, or held a moment ago.
pub(crate) fn held_by_hand(held: &HandHeldColliders, c: ColliderHandle) -> bool {
    !held.is_empty() && held.contains_key(&c)
}

/// A body held by a VR hand (Reborn's hand springs, `vr_physics_grab.h`): its point is
/// pulled to where it belongs in the hand, and with one hand on it, it turns towards the
/// rotation it had in the hand.
#[derive(Debug, Clone, PartialEq)]
pub struct HandGrip {
    pub grip: Grip,
    /// The body's wanted rotation (x, y, z, w; game space), none to leave its turn to the
    /// hands' points.
    pub turn: Option<[f32; 4]>,
    /// Largest acceleration the hand gives it, game units / s² (Reborn's
    /// `vrGrabMaxAcceleration`).
    pub max_accel: f32,
    /// Largest angular acceleration, radians / s² (Reborn's `MaxTurnAcceleration`, 300 for
    /// a body of up to 10 kg).
    pub max_turn: f32,
}

/// The heaviest body a hand moves as fast as the game's grab moves any body, kg (Reborn's
/// `VrGrabLightMass`).
pub const HAND_LIGHT_MASS: f32 = 10.0;
/// The game's grab's acceleration, game units / s², the most a hand gives [hypothesis:
/// [`HoldParams::max_force`] over a body of [`HAND_LIGHT_MASS`]].
pub const HAND_FULL_ACCEL: f32 = 10_000.0;
/// Reborn's `MaxTurnAcceleration`, radians / s².
pub const HAND_MAX_TURN: f32 = 300.0;

/// Reborn's `vrGrabMaxAcceleration`: a hand pushes with a fixed force, enough for the game's
/// acceleration up to [`HAND_LIGHT_MASS`], shared by the hands on one body, never below
/// 1.5 g so a lifted body does not slip out of the hand.
pub fn hand_max_accel(mass: f32, hands: u32, full: f32, gravity: f32) -> f32 {
    let minimum = (1.5 * gravity).min(full);
    if mass.is_nan() || mass <= 0.0 {
        return full;
    }
    (full * hands as f32 * HAND_LIGHT_MASS / mass).min(full).max(minimum)
}

impl PhysWorld {
    /// The rapier handles of the bodies the hands hold.
    pub(crate) fn hand_handles(&self) -> [Option<RigidBodyHandle>; 2] {
        std::array::from_fn(|i| self.hand_grips[i].as_ref().and_then(|g| self.grip_handle(g.grip.on, g.grip.body)))
    }

    /// Hold `on` by the point `at` (game units) with VR hand `hand` (0 left, 1 right),
    /// replacing what that hand held. Its colliders stop meeting the characters (Reborn
    /// gives the body the player's collision group). Returns the body's mass and its
    /// rotation now (x, y, z, w), `None` when there is nothing to hold.
    pub fn hand_grab(&mut self, hand: usize, on: GripOn, at: [f32; 3], params: HoldParams) -> Option<(f32, [f32; 4])> {
        self.release_hand(hand, false);
        if let GripOn::Ragdoll(id) = on {
            self.rouse_ragdoll(id);
        }
        let (i, b) = self.grip_body(on, at)?;
        let body = self.w.bodies.get_mut(b)?;
        let m = body.mass();
        if !(m.is_finite() && m > 0.0) {
            return None;
        }
        let pose = *body.position();
        let local = pose.rotation.inverse() * (vec3(at) * self.k - pose.translation);
        body.wake_up(true);
        let colliders = body.colliders().to_vec();
        for c in colliders {
            if let Some(co) = self.w.colliders.get_mut(c) {
                let g = co.collision_groups();
                // Held again before its groups came back: its own groups are the saved ones.
                let (g, s) = *self.hand_groups.entry(c).or_insert((g, co.solver_groups()));
                let held = InteractionGroups::new(g.memberships, g.filter.difference(crate::character::CHARACTER_SOLVER), InteractionTestMode::And);
                let held_solver = InteractionGroups::new(s.memberships, s.filter.difference(crate::character::CHARACTER_SOLVER), InteractionTestMode::And);
                co.set_collision_groups(held);
                co.set_solver_groups(held_solver);
            }
        }
        self.struck.push(b);
        let max_accel = hand_max_accel(m, 1, HAND_FULL_ACCEL, self.params.gravity);
        let max_turn = HAND_MAX_TURN * (HAND_LIGHT_MASS / m).min(1.0);
        let r = pose.rotation;
        self.hand_grips[hand] = Some(HandGrip { grip: Grip { on, body: i, local: arr3(local), mass: m, target: at, params }, turn: Some([r.x, r.y, r.z, r.w]), max_accel, max_turn });
        Some((m, [r.x, r.y, r.z, r.w]))
    }

    /// Where the hand's held point is wanted (game units) and the body's wanted rotation.
    pub fn set_hand_target(&mut self, hand: usize, target: [f32; 3], turn: Option<[f32; 4]>) {
        if let Some(g) = self.hand_grips[hand].as_mut() {
            g.grip.target = target;
            g.turn = turn;
        }
    }

    /// What the hand holds, while its body is still there.
    pub fn hand_holding(&self, hand: usize) -> Option<&HandGrip> {
        let g = self.hand_grips[hand].as_ref()?;
        self.grip_handle(g.grip.on, g.grip.body)?;
        Some(g)
    }

    /// The hand's held point now (game units).
    pub fn hand_grip_point(&self, hand: usize) -> Option<[f32; 3]> {
        let g = self.hand_grips[hand].as_ref()?;
        let body = self.w.bodies.get(self.grip_handle(g.grip.on, g.grip.body)?)?;
        let pose = body.position();
        Some(arr3((pose.rotation * vec3(g.grip.local) + pose.translation) / self.k))
    }

    /// The rotation (x, y, z, w) and centre of mass (game units) of the body the hand holds.
    pub fn hand_body_pose(&self, hand: usize) -> Option<([f32; 4], [f32; 3])> {
        let g = self.hand_grips[hand].as_ref()?;
        let body = self.w.bodies.get(self.grip_handle(g.grip.on, g.grip.body)?)?;
        let r = body.position().rotation;
        Some(([r.x, r.y, r.z, r.w], arr3(body.center_of_mass() / self.k)))
    }

    /// Whether both hands hold the same body.
    pub fn hands_share_body(&self) -> bool {
        let [a, b] = self.hand_handles();
        a.is_some() && a == b
    }

    /// The hand lets go. The body keeps the velocity the hand gave it (a throw is the hand's
    /// own motion, as Reborn's); with `restore_now` its colliders meet the characters again
    /// at once, else once it is clear of them ([`PhysWorld::restore_hand_groups`]).
    pub fn release_hand(&mut self, hand: usize, restore_now: bool) -> Option<HandGrip> {
        let g = self.hand_grips[hand].take()?;
        let other = self.hand_handles()[1 - hand];
        if let Some(b) = self.grip_handle(g.grip.on, g.grip.body) {
            if let Some(body) = self.w.bodies.get_mut(b) {
                body.wake_up(true);
            }
            self.struck.push(b);
            if Some(b) != other {
                self.hand_released.push((b, 0.0));
            }
        }
        if restore_now {
            self.restore_hand_groups(None, 0.0);
        }
        Some(g)
    }

    /// The colliders of bodies let go of meet the characters again once the body's centre
    /// is `clear` game units from `player` across the ground (Reborn's `ClearDistance`, 0.6 m),
    /// or 5 s after it was let go; with no player, at once.
    pub fn restore_hand_groups(&mut self, player: Option<[f32; 3]>, dt: f32) {
        if self.hand_released.is_empty() {
            return;
        }
        let held = self.hand_handles();
        let k = self.k;
        let clear = 0.6 * self.params.units_per_metre;
        let mut done = Vec::new();
        for (b, t) in self.hand_released.iter_mut() {
            *t += dt;
            if held.contains(&Some(*b)) {
                done.push(*b);
                continue;
            }
            let Some(body) = self.w.bodies.get(*b) else {
                done.push(*b);
                continue;
            };
            let c = body.center_of_mass() / k;
            let far = player.is_none_or(|p| (c.x - p[0]).powi(2) + (c.y - p[1]).powi(2) >= clear * clear);
            if far || *t >= 5.0 {
                done.push(*b);
            }
        }
        for b in done {
            self.hand_released.retain(|(x, _)| *x != b);
            if held.contains(&Some(b)) {
                continue;
            }
            let Some(body) = self.w.bodies.get(b) else { continue };
            for c in body.colliders().to_vec() {
                if let (Some((g, s)), Some(co)) = (self.hand_groups.remove(&c), self.w.colliders.get_mut(c)) {
                    co.set_collision_groups(g);
                    co.set_solver_groups(s);
                }
            }
        }
    }

    /// Set the velocities of the bodies the hands hold for the next step: each held point
    /// closes on its target as the grab's ([`PhysWorld::drive_grip`]), its velocity change
    /// bounded by the hand's acceleration; a body held by one hand turns towards its wanted
    /// rotation, one held by both is turned by the two points (Reborn's `vrGrabTurnStep`).
    pub(crate) fn drive_hand_grips(&mut self) {
        let handles = self.hand_handles();
        for i in 0..2 {
            if self.hand_grips[i].is_some() && handles[i].is_none() {
                self.hand_grips[i] = None;
            }
        }
        let shared = handles[0].is_some() && handles[0] == handles[1];
        let (k, dt) = (self.k, self.params.dt);
        let up = -self.w.gravity * dt;
        let mut done: Vec<RigidBodyHandle> = Vec::new();
        for i in 0..2 {
            let (Some(g), Some(b)) = (self.hand_grips[i].clone(), handles[i]) else { continue };
            if done.contains(&b) {
                continue;
            }
            done.push(b);
            let other = if shared { self.hand_grips[1 - i].clone() } else { None };
            let Some(body) = self.w.bodies.get_mut(b) else { continue };
            if !body.is_dynamic() {
                continue;
            }
            let pose = *body.position();
            let com = body.center_of_mass();
            let grips: Vec<&HandGrip> = std::iter::once(&g).chain(other.as_ref()).collect();
            let n = grips.len() as f32;
            let mut want = Vector::ZERO;
            let mut torque = Vector::ZERO;
            let mut arms = 0.0;
            for h in &grips {
                let at = pose.rotation * vec3(h.grip.local) + pose.translation;
                let gap = vec3(h.grip.target) * k - at;
                want += gap * h.grip.params.stiffness;
                let r = at - com;
                torque += r.cross(gap * h.grip.params.stiffness);
                arms += r.length_squared();
            }
            want = (want / n).clamp_length_max(g.grip.params.max_speed * k);
            let hands = grips.len() as u32;
            let accel = hand_max_accel(g.grip.mass, hands, HAND_FULL_ACCEL, self.params.gravity);
            let now = body.linvel();
            let v = now + (want - now).clamp_length_max(accel * dt * k) + up;
            body.set_linvel(v, true);
            let spin = body.angvel();
            let max_turn = HAND_MAX_TURN * (hands as f32 * HAND_LIGHT_MASS / g.grip.mass.max(1e-3)).min(1.0);
            let want_spin = if shared {
                if arms > 1e-8 { torque / arms } else { Vector::ZERO }
            } else if let Some([x, y, z, w]) = g.turn {
                let goal = Rotation::from_xyzw(x, y, z, w).normalize();
                let mut d = goal * pose.rotation.inverse();
                if d.w < 0.0 {
                    d = -d;
                }
                d.to_scaled_axis() * g.grip.params.stiffness
            } else {
                spin * g.grip.params.spin_kept.clamp(0.0, 1.0).powf(dt)
            };
            let w = spin + (want_spin - spin).clamp_length_max(max_turn * dt);
            body.set_angvel(w, true);
        }
    }
}

#[cfg(test)]
mod hand_tests {
    use super::*;

    #[test]
    fn a_hand_moves_light_bodies_at_the_game_s_pace_and_heavy_ones_slower() {
        let g = 9.81 * 70.0;
        assert_eq!(hand_max_accel(5.0, 1, HAND_FULL_ACCEL, g), HAND_FULL_ACCEL);
        assert!((hand_max_accel(20.0, 1, HAND_FULL_ACCEL, g) - HAND_FULL_ACCEL / 2.0).abs() < 1e-3);
        assert!((hand_max_accel(20.0, 2, HAND_FULL_ACCEL, g) - HAND_FULL_ACCEL).abs() < 1e-3, "two hands share the load");
        assert!((hand_max_accel(10_000.0, 1, HAND_FULL_ACCEL, g) - 1.5 * g).abs() < 1e-3, "never below 1.5 g");
    }
}
