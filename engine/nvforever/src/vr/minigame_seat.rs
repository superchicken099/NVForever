//! The seat at the casino's tables and machines and at the vigor tester, as FNVVR Reborn takes
//! it [observed: the fork owner's FNVVR fork, vr_minigames.cpp `takeSeat`, `BlackJackFit`,
//! `RouletteFit`, `SlotMachineFit`, `VigorTesterSeat`, `updateActorsInTheWay`;
//! vr_minigame_space.cpp `vrSeatCamera`, `vrBodyInTheWay`]:
//!
//! - While the menu is open the player's head stands at the seat before the object of the world
//!   the menu came from, turned to it, wherever the body stands; it goes back as the menu
//!   closes. At a slot machine the head is also at a stool's height over the machine, close
//!   enough to pull its lever; elsewhere it keeps its own height.
//! - The menu's felt lies on the world's table, which stays ([`table_fit`]); of Roulette's only
//!   the wheel goes, which would stand through the menu's. A table of another model takes the
//!   place of the menu's camera for the seat, and the view's own fit.
//! - Whoever walks or sits where the head or the table is, is not drawn meanwhile, looked at
//!   again every six frames; the dealer and the staff beside the table stay. The player's own
//!   body on the stool is not drawn either.

use bevy::math::Affine3A;
use bevy::prelude::*;
use nvf_assets::model::ModelCtx;

use super::{VrState, UNITS_PER_METER};
use crate::limbs::ActorRig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Game {
    Blackjack,
    Roulette,
    Slots,
    Vigor,
}

/// A seat at an object, in its model's space: where the head stands, the way it faces, its
/// height over the object where that is the seat's, and the ground the object covers (min x,
/// max x, min y, max y).
#[derive(Debug, Clone, PartialEq)]
struct Seat {
    at: Vec2,
    facing: Vec2,
    eye: Option<f32>,
    areas: Vec<[f32; 4]>,
}

/// A body is in the way this near the seat and this near the object's ground, between these
/// heights [observed: vr_minigame_space.cpp `SeatClearing`, `BodyRadius`, `BodyLowest`,
/// `BodyHighest`].
const SEAT_CLEARING: f32 = 25.0;
const BODY_RADIUS: f32 = 6.0;
const BODY_HEIGHTS: (f32, f32) = (-40.0, 140.0);
/// Frames between two looks at who is in the way.
const LOOK_EVERY: u32 = 6;
/// The world's wheel, which stands over the menu's table.
const WORLD_WHEEL: &str = "Object02:0";

/// Whether `path` is one of the models Reborn's measures are of.
fn known(game: Game, path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains(match game {
        Game::Blackjack => "cardtable01",
        Game::Roulette => "roulettetable01",
        Game::Slots => "slot_machine0",
        Game::Vigor => "vitomaticvigortester",
    })
}

fn seat(game: Game) -> Seat {
    match game {
        // Round on the players' side, the stools about it.
        Game::Blackjack => Seat {
            at: Vec2::new(-62.0, 16.0),
            facing: Vec2::X,
            eye: None,
            areas: vec![[-13.0, 46.3, -90.2, 85.5], [-30.0, 46.3, -70.0, 66.0], [-45.9, 46.3, -45.0, 40.0]],
        },
        Game::Roulette => Seat { at: Vec2::new(80.0, 32.4), facing: Vec2::NEG_X, eye: None, areas: vec![[-24.0, 63.8, -86.4, 87.2]] },
        Game::Slots => Seat { at: Vec2::new(0.0, -34.0), facing: Vec2::Y, eye: Some(44.0), areas: vec![[-20.3, 20.3, -16.9, 16.9]] },
        Game::Vigor => Seat { at: Vec2::new(0.0, 64.0), facing: Vec2::NEG_Y, eye: None, areas: vec![[-40.9, 40.9, -16.6, 18.6]] },
    }
}

/// How the menu's table lies on the world's `path` (the menu's model space to the world
/// model's), for the views (roulette_view.rs, blackjack_view.rs); none of a model Reborn has
/// no measures of, nor flat.
pub fn table_fit(game: Game, path: &str) -> Option<Affine3A> {
    if !nvf_play::headset_texts::is_run() || !known(game, path) {
        return None;
    }
    fit(game)
}

fn fit(game: Game) -> Option<Affine3A> {
    match game {
        Game::Blackjack => Some(Affine3A::from_scale_rotation_translation(Vec3::splat(2.0), Quat::IDENTITY, Vec3::new(0.2, -2.35, 76.4))),
        Game::Roulette => Some(Affine3A::from_mat3_translation(Mat3::from_cols(Vec3::Y, Vec3::NEG_X, Vec3::Z) * 1.28, Vec3::new(23.0, 32.4, 77.6))),
        _ => None,
    }
}

/// Whether a body at `p` (the object's space) is where the head or the object is.
fn in_the_way(seat: &Seat, p: Vec3) -> bool {
    if p.z < BODY_HEIGHTS.0 || p.z > BODY_HEIGHTS.1 {
        return false;
    }
    p.truncate().distance_squared(seat.at) < SEAT_CLEARING * SEAT_CLEARING
        || seat.areas.iter().any(|[x0, x1, y0, y1]| p.x > x0 - BODY_RADIUS && p.x < x1 + BODY_RADIUS && p.y > y0 - BODY_RADIUS && p.y < y1 + BODY_RADIUS)
}

/// The Bevy yaw that looks along `facing` (game space, level).
fn yaw_along(facing: Vec3) -> f32 {
    let b = nvf_play::space::to_bevy([facing.x, facing.y, 0.0]);
    (-b.x).atan2(-b.z)
}

struct Taken {
    game: Game,
    object: fnv_sim::FormId,
    place: Affine3A,
    seat: Seat,
    /// The stage's yaw and middle before, and the middle taken here.
    before: (f32, Vec3),
    centre: Vec3,
    actors: Vec<(Entity, Visibility)>,
    shapes: Vec<(Entity, Visibility)>,
    wait: u32,
}

/// The seat the player's head is at.
#[derive(Resource, Default)]
pub struct MinigameSeat {
    taken: Option<Taken>,
}

impl MinigameSeat {
    pub fn game(&self) -> Option<Game> {
        self.taken.as_ref().map(|t| t.game)
    }

    /// At a card table: the words stand over it (vr/stereo.rs).
    pub fn at_table(&self) -> bool {
        matches!(self.game(), Some(Game::Blackjack | Game::Roulette))
    }
}

/// The world's model of a reference, by its path below `meshes\`.
fn model_path(sim: &nvf_play::sim::SimState, play: &nvf_play::PlayWorld, r: fnv_sim::FormId) -> Option<String> {
    let base = sim.world.peek(r).map(|s| s.base).or_else(|| sim.base_of(r.0))?;
    let path = nvf_play::dropped::model_path(&play.0, base, 0)?;
    Some(path.trim_start_matches("meshes\\").trim_start_matches("Meshes\\").to_string())
}

/// The vigor tester nearest the player in the cell they are in.
fn vigor_tester(sim: &nvf_play::sim::SimState, play: &nvf_play::PlayWorld) -> Option<fnv_sim::FormId> {
    let me = sim.world.peek(fnv_sim::FormId::PLAYER_REF)?;
    let at = Vec3::from(me.pos);
    sim.refs
        .by_cell
        .get(&me.cell?)?
        .iter()
        .filter(|r| model_path(sim, play, **r).is_some_and(|p| known(Game::Vigor, &p)))
        .filter_map(|r| Some((*r, Vec3::from(crate::roulette_view::ref_place(sim, *r)?.translation).distance(at))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(r, _)| r)
}

/// The vigor tester of the room the player is in, for its menu to stand on (nvf_play
/// `vigor::VigorRoom`): found as the player comes into a cell.
pub fn find_vigor_tester(
    (sim, play): (Option<Res<nvf_play::sim::SimState>>, Option<Res<nvf_play::PlayWorld>>),
    menu: Option<Res<nvf_play::chargen::vigor::VigorMenu>>,
    mut room: ResMut<nvf_play::chargen::vigor::VigorRoom>,
    mut cell: Local<Option<fnv_sim::FormId>>,
) {
    let (Some(sim), Some(play)) = (sim, play) else { return };
    let now = sim.world.peek(fnv_sim::FormId::PLAYER_REF).and_then(|p| p.cell);
    if now == *cell || menu.is_some_and(|m| m.is_open()) {
        return;
    }
    *cell = now;
    let found = vigor_tester(&sim, &play).and_then(|r| Some((r.0, crate::roulette_view::ref_place(&sim, r)?)));
    room.on = found.map(|(r, at)| (r, Transform::from_matrix(Mat4::from(Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2) * at))));
    if let Some((r, _)) = room.on {
        info!("VR: the vigor tester {r:08X} is in this room: its menu will be on it");
    }
}

/// The object the open mini-game is on.
fn object(
    (blackjack, roulette, slots): (Option<&nvf_play::blackjack::BlackjackScreen>, Option<&nvf_play::roulette::RouletteScreen>, Option<&nvf_play::slots::SlotsScreen>),
    vigor: Option<u32>,
) -> Option<(Game, fnv_sim::FormId)> {
    let b = blackjack.and_then(|s| s.0.as_ref()).and_then(|s| s.table_ref).map(|r| (Game::Blackjack, r));
    let r = roulette.and_then(|s| s.0.as_ref()).and_then(|s| s.table_ref).map(|r| (Game::Roulette, r));
    let m = slots.and_then(|s| s.0.as_ref()).and_then(|s| s.machine).map(|r| (Game::Slots, r));
    b.or(r).or(m).or(vigor.map(|r| (Game::Vigor, fnv_sim::FormId(r))))
}

/// Takes the seat as the menu opens and leaves it as it closes.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn minigame_seat(
    mut held: ResMut<MinigameSeat>,
    mut state: ResMut<VrState>,
    (blackjack, roulette, slots): (Option<Res<nvf_play::blackjack::BlackjackScreen>>, Option<Res<nvf_play::roulette::RouletteScreen>>, Option<Res<nvf_play::slots::SlotsScreen>>),
    (vigor, vigor_room): (Option<Res<nvf_play::chargen::vigor::VigorMenu>>, Res<nvf_play::chargen::vigor::VigorRoom>),
    (sim, play, view): (Option<Res<nvf_play::sim::SimState>>, Option<Res<nvf_play::PlayWorld>>, Res<crate::roulette_view::TableCamera>),
    mut models: ModelCtx,
    mut body: Option<ResMut<crate::player_body::PlayerBody>>,
    shapes: Query<(Entity, &nvf_play::RefVisual, &Mesh3d)>,
    rigs: Query<(Entity, &ActorRig)>,
    globals: Query<&GlobalTransform>,
    mut visibility: Query<&mut Visibility>,
) {
    let vigor = vigor_room.on.filter(|_| vigor.is_some_and(|v| v.in_room())).map(|v| v.0);
    let want = object((blackjack.as_deref(), roulette.as_deref(), slots.as_deref()), vigor);
    if held.taken.as_ref().is_some_and(|t| want != Some((t.game, t.object))) {
        let Some(mut t) = held.taken.take() else { return };
        // Back where the player stood, as they stood in the room; a new middle of the room
        // taken meanwhile stays.
        if state.center == Some(t.centre) {
            (state.yaw_base, state.center) = (t.before.0, Some(t.before.1));
        } else {
            state.center = None;
        }
        (state.seat, state.seat_eye) = (None, None);
        crate::roulette_view::unhide(&mut t.actors, &mut visibility);
        crate::roulette_view::unhide(&mut t.shapes, &mut visibility);
        if let Some(b) = body.as_deref_mut().filter(|b| b.out_of_view) {
            b.out_of_view = false;
        }
        info!("VR: up from the seat ({:?}): back where you stood", t.game);
    }
    let (Some((game, object)), Some(sim), Some(play)) = (want, sim, play) else { return };
    if held.taken.is_none() {
        let (true, Some(centre)) = (state.tracking, state.center) else { return };
        let (Some(place), Some(path)) = (crate::roulette_view::ref_place(&sim, object), model_path(&sim, &play, object)) else { return };
        let to_bevy = |p: Vec3| nvf_play::space::to_bevy(p.to_array());
        let ours = known(game, &path);
        // A machine whose reels are driven is of the vanilla cabinet's size (slots_view.rs).
        let seat = if ours || game == Game::Slots {
            seat(game)
        } else {
            // Where the menu's own camera is, over the object's ground.
            let Some((camera, _)) = view.0 else { return };
            let back = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
            let own = place.inverse();
            let areas = models.model(&format!("meshes\\{path}")).and_then(|m| m.bounds).map(|(lo, hi)| vec![[lo.x, hi.x, lo.y, hi.y]]).unwrap_or_default();
            Seat {
                at: own.transform_point3(back(camera.translation)).truncate(),
                facing: own.transform_vector3(back(camera.rotation * Vec3::NEG_Z)).truncate().normalize_or(Vec2::Y),
                eye: None,
                areas,
            }
        };
        let at = to_bevy(place.transform_point3(seat.at.extend(0.0)));
        let (yaw, _, _) = state.head.rotation.to_euler(EulerRot::YXZ);
        let before = (state.yaw_base, centre);
        state.seat = Some(Vec2::new(at.x, at.z));
        state.seat_eye = seat.eye.map(|h| to_bevy(place.transform_point3(Vec3::Z * h)).y);
        // The head itself is at the seat; its height is the player's own, or the seat's.
        let head = state.head.translation;
        let centre = Vec3::new(head.x, if seat.eye.is_some() { head.y } else { centre.y }, head.z);
        state.center = Some(centre);
        state.yaw_base = yaw_along(place.transform_vector3(seat.facing.extend(0.0))) - yaw;
        let mut hidden = Vec::new();
        if game == Game::Roulette && ours {
            if let Some(m) = models.model(&format!("meshes\\{path}")) {
                let wheel: Vec<AssetId<Mesh>> = m.shapes.iter().filter(|s| s.name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(WORLD_WHEEL))).map(|s| s.mesh.id()).collect();
                let twins = nvf_play::roulette::table_twins(&sim, Some(&play), object, "roulette");
                for (e, _, _) in shapes.iter().filter(|(_, r, m)| wheel.contains(&m.0.id()) && twins.iter().any(|t| t.0 == r.0)) {
                    if let Ok(mut v) = visibility.get_mut(e) {
                        hidden.push((e, *v));
                        *v = Visibility::Hidden;
                    }
                }
            }
        }
        let far = Vec2::new(at.x - state.game_eye.x, at.z - state.game_eye.z).length() / UNITS_PER_METER;
        info!("VR: seated at {object} ({path}{}), {far:.1} m from where you stood, {} shapes of it hidden", if ours { "" } else { ", a model of unknown measures: its menu's view" }, hidden.len());
        held.taken = Some(Taken { game, object, place, seat, before, centre, actors: Vec::new(), shapes: hidden, wait: 0 });
    }
    let Some(t) = held.taken.as_mut() else { return };
    if let Some(b) = body.as_deref_mut().filter(|b| !b.out_of_view) {
        b.out_of_view = true;
    }
    if t.wait > 0 {
        t.wait -= 1;
        return;
    }
    t.wait = LOOK_EVERY - 1;
    let own = (Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2) * t.place).inverse();
    for (e, rig) in &rigs {
        if rig.reference == fnv_sim::FormId::PLAYER_REF.0 {
            continue;
        }
        let pelvis = rig.skel.by_name.get("Bip01 Pelvis").and_then(|i| rig.nodes.get(*i)).copied().unwrap_or(e);
        let Ok(at) = globals.get(pelvis) else { continue };
        let way = in_the_way(&t.seat, own.transform_point3(at.translation()));
        let was = t.actors.iter().position(|(a, _)| *a == e);
        match (way, was) {
            (true, None) => {
                if let Ok(mut v) = visibility.get_mut(e) {
                    if *v != Visibility::Hidden {
                        t.actors.push((e, *v));
                        *v = Visibility::Hidden;
                        info!("VR: {:08X} is in the way at the seat and not drawn", rig.reference);
                    }
                }
            }
            (false, Some(i)) => {
                let (_, before) = t.actors.swap_remove(i);
                if let Ok(mut v) = visibility.get_mut(e) {
                    *v = before;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seats_face_their_objects_from_outside_them() {
        for g in [Game::Blackjack, Game::Roulette, Game::Slots, Game::Vigor] {
            let s = seat(g);
            assert!(!s.areas.iter().any(|[x0, x1, y0, y1]| s.at.x > *x0 && s.at.x < *x1 && s.at.y > *y0 && s.at.y < *y1), "{g:?}: outside");
            // The object begins within 50 units of the seat.
            let ahead = s.at + s.facing * 50.0;
            assert!(s.areas.iter().any(|[x0, x1, y0, y1]| ahead.x > *x0 && ahead.x < *x1 && ahead.y > *y0 && ahead.y < *y1), "{g:?}: {ahead}");
        }
    }

    #[test]
    fn the_yaw_looks_the_way_the_seat_faces() {
        for f in [Vec3::X, Vec3::Y, Vec3::new(-0.6, 0.8, 0.0), Vec3::NEG_Y] {
            let looks = Quat::from_rotation_y(yaw_along(f)) * Vec3::NEG_Z;
            assert!(looks.abs_diff_eq(nvf_play::space::to_bevy(f.to_array()), 1e-5), "{f}: {looks}");
        }
    }

    #[test]
    fn a_body_is_in_the_way_at_the_seat_and_on_the_table_not_beside_it() {
        let s = seat(Game::Roulette);
        assert!(in_the_way(&s, Vec3::new(75.0, 40.0, 36.0)), "on the player's stool");
        assert!(in_the_way(&s, Vec3::new(20.0, 0.0, 40.0)), "through the table");
        assert!(!in_the_way(&s, Vec3::new(-40.0, 10.0, 60.0)), "the dealer behind it");
        assert!(!in_the_way(&s, Vec3::new(75.0, -30.0, 36.0)), "two stools on");
        assert!(!in_the_way(&s, Vec3::new(75.0, 40.0, 200.0)), "a floor up");
    }

    #[test]
    fn the_menus_felts_lie_over_the_worlds_tables() {
        let b = fit(Game::Blackjack).unwrap();
        assert!(b.transform_point3(Vec3::ZERO).abs_diff_eq(Vec3::new(0.2, -2.35, 76.4), 1e-4));
        assert!((b.transform_vector3(Vec3::X).length() - 2.0).abs() < 1e-5);
        // Roulette's felt turned a quarter: its x is the table's y.
        let r = fit(Game::Roulette).unwrap();
        assert!((r.transform_point3(Vec3::X) - r.transform_point3(Vec3::ZERO)).abs_diff_eq(Vec3::Y * 1.28, 1e-4));
        assert!(r.matrix3.determinant() > 0.0, "turned, not mirrored");
        assert!(known(Game::Slots, "Clutter\\Casino\\Slot_Machine01.NIF") && !known(Game::Blackjack, "clutter\\casino\\blackjacktable01.nif"));
    }
}
