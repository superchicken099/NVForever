//! VR on the systems it is not built for (it is Windows only so far, docs/design/vr.md): the few
//! items of `vr/` that shared systems name, under the same paths, with nothing in a headset.
//! No system adds any of them, so every use of them does what the flat game does. `--vr` there
//! says so in the log and the game starts on the monitor (main.rs).

// What stands here is named, never made.
#![allow(dead_code)]

/// vr/mod.rs
#[derive(bevy::prelude::Resource, Default)]
pub struct VrState;

/// vr/stereo.rs
pub mod stereo {
    #[derive(bevy::prelude::Component)]
    pub struct VrEye(pub usize);
}

/// vr/fovea.rs
pub mod fovea {
    #[derive(bevy::prelude::Component)]
    pub struct VrInset(pub usize);
}

/// vr/minigame_seat.rs
pub mod minigame_seat {
    pub enum Game {
        Blackjack,
        Roulette,
    }

    pub fn table_fit(_: Game, _: &str) -> Option<bevy::math::Affine3A> {
        None
    }
}

/// vr/reflectron_room.rs
pub mod reflectron_room {
    pub fn stands() -> bool {
        false
    }
}

/// vr/lock_hands.rs
pub mod lock_hands {
    #[derive(bevy::prelude::Component)]
    pub struct RoomLock;
}

/// vr/room_scene.rs
pub mod room_scene {
    use bevy::prelude::*;
    use nvf_assets::NifMaterial;

    #[derive(Component)]
    pub struct RoomScene {
        pub target: Vec3,
        pub ahead: f32,
        pub drop: f32,
        pub units_per_meter: f32,
    }

    pub fn dress(_: &mut Commands, _: &mut Assets<NifMaterial>, _: Entity, _: &Handle<NifMaterial>) {}

    pub fn lamp(_: &mut Commands, _: Entity, _: Vec3, _: f32, _: f32) {}
}

/// vr/room_menu.rs
pub mod room_menu {
    use std::sync::Arc;

    use bevy::math::Affine3A;
    use bevy::prelude::*;

    use crate::pipboy_arm::Posed;

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Thing {
        Felt,
    }

    pub enum Stands {
        World(Affine3A),
    }

    pub struct RoomThing;

    impl RoomThing {
        pub fn new(_: Thing, _: Arc<Posed>, _: Stands, _: Quat) -> RoomThing {
            RoomThing
        }
    }

    #[derive(Resource, Default)]
    pub struct RoomMenu {
        pub things: Vec<RoomThing>,
        pub at: Option<(Thing, Vec2)>,
    }

    impl RoomMenu {
        pub fn remove(&mut self, _: impl Fn(Thing) -> bool) {}
    }
}
