//! Placed references a script moved out of their place in the plugins (MoveTo, SetPos).
//!
//! Render streaming, `crate::script_draw` and `crate::ambient` find a cell's references by
//! where the plugins put them. A reference moved into another cell is in none of those
//! lists where it stands: with the cell it came from not loaded nothing drew it, and a
//! sound marker always sounded from its old place. Honest Hearts' rain is made so: its quest
//! script holds two activators with the rain's particles, and a sound marker, at the player
//! all the time it rains [observed: the plugin's script source], so it rained only near the
//! cell they were placed in; Desert Natural Weathers uses the same objects for the Mojave's
//! and the Capital Wasteland's rain [observed: its scripts].
//!
//! [`Strays`] lists them: told of every move by `crate::RefRepose`, and read once from the
//! world's states when a new or restored world takes the last one's place
//! (`World::presence_epoch`). `script_draw::sync` draws [`Strays::refs`] where they stand
//! while their own cell is not loaded (when it is, what draws that cell's references moves
//! them), and `ambient` plays [`Strays::sounds`] from where they are.
//!
//! Not built: the collision of such a reference (`crate::phys` builds a cell's from its
//! placed references).

use crate::dropped::render_cell;
use crate::music::Space;
use crate::sim::SimState;
use crate::{PlaySet, PlayWorld, RefRepose, RenderCell};
use bevy::prelude::*;
use fnv_sim::FormId;
use fnv_world::{cell_of, WorldIndex};
use std::collections::BTreeMap;

/// A reference in another render cell than its placement's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stray {
    pub home: Option<RenderCell>,
    pub now: RenderCell,
}

/// A sound marker away from its placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StraySound {
    pub space: Space,
    pub at: [f32; 3],
    pub sound: u32,
}

#[derive(Resource, Default, Debug)]
pub struct Strays {
    /// The world they were read from (`World::presence_epoch`).
    world: Option<u64>,
    pub refs: BTreeMap<u32, Stray>,
    pub sounds: BTreeMap<u32, StraySound>,
}

/// The render cell the plugins put a reference in.
fn home(index: &WorldIndex, p: &fnv_sim::refs::PlacedRef) -> Option<RenderCell> {
    let c = index.cells.get(&p.cell?.0)?;
    Some(c.world.map_or(RenderCell::Interior(c.form_id), |world| {
        let (x, y) = cell_of(p.pos[0], p.pos[1]);
        RenderCell::Exterior { world, x, y }
    }))
}

impl Strays {
    /// Look where `id` is now.
    fn look(&mut self, play: &PlayWorld, sim: &SimState, id: u32) {
        self.refs.remove(&id);
        self.sounds.remove(&id);
        let (Some(p), Some(s)) = (sim.refs.get(FormId(id)), sim.world.peek(FormId(id))) else { return };
        if &p.sig != b"REFR" || (s.pos == p.pos && s.cell == p.cell) {
            return;
        }
        let Some(now) = render_cell(play.index, s) else { return };
        let base = play.lo.index.get(&p.base.0).and_then(|d| d.last());
        if base.is_some_and(|d| &play.lo.records[d.plugin as usize][d.ordinal as usize].header.sig == b"SOUN") {
            let space = match now {
                RenderCell::Interior(c) => Space::Interior(c),
                RenderCell::Exterior { world, .. } => Space::World(world),
            };
            self.sounds.insert(id, StraySound { space, at: s.pos, sound: p.base.0 });
            return;
        }
        let home = home(play.index, p);
        if home != Some(now) {
            self.refs.insert(id, Stray { home, now });
        }
    }
}

/// Keep [`Strays`] up to date.
pub(crate) fn note(play: Res<PlayWorld>, sim: Res<SimState>, mut moved: MessageReader<RefRepose>, mut strays: ResMut<Strays>) {
    let world = Some(sim.world.presence_epoch());
    if strays.world != world {
        *strays = Strays { world, ..default() };
        moved.clear();
        for (id, _) in sim.world.placed_states() {
            strays.look(&play, &sim, id.0);
        }
        if !strays.refs.is_empty() || !strays.sounds.is_empty() {
            info!("moved references: {} in another cell than their own, {} sound markers", strays.refs.len(), strays.sounds.len());
        }
        return;
    }
    for m in moved.read() {
        strays.look(&play, &sim, m.form_id);
    }
}

pub struct StraysPlugin;

impl Plugin for StraysPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Strays>().add_systems(Update, note.in_set(PlaySet::Sync).before(crate::script_draw::sync));
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::script_draw::tests::{play_over, record, sub, top};
    use fnv_sim::refs::PlacedRef;

    pub(crate) const HOME: u32 = 0x200;
    pub(crate) const FIELD: u32 = 0x201;
    pub(crate) const ROOM: u32 = 0x202;
    pub(crate) const LAND: u32 = 0x3C;
    pub(crate) const RAIN: u32 = 0x301;
    pub(crate) const HUM: u32 = 0x302;
    const STONE: u32 = 0x100;
    const SOUND: u32 = 0x101;

    /// Two exterior cells of a worldspace and a room; an activator and a sound marker, both
    /// initially disabled, placed in the first cell.
    pub(crate) fn world() -> (PlayWorld, SimState) {
        let refr = |fid: u32, base: u32| record(b"REFR", 0x800, fid, &[sub(b"NAME", base.to_le_bytes().to_vec()), sub(b"DATA", vec![0; 24])]);
        let model = record(b"ACTI", 0, STONE, &[sub(b"EDID", b"TestRain\0".to_vec()), sub(b"MODL", b"test\\rain.nif\0".to_vec())]);
        let sound = record(b"SOUN", 0, SOUND, &[sub(b"EDID", b"TestHum\0".to_vec())]);
        let mut play = play_over(&[top(b"ACTI", &model), top(b"SOUN", &sound), top(b"REFR", &[refr(RAIN, STONE), refr(HUM, SOUND)].concat())]);
        let mut index = WorldIndex::default();
        for (cell, world, grid) in [(HOME, Some(LAND), Some((0, 0))), (FIELD, Some(LAND), Some((5, 0))), (ROOM, None, None)] {
            index.cells.insert(cell, fnv_world::Cell { form_id: cell, world, grid, ..Default::default() });
        }
        play.0.index = Box::leak(Box::new(index));
        let at = |id: u32, base: u32| PlacedRef { base: FormId(base), cell: Some(FormId(HOME)), flags: 0x800, pos: [100.0, 100.0, 0.0], ..crate::sim::placed_ref(id) };
        (play, SimState::over_placed([at(RAIN, STONE), at(HUM, SOUND)]))
    }

    pub(crate) fn put(app: &mut App, id: u32, cell: u32, pos: [f32; 3]) {
        let mut sim = app.world_mut().resource_mut::<SimState>();
        let s = sim.world.get(FormId(id)).unwrap();
        (s.cell, s.pos) = (Some(FormId(cell)), pos);
        app.world_mut().write_message(RefRepose { form_id: id });
    }

    #[test]
    fn a_move_out_of_the_cell_and_back_is_followed_and_a_new_world_is_read_whole() {
        let (play, sim) = world();
        let mut app = App::new();
        app.add_message::<RefRepose>().insert_resource(play).insert_resource(sim).init_resource::<Strays>().add_systems(Update, note);
        app.update();
        assert!(app.world().resource::<Strays>().refs.is_empty() && app.world().resource::<Strays>().sounds.is_empty());
        put(&mut app, RAIN, FIELD, [5.0 * 4096.0 + 10.0, 10.0, 50.0]);
        // The marker only a few steps: a stray sound all the same, it sounds from there.
        put(&mut app, HUM, HOME, [300.0, 100.0, 0.0]);
        app.update();
        let s = app.world().resource::<Strays>();
        let first = RenderCell::Exterior { world: LAND, x: 0, y: 0 };
        assert_eq!(s.refs[&RAIN], Stray { home: Some(first), now: RenderCell::Exterior { world: LAND, x: 5, y: 0 } });
        assert_eq!(s.sounds[&HUM], StraySound { space: Space::World(LAND), at: [300.0, 100.0, 0.0], sound: SOUND });
        assert_eq!((s.refs.len(), s.sounds.len()), (1, 1));
        // The list is of one world: read again from the states when that is another.
        *app.world_mut().resource_mut::<Strays>() = Strays::default();
        app.update();
        let s = app.world().resource::<Strays>();
        assert_eq!((s.refs.len(), s.sounds.len()), (1, 1));
        put(&mut app, RAIN, ROOM, [0.0; 3]);
        app.update();
        assert_eq!(app.world().resource::<Strays>().refs[&RAIN].now, RenderCell::Interior(ROOM));
        put(&mut app, RAIN, HOME, [100.0, 100.0, 0.0]);
        put(&mut app, HUM, HOME, [100.0, 100.0, 0.0]);
        app.update();
        let s = app.world().resource::<Strays>();
        assert!(s.refs.is_empty() && s.sounds.is_empty());
    }
}
