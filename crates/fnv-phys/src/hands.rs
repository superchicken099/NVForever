//! The VR hands' pushers: a free hand pushes loose objects, as FNVVR Reborn's hand bodies do
//! [observed: the fork owner's FNVVR fork, README "Hold and throw objects, push them";
//! vr_physics_grab.h "A free hand pushes objects with a keyframed sphere (VrHandBodies)";
//! vr_grab.h `vrHandBodyStep`, a body moved to the hand each step].
//!
//! Each hand is a kinematic ball ([`HAND_RADIUS`]) moved to where the game says the hand is
//! ([`PhysWorld::set_hand_pusher`]); rapier's kinematic body shoves the dynamic bodies it
//! meets. It is in the characters' group, so the heavy bodies a walking character does not
//! shove (over `character::PUSH_MAX_MASS`, `PhysWorld::heavy_unpushed`) are not shoved by a
//! hand either [design: Reborn bounds the hand's force (`vrGrabMaxAcceleration`); a kinematic
//! body has no bound, so the heavy ones are left out instead]. Fixed and kinematic bodies
//! (walls, actors, the player) take no contact from it. Its collider carries [`HAND_DATA`],
//! which no owner decodes to: no query sees it (`Filter::accepts`), nor the character
//! controller (`character::solid_for`), so the hand's own rays and the player's steps pass
//! it.

use crate::convert::vec3;
use crate::world::{DirtyBy, PhysWorld};
use rapier3d::prelude::*;

/// The pusher's radius, metres: about a closed hand [design].
pub const HAND_RADIUS: f32 = 0.04;

/// The user data of a hand's collider: kind 9, which `Owner::decode` does not know.
pub(crate) const HAND_DATA: u128 = 9;

/// Whether a collider is a hand's pusher.
pub(crate) fn is_hand(c: &Collider) -> bool {
    c.user_data == HAND_DATA
}

impl PhysWorld {
    /// Put hand `hand` (0 left, 1 right)'s pusher at `at` (game units) for the next step,
    /// moving it there over the step so that it shoves what is on the way; `None` takes
    /// it away (a hand that holds, is not tracked, or the player not playing).
    pub fn set_hand_pusher(&mut self, hand: usize, at: Option<[f32; 3]>) {
        let Some(slot) = self.hand_pushers.get(hand).copied() else { return };
        let k = self.k;
        match (slot, at) {
            (Some(b), Some(p)) => {
                if let Some(body) = self.w.bodies.get_mut(b) {
                    body.set_next_kinematic_translation(vec3(p) * k);
                }
            }
            (None, Some(p)) => {
                let body = self.insert_body(RigidBodyBuilder::kinematic_position_based().translation(vec3(p) * k).user_data(HAND_DATA));
                let groups = InteractionGroups::new(crate::character::CHARACTER_SOLVER, Group::ALL, InteractionTestMode::And);
                let co = ColliderBuilder::ball(HAND_RADIUS).user_data(HAND_DATA).collision_groups(groups).solver_groups(groups);
                self.w.insert_collider(co, Some(body));
                self.hand_pushers[hand] = Some(body);
                self.mark_dirty(DirtyBy::Bodies);
            }
            (Some(b), None) => {
                self.remove_body(b);
                self.hand_pushers[hand] = None;
                self.mark_dirty(DirtyBy::Bodies);
            }
            (None, None) => {}
        }
    }

    /// Where hand `hand`'s pusher is (game units), while it has one.
    pub fn hand_pusher(&self, hand: usize) -> Option<[f32; 3]> {
        let b = self.hand_pushers.get(hand).copied().flatten()?;
        let t = self.w.bodies.get(b)?.translation() / self.k;
        Some([t.x, t.y, t.z])
    }
}
