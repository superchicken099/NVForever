//! The vigor tester used where it stands, as in FNVVR Reborn [observed: the fork owner's FNVVR fork,
//! README "the vigor tester is used on the machine itself"; vr_minigames.cpp
//! `placeVigorTester`, `VigorTesterFace`]: the menu's machine takes the place of the world's
//! own (nvf_play `chargen/vigor.rs` `VigorRoom`), the player stands before its counter
//! (vr/minigame_seat.rs), and the lasers press the machine's own buttons.

use std::sync::Arc;

use bevy::camera::primitives::Aabb;
use bevy::math::Affine3A;
use bevy::prelude::*;
use nvf_play::chargen::vigor::{VigorMenu, VigorRoom};

use super::room_menu::{RoomMenu, RoomThing, Stands, Thing};
use crate::pipboy_arm::Posed;

/// The machine's face, where a laser that meets no button ends: its middle (the machine's
/// space), and its width and height.
const FACE: Vec3 = Vec3::new(0.0, -10.9, 92.0);
const FACE_SIZE: Vec2 = Vec2::new(66.0, 62.0);


fn is_vigor(t: Thing) -> bool {
    matches!(t, Thing::VigorButton(_) | Thing::VigorFace)
}

/// The world's own machine is not drawn while the menu's stands in for it: after the menu has
/// opened or closed.
pub fn give_way(menu: Option<Res<VigorMenu>>, vigor: Res<VigorRoom>, refs: Query<(Entity, &nvf_play::RefVisual)>, mut visibility: Query<&mut Visibility>, mut hidden: Local<Option<Vec<(Entity, Visibility)>>>) {
    let open = menu.as_deref().is_some_and(VigorMenu::in_room);
    if open == hidden.is_some() {
        return;
    }
    if let Some(mut h) = hidden.take() {
        crate::roulette_view::unhide(&mut h, &mut visibility);
    } else if let Some((r, _)) = vigor.on {
        let h = crate::roulette_view::hide_ref(r, &refs, &mut visibility);
        info!("VR: the vigor tester's menu is on the machine {r:08X} itself ({} of its shapes give way)", h.len());
        *hidden = Some(h);
    }
}

/// Each frame of the menu: the buttons the page has as things to point at, and the one
/// pointed at for the menu. Before the menu reads its input.
#[allow(clippy::type_complexity)]
pub fn vigor_room(
    menu: Option<Res<VigorMenu>>,
    mut vigor: ResMut<VigorRoom>,
    mut room: ResMut<RoomMenu>,
    shapes: Query<(&Aabb, &GlobalTransform, &InheritedVisibility)>,
    mut buttons: Local<Vec<String>>,
) {
    let (Some(menu), Some((_, machine))) = (menu.filter(|m| m.in_room()), vigor.on) else {
        if vigor.over.is_some() || !buttons.is_empty() {
            room.remove(is_vigor);
            buttons.clear();
            vigor.over = None;
        }
        return;
    };
    // Last frame's things are what the laser met this frame.
    let over = match room.at {
        Some((Thing::VigorButton(i), _)) => buttons.get(i as usize).cloned(),
        _ => None,
    };
    if vigor.over != over {
        vigor.over = over;
    }
    room.remove(is_vigor);
    buttons.clear();
    let machine = machine.compute_affine();
    // Its front is its +Y; the picture upright, as seen from there.
    let front = Quat::from_mat3(&Mat3::from_cols(Vec3::NEG_X, Vec3::Z, Vec3::Y));
    let lying = Quat::IDENTITY;
    room.things.push(RoomThing::new(Thing::VigorFace, Arc::new(Posed::rectangle(FACE_SIZE)), Stands::World(machine * Affine3A::from_rotation_translation(front, FACE)), lying));
    for (name, e) in menu.live_buttons() {
        let Ok((aabb, at, seen)) = shapes.get(e) else { continue };
        if !seen.get() {
            continue;
        }
        let i = buttons.len() as u8;
        buttons.push(name);
        room.things.push(RoomThing::new(Thing::VigorButton(i), Arc::new(Posed::block(aabb.center.into(), aabb.half_extents.into())), Stands::World(at.affine()), lying));
    }
    room.alone = true;
}
