//! VR: holding world objects in the hands, as FNVVR Reborn does [observed: the fork owner's FNVVR
//! fork, src/d3d9/vr/vr_physics_grab.h, .cpp `updateHand`, `grab`, `probe`, `aimTarget`,
//! `holdable`, `moveTarget`, `store`; vr_grab.h, .cpp `VrGrabHand`, `vrGrabProbeRays`,
//! `vrGrabPullSpeed`, `vrGrabMaxAcceleration`]:
//!
//! - **Each hand its own**: a press of a free hand's grip holds what the hand touches: the
//!   nearest hit of 14 short rays from a sphere of 10 cm around the hand to its centre (the
//!   six axes and the eight corners), by the point touched, which keeps its place in the
//!   hand and so follows the hand's moves and turns. The hand keeps looking for 0.25 s after
//!   the press, so a touch a moment late still counts; a grip held longer grabs nothing
//!   until pressed again.
//! - **Pulled**: a press that touches nothing pulls the game's activation target, when this
//!   hand's ray named it (`activate::TargetHand`), by its centre of mass into the hand at
//!   4 m/s, slower for bodies over 10 kg (with the square root of the mass ratio, down to
//!   0.35 of it). Not a body: a corpse is taken by the limb the hand touches.
//! - **What**: a loose object's dynamic body no heavier than the game's grab takes
//!   (`fGrabMaxWeightWalking`, `grab::weights`), a corpse's limb (its ragdoll brings the
//!   rest). Not a fixed or keyframed body, nor a living actor (the reaction and drag are
//!   not here: `crate::grab` docs).
//! - **The springs** (`fnv_phys::PhysWorld::hand_grab`): each held point is pulled to where
//!   it belongs in the hand with a fixed force per hand (light bodies as fast as the game's
//!   grab, heavier ones slower, two hands on one body share the load); a body in one hand
//!   turns with the hand, one in both is turned by the two points. It does not meet the
//!   player while held and until it is 0.6 m away from the player after.
//! - **Let go** when the grip opens, the hand stops being free or is lost, the object leaves
//!   the world, or it stays 96 units (the game grab's `MaxStretch`) from the hand. The body
//!   keeps the velocity the hand gave it: a throw is the hand's own swing.
//! - **At the chest**: an item let go of there goes into the inventory by the player's own
//!   activation of it (`activate::ActivateNext`).
//! - **Scripts**: the object's OnGrab and OnRelease run (`grab::tell_scripts`, the first held
//!   one); grabbing someone else's thing is stealing it with the tweak on, as the grab's.
//!
//! Positions are game space; the hands' rotations map the hand's frame (Bevy's controller
//! frame turned into game space) to the world.

use bevy::prelude::*;
use fnv_phys::{layers, Filter, GripOn, HoldParams, Owner};

use crate::phys::PhysState;
use crate::sim::SimState;
use crate::{PlaySet, PlayState};

/// A hand for the grab, as the VR side gives it each frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandInput {
    /// The hand's centre (the palm), game space.
    pub at: [f32; 3],
    /// The hand's rotation (x, y, z, w), game space.
    pub rot: [f32; 4],
    /// The grip is held.
    pub grip: bool,
    /// The hand may hold: not holding the weapon, nor busy with something else.
    pub free: bool,
    /// The hand is at the chest (Reborn's `vrGrabAtChest`).
    pub chest: bool,
}

/// What a hand holds, for the VR side (the fingers, the hand kept on the object).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HandHeld {
    pub on: GripOn,
    /// The held point in the hand's frame (game units).
    pub offset: [f32; 3],
    /// The held point on the body now (game space).
    pub point: [f32; 3],
    /// Still on its way to the hand.
    pub pulled: bool,
    /// Taken this frame.
    pub fresh: bool,
    /// The point touched when taken (game space), for the palm's turn. None for a thing
    /// pulled into the hand: it comes to the hand's centre as the hand is.
    pub touched: Option<[f32; 3]>,
    /// The hand's rotation on the body now (x, y, z, w; game space): where the hand would be
    /// for the body to sit in it as when taken. None while both hands hold it.
    pub on_body: Option<[f32; 4]>,
}

/// The hands' grabs, left and right.
#[derive(Resource, Debug, Default, Clone)]
pub struct HandGrabs {
    pub held: [Option<HandHeld>; 2],
    hands: [GrabHand; 2],
    told: Option<u32>,
    logged: u32,
}

/// Reach of the hand's probe, metres (Reborn's `ProbeRadius`).
pub const PROBE_RADIUS: f32 = 0.10;
/// How long a press keeps looking, seconds (Reborn's `GrabWindow`).
pub const GRAB_WINDOW: f32 = 0.25;
/// A pulled light body's speed, metres a second (Reborn's `PullSpeed`).
pub const PULL_SPEED: f32 = 4.0;
/// The lightest pulled body slowed, kg, and the least share of the speed.
pub const LIGHT_MASS: f32 = 10.0;
pub const MIN_PULL_SCALE: f32 = 0.35;
/// Held this far from the hand, game units, it is let go (Reborn's `MaxStretch`).
pub const MAX_STRETCH: f32 = 96.0;
const UNITS_PER_METRE: f32 = 70.0;

/// What a hand asks for this frame (Reborn's `VrGrabRequest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    None,
    Grab,
    Release,
}

/// One hand's grip (Reborn's `VrGrabHand`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GrabHand {
    holding: bool,
    grip_down: bool,
    pulled: bool,
    window: f32,
    pull_speed: f32,
    /// The held point in the hand's frame.
    pub offset: Vec3,
    /// The body's rotation in the hand's frame when taken.
    body_in_hand: Quat,
}

impl GrabHand {
    /// One frame of the hand: `hand` tracked, its grip, whether it is free.
    pub fn update(&mut self, tracked: bool, grip: bool, free: bool, dt: f32) -> Request {
        let pressed = grip && !self.grip_down;
        self.grip_down = grip;
        if self.holding {
            if !tracked || !grip || !free {
                return Request::Release;
            }
            if self.pulled {
                self.advance_pull(dt);
            }
            return Request::None;
        }
        if !tracked || !grip || !free {
            self.window = 0.0;
            return Request::None;
        }
        if pressed {
            self.window = GRAB_WINDOW;
        }
        if self.window <= 0.0 {
            return Request::None;
        }
        self.window -= dt;
        Request::Grab
    }

    pub fn hold(&mut self, hand: (Vec3, Quat), point: Vec3) {
        self.holding = true;
        self.pulled = false;
        self.window = 0.0;
        self.offset = hand.1.inverse() * (point - hand.0);
    }

    pub fn pull(&mut self, hand: (Vec3, Quat), point: Vec3, speed: f32) {
        self.hold(hand, point);
        self.pulled = true;
        self.pull_speed = speed;
    }

    pub fn let_go(&mut self) {
        self.holding = false;
        self.pulled = false;
        self.window = 0.0;
    }

    pub fn holding(&self) -> bool {
        self.holding
    }

    fn advance_pull(&mut self, dt: f32) {
        let d = self.offset.length();
        let step = self.pull_speed * dt;
        if d <= step {
            self.offset = Vec3::ZERO;
            self.pulled = false;
        } else {
            self.offset *= (d - step) / d;
        }
    }

    /// Where the held point belongs for a hand pose.
    pub fn target(&self, hand: (Vec3, Quat)) -> Vec3 {
        hand.0 + hand.1 * self.offset
    }
}

/// Reborn's `vrGrabPullSpeed`, game units a second.
pub fn pull_speed(mass: f32) -> f32 {
    let full = PULL_SPEED * UNITS_PER_METRE;
    if mass.is_nan() || mass <= LIGHT_MASS {
        return full;
    }
    full * (LIGHT_MASS / mass).sqrt().max(MIN_PULL_SCALE)
}

/// Reborn's `vrGrabProbeRays`: from a sphere around the hand to its centre.
pub fn probe_rays(centre: Vec3, radius: f32) -> [(Vec3, Vec3); 14] {
    const C: f32 = 0.577_350_3;
    const D: [[f32; 3]; 14] = [
        [1.0, 0.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
        [C, C, C],
        [-C, C, C],
        [C, -C, C],
        [-C, -C, C],
        [C, C, -C],
        [-C, C, -C],
        [C, -C, -C],
        [-C, -C, -C],
    ];
    D.map(|d| (centre + Vec3::from_array(d) * radius, centre))
}

pub struct HandGrabPlugin;

impl Plugin for HandGrabPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HandGrabs>()
            .init_resource::<crate::activate::TargetHand>()
            .init_resource::<crate::activate::TargetPoint>()
            .add_systems(Update, hand_grab.in_set(PlaySet::Activation).after(crate::grab::grab).before(crate::activate::activate));
    }
}

/// What a hand touches that it can hold: the nearest hit of the probe (game space).
fn probe(phys: &mut PhysState, centre: Vec3, max_mass: f32) -> Option<(GripOn, Vec3)> {
    let mut best: Option<(f32, GripOn, Vec3)> = None;
    for (from, to) in probe_rays(centre, PROBE_RADIUS * UNITS_PER_METRE) {
        let mut filter = Filter::default();
        filter.exclude_layers.insert(layers::TRIGGER);
        filter.exclude_layers.insert(layers::NON_COLLIDABLE);
        let d = to - from;
        let len = d.length();
        let Some(hit) = phys.ray(from.to_array(), (d / len).to_array(), len, filter) else { continue };
        let point = Vec3::from_array(hit.point);
        let dist = point.distance(centre);
        if best.as_ref().is_some_and(|b| dist >= b.0) {
            continue;
        }
        let Some(on) = holdable(phys, hit.owner, point, max_mass) else { continue };
        best = Some((dist, on, point));
    }
    best.map(|(_, on, p)| (on, p))
}

/// Whether a hit owner can be held there (Reborn's `holdable`).
fn holdable(phys: &PhysState, owner: Owner, at: Vec3, max_mass: f32) -> Option<GripOn> {
    let on = match owner {
        Owner::Ref { form_id, .. } => GripOn::Ref(form_id),
        Owner::Actor { form_id, layer, .. } if layer == layers::DEAD_BIP && phys.world.has_ragdoll(form_id) => GripOn::Ragdoll(form_id),
        _ => return None,
    };
    if phys.world.is_ref_mod_grabbed(on.form_id()) {
        return None;
    }
    let mass = phys.world.grip_mass(on, at.to_array())?;
    (matches!(on, GripOn::Ragdoll(_)) || mass <= max_mass).then_some(on)
}

fn quat(r: [f32; 4]) -> Quat {
    Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize()
}

/// The hands take, hold and let go (see the module notes).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn hand_grab(
    time: Res<Time>,
    state: Res<State<PlayState>>,
    mut grabs: ResMut<HandGrabs>,
    phys: Option<ResMut<PhysState>>,
    mut sim: ResMut<SimState>,
    mut script: Option<ResMut<crate::script::ScriptState>>,
    (aim, target, target_hand, player): (Option<Res<crate::HandAim>>, Res<crate::activate::Target>, Res<crate::activate::TargetHand>, Option<Res<crate::player::Player>>),
    mut next: Option<ResMut<crate::activate::ActivateNext>>,
) {
    let g = &mut *grabs;
    let inputs = aim.as_deref().map_or([None; 2], |a| a.hands);
    let Some(mut phys) = phys else {
        g.held = [None; 2];
        return;
    };
    let dt = time.delta_secs();
    let playing = *state.get() == PlayState::Playing;
    let max_walk = crate::grab::weights(&sim).0;
    for h in g.held.iter_mut().flatten() {
        h.fresh = false;
    }
    for i in 0..2 {
        let input = inputs[i].filter(|_| playing);
        let pose = input.map(|h| (Vec3::from_array(h.at), quat(h.rot)));
        // The object left the world.
        if g.hands[i].holding() && phys.world.hand_holding(i).is_none_or(|h| !sim.present(h.grip.on.form_id())) {
            info!("hand grab: the {} hand lost what it held, which left the world", side(i));
            phys.world.release_hand(i, false);
            g.hands[i].let_go();
            g.held[i] = None;
        }
        let req = g.hands[i].update(input.is_some(), input.is_some_and(|h| h.grip), input.is_some_and(|h| h.free), dt);
        match req {
            Request::Grab => {
                let (Some(p), Some(_)) = (pose, input) else { continue };
                let touched = probe(&mut phys, p.0, max_walk);
                let (on, point, pulled) = match touched {
                    Some((on, point)) => (on, point, false),
                    None => {
                        // The target this hand named, pulled by its centre of mass (its
                        // origin put a bottle's foot in the hand, the bottle above it), not
                        // out of the other hand.
                        let Some(t) = target.0.as_ref().filter(|_| target_hand.0 == Some(i)) else { continue };
                        let on = GripOn::Ref(t.form_id);
                        if g.held[1 - i].is_some_and(|o| o.on == on) {
                            continue;
                        }
                        let Some(centre) = phys.world.grip_centre(on, p.0.to_array()).map(Vec3::from_array) else { continue };
                        if holdable(&phys, Owner::Ref { form_id: t.form_id, object: 0, layer: 0 }, centre, max_walk).is_none() {
                            continue;
                        }
                        (on, centre, true)
                    }
                };
                let params = HoldParams { stiffness: 30.0, max_speed: 1500.0, ..HoldParams::default() };
                let Some((mass, body_rot)) = phys.world.hand_grab(i, on, point.to_array(), params) else { continue };
                let name = crate::grab::name_of(&sim, script.as_deref(), on.form_id());
                crate::grab::steal_if_owned(on, &name, &mut sim, script.as_deref_mut());
                if pulled {
                    g.hands[i].pull(p, point, pull_speed(mass));
                } else {
                    g.hands[i].hold(p, point);
                }
                g.hands[i].body_in_hand = p.1.inverse() * quat(body_rot);
                g.held[i] = Some(HandHeld { on, offset: g.hands[i].offset.to_array(), point: point.to_array(), pulled, fresh: true, touched: (!pulled).then(|| point.to_array()), on_body: None });
                if g.logged < 50 {
                    g.logged += 1;
                    info!(
                        "hand grab: the {} hand {} {name} ({mass:.1} kg), {:.0} cm from the hand's centre{}",
                        side(i),
                        if pulled { "pulls" } else { "holds" },
                        point.distance(p.0) / UNITS_PER_METRE * 100.0,
                        if phys.world.hands_share_body() { ", with the other hand" } else { "" }
                    );
                }
            }
            Request::Release => {
                let held = g.held[i].take();
                g.hands[i].let_go();
                let Some(gr) = phys.world.release_hand(i, false) else { continue };
                let name = crate::grab::name_of(&sim, script.as_deref(), gr.grip.on.form_id());
                // Let go of at the chest: picked up.
                let chest = input.is_some_and(|h| h.chest && h.free && !h.grip);
                if let (true, GripOn::Ref(r)) = (chest, gr.grip.on) {
                    let other = g.held[1 - i].is_some_and(|o| o.on == gr.grip.on);
                    if !other && crate::grab::is_item(&sim, r) {
                        if let Some(n) = next.as_deref_mut() {
                            n.0 = Some(r);
                            info!("hand grab: {name} let go of at the chest by the {} hand: picked up", side(i));
                            continue;
                        }
                    }
                }
                if g.logged < 50 && held.is_some() {
                    g.logged += 1;
                    let v = phys.world.ref_bodies(gr.grip.on.form_id()).first().map_or(0.0, |b| Vec3::from_array(b.linvel).length());
                    info!("hand grab: the {} hand let go of {name}{}", side(i), if v > 140.0 { format!(", thrown at {:.1} m/s", v / UNITS_PER_METRE) } else { String::new() });
                }
            }
            Request::None => {
                let (Some(p), true) = (pose, g.hands[i].holding()) else { continue };
                let want = g.hands[i].target(p);
                let one_hand = !phys.world.hands_share_body();
                let turn = one_hand.then(|| {
                    let r = p.1 * g.hands[i].body_in_hand;
                    [r.x, r.y, r.z, r.w]
                });
                phys.world.set_hand_target(i, want.to_array(), turn);
                let point = phys.world.hand_grip_point(i).map(Vec3::from_array);
                let on_body = phys.world.hand_body_pose(i).filter(|_| one_hand).map(|(r, _)| {
                    let q = quat(r) * g.hands[i].body_in_hand.inverse();
                    [q.x, q.y, q.z, q.w]
                });
                if let Some(h) = g.held[i].as_mut() {
                    h.on_body = on_body;
                    h.offset = g.hands[i].offset.to_array();
                    h.pulled = g.hands[i].pulled;
                    if let Some(pt) = point {
                        h.point = pt.to_array();
                    }
                }
                // Stuck behind something, or pulled free: let go.
                if !g.hands[i].pulled && point.is_some_and(|pt| pt.distance(want) > MAX_STRETCH) {
                    info!("hand grab: the {} hand let go, held too far from the hand", side(i));
                    phys.world.release_hand(i, false);
                    g.hands[i].let_go();
                    g.held[i] = None;
                }
            }
        }
    }
    // Bodies let go of meet the player again once clear of the player.
    let feet = player.as_deref().map(|p| p.feet);
    phys.world.restore_hand_groups(feet, dt);
    // The scripts know the first held object.
    let now = g.held.iter().flatten().next().map(|h| h.on.form_id());
    if now != g.told {
        g.told = now;
        crate::grab::tell_scripts(script.as_deref_mut(), &mut sim, now);
    }
}

fn side(i: usize) -> &'static str {
    if i == 0 { "left" } else { "right" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_looks_for_a_quarter_second_and_a_held_grip_grabs_nothing_after() {
        let mut h = GrabHand::default();
        assert_eq!(h.update(true, true, true, 0.1), Request::Grab);
        assert_eq!(h.update(true, true, true, 0.1), Request::Grab);
        assert_eq!(h.update(true, true, true, 0.1), Request::Grab);
        assert_eq!(h.update(true, true, true, 0.1), Request::None, "the window is spent");
        assert_eq!(h.update(true, false, true, 0.1), Request::None);
        assert_eq!(h.update(true, true, true, 0.1), Request::Grab, "pressed again");
        h.hold((Vec3::ZERO, Quat::IDENTITY), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(h.update(true, true, true, 0.1), Request::None);
        assert_eq!(h.update(true, true, false, 0.1), Request::Release, "no longer free");
    }

    #[test]
    fn a_pulled_point_comes_to_the_hand_s_centre_and_heavy_bodies_come_slower() {
        let mut h = GrabHand::default();
        h.pull((Vec3::ZERO, Quat::IDENTITY), Vec3::new(140.0, 0.0, 0.0), pull_speed(1.0));
        h.update(true, true, true, 0.0);
        h.update(true, true, true, 0.25);
        assert!((h.offset.x - 70.0).abs() < 1e-3, "{}", h.offset);
        h.update(true, true, true, 0.5);
        assert_eq!(h.offset, Vec3::ZERO);
        assert_eq!(pull_speed(40.0), 280.0 * 0.5);
        assert_eq!(pull_speed(10_000.0), 280.0 * MIN_PULL_SCALE);
    }

    #[test]
    fn the_held_point_keeps_its_place_in_the_turning_hand() {
        let mut h = GrabHand::default();
        let hand = (Vec3::new(10.0, 0.0, 0.0), Quat::IDENTITY);
        h.hold(hand, Vec3::new(10.0, 5.0, 0.0));
        let turned = (Vec3::new(10.0, 0.0, 0.0), Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        assert!((h.target(turned) - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn the_probe_comes_in_to_the_centre_from_fourteen_sides() {
        let rays = probe_rays(Vec3::new(1.0, 2.0, 3.0), 7.0);
        assert!(rays.iter().all(|(f, t)| (f.distance(*t) - 7.0).abs() < 1e-4 && *t == Vec3::new(1.0, 2.0, 3.0)));
    }
}
