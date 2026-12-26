//! A living actor's limb held in the hand, as FNVVR Reborn holds one [observed: the fork owner's
//! FNVVR fork, README "grab a living NPC's arm or head and it follows your hand";
//! src/d3d9/vr/vr_living_grab.h]: the grip pressed with the hand on a living actor takes the
//! part it touches; while the grip is held that part of the actor's body follows the hand,
//! the limb it hangs from going with it, and the rest of the body keeps its animation. Let
//! go, the limb eases back into the animation.
//!
//! The actor gets the powered rig the code mods' physical rig builds (codemod_rig.rs: its
//! ragdoll on the living hit layer, every body following its bone), held by the engine
//! (`Phase4aBridge::hold_engine_rig`). The touched body goes limp with what it hangs from, up
//! to the first body other limbs hang from too: that one keeps its animation, so the rest of
//! the actor keeps its pose (Reborn's `vrLimbLoosen` leaves it half its drive [design: here
//! all of it]; limp, the chest folded over backwards by an arm held [observed: rig
//! 2026-12-23]). The touched body is pulled to where the hand holds it each frame (its velocity set
//! towards that place over [`PULL_TIME`]), as Reborn's stiffer spring on the held body with
//! the limb's drive weights lowered. The actor's root body stays animated, so the actor is
//! never knocked down by it. What the hands do to the actor beyond the limb (its temper,
//! complaints, dragging, yanks, shoves, the action points) is vr/manhandle.rs, from the holds
//! this module shares ([`Hold::holding`]).


use bevy::prelude::*;
use fnv_phys::{layers, Filter, Owner};
use nvf_play::codemod_p4a::fnv_codemod::phase4a::{BodyMode, RigCommand};
use nvf_play::codemod_p4a::{MotionFrame, Phase4aBridge};
use nvf_play::phys::PhysState;

use super::input::VrInput;
use super::{UNITS_PER_METER, VrState};

/// How far ahead of the palm the hand finds a limb, metres (from 5 cm behind it).
pub const REACH: f32 = 0.20;
/// The grip presses past the first and lets go under the second.
const GRIP_ON: f32 = 0.6;
const GRIP_OFF: f32 = 0.4;
/// Seconds over which the held body is pulled to the hand.
pub const PULL_TIME: f32 = 0.08;
/// The fastest the pull moves it, game units a second.
const PULL_MOST: f32 = 900.0;
/// How far the held body gets from where the hand would have it before the actor has pulled
/// free, metres (Reborn's `PullFreeStretch`): the player walked off from one the grip cannot
/// drag, or it walked off itself. One the grip keeps in place follows from further
/// (`MaxStretch`, 96 game units).
const PULL_FREE: f32 = 0.6;
const PULL_FREE_KEPT: f32 = 96.0 / UNITS_PER_METER;

/// Whether a body held `gap` game units from its place in the hand is lost to it.
pub fn pulled_free(gap: f32, kept: bool) -> bool {
    gap > UNITS_PER_METER * if kept { PULL_FREE_KEPT } else { PULL_FREE }
}
/// Seconds the rig is kept after the limb is let go: its ease back into the animation.
const KEEP_AFTER: f32 = 0.5;
/// Seconds to wait for the rig to be built.
const WAIT_MOST: f32 = 1.0;
const MOD_ID: &str = "vr-hands";

#[derive(Debug, Clone, Default)]
enum Hand {
    #[default]
    Free,
    /// The rig is being built for `actor`; the hand touched it at `point` (game space).
    Waiting { actor: u32, point: [f32; 3], since: f32 },
    /// Holding `body`, the limb's `limp` bodies; the body sits at `offset` in the hand's frame.
    Holding { actor: u32, body: u16, limp: Vec<u16>, offset: Vec3 },
}

impl Hand {
    fn actor(&self) -> Option<u32> {
        match self {
            Hand::Free => None,
            Hand::Waiting { actor, .. } | Hand::Holding { actor, .. } => Some(*actor),
        }
    }
}

#[derive(Resource, Default)]
pub struct Hold {
    hands: [Hand; 2],
    grip: [bool; 2],
    /// Rigs let go of, kept until their time is up.
    leaving: Vec<(u32, f32)>,
    said: [bool; 3],
    /// Per hand, the actor its limb is held of and how far the hand has taken the held body
    /// from where it is (game units), this frame.
    pub gaps: [Option<(u32, Vec3)>; 2],
    /// Where that hand would have the held body (game space).
    pub targets: [Vec3; 2],
    /// Per hand, the grip is strong enough to keep the actor in place (vr/manhandle.rs).
    pub kept: [bool; 2],
    /// Per hand, an actor let go of this frame.
    pub let_go: [Option<u32>; 2],
    force_off: [bool; 2],
}

impl Hold {
    /// The actor whose limb a hand holds.
    pub fn holding(&self, hand: usize) -> Option<u32> {
        match self.hands[hand] {
            Hand::Holding { actor, .. } => Some(actor),
            _ => None,
        }
    }

    /// Lets go of a hand's actor (a yank knocked it down, the actor broke free): the limb
    /// eases back as when the grip is let go.
    pub fn release(&mut self, hand: usize) {
        self.force_off[hand] = true;
    }
}

/// The body nearest `point` among `bodies` (game space), not the root (the body with no
/// parent); with the limb that goes with it: it and what it hangs from, up to the root or a
/// body with other limbs (the chest).
pub fn limb_at(point: Vec3, bodies: &[Option<Vec3>], parents: &[i32]) -> Option<(u16, Vec<u16>)> {
    let (i, _) = bodies
        .iter()
        .enumerate()
        .filter(|(i, b)| b.is_some() && parents.get(*i).is_some_and(|p| *p >= 0))
        .map(|(i, b)| (i, b.unwrap().distance(point)))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let mut limp = vec![i as u16];
    let mut body = parents[i];
    // No further than there are bodies, whatever the parents say.
    while limp.len() < parents.len() && parents.get(body as usize).is_some_and(|p| *p >= 0) && parents.iter().filter(|p| **p == body).count() == 1 {
        limp.push(body as u16);
        body = parents[body as usize];
    }
    Some((i as u16, limp))
}

/// The velocity change that pulls a body at `pos` moving at `vel` to `target` (game units).
pub fn pull(pos: Vec3, vel: Vec3, target: Vec3) -> Vec3 {
    let want = ((target - pos) / PULL_TIME).clamp_length_max(PULL_MOST);
    want - vel
}

#[allow(clippy::too_many_arguments)]
pub fn limb_hold(
    vr: Res<VrInput>,
    state: Res<VrState>,
    (play, paused): (Option<Res<State<nvf_play::PlayState>>>, Option<Res<nvf_play::pause::Paused>>),
    (bridge, frame, phys): (Option<Res<Phase4aBridge>>, Option<ResMut<MotionFrame>>, Option<ResMut<PhysState>>),
    time: Res<Time<Real>>,
    hands: Res<super::hands::VrHands>,
    mut h: ResMut<Hold>,
) {
    let (Some(bridge), Some(mut frame), Some(mut phys)) = (bridge, frame, phys) else { return };
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0);
    let h = &mut *h;
    h.gaps = [None; 2];
    h.let_go = [None; 2];
    for i in 0..2 {
        let grip = if i == 0 { vr.grip_l } else { vr.grip_r };
        let was = h.grip[i];
        h.grip[i] = if was { grip > GRIP_OFF } else { grip > GRIP_ON };
        // Let go by vr/manhandle.rs: held off until the grip is let go and pressed again.
        // Before the press is read: a grip still held is no new press, or the hand took hold
        // again every other frame.
        if h.force_off[i] {
            h.force_off[i] = grip > GRIP_OFF;
            h.grip[i] = false;
        }
        let pressed = h.grip[i] && !was;
        let pose = vr.frame(i).filter(|_| state.tracking && playing);
        let hand_world = pose.map(|p| state.to_world(&p));
        let hand_game = hand_world.map(|w| (Vec3::from(nvf_play::space::to_game(w.translation)), game_rotation(w.rotation)));
        // Let go: the grip, the hand lost, play stopped, or the rig gone (a corpse now).
        let gone = h.hands[i].actor().is_some_and(|a| bridge.rig_layout(a).is_none() && matches!(h.hands[i], Hand::Holding { .. }));
        // Or the hand no longer free for it, or the living not to be held.
        let free = hands.takes(i) && hands.living();
        if h.hands[i].actor().is_some() && (!h.grip[i] || hand_game.is_none() || gone || !free) {
            if let Hand::Holding { actor, mut limp, .. } = std::mem::take(&mut h.hands[i]) {
                h.let_go[i] = Some(actor);
                // What the other hand holds too stays limp.
                if let Hand::Holding { actor: other, limp: theirs, .. } = &h.hands[1 - i] {
                    limp.retain(|b| *other != actor || !theirs.contains(b));
                }
                frame.rig.push((MOD_ID.into(), RigCommand::SetModes { actor, modes: limp.iter().map(|&b| (b, BodyMode::Kinematic)).collect() }));
                info!("VR: the {} hand let go of actor {actor:08X}'s limb", side(i));
                h.leaving.push((actor, now + KEEP_AFTER));
            } else if let Hand::Waiting { actor, .. } = std::mem::take(&mut h.hands[i]) {
                h.leaving.push((actor, now));
            }
            continue;
        }
        let Some((hand_at, hand_rot)) = hand_game else { continue };
        let fwd = hand_world.map_or(Vec3::NEG_Z, |w| w.rotation * Vec3::NEG_Z);
        match h.hands[i].clone() {
            // A fist closing as it lands is a punch, not a grab (vr/hands.rs `may_take`).
            Hand::Free if pressed && free => {
                // The game's forward in game space from the hand's pointing.
                let tip = Vec3::from(nvf_play::space::to_game(hand_world.unwrap().translation + fwd * (REACH * UNITS_PER_METER)));
                let back = hand_at - (tip - hand_at) * (0.05 / REACH);
                let dir = (tip - back).normalize_or_zero();
                // Not the player's own capsule, which the hand starts inside (as the grab).
                let mut filter = phys.player.as_ref().map_or_else(Filter::default, |c| Filter::excluding(c.key()));
                filter.exclude_layers.insert(layers::TRIGGER);
                filter.exclude_layers.insert(layers::NON_COLLIDABLE);
                let Some(hit) = phys.ray(back.to_array(), dir.to_array(), (tip - back).length(), filter) else {
                    info!("VR: the {} hand's grip touched nothing within {REACH} m", side(i));
                    continue;
                };
                // The actor's hit volume, or the capsule that walks it (around the body).
                let living = match hit.owner {
                    Owner::Actor { form_id, layer, .. } if layer != layers::DEAD_BIP => Some(form_id),
                    Owner::Character { id } => Some(id),
                    _ => None,
                };
                match living {
                    Some(form_id) => {
                        bridge.hold_engine_rig(form_id, true);
                        h.leaving.retain(|(a, _)| *a != form_id);
                        h.hands[i] = Hand::Waiting { actor: form_id, point: hit.point, since: 0.0 };
                        info!("VR: the {} hand takes hold of living actor {form_id:08X}", side(i));
                    }
                    None => info!("VR: the {} hand's grip touched {:?}, not a living actor", side(i), hit.owner),
                }
            }
            Hand::Waiting { actor, point, since } => {
                let layout = bridge.rig_layout(actor);
                let nodes = phys.world.ragdoll_nodes(actor);
                match (layout, nodes) {
                    (Some(layout), Some(nodes)) => {
                        let bodies: Vec<Option<Vec3>> = nodes.iter().map(|n| n.as_ref().map(|n| Vec3::from(n.translation))).collect();
                        match limb_at(Vec3::from(point), &bodies, &layout.parents) {
                            Some((body, limp)) => {
                                frame.rig.push((MOD_ID.into(), RigCommand::SetModes { actor, modes: limp.iter().map(|&b| (b, BodyMode::Limp)).collect() }));
                                let at = bodies[body as usize].unwrap_or(Vec3::from(point));
                                let offset = hand_rot.inverse() * (at - hand_at);
                                info!(
                                    "VR: the {} hand holds actor {actor:08X}'s {} ({} limp bodies)",
                                    side(i),
                                    layout.bodies.get(body as usize).map_or("?", |s| s.as_str()),
                                    limp.len()
                                );
                                h.kept[i] = false;
                                h.hands[i] = Hand::Holding { actor, body, limp, offset };
                            }
                            None => h.hands[i] = Hand::Free,
                        }
                    }
                    _ if since + dt > WAIT_MOST => {
                        if !h.said[0] {
                            h.said[0] = true;
                            info!("VR: actor {actor:08X} has no powered rig to hold (no ragdoll for its skeleton?)");
                        }
                        h.leaving.push((actor, now));
                        h.hands[i] = Hand::Free;
                    }
                    _ => h.hands[i] = Hand::Waiting { actor, point, since: since + dt },
                }
            }
            Hand::Holding { actor, body, offset, .. } => {
                let Some(n) = phys.world.ragdoll_nodes(actor).and_then(|n| n.get(body as usize).copied().flatten()) else { continue };
                let mass = bridge.rig_layout(actor).and_then(|l| l.masses.get(body as usize).copied()).filter(|m| *m > 0.0).unwrap_or(5.0);
                let pos = Vec3::from(n.translation);
                if pulled_free(pos.distance(hand_at + hand_rot * offset), h.kept[i]) {
                    info!("VR: actor {actor:08X} pulled free of the {} hand", side(i));
                    h.release(i);
                    continue;
                }
                h.gaps[i] = Some((actor, hand_at + hand_rot * offset - pos));
                h.targets[i] = hand_at + hand_rot * offset;
                let dv = pull(pos, Vec3::from(n.linvel), hand_at + hand_rot * offset);
                frame.rig.push((MOD_ID.into(), RigCommand::Impulse { actor, body, point: n.translation, impulse: (dv * mass).to_array() }));
                if !h.said[1] {
                    h.said[1] = true;
                    info!("VR: the held limb follows the hand ({:.0} units from it)", pos.distance(hand_at + hand_rot * offset));
                }
            }
            _ => {}
        }
    }
    // Rigs let go of and not held again go when their time is up.
    let held: Vec<u32> = h.hands.iter().filter_map(Hand::actor).collect();
    h.leaving.retain(|&(actor, at)| {
        if held.contains(&actor) {
            return false;
        }
        if now >= at {
            bridge.hold_engine_rig(actor, false);
            return false;
        }
        true
    });
}

/// A rotation in Bevy space as the same turn in game space (Z up).
fn game_rotation(r: Quat) -> Quat {
    let g = |v: Vec3| Vec3::from(nvf_play::space::to_game(v)) - Vec3::from(nvf_play::space::to_game(Vec3::ZERO));
    let basis = |v: Vec3| g(r * v);
    // The game's axes as Bevy directions, turned, back in the game's.
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    let to_bevy = |v: Vec3| nvf_play::space::to_bevy(v.to_array()) - nvf_play::space::to_bevy([0.0; 3]);
    Quat::from_mat3(&Mat3::from_cols(basis(to_bevy(x)), basis(to_bevy(y)), basis(to_bevy(z)))).normalize()
}

fn side(i: usize) -> &'static str {
    if i == 0 { "left" } else { "right" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hand_takes_the_nearest_limb_and_the_one_it_hangs_from_never_the_root() {
        // 0 pelvis (root), 1 spine, 2 upper arm, 3 forearm, 4 head.
        let parents = [-1, 0, 1, 2, 1];
        let bodies = [Some(Vec3::ZERO), Some(Vec3::Z * 20.0), Some(Vec3::new(10.0, 0.0, 40.0)), Some(Vec3::new(25.0, 0.0, 40.0)), Some(Vec3::Z * 60.0)];
        let (body, limp) = limb_at(Vec3::new(26.0, 0.0, 41.0), &bodies, &parents).unwrap();
        assert_eq!((body, limp), (3, vec![3, 2]));
        // At the pelvis: the spine, alone (its parent is the root).
        let (body, limp) = limb_at(Vec3::new(0.0, 0.0, 5.0), &bodies, &parents).unwrap();
        assert_eq!((body, limp), (1, vec![1]));
    }

    #[test]
    fn the_limb_ends_at_the_chest_other_limbs_hang_from() {
        // 0 pelvis (root), 1 chest, 2 upper arm, 3 forearm, 4 hand, 5 head.
        let parents = [-1, 0, 1, 2, 3, 1];
        let bodies: Vec<Option<Vec3>> = (0..6).map(|i| Some(Vec3::X * 10.0 * i as f32)).collect();
        assert_eq!(limb_at(Vec3::X * 40.0, &bodies, &parents), Some((4, vec![4, 3, 2])), "a hand takes the whole arm along");
        assert_eq!(limb_at(Vec3::X * 20.0, &bodies, &parents), Some((2, vec![2])), "an upper arm not the chest");
        assert_eq!(limb_at(Vec3::X * 50.0, &bodies, &parents), Some((5, vec![5])));
        assert_eq!(limb_at(Vec3::X * 10.0, &bodies, &parents), Some((1, vec![1])));
    }

    #[test]
    fn an_actor_pulls_free_past_an_arm_s_length_unless_the_grip_keeps_it() {
        let m = UNITS_PER_METER;
        assert!(!pulled_free(0.55 * m, false) && pulled_free(0.65 * m, false));
        assert!(!pulled_free(1.3 * m, true) && pulled_free(1.4 * m, true));
    }

    #[test]
    fn the_pull_reaches_the_hand_over_its_time_and_no_faster_than_its_cap() {
        let dv = pull(Vec3::ZERO, Vec3::ZERO, Vec3::X * 8.0);
        assert!((dv - Vec3::X * 100.0).length() < 1e-3);
        let far = pull(Vec3::ZERO, Vec3::ZERO, Vec3::X * 1000.0);
        assert!((far.length() - PULL_MOST).abs() < 1e-2);
        // Moving already: only the difference.
        assert!(pull(Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 8.0).length() < 1e-3);
    }
}
