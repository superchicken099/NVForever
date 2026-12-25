//! A terminal's screen in the room, as in FNVVR Reborn [observed: the user's FNVVR fork,
//! README "terminals light up their own screen in the world"; vr_minigames.cpp
//! `placeTerminalOnScreen`, `placeRenderedMenu`, `TerminalScreens`; vr_minigame_space.cpp
//! `vrSceneFitOnScreen`]:
//!
//! - The screen comes up on the glass of the very terminal the player used: the menu's own
//!   glass (`terminalinterface01.nif` `screen:0`, with the picture nvf_play draws) laid on the
//!   world's, 0.95 of the size that fits in it, and the lines of text the wall terminals have
//!   painted on them (`Text01` to `Text06`) hidden meanwhile. The view is not moved.
//! - A terminal without a glass of the four known ones (a talking door's, a mod's) comes up as
//!   the menu's whole monitor in the room, 0.7 m before the player and 0.62 m wide
//!   (vr/room_scene.rs).
//! - The lasers point at the glass, and at the monitor's power button, itself
//!   (vr/room_menu.rs); nothing of it is on the interface's panel, which only a message box
//!   brings back.
//!
//! Dead Money's desk terminal glows three times as bright as the others, which in Reborn drowns
//! the text drawn over it; here the picture covers the glass.

use std::sync::Arc;

use bevy::math::Affine3A;
use bevy::prelude::*;
use nvf_assets::model::ModelCtx;
use nvf_play::terminal::{TerminalImage, TerminalInput, TerminalPointer, TerminalScreen};

use super::room_menu::{RoomMenu, RoomThing, Stands, Thing};
use super::room_scene::RoomScene;
use crate::pipboy_arm::Posed;

/// A glass in the frame of its shape: its middle, its right and its up, its width and height.
#[derive(Debug, Clone, Copy)]
struct Glass {
    centre: Vec3,
    right: Vec3,
    up: Vec3,
    size: Vec2,
}

const fn glass(centre: [f32; 3], right: [f32; 3], up: [f32; 3], size: [f32; 2]) -> Glass {
    Glass { centre: Vec3::from_array(centre), right: Vec3::from_array(right), up: Vec3::from_array(up), size: Vec2::from_array(size) }
}

/// The menu's own (terminalinterface01.nif).
const MENU: Glass = glass([0.0, -0.02, -0.03], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [6.2, 4.46]);
const DESK: Glass = glass([5.19, 0.02, 23.48], [0.0, 1.0, 0.0], [-0.0865, 0.0, 0.9962], [21.29, 17.4]);
/// The world's, by the shape that is one [observed: Reborn's table; the shapes of
/// terminaldesk01.nif and nvdlc01_terminaldesk01.nif, terminaldeskr01.nif, terminal01.nif,
/// terminal02.nif].
const WORLD: [(&str, Glass); 4] = [
    ("TerminalDesk01base:1", DESK),
    ("TerminalDeskR01:1", DESK),
    ("T01Screen01:1", glass([22.48, -1.69, 12.68], [0.0, 1.0, 0.0], [-0.005, 0.0, 1.0], [30.78, 25.15])),
    ("T01Screen02:1", glass([24.34, -1.69, 8.59], [0.0, 1.0, 0.0], [0.1687, 0.0, 0.9857], [30.78, 25.15])),
];
/// How much of the world's glass the menu's takes.
const FILL: f32 = 0.95;
/// The whole monitor in the room: this far ahead (metres), its model's units to a metre (the
/// 10.29 units its camera sees across are 0.62 m).
const AHEAD: f32 = 0.7;
const UNITS: f32 = 16.59;

/// The glass at its place: middle, axes (right, up, out) and size.
fn placed(at: &Affine3A, g: &Glass) -> (Vec3, Mat3, Vec2) {
    let right = at.transform_vector3(g.right);
    let scale = right.length();
    let right = right / scale;
    let up = at.transform_vector3(g.up);
    let up = (up - right * up.dot(right)).normalize();
    (at.transform_point3(g.centre), Mat3::from_cols(right, up, right.cross(up)), g.size * scale)
}

/// The move that lays the glass `from` (its shape at `from_at`) on the glass `onto` (its at
/// `onto_at`), `fill` of the size that fits.
fn lay(from_at: &Affine3A, from: &Glass, onto_at: &Affine3A, onto: &Glass, fill: f32) -> Affine3A {
    let (a, a_axes, a_size) = placed(from_at, from);
    let (b, b_axes, b_size) = placed(onto_at, onto);
    let scale = fill * (b_size / a_size).min_element();
    let turn = b_axes * a_axes.transpose();
    Affine3A::from_mat3_translation(turn * scale, b - turn * (a * scale))
}

/// Game space (Z up) to Bevy's.
fn upright() -> Affine3A {
    Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

/// The world's painted lines of text, by a shape's or its nodes' name.
fn painted(name: &str) -> bool {
    name.get(..4).is_some_and(|t| t.eq_ignore_ascii_case("text")) && name.get(4..6).is_some_and(|n| matches!(n, "01" | "02" | "03" | "04" | "05" | "06"))
}

#[derive(Default)]
pub struct Drawn {
    entities: Vec<Entity>,
    hidden: Vec<(Entity, Visibility)>,
    /// The terminal it is for: another one opened from it starts anew.
    of: Option<fnv_sim::FormId>,
}

/// The terminal put in the room as it opens, and away as it closes. Before the menu's own
/// pointer is read.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn terminal_room(
    mut commands: Commands,
    screen: Res<TerminalScreen>,
    picture: Option<Res<TerminalImage>>,
    mut models: ModelCtx,
    (sim, play): (Option<Res<nvf_play::sim::SimState>>, Option<Res<nvf_play::PlayWorld>>),
    shapes: Query<(Entity, &nvf_play::RefVisual, &Mesh3d)>,
    mut visibility: Query<&mut Visibility>,
    mut room: ResMut<RoomMenu>,
    mut pointer: ResMut<TerminalPointer>,
    mouse: nvf_play::pad::ActionButtons<MouseButton>,
    mut out: MessageWriter<TerminalInput>,
    script: Option<Res<nvf_play::script::ScriptState>>,
    mut drawn: Local<Drawn>,
) {
    let open = screen.0.as_ref().map(|s| s.reference);
    if drawn.of.is_some() && drawn.of != open {
        for e in drawn.entities.drain(..) {
            commands.entity(e).despawn();
        }
        crate::roulette_view::unhide(&mut drawn.hidden, &mut visibility);
        room.remove(|t| matches!(t, Thing::TerminalGlass | Thing::TerminalButton));
        *drawn = Drawn::default();
        pointer.canvas = None;
        nvf_play::terminal::set_in_room(true);
    }
    let (Some(reference), Some(picture)) = (open, picture) else { return };
    if drawn.of.is_none() {
        drawn.of = Some(reference);
        let base = screen.0.as_ref().map_or(reference, |s| s.base);
        let Some(monitor) = crate::terminal_view::monitor_of(&mut models, script.as_deref(), base) else {
            warn!("VR: {} not loaded: the terminal is on the panel", crate::terminal_view::MONITOR_MODEL);
            nvf_play::terminal::set_in_room(false);
            return;
        };
        let Some(own) = monitor.shapes.iter().find(|s| s.name.as_deref().is_some_and(crate::terminal_view::is_glass)) else {
            nvf_play::terminal::set_in_room(false);
            return;
        };
        let own_at = monitor.root * own.transform;
        // The world's terminal, and which of its shapes is a glass.
        let world = sim.as_deref().zip(play.as_deref()).and_then(|(sim, play)| {
            let at = crate::roulette_view::ref_place(sim, reference)?;
            let base = sim.world.peek(reference).map(|r| r.base).or_else(|| sim.base_of(reference.0))?;
            let path = nvf_play::dropped::model_path(&play.0, base, 0)?;
            let path = path.trim_start_matches("meshes\\").trim_start_matches("Meshes\\").to_string();
            Some((at, models.model(&format!("meshes\\{path}"))?, path))
        });
        let on = world.as_ref().and_then(|(at, m, _)| {
            m.shapes.iter().find_map(|s| {
                let name = s.name.as_deref()?;
                let (_, g) = WORLD.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?;
                Some((name.to_string(), *at * s.transform, *g))
            })
        });
        room.alone = true;
        if let (Some((name, glass_at, g)), Some((_, model, path))) = (on, &world) {
            let place = upright() * lay(&own_at, &MENU, &glass_at, &g, FILL) * own_at;
            let material = super::room_scene::over_the_world(&mut models.materials, &own.material, |m| super::console_terminal::terminal_picture(m, &picture.image));
            let e = commands
                .spawn((Name::new("Terminal's screen on its glass"), Mesh3d(own.mesh.clone()), MeshMaterial3d(material), Transform::from_matrix(Mat4::from(place)), super::room_scene::eyes_only()))
                .id();
            drawn.entities.push(e);
            // What is painted on the wall terminals.
            let mut texts: Vec<AssetId<Mesh>> = model.shapes.iter().filter(|s| s.name.iter().chain(&s.ancestors).any(|n| painted(n))).map(|s| s.mesh.id()).collect();
            if let Some(rig) = &model.rig {
                texts.extend(rig.shapes.iter().filter(|s| painted(&s.look.0) || rig.nodes[s.node].name.as_deref().is_some_and(painted)).map(|s| s.mesh.id()));
            }
            for (e, _, _) in shapes.iter().filter(|(_, r, m)| r.0 == reference.0 && texts.contains(&m.0.id())) {
                if let Ok(mut v) = visibility.get_mut(e) {
                    drawn.hidden.push((e, *v));
                    *v = Visibility::Hidden;
                }
            }
            if let Some(shape) = own.cpu.as_deref().and_then(|m| Posed::new(m, None, Mat4::IDENTITY)) {
                room.things.push(RoomThing::new(Thing::TerminalGlass, Arc::new(shape), Stands::World(place), upright_lying()));
            }
            info!("VR: the terminal {reference} shows on the world's {name} ({path}; {} painted lines hidden)", drawn.hidden.len());
        } else {
            let holder = commands.spawn((Name::new("Terminal's monitor in the room"), RoomScene { target: Vec3::ZERO, ahead: AHEAD, drop: 0.0, units_per_meter: UNITS }, Visibility::Hidden)).id();
            super::console_terminal::spawn_monitor(&mut commands, &mut models, &monitor, &picture.image, holder);
            for s in &monitor.shapes {
                let thing = match s.name.as_deref() {
                    Some(n) if crate::terminal_view::is_glass(n) => Thing::TerminalGlass,
                    Some(n) if crate::terminal_view::is_button(n) => Thing::TerminalButton,
                    _ => continue,
                };
                if let Some(shape) = s.cpu.as_deref().and_then(|m| Posed::new(m, None, Mat4::IDENTITY)) {
                    let at = upright() * monitor.root * s.transform;
                    room.things.push(RoomThing::new(thing, Arc::new(shape), Stands::On(holder, at), upright_lying()));
                }
            }
            drawn.entities.push(holder);
            let path = world.map_or("no model".to_string(), |w| w.2);
            info!("VR: the terminal {reference} has no glass of its own to show on ({path}): its monitor stands in the room");
        }
    }
    // Where the laser is on it.
    let mouse = mouse.snapshot();
    pointer.canvas = match room.at {
        Some((Thing::TerminalGlass, uv)) => crate::terminal_view::canvas_point(uv),
        _ => None,
    };
    if matches!(room.at, Some((Thing::TerminalButton, _))) && mouse.just_pressed(MouseButton::Left) {
        info!("terminal: the power button pressed");
        out.write(TerminalInput::Exit);
    }
}

/// The dot's axes on a glass whose front is its frame's −Y.
fn upright_lying() -> Quat {
    Quat::from_mat3(&Mat3::from_cols(Vec3::X, Vec3::Z, Vec3::NEG_Y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menus_glass_lies_on_the_worlds_inside_its_frame() {
        let menu_at = Affine3A::from_translation(Vec3::new(0.3, -1.0, 0.4));
        for (name, g) in &WORLD {
            // A terminal somewhere in the world, turned, at a scale of its own.
            let at = Affine3A::from_scale_rotation_translation(Vec3::splat(1.2), Quat::from_rotation_z(2.1), Vec3::new(5000.0, -300.0, 90.0));
            let f = lay(&menu_at, &MENU, &at, g, FILL);
            let (c, axes, size) = placed(&(f * menu_at), &MENU);
            let (wc, waxes, wsize) = placed(&at, g);
            assert!(c.abs_diff_eq(wc, 1e-2), "{name}: {c} {wc}");
            for (a, b) in [(axes.x_axis, waxes.x_axis), (axes.y_axis, waxes.y_axis), (axes.z_axis, waxes.z_axis)] {
                assert!(a.abs_diff_eq(b, 1e-4), "{name}: {a} {b}");
            }
            assert!(size.cmple(wsize * FILL + 1e-2).all() && (size / wsize).max_element() > FILL - 1e-3, "{name}: {size} in {wsize}");
        }
    }

    #[test]
    fn only_the_painted_lines_are_text() {
        assert!(painted("Text01") && painted("text06:0") && !painted("Text07") && !painted("Textile01") && !painted("Tex") && !painted("T01Screen01:1"));
    }
}
