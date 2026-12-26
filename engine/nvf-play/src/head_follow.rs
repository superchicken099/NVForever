//! Room-scale walking (VR, docs/design/vr.md): the player's character follows the head when
//! the player walks in the room, through the same collision as the stick's walking, and the
//! view stops at a wall instead of passing through it.
//!
//! The rules are FNVVR Reborn's [observed: the fork owner's FNVVR fork, src/d3d9/vr/
//! vr_roomscale_rules.h and .cpp, vr_roomscale.cpp]: the head may stray 12 cm from the
//! capsule before it follows; it follows at up to 5 m/s; what the capsule moved for the head
//! is told from what the stick moved it; once the capsule has been blocked for 0.1 s the
//! head stops 25 cm from it. The headset's side (nvforever `vr`) writes [`HeadFollow::wanted`]
//! each frame and reads back [`HeadFollow::take_achieved`]; the player's step (`player.rs`)
//! moves the capsule by it.
//!
//! All vectors are on the game's ground plane (game x, y), in game units.

use bevy::prelude::*;

/// The head's distance from the capsule before it follows, metres.
pub const DEAD_ZONE_M: f32 = 0.12;
/// The head's distance from a blocked capsule before the view stops, metres.
pub const HEAD_ROOM_M: f32 = 0.25;
/// The fastest the capsule catches up with the head, metres a second.
pub const MAX_SPEED_M: f32 = 5.0;
/// How long the capsule keeps following after a move was asked, seconds.
pub const FOLLOW_SECS: f32 = 0.25;
/// How long the capsule is blocked before the view stops, seconds.
pub const BLOCKED_SECS: f32 = 0.1;
/// Game units in a metre [hypothesis: the community's 1/70 m to within 0.02 %].
pub const UNITS_PER_METRE: f32 = 1.0 / 0.0142875;

/// Below this a move is rounding, game units.
const NO_MOVE: f32 = 0.01;

fn len(v: [f32; 2]) -> f32 {
    v[0].hypot(v[1])
}

fn scaled(v: [f32; 2], k: f32) -> [f32; 2] {
    [v[0] * k, v[1] * k]
}

/// The move that brings the capsule back within `dead_zone` of the head, `offset` being the
/// head from the capsule.
pub fn wanted_move(offset: [f32; 2], dead_zone: f32) -> [f32; 2] {
    let d = len(offset);
    if d <= dead_zone {
        return [0.0; 2];
    }
    scaled(offset, (d - dead_zone) / d)
}

/// `m` shortened to at most `max_step`.
pub fn limit_move(m: [f32; 2], max_step: f32) -> [f32; 2] {
    let d = len(m);
    if d <= max_step {
        return m;
    }
    scaled(m, max_step / d)
}

/// The part of what the capsule `moved` that the head's move (`asked`) accounts for, the
/// stick's (`game_move`) being the rest. Without a stick move everything is the head's while
/// it follows; when it does not (no head's move asked lately), or the move is longer than
/// twice a step (a teleport), something else moved the player and the view goes along.
pub fn achieved_move(moved: [f32; 2], game_move: [f32; 2], asked: [f32; 2], following: bool, max_step: f32) -> [f32; 2] {
    if len(game_move) <= NO_MOVE {
        if !following || len(moved) > 2.0 * max_step {
            return [0.0; 2];
        }
        return moved;
    }
    // The walls may have stopped the stick's move rather than the head's, which then must not
    // read as the head's going backwards.
    let achieved = [moved[0] - game_move[0], moved[1] - game_move[1]];
    if achieved[0] * asked[0] + achieved[1] * asked[1] <= 0.0 {
        return [0.0; 2];
    }
    limit_move(achieved, len(asked))
}

/// Something stopped the capsule: it made less than half the head's move.
pub fn is_blocked(achieved: [f32; 2], asked: [f32; 2]) -> bool {
    let wanted = len(asked);
    wanted > NO_MOVE && len(achieved) < 0.5 * wanted
}

/// How far the head's place in the world moves back, along `offset`, to stay within
/// `head_room` of the capsule.
pub fn pushback(offset: [f32; 2], head_room: f32) -> [f32; 2] {
    let d = len(offset);
    if d <= head_room {
        return [0.0; 2];
    }
    scaled(offset, (d - head_room) / d)
}

/// The head's moves asked of the capsule and what it made of them.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct HeadFollow {
    /// The move still asked (game x, y, units); the headset's side sets it each frame.
    pub wanted: [f32; 2],
    /// What the capsule moved for the head since the headset's side last took it.
    achieved: [f32; 2],
    /// Seconds the capsule still counts as following.
    following: f32,
    /// Seconds the capsule has been blocked.
    pub blocked: f32,
}

impl HeadFollow {
    /// The part of the wanted move for one physics step of `dt` seconds (at most the fastest
    /// speed's step), taken off what is still wanted.
    pub fn take_step(&mut self, dt: f32) -> [f32; 2] {
        let asked = if dt > 1e-4 { limit_move(self.wanted, MAX_SPEED_M * UNITS_PER_METRE * dt) } else { [0.0; 2] };
        self.wanted = [self.wanted[0] - asked[0], self.wanted[1] - asked[1]];
        asked
    }

    /// One physics step's outcome: the capsule `moved`, the stick asked `game_move`, the
    /// head `asked` (from [`Self::take_step`]).
    pub fn record(&mut self, moved: [f32; 2], game_move: [f32; 2], asked: [f32; 2], dt: f32) {
        if asked != [0.0; 2] {
            self.following = FOLLOW_SECS;
        }
        let a = achieved_move(moved, game_move, asked, self.following > 0.0, MAX_SPEED_M * UNITS_PER_METRE * dt);
        self.achieved = [self.achieved[0] + a[0], self.achieved[1] + a[1]];
        self.following = (self.following - dt).max(0.0);
        // Once the head is back within the dead zone the capsule has nothing more to do,
        // which says nothing about what stands in its way.
        self.blocked = if is_blocked(a, asked) { self.blocked + dt } else { 0.0 };
    }

    /// What the capsule moved for the head since the last call (the view must not move by
    /// it a second time).
    pub fn take_achieved(&mut self) -> [f32; 2] {
        std::mem::take(&mut self.achieved)
    }

    /// The capsule may not walk (a seat, a menu, a fly through walls): nothing is asked.
    pub fn stand(&mut self) {
        self.wanted = [0.0; 2];
        self.blocked = 0.0;
    }

    /// The capsule has been blocked long enough for the view to stop at it.
    pub fn view_stops(&self) -> bool {
        self.blocked >= BLOCKED_SECS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    #[test]
    fn the_capsule_follows_a_head_past_the_dead_zone_by_what_is_past_it() {
        assert_eq!(wanted_move([5.0, 0.0], 8.4), [0.0; 2]);
        assert!(close(wanted_move([0.0, 20.0], 8.4), [0.0, 11.6]));
        assert!(close(limit_move([30.0, 40.0], 10.0), [6.0, 8.0]));
        assert_eq!(limit_move([3.0, 4.0], 10.0), [3.0, 4.0]);
    }

    #[test]
    fn the_stick_and_the_head_share_what_the_capsule_moved() {
        // No stick: the head's, while following; a push or a teleport otherwise.
        assert_eq!(achieved_move([2.0, 0.0], [0.0; 2], [2.0, 0.0], true, 5.0), [2.0, 0.0]);
        assert_eq!(achieved_move([2.0, 0.0], [0.0; 2], [0.0; 2], false, 5.0), [0.0; 2]);
        assert_eq!(achieved_move([200.0, 0.0], [0.0; 2], [2.0, 0.0], true, 5.0), [0.0; 2]);
        // With the stick: the rest, never more than asked, never backwards.
        assert!(close(achieved_move([5.0, 0.0], [3.0, 0.0], [1.0, 0.0], true, 5.0), [1.0, 0.0]));
        assert!(close(achieved_move([3.5, 0.0], [3.0, 0.0], [1.0, 0.0], true, 5.0), [0.5, 0.0]));
        assert_eq!(achieved_move([2.0, 0.0], [3.0, 0.0], [1.0, 0.0], true, 5.0), [0.0; 2]);
    }

    #[test]
    fn a_wall_stops_the_view_after_a_tenth_of_a_second() {
        assert!(is_blocked([0.1, 0.0], [2.0, 0.0]));
        assert!(!is_blocked([1.5, 0.0], [2.0, 0.0]));
        assert!(!is_blocked([0.0; 2], [0.0; 2]), "nothing asked: nothing blocked");
        assert_eq!(pushback([10.0, 0.0], 17.5), [0.0; 2]);
        assert!(close(pushback([0.0, 27.5], 17.5), [0.0, 10.0]));
        let mut f = HeadFollow { wanted: [100.0, 0.0], ..default() };
        let dt = 1.0 / 60.0;
        for _ in 0..7 {
            let asked = f.take_step(dt);
            assert!(asked[0] > 0.0 && asked[0] <= MAX_SPEED_M * UNITS_PER_METRE * dt + 1e-3);
            f.record([0.0; 2], [0.0; 2], asked, dt);
        }
        assert!(f.view_stops(), "blocked {:.3} s", f.blocked);
        assert_eq!(f.take_achieved(), [0.0; 2]);
        f.stand();
        assert!(!f.view_stops() && f.wanted == [0.0; 2]);
    }

    #[test]
    fn what_the_capsule_made_is_taken_once() {
        let mut f = HeadFollow { wanted: [3.0, 4.0], ..default() };
        let asked = f.take_step(1.0 / 60.0);
        assert_eq!(asked, [3.0, 4.0]);
        assert_eq!(f.wanted, [0.0; 2]);
        f.record([3.0, 4.0], [0.0; 2], asked, 1.0 / 60.0);
        assert_eq!(f.take_achieved(), [3.0, 4.0]);
        assert_eq!(f.take_achieved(), [0.0; 2]);
    }
}
