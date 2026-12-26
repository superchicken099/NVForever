//! What a menu has standing in the room for the controllers' lasers to point at, besides the
//! interface's panel or instead of it: a terminal's glass and its button (vr/terminal_room.rs),
//! Roulette's felt (vr/minigame_seat.rs), the Vigor Tester's buttons (vr/vigor_room.rs),
//! the Reflectron's (vr/reflectron_room.rs). FNVVR
//! Reborn lays its menus' lasers on the things the same way [observed: the fork owner's FNVVR fork,
//! vr_minigames.cpp `placeTerminalPanel`, `placeRouletteSurface`].
//!
//! A menu puts its things in [`RoomMenu::things`] while it is open; each frame they are brought
//! into the stage once the head is placed ([`place_things`]), and vr/laser.rs says at the next
//! frame's start which one the pointing hand's laser meets, and where on it ([`RoomMenu::at`]).
//! The trigger is the mouse's left button on them, as on the panel.

use std::sync::Arc;

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::{VrState, UNITS_PER_METER};
use crate::pipboy_arm::Posed;

/// What a laser can point at in the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thing {
    TerminalGlass,
    TerminalButton,
    Felt,
    VigorButton(u8),
    /// The Vigor Tester's face between them.
    VigorFace,
    /// The Reflectron's four (vr/reflectron_room.rs).
    ReflectronButton(u8),
}

/// Where a thing's shape stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stands {
    /// Its own space to the world (Bevy space, game units).
    World(Affine3A),
    /// To a holder's (vr/room_scene.rs), placed in the world itself.
    On(Entity, Affine3A),
}

pub struct RoomThing {
    pub thing: Thing,
    pub shape: Arc<Posed>,
    pub stands: Stands,
    /// How the laser's dot lies on it, in its own space (the dot's x, y and way out).
    pub lying: Quat,
    /// Its own space to the stage, this frame.
    stage: Option<Affine3A>,
}

impl RoomThing {
    pub fn new(thing: Thing, shape: Arc<Posed>, stands: Stands, lying: Quat) -> RoomThing {
        RoomThing { thing, shape, stands, lying, stage: None }
    }
}

/// A laser's meeting with one of them: how far along the ray (metres) and where on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Met {
    pub thing: Thing,
    pub far: f32,
    pub uv: Vec2,
    pub lying: Quat,
}

#[derive(Resource, Default)]
pub struct RoomMenu {
    pub things: Vec<RoomThing>,
    /// The menu is wholly in the room: the lasers pass the interface's panel by, except while
    /// a message box is on it.
    pub alone: bool,
    /// What the pointing laser meets and where (texture coordinates).
    pub at: Option<(Thing, Vec2)>,
}

impl RoomMenu {
    /// The nearest thing a ray (stage, metres) meets.
    pub fn meet(&self, origin: Vec3, dir: Vec3) -> Option<Met> {
        self.things
            .iter()
            .filter_map(|t| {
                let stage = t.stage?;
                let own = stage.inverse();
                let (far, uv) = t.shape.hit(own.transform_point3(origin), own.transform_vector3(dir))?;
                let (_, turn, _) = stage.to_scale_rotation_translation();
                Some(Met { thing: t.thing, far, uv, lying: turn * t.lying })
            })
            .min_by(|a, b| a.far.total_cmp(&b.far))
    }

    pub fn remove(&mut self, is: impl Fn(Thing) -> bool) {
        self.things.retain(|t| !is(t.thing));
        if self.things.is_empty() {
            self.alone = false;
        }
    }
}

/// The world to the stage.
pub fn stage_from_world(state: &VrState) -> Affine3A {
    let w = state.to_world(&Transform::IDENTITY);
    Affine3A::from_scale_rotation_translation(Vec3::splat(UNITS_PER_METER), w.rotation, w.translation).inverse()
}

/// The things in the stage, once the head and the scenes are placed.
pub fn place_things(mut room: ResMut<RoomMenu>, state: Res<VrState>, holders: Query<&Transform>) {
    if room.things.is_empty() {
        return;
    }
    let stage = stage_from_world(&state);
    for t in &mut room.things {
        t.stage = match t.stands {
            Stands::World(at) => Some(stage * at),
            Stands::On(e, at) => holders.get(e).ok().map(|h| stage * h.compute_affine() * at),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_laser_meets_the_nearest_thing_and_says_where_on_it() {
        let square = Arc::new(Posed::rectangle(Vec2::new(10.0, 6.0)));
        let state = VrState { game_eye: Vec3::new(500.0, 120.0, -900.0), yaw_base: 0.6, center: Some(Vec3::new(0.1, 1.6, 0.2)), ..VrState::default() };
        // Two of them a metre and two before the eyes, facing them.
        let place = |ahead: f32| {
            let at = state.to_world(&Transform::from_xyz(0.1, 1.6, 0.2 - ahead));
            Stands::World(Affine3A::from_rotation_translation(at.rotation, at.translation))
        };
        let mut room = RoomMenu {
            things: vec![RoomThing::new(Thing::Felt, square.clone(), place(2.0), Quat::IDENTITY), RoomThing::new(Thing::TerminalGlass, square, place(1.0), Quat::IDENTITY)],
            ..default()
        };
        let stage = stage_from_world(&state);
        for t in &mut room.things {
            let Stands::World(at) = t.stands else { unreachable!() };
            t.stage = Some(stage * at);
        }
        // To the upper right quarter of the near one: 10 x 6 units are 14.3 x 8.6 cm.
        let eye = Vec3::new(0.1, 1.6, 0.2);
        let to = Vec3::new(2.5, 1.5, 0.0) / UNITS_PER_METER + Vec3::NEG_Z;
        let m = room.meet(eye, to.normalize()).unwrap();
        assert_eq!(m.thing, Thing::TerminalGlass);
        assert!((m.far - to.length()).abs() < 1e-3, "{}", m.far);
        assert!(m.uv.abs_diff_eq(Vec2::new(0.75, 0.25), 1e-3), "{}", m.uv);
        assert!(m.lying.angle_between(Quat::IDENTITY) < 1e-2);
        assert!(room.meet(eye, Vec3::Z).is_none());
        room.remove(|t| t == Thing::TerminalGlass);
        assert_eq!(room.meet(eye, Vec3::NEG_Z).map(|m| m.thing), Some(Thing::Felt));
    }
}
