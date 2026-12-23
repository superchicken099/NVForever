//! VR melee by the hand's blade, as FNVVR Reborn hits [observed: the user's FNVVR fork,
//! src/d3d9/vr/vr_melee_swing.h `VrMeleeSwing`]: each frame the blade of the melee weapon in
//! the hand (or a fist's knuckles) is swept from where it was on the previous frame to where
//! it is now, both taken relative to the player so that only the hand's own motion sweeps
//! (running into an actor or turning does not hit). What it touches while its tip moves at
//! least [`HIT_SPEED`] takes the game's hit as if the swing had reached it, on the limb the
//! blade touched, the blood and the push along the blade's motion (`combat::melee`).
//! Automatic melee weapons (the chainsaw, the thermic lance) keep the game's attack control;
//! each of their blows lands on what the blade touches then, however slowly it moves.
//!
//! [design: Reborn sweeps capsules around the actors' bones; here the blade's lines are cast
//! against the actors' hit volumes and the world, as a shot's rays are, at a few points
//! between the two frames' blades and along the tip's path.]

use fnv_combat::projectile::{ActorId, CombatWorld, WorldHit};
use fnv_combat::vec::{self, V3};

/// The tip moving this fast (m/s) hits (Reborn's `vrMeleeHitSpeed`).
pub const HIT_SPEED: f32 = 2.0;
/// The hands that landed a blow since it was last read (bit 0 the left, bit 1 the right;
/// [`BLOW_POWER`] for a power blow): the headset's controllers vibrate with them.
pub static BLOWS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub const BLOW_POWER: u8 = 4;

/// Seconds before the same blade hits the same actor again.
pub const REHIT: f32 = 0.4;
/// Lines cast between last frame's blade and this frame's.
const STEPS: usize = 6;

/// A hand's blade this frame (game space, relative to the player as described above).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BladeSweep {
    /// Last frame's and this frame's blade: from the hand end to the tip.
    pub from: [V3; 2],
    pub to: [V3; 2],
    /// The tip's speed, m/s.
    pub speed: f32,
    /// A fist's knuckles, not a weapon's blade.
    pub fist: bool,
}

impl BladeSweep {
    /// The direction the tip moved, for the blow's blood and push; none when it stood.
    pub fn motion(&self) -> Option<V3> {
        let d = vec::sub(self.to[1], self.from[1]);
        (vec::len(d) > 1e-4).then(|| vec::normalize(d))
    }
}

fn lerp(a: V3, b: V3, t: f32) -> V3 {
    vec::add(a, vec::scale(vec::sub(b, a), t))
}

/// What the blade touched over the sweep: the first thing on each line cast (the blade at
/// [`STEPS`] points between the two frames, and the tip's path), each actor once, nearest
/// to last frame's blade first, then the world's first hit when no actor was touched.
pub fn blade_touches(world: &impl CombatWorld, s: &BladeSweep, ignore: &[ActorId]) -> (Vec<(ActorId, WorldHit)>, Option<WorldHit>) {
    let mut actors: Vec<(ActorId, WorldHit)> = Vec::new();
    let mut first_world: Option<WorldHit> = None;
    let mut look = |h: Option<WorldHit>| {
        let Some(h) = h else { return };
        match h.actor {
            Some(a) if !actors.iter().any(|(b, _)| *b == a) => actors.push((a, h)),
            Some(_) => {}
            None => {
                if first_world.is_none() {
                    first_world = Some(h);
                }
            }
        }
    };
    for k in 0..=STEPS {
        let t = k as f32 / STEPS as f32;
        look(world.ray(lerp(s.from[0], s.to[0], t), lerp(s.from[1], s.to[1], t), ignore));
    }
    look(world.ray(s.from[1], s.to[1], ignore));
    (actors, first_world)
}

/// The blade this frame alone (an automatic weapon's blow): what its line touches now.
pub fn blade_now(world: &impl CombatWorld, s: &BladeSweep, ignore: &[ActorId]) -> Vec<(ActorId, WorldHit)> {
    world.ray(s.to[0], s.to[1], ignore).and_then(|h| h.actor.map(|a| (a, h))).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One actor: a box from x 100 to 120, y -20 to 20, z 0 to 200.
    struct OneActor;

    impl CombatWorld for OneActor {
        fn ray(&self, from: V3, to: V3, _: &[ActorId]) -> Option<WorldHit> {
            // Walk the segment finely; the first point inside the box.
            for i in 0..=200 {
                let p = lerp(from, to, i as f32 / 200.0);
                if (100.0..=120.0).contains(&p[0]) && (-20.0..=20.0).contains(&p[1]) && (0.0..=200.0).contains(&p[2]) {
                    return Some(WorldHit { point: p, normal: [-1.0, 0.0, 0.0], distance: vec::len(vec::sub(p, from)), actor: Some(7), part: Some(3), object: None, small_transparent: false, material: None });
                }
            }
            None
        }
        fn actors_near(&self, _: V3, _: f32) -> Vec<(ActorId, V3)> {
            Vec::new()
        }
    }

    #[test]
    fn a_blade_swept_through_an_actor_between_two_frames_touches_it_once() {
        // The blade points along +x from x 40 to x 90 (short of the actor) and sweeps from
        // y -60 to y +60 at z 100: at no frame's end it is inside, but it passes through.
        let s = BladeSweep { from: [[40.0, -60.0, 100.0], [130.0, -60.0, 100.0]], to: [[40.0, 60.0, 100.0], [130.0, 60.0, 100.0]], speed: 4.0, fist: false };
        let (actors, world) = blade_touches(&OneActor, &s, &[]);
        assert_eq!(actors.len(), 1);
        assert_eq!(actors[0].0, 7);
        assert_eq!(actors[0].1.part, Some(3), "the limb the blade touched");
        assert!(world.is_none());
        assert_eq!(s.motion(), Some([0.0, 1.0, 0.0]));
    }

    #[test]
    fn a_blade_that_passes_beside_an_actor_touches_nothing() {
        let s = BladeSweep { from: [[40.0, -60.0, 300.0], [130.0, -60.0, 300.0]], to: [[40.0, 60.0, 300.0], [130.0, 60.0, 300.0]], speed: 4.0, fist: false };
        assert!(blade_touches(&OneActor, &s, &[]).0.is_empty());
        assert!(blade_now(&OneActor, &s, &[]).is_empty());
    }
}
