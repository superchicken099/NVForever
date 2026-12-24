//! Caravan at a table in the room in VR (vr/mod.rs), as FNVVR Reborn plays it [observed: the
//! user's FNVVR fork, README "Mini-games in the room"; vr_minigames.cpp, vr_caravan_pick.cpp,
//! vr_caravan_reach.cpp, vr_caravan_values.cpp].
//!
//! - **The table** stands between the player and the challenger: the mat on a counter that is
//!   there, else on a surface of the world at a table's height, else on the game's own diner
//!   table brought for it. The player sits at its near edge, facing the challenger, at their
//!   own height, and is back where they were when the menu closes; both changes behind black
//!   ([`lay`], [`table_in_room`]). Its cards are the size of real ones: the menu's frame
//!   (`nvf_play::caravan::screen`), laid out as the flat table is, 1 mm to 1.65 of its units.
//! - **The player's cards** are a fan in the left hand, on the table while that controller is
//!   not tracked. The right laser takes one with its trigger; either laser then points at the
//!   place for it on the mat, green, and its trigger lays it there. B throws the chosen card
//!   away, B held a caravan (red), Y cancels ([`TableButtons`]). The stick still chooses.
//! - **The deck** is built from two rows of cards on the mat: the deck's face up in the far
//!   one, the others in the near one; a card clicked goes to the other.
//! - **The challenger** looks at the player, and at the table while cards move or it thinks;
//!   holds its cards in a raised hand while the game is on, and reaches for a card with the
//!   other one to lay it down ([`reach`]).
//! - The caravans' values lie on the mat at their ends, how many cards are left beside the
//!   draw piles, and the bets pile up on the table's sign.
//! - The interface panel keeps the menu's words and buttons, over the table (vr/stereo.rs).
//!
//! Lengths on the table are the game scene's own, 25 mm each ([`UNIT`] frame units): x to the
//! right, y away from the player, z up off the mat [observed: `nv_caravan-table.nif`].

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::math::Affine3A;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use fnv_sim::FormId;
use nvf_assets::model::ModelCtx;
use nvf_assets::nif_material;
use nvf_play::caravan::screen::{active_preview, builder_row, place, places, table_cards, value_display, TableCard, CARD};
use nvf_play::caravan::{CaravanInput, CaravanScreen, Pick, Session, Stage};
use nvf_play::pause::AidTime;
use nvf_play::space::{to_bevy, to_game};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};

use super::console_keyboard::{Ink, Sheet};
use super::input::VrInput;
use super::laser::VrLaser;
use super::{VrState, UNITS_PER_METER};
use crate::caravan_view::{move_money, on_table, place_cards, place_money, turn, Table, GONE_SECONDS, MM};
use crate::darts_arm::{rot, solve, world_of};
use crate::limbs::ActorRig;

/// Frame units to the scene's unit (25 mm), and the scene's origin in the frame (y down).
const UNIT: f32 = 25.0 * MM;
const ORIGIN: Vec2 = Vec2::new(427.0, 109.0);
/// Game units to the scene's unit.
const UNIT_GAME: f32 = UNITS_PER_METER / 40.0;
/// The mat, scene units: its left, near, right and far edges [observed: the planks' shape].
const MAT: [f32; 4] = [-28.0, -21.0, 28.9, 14.7];
/// The planks' top in the table's model; the shapes on them are lowered by it.
const PLANKS_TOP: f32 = 1.1;
/// The eye sits this far behind the near edge, scene units (25 cm).
const SEAT: f32 = MAT[1] - 10.0;

/// The far edge stops this far before the challenger's feet, and the challenger may stand so
/// far away for the table to go between the two, game units.
const GAP: f32 = 20.0;
const REACH: f32 = 300.0;
/// A surface that takes the mat is this high over the player's feet, and flat within this.
const SURFACE: (f32, f32) = (55.0, 110.0);
const RAY_TOP: f32 = 120.0;
const FLAT: f32 = 3.0;
/// The counter is looked for in steps of this, its edges found to this.
const SCAN_STEP: f32 = 5.0;
const SCAN_PRECISION: f32 = 0.5;
/// The mat shrinks to a counter's depth down to this, then hangs over each edge by this at
/// most.
const SHRINK_LEAST: f32 = 0.85;
const OVERHANG: f32 = 8.0;

/// The game's table brought when no surface takes the mat: 117 by 57 units, its top so high
/// over its origin, its long side along its +X; its middle goes under the mat's.
const DINER_TABLE: &str = "meshes\\furniture\\dinertable01_nv.nif";
const DINER_TOP: f32 = 55.3;
const MAT_MIDDLE: Vec2 = Vec2::new(0.45, -3.15);
/// The game's Caravan table: of its shapes the sign the bets go on and its shade, the carved
/// names and what lies beside the cards; its planks only without a table under them.
const TABLE_MODEL: &str = "meshes\\terminals\\nv_caravan\\nv_caravan-table.nif";
const SHOWN: [&str; 4] = ["Plane02:0", "Object03:0", "Object02:0", "Cylinder03:0"];
const PLANKS_SHAPE: &str = "Table:0";
const NAMES_SHAPE: &str = "Object02:0";
/// The sign's middle, scene units.
const SIGN: Vec2 = Vec2::new(-17.1, -10.21);
/// Half the side of the square on it the bets pile up in, frame units.
const POT_HALF: f32 = 290.0;

/// Seconds the view comes back from black as the table opens and after it closes, and goes to
/// black in as it closes (the end of the menu's own half second).
const FADE_IN: f32 = 0.5;
const FADE_OUT: f32 = 0.3;

/// The fan in the left hand, metres and directions in the controller's raw pose (Reborn's):
/// where the cards are held, their tips' way and their faces'.
const HOLD: Vec3 = Vec3::new(0.025, 0.01, 0.0);
const TIPS: Vec3 = Vec3::new(0.0, -0.9, -0.45);
const FACES: Vec3 = Vec3::new(1.0, 0.0, 0.3);
/// The grip pose in the raw one: turned about +X, and its place (the left hand's)
/// [observed: Reborn's vr_openxr_actions.cpp `vrOpenXrTouchRawPoseInGrip`].
const GRIP_TURN_DEG: f32 = 20.6;
const GRIP_AT: Vec3 = Vec3::new(0.007, -0.00183, 0.10195);
/// The fan's cards: radians from one to the next, how far under the hold they meet, from there
/// to a card's middle, how much nearer each is, and how far the chosen one stands out (scene
/// units).
const FAN_STEP: f32 = 0.229;
const FAN_PIVOT: f32 = -1.65;
const FAN_REACH: f32 = 3.6;
const FAN_LAYER: f32 = 0.035;
const FAN_RAISED: f32 = 0.6;

/// The challenger's cards in the hand bone's frame (game units, then a direction), their backs'
/// way on the table, radians between two, from the hold to a card's middle, and how much
/// further each is (scene units).
const FOE_GRIP: Vec3 = Vec3::new(8.3, 2.2, 2.1);
const FOE_TIPS: Vec3 = Vec3::new(0.0, 0.87, -0.49);
const FOE_BACKS: Vec3 = Vec3::new(0.0, -1.0, 0.3);
const FOE_STEP: f32 = 0.16;
const FOE_REACH: f32 = 1.4;
const FOE_LAYER: f32 = 0.04;
/// The fingers' ends in the hand bone's frame.
const FOE_FINGERS: Vec3 = Vec3::new(8.3, 0.0, 0.0);
/// A hand this much over the other is raised, and lowered again under the second.
const RAISED: (f32, f32) = (15.0, 10.0);
/// The idle that raises it: reading a paper held in one hand (`LooseReadPaperOnHandA`; the
/// paper is not shown). Asked for again when it ends, at most so often (seconds).
const RAISE_HAND: FormId = FormId(0x0005_DB21);
const ASK_AGAIN: f32 = 1.5;

/// Seconds the challenger's hand takes to its fan, to carry the card and back; a card of the
/// player's on its way; one drawn or thrown down; how far apart cards dealt together start.
const REACH_TIME: f32 = 0.4;
const CARRY_TIME: f32 = 0.55;
const RETURN_TIME: f32 = 0.45;
const OWN_TIME: f32 = 0.9;
const DRAW_TIME: f32 = 0.5;
const DEAL_GAP: f32 = 0.08;
/// How high a card rises half way, scene units, and how fast one closes on a place that moves
/// a little (per second).
const ARC: f32 = 2.0;
const CLOSE_RATE: f32 = 12.0;
/// Cards lie this far over each other, frame units (half a millimetre), and one of a draw pile
/// is so thick.
const LAYER: f32 = 0.8;
const PILE_CARD: f32 = 0.5;

/// A place is taken from so far off (scene units), and the one it has keeps it by this much.
const SNAP: f32 = 3.0;
const STICKY: f32 = 0.4;
/// B held so long throws a caravan away.
const HOLD_SECONDS: f32 = 0.6;
/// The triggers press past this and let go under the second (vr/laser.rs), and the stick has
/// the choice past this.
const PRESS: f32 = 0.55;
const RELEASE: f32 = 0.4;
const STICK: f32 = 0.2;

/// The deck's two rows: the middle of the mat, how far apart cards lie, how many each side, the
/// rows' middles (frame, y down), and how much bigger the middle card is.
const ROW_MIDDLE: f32 = 446.0;
const ROW_STEP: f32 = 53.0;
const ROW_SHOWN: usize = 12;
const ROWS: [f32; 2] = [330.0, 640.0];
const ROW_CHOSEN: f32 = 1.2;

/// The values' plates, frame units; where they lie (scene units): the rows', and the piles'.
const PLATE: Vec2 = Vec2::new(81.5, 48.0);
const VALUES_Y: [f32; 2] = [-19.6, 4.8];
const PILES_AT: [Vec2; 2] = [Vec2::new(26.3, -9.65), Vec2::new(26.3, -4.38)];
/// Their picture: four by two cells, and a cell's size.
const CELL: UVec2 = UVec2::new(128, 76);
const PLATE_ALPHA: f32 = 0.6;

/// The lamp over the table: how high (scene units), its brightness and reach [design: a dim
/// bar's cards can be read, the room stays as it is].
const LAMP_UP: f32 = 26.0;
const LAMP: f32 = 0.35;
const LAMP_REACH: f32 = 110.0;

const PLAYER: usize = 0;
const OPPONENT: usize = 1;

/// A point of the scene in the table's space (the frame's units, y up the screen).
fn on_frame(p: Vec2) -> Vec2 {
    Vec2::new(ORIGIN.x + p.x * UNIT, -ORIGIN.y + p.y * UNIT)
}

/// [`on_frame`] undone.
fn on_scene(p: Vec2) -> Vec2 {
    Vec2::new((p.x - ORIGIN.x) / UNIT, (p.y + ORIGIN.y) / UNIT)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---- Where the table goes ----

/// Where the scene lies in the game: its origin on the surface, the way its y goes, its size
/// (1: real cards), and whether it needs a table of its own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub origin: Vec3,
    pub towards: Vec2,
    pub scale: f32,
    pub own_table: bool,
}

impl Place {
    fn right(&self) -> Vec2 {
        Vec2::new(self.towards.y, -self.towards.x)
    }

    /// A point of the scene in the game.
    fn point(&self, p: Vec3) -> Vec3 {
        let k = UNIT_GAME * self.scale;
        self.origin + (self.right() * p.x * k + self.towards * p.y * k).extend(p.z * k)
    }

    /// Bevy's turn that takes −Z the way the scene's y goes.
    fn turn(&self) -> Quat {
        Quat::from_rotation_y((-self.towards.x).atan2(self.towards.y))
    }

    /// The scene in Bevy's world, in the frame's units.
    fn holder(&self) -> Transform {
        Transform { translation: to_bevy(self.origin.to_array()), rotation: self.turn(), scale: Vec3::splat(UNIT_GAME * self.scale / UNIT) }
    }
}

/// The table's space under its holder: the game's axes in Bevy's, the scene's origin at the
/// holder's.
fn space_in_holder() -> Transform {
    let rotation = Quat::from_rotation_x(-FRAC_PI_2);
    Transform { translation: rotation * Vec3::new(-ORIGIN.x, ORIGIN.y, 0.0), rotation, scale: Vec3::ONE }
}

/// A counter on the way to the challenger: its edges from the player, and its top.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Counter {
    front: f32,
    back: f32,
    top: f32,
}

/// The first surface at a table's height on the way from `feet`, up to `end` away. `top`: the
/// surface's height under a point, if it is a table's.
fn counter(feet: Vec2, towards: Vec2, end: f32, top: &mut dyn FnMut(Vec2) -> Option<f32>) -> Option<Counter> {
    let mut found: Option<(f32, Counter)> = None;
    let mut t = 0.0;
    // The edge between a distance off the counter and one on it.
    let edge = |mut off: f32, mut on: f32, z: f32, top: &mut dyn FnMut(Vec2) -> Option<f32>| {
        while (on - off).abs() > SCAN_PRECISION {
            let middle = 0.5 * (on + off);
            if top(feet + towards * middle).is_some_and(|h| (h - z).abs() <= FLAT) {
                on = middle;
            } else {
                off = middle;
            }
        }
        on
    };
    while t <= end {
        let z = top(feet + towards * t);
        match (&mut found, z) {
            (None, Some(z)) => found = Some((t, Counter { front: t, back: t, top: z })),
            (None, None) => {}
            (Some((_, c)), z) if z.is_none_or(|z| (z - c.top).abs() > FLAT) => {
                c.back = edge(t, t - SCAN_STEP, c.top, top);
                break;
            }
            (Some((_, c)), _) => c.back = t,
        }
        t += SCAN_STEP;
    }
    let (first, mut c) = found?;
    c.front = if first > 0.0 { edge(first - SCAN_STEP, first, c.top, top) } else { 0.0 };
    c.back = c.back.max(first);
    Some(c)
}

/// The mat in the middle of `c`, shrunk to its depth as far as may be; `None` when it is too
/// narrow. A counter shorter than the mat is wide still takes it.
fn on_counter(feet: Vec3, towards: Vec2, c: Counter) -> Option<Place> {
    let depth = c.back - c.front;
    let mat = (MAT[3] - MAT[1]) * UNIT_GAME;
    let scale = (depth / mat).clamp(SHRINK_LEAST, 1.0);
    if mat * scale - depth > 2.0 * OVERHANG {
        return None;
    }
    let k = UNIT_GAME * scale;
    let along = 0.5 * (c.front + c.back) - 0.5 * (MAT[1] + MAT[3]) * k;
    let right = Vec2::new(towards.y, -towards.x);
    let at = feet.truncate() + towards * along - right * (0.5 * (MAT[0] + MAT[2]) * k);
    Some(Place { origin: at.extend(c.top), towards, scale, own_table: false })
}

/// Where the table goes (game space): between the player's `feet` and the `challenger`'s, or
/// before the `eye` the way it faces when nobody near sits across. `top`: the height of the
/// surface under a point, if it is one a table could have.
pub fn lay(feet: Vec3, challenger: Option<Vec3>, eye: Vec2, facing: Vec2, top: &mut dyn FnMut(Vec2) -> Option<f32>) -> Place {
    let near = challenger.map(|c| (c - feet, c)).filter(|(d, _)| {
        let distance = d.truncate().length();
        distance > 1e-3 && distance <= REACH && d.z.abs() <= SURFACE.1
    });
    let Some((d, other)) = near else {
        let origin = eye - facing * (SEAT * UNIT_GAME);
        return Place { origin: origin.extend(feet.z + DINER_TOP), towards: facing, scale: 1.0, own_table: true };
    };
    let distance = d.truncate().length();
    let towards = d.truncate() / distance;
    if distance > GAP {
        if let Some(p) = counter(feet.truncate(), towards, distance - GAP, top).and_then(|c| on_counter(feet, towards, c)) {
            return p;
        }
    }
    let origin = other.truncate() - towards * (GAP + MAT[3] * UNIT_GAME);
    let mut p = Place { origin: origin.extend(feet.z + DINER_TOP), towards, scale: 1.0, own_table: true };
    // A surface under the whole mat.
    let points = [(0.5 * (MAT[0] + MAT[2]), 0.5 * (MAT[1] + MAT[3])), (MAT[0], MAT[1]), (MAT[2], MAT[1]), (MAT[0], MAT[3]), (MAT[2], MAT[3])];
    let heights: Vec<f32> = points.iter().filter_map(|(x, y)| top(p.point(Vec3::new(*x, *y, 0.0)).truncate())).collect();
    if heights.len() == points.len() {
        let (low, high) = heights.iter().fold((f32::MAX, f32::MIN), |(l, h), z| (l.min(*z), h.max(*z)));
        if high - low <= FLAT {
            p.origin.z = high;
            p.own_table = false;
        }
    }
    p
}

// ---- The cards in the hands ----

/// A frame whose y is `up`, its z as near `face` as that lets it (Reborn's
/// `vrCaravanFanInHand`).
fn fan_frame(up: Vec3, face: Vec3) -> Quat {
    let u = up.normalize_or(Vec3::Y);
    let n = (face - u * face.dot(u)).try_normalize().unwrap_or_else(|| u.any_orthonormal_vector());
    Quat::from_mat3(&Mat3::from_cols(u.cross(n), u, n))
}

/// Card `i` of `n` in the player's fan (its frame: x right, y up the cards, z out of their
/// faces; the frame's units).
fn fan_card(i: usize, n: usize, raised: bool) -> Transform {
    let angle = (i as f32 - 0.5 * (n.max(1) - 1) as f32) * FAN_STEP;
    let up = Vec3::new(angle.sin(), angle.cos(), 0.0);
    let reach = FAN_REACH + if raised { FAN_RAISED } else { 0.0 };
    let at = Vec3::new(0.0, FAN_PIVOT, FAN_LAYER * i as f32) + up * reach;
    Transform::from_translation(at * UNIT).with_rotation(Quat::from_rotation_z(-angle))
}

/// Card `i` of `n` in the challenger's fan (its frame's z the backs' way), its face shown
/// instead with `open` (BetterCaravan's cards laid open).
fn foe_card(i: usize, n: usize, open: bool) -> Transform {
    let angle = (i as f32 - 0.5 * (n.max(1) - 1) as f32) * FOE_STEP;
    let up = Vec3::new(angle.sin(), angle.cos(), 0.0);
    let out = if open { Vec3::Z } else { Vec3::NEG_Z };
    let rotation = Quat::from_mat3(&Mat3::from_cols(up.cross(out), up, out));
    Transform::from_translation((up * FOE_REACH + Vec3::Z * (FOE_LAYER * i as f32)) * UNIT).with_rotation(rotation)
}

/// The fan's frame for a left grip pose in the world (Bevy space, game units; its own size).
fn fan_in_hand(grip: &Transform) -> Transform {
    // The raw pose from the grip's.
    let raw = grip.rotation * Quat::from_rotation_x(GRIP_TURN_DEG.to_radians()).inverse();
    let at = grip.translation + raw * ((HOLD - GRIP_AT) * UNITS_PER_METER);
    Transform::from_translation(at).with_rotation(raw * fan_frame(TIPS, FACES))
}

/// Where the challenger's hand is, playing a card, some seconds after it began.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Reaching {
    /// How far the hand has left its pose for the card.
    weight: f32,
    done: bool,
}

fn reach(time: f32) -> Reaching {
    let back = time - REACH_TIME - CARRY_TIME;
    if back >= RETURN_TIME {
        return Reaching { weight: 0.0, done: true };
    }
    let weight = if back > 0.0 { 1.0 - smooth(back / RETURN_TIME) } else { smooth(time / REACH_TIME) };
    Reaching { weight, done: false }
}

// ---- A card on its way ----

/// What a card lies in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    Mat,
    Hand,
    Foe,
}

/// The hands' fans in the table's space this frame.
#[derive(Default, Clone, Copy)]
struct Fans {
    hand: Option<Transform>,
    foe: Option<Transform>,
}

impl Fans {
    fn place(&self, anchor: Anchor, local: &Transform) -> Transform {
        let frame = match anchor {
            Anchor::Mat => None,
            Anchor::Hand => self.hand,
            Anchor::Foe => self.foe,
        };
        frame.map_or(*local, |f| f.mul_transform(*local))
    }
}

struct Flight {
    from: Transform,
    /// Still a card of the challenger's fan until the hand has it.
    held: Option<Transform>,
    wait: f32,
    time: f32,
    length: f32,
}

/// Where a card is and what it lies in.
struct Motion {
    anchor: Anchor,
    local: Transform,
    /// In the table's space, as last drawn.
    at: Transform,
    flight: Option<Flight>,
}

impl Motion {
    fn resting(anchor: Anchor, local: Transform) -> Motion {
        Motion { anchor, local, at: local, flight: None }
    }

    /// Off to a place in something else, from where it is.
    fn fly(&mut self, anchor: Anchor, goal: Transform, held: Option<Transform>, wait: f32, length: f32) {
        *self = Motion { anchor, local: goal, at: self.at, flight: Some(Flight { from: self.at, held, wait, time: 0.0, length }) };
    }

    fn step(&mut self, fans: &Fans, goal: Transform, dt: f32) {
        let close = 1.0 - (-CLOSE_RATE * dt).exp();
        self.local.translation = self.local.translation.lerp(goal.translation, close);
        self.local.rotation = self.local.rotation.slerp(goal.rotation, close);
        self.local.scale = self.local.scale.lerp(goal.scale, close);
        let to = fans.place(self.anchor, &self.local);
        let Some(f) = &mut self.flight else {
            self.at = to;
            return;
        };
        if f.wait > 0.0 {
            f.wait -= dt;
            if let Some(held) = f.held.filter(|_| fans.foe.is_some()) {
                f.from = fans.place(Anchor::Foe, &held);
            }
            self.at = f.from;
            return;
        }
        f.time += dt;
        let w = smooth(f.time / f.length);
        let mut at = f.from;
        at.translation = f.from.translation.lerp(to.translation, w) + Vec3::Z * (ARC * UNIT * (PI * w).sin());
        at.rotation = f.from.rotation.slerp(to.rotation, w);
        at.scale = f.from.scale.lerp(to.scale, w);
        self.at = at;
        if f.time >= f.length {
            self.flight = None;
        }
    }
}

// ---- Pointing and pressing ----

/// How far along a ray it meets a card (`card`: the unit square's place), either side.
fn ray_card(origin: Vec3, dir: Vec3, card: &Affine3A) -> Option<f32> {
    let into = card.inverse();
    let (o, d) = (into.transform_point3(origin), into.transform_vector3(dir));
    if d.z.abs() < 1e-9 {
        return None;
    }
    let t = -o.z / d.z;
    let at = o + d * t;
    (t > 0.0 && at.x.abs() <= 0.5 && at.y.abs() <= 0.5).then_some(t)
}

/// The place nearest `at` within `reach`; the `current` one keeps the choice while no other is
/// clearly nearer (Reborn's `vrNearestPoint`). `spots`: middles and half sizes that count as on
/// them.
fn nearest(spots: &[(Vec2, Vec2)], at: Vec2, current: Option<usize>, reach: f32) -> Option<usize> {
    let far = |i: usize| {
        let (c, half) = spots[i];
        let d = ((at - c).abs() - half).max(Vec2::ZERO).length();
        (d, if current == Some(i) { d - STICKY } else { d })
    };
    (0..spots.len()).map(|i| (i, far(i))).filter(|(_, (d, _))| *d <= reach).min_by(|a, b| a.1 .1.total_cmp(&b.1 .1)).map(|(i, _)| i)
}

/// What B and Y ask for at the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    DiscardCard,
    DiscardTrack,
    Cancel,
}

/// B and Y while a game is played (Reborn's `VrCaravanButtons`): B let go discards the chosen
/// card, held it throws a caravan away, and while a place is being chosen it goes back as Y
/// always does.
#[derive(Default)]
pub struct TableButtons {
    held: Option<f32>,
    used: bool,
    option: bool,
}

impl TableButtons {
    /// Buttons held as the table comes up do nothing until they are let go.
    fn pressed() -> TableButtons {
        TableButtons { held: Some(0.0), used: true, option: true }
    }

    fn update(&mut self, back: bool, option: bool, choosing: bool, dt: f32) -> Option<Command> {
        let fresh_option = option && !std::mem::replace(&mut self.option, option);
        match (back, self.held) {
            (true, None) => {
                (self.held, self.used) = (Some(0.0), choosing);
                if choosing {
                    return Some(Command::Cancel);
                }
            }
            (true, Some(t)) => {
                self.held = Some(t + dt);
                if !self.used && t + dt >= HOLD_SECONDS {
                    self.used = true;
                    if !choosing {
                        return Some(Command::DiscardTrack);
                    }
                }
            }
            (false, Some(_)) => {
                self.held = None;
                if !std::mem::take(&mut self.used) && !choosing {
                    return Some(Command::DiscardCard);
                }
            }
            (false, None) => {}
        }
        fresh_option.then_some(Command::Cancel)
    }
}

/// Whether the triggers are the table's this frame, not the pad's. While the deck is put
/// together only with a laser on the table (`met`), as in Reborn: elsewhere the right one is
/// the pad's, which begins the game ("Play Caravan"). A pull begun on the table stays the
/// table's until it is let go (`pulling`), or a laser that slid off a card would begin it.
fn table_has_triggers(stage: Stage, met: bool, pulling: bool) -> bool {
    match stage {
        Stage::Play => true,
        Stage::Deck => met || pulling,
        _ => false,
    }
}

/// What a laser meets on the table.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Met {
    /// A card of the player's hand.
    Card(usize),
    /// A card of the deck's rows: the row, and which of the player's cards.
    Row(usize, usize),
    /// A point of the mat, scene units.
    Mat(Vec2),
}

// ---- The table in the room ----

/// The challenger at the table.
#[derive(Default)]
struct Foe {
    actor: Option<Entity>,
    /// The hand that holds the cards (0 left, 1 right).
    raised: Option<usize>,
    /// Asked to raise a hand; when next.
    asked: bool,
    ask_at: f32,
    looks_at_table: Option<bool>,
    /// The card it is laying down, and for how long.
    laying: Option<(Entity, f32)>,
}

struct Values {
    ink: Ink,
    sheet: Handle<Image>,
    cells: [Entity; 8],
    painted: Vec<Option<(String, [u8; 3])>>,
}

struct Built {
    entities: Vec<Entity>,
    place: Place,
    /// The table's space in the world.
    space: Affine3A,
    table: Table,
    motions: HashMap<Entity, Motion>,
    marks: Vec<Entity>,
    mark_mesh: Handle<Mesh>,
    /// Green and red, bright and faint.
    mark_looks: [[Handle<StandardMaterial>; 2]; 2],
    values: Option<Values>,
    piles: [Entity; 2],
    foe: Foe,
    buttons: TableButtons,
    /// The view before: the stage's yaw and its centre; and the centre at the table.
    before: (f32, Vec3),
    centre: Vec3,
    /// The triggers held, the hand that chose last, what the lasers chose last, whether the
    /// stick has the choice, the caravan B held was on.
    held: [bool; 2],
    active: usize,
    chosen: Option<Met>,
    by_stick: bool,
    throw_away: Option<(usize, u32)>,
}

#[derive(Resource, Default)]
pub struct RoomTable {
    built: Option<Built>,
    /// How black the view is for the change of place (vr/splatter.rs).
    pub fade: f32,
    /// The player's cards and the deck's rows as last drawn, in the world: the unit square's
    /// place.
    hand: Vec<Affine3A>,
    rows: Vec<(usize, usize, Affine3A)>,
    /// The triggers, and B and Y, are the table's, not the pad's (vr/input.rs).
    pub takes_triggers: bool,
    pub takes_buttons: bool,
    moving: bool,
}

impl RoomTable {
    /// The table stands in the room.
    pub fn stands(&self) -> bool {
        self.built.is_some()
    }
}

/// Game space's x and y in Bevy's x and z.
fn flat(p: Vec3) -> Vec2 {
    let g = to_game(p);
    Vec2::new(g[0], g[1])
}

/// The bets' ground: a square in the middle of the frame, which lies on the sign.
fn sign_ground(pad: f32) -> Vec<(Vec2, Vec2)> {
    let (w, h) = (nvf_play::caravan::screen::FRAME_W, 960.0);
    let (lo, hi) = (Vec2::new(w, h) / 2.0 - POT_HALF + pad, Vec2::new(w, h) / 2.0 + POT_HALF - pad);
    vec![
        (Vec2::ZERO, Vec2::new(lo.x, h)),
        (Vec2::new(hi.x, 0.0), Vec2::new(w, h)),
        (Vec2::new(lo.x, 0.0), Vec2::new(hi.x, lo.y)),
        (Vec2::new(lo.x, hi.y), Vec2::new(hi.x, h)),
    ]
}

/// A flat square's look for the eyes alone: unlit, seen from above.
fn plain(picture: Option<Handle<Image>>, colour: Color) -> StandardMaterial {
    StandardMaterial { base_color: colour, base_color_texture: picture, unlit: true, fog_enabled: false, alpha_mode: AlphaMode::Blend, ..default() }
}

fn eyes_only() -> (RenderLayers, NotShadowCaster, NotShadowReceiver) {
    (RenderLayers::layer(super::stereo::HUD_LAYER), NotShadowCaster, NotShadowReceiver)
}

/// A picture made here.
fn picture(size: UVec2, px: Vec<u8>) -> Option<Image> {
    let mut image = nvf_assets::texture::checked_image(size.x, size.y, 1, TextureFormat::Rgba8UnormSrgb, px).map_err(|e| warn!("VR: Caravan table: {e}")).ok()?;
    image.asset_usage = RenderAssetUsages::default();
    image.sampler = bevy::image::ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor::linear());
    Some(image)
}

/// A place's mark: a card's outline and a faint fill.
fn paint_mark() -> (UVec2, Vec<u8>) {
    let size = UVec2::new(CARD.x as u32, CARD.y as u32);
    let mut s = Sheet::new(size);
    let (w, h, t) = (size.x as f32, size.y as f32, 6.0);
    s.fill([0.0, 0.0, w, h], [255.0; 3], 0.22);
    for r in [[0.0, 0.0, w, t], [0.0, h - t, w, h], [0.0, t, t, h - t], [w - t, t, w, h - t]] {
        s.fill(r, [255.0; 3], 0.9);
    }
    (size, s.bytes())
}

/// The plates' picture: a rounded dark plate and its text in each cell that has one.
fn paint_values(ink: &Ink, cells: &[Option<(String, [u8; 3])>]) -> Vec<u8> {
    let mut s = Sheet::new(CELL * UVec2::new(4, 2));
    let cell = CELL.as_vec2();
    for (i, c) in cells.iter().enumerate() {
        let Some((text, colour)) = c else { continue };
        let at = Vec2::new((i % 4) as f32, (i / 4) as f32) * cell;
        let (half, round) = (cell * 0.5 - 1.0, 14.0);
        for y in 0..CELL.y {
            for x in 0..CELL.x {
                let q = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5) - cell * 0.5).abs() - half + round;
                let out = q.max(Vec2::ZERO).length() + q.max_element().min(0.0) - round;
                s.over((at.x as u32 + x) as usize, (at.y as u32 + y) as usize, [0.0; 3], PLATE_ALPHA * (0.5 - out).clamp(0.0, 1.0));
            }
        }
        let high = ink.font.glyph_of('8').ascent.max(1.0);
        let scale = (0.56 * cell.y / high).min((cell.x - 18.0) / ink.font.width(text).max(1.0));
        s.print_at(ink, text, at + cell * 0.5, scale, colour.map(f32::from), 1.0);
    }
    s.bytes()
}

/// A plate's mesh: its cell of the picture.
fn plate_mesh(i: usize) -> Mesh {
    let (u, v) = ((i % 4) as f32 / 4.0, (i / 4) as f32 / 2.0);
    let mut m = Mesh::from(Rectangle::new(PLATE.x, PLATE.y));
    // (Bevy's rectangle: top right, top left, bottom left, bottom right.)
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[u + 0.25, v], [u, v], [u, v + 0.5], [u + 0.25, v + 0.5]]);
    m
}

/// Puts the table together at `place`.
fn build(commands: &mut Commands, models: &mut ModelCtx, plain_looks: &mut Assets<StandardMaterial>, p: Place, before: (f32, Vec3), centre: Vec3) -> Built {
    let holder_at = p.holder();
    let space_at = space_in_holder();
    let holder = commands.spawn((Name::new("Caravan table in the room"), holder_at, Visibility::Inherited)).id();
    let space = commands.spawn((space_at, Visibility::Inherited, ChildOf(holder))).id();
    let mut entities = vec![holder];

    // The game's diner table under the mat.
    let mut stood = !p.own_table;
    if p.own_table {
        match models.model(DINER_TABLE) {
            Some(m) => {
                let at = p.point(MAT_MIDDLE.extend(0.0)) - Vec3::Z * DINER_TOP;
                let stand = commands.spawn((Name::new("Caravan's own table"), Transform::from_translation(to_bevy(at.to_array())).with_rotation(p.turn() * Quat::from_rotation_x(-FRAC_PI_2)), Visibility::Inherited)).id();
                for s in &m.shapes {
                    commands.spawn((Mesh3d(s.mesh.clone()), MeshMaterial3d(s.material.clone()), Transform::from_matrix(Mat4::from(m.root * s.transform)), Visibility::Inherited, ChildOf(stand)));
                }
                entities.push(stand);
                stood = true;
            }
            None => warn!("VR: {DINER_TABLE} is not in the game's data: the Caravan planks lie on nothing"),
        }
    }

    // The game's Caravan table's own things.
    match models.model_with_cpu(TABLE_MODEL) {
        Some(m) => {
            let scene = Affine3A::from_scale_rotation_translation(Vec3::splat(UNIT), Quat::IDENTITY, Vec3::new(ORIGIN.x, -ORIGIN.y, -PLANKS_TOP * UNIT));
            for s in &m.shapes {
                let name = s.name.as_deref().unwrap_or("");
                let is = |n: &str| name.eq_ignore_ascii_case(n);
                if !(SHOWN.iter().any(|n| is(n)) || (is(PLANKS_SHAPE) && !stood)) {
                    continue;
                }
                let mut at = scene * m.root * s.transform;
                if is(NAMES_SHAPE) {
                    // The names a hair over the surface, wherever the planks had them.
                    let low = s.cpu.as_ref().and_then(|c| c.attribute(Mesh::ATTRIBUTE_POSITION)).and_then(|a| a.as_float3()).map(|v| v.iter().map(|q| at.transform_point3(Vec3::from_array(*q)).z).fold(f32::MAX, f32::min));
                    at.translation.z += 0.4 - low.unwrap_or(0.4);
                }
                commands.spawn((Name::new(format!("Caravan {name}")), Mesh3d(s.mesh.clone()), MeshMaterial3d(s.material.clone()), Transform::from_matrix(Mat4::from(at)), Visibility::Inherited, ChildOf(space)));
            }
        }
        None => warn!("VR: {TABLE_MODEL} is not in the game's data: the Caravan table is bare"),
    }
    let lamp = on_frame(MAT_MIDDLE).extend(LAMP_UP * UNIT);
    commands.spawn((
        Name::new("Caravan table lamp"),
        PointLight { color: Color::srgb(1.0, 0.9, 0.76), intensity: crate::lights::lumens(LAMP, crate::sky::light_unit()), range: LAMP_REACH, shadow_maps_enabled: false, ..default() },
        Transform::from_translation(lamp),
        ChildOf(space),
    ));

    // The bets, piling up on the sign.
    let middle = on_table(Vec2::new(nvf_play::caravan::screen::FRAME_W / 2.0, 480.0));
    let pot = commands.spawn((Transform::from_translation((on_frame(SIGN) - middle).extend(0.45 * UNIT)), Visibility::Inherited, ChildOf(space))).id();
    let table = Table::new(&mut models.meshes, space, pot, RenderLayers::layer(0));

    // The draw piles under their top cards.
    let block = models.meshes.add(Cuboid::new(CARD.x - 1.0, CARD.y - 1.0, 1.0));
    let paper = models.materials.add(nif_material(StandardMaterial { base_color: Color::srgb(0.72, 0.68, 0.58), perceptual_roughness: 0.9, ..default() }));
    let piles = std::array::from_fn(|_| commands.spawn((Name::new("Caravan draw pile"), Mesh3d(block.clone()), MeshMaterial3d(paper.clone()), Transform::default(), Visibility::Hidden, ChildOf(space))).id());

    // The places' marks.
    let (size, px) = paint_mark();
    let look = picture(size, px).map(|i| models.images.add(i));
    let looks = |r: f32, g: f32, b: f32, assets: &mut Assets<StandardMaterial>| [1.0, 0.3].map(|a| assets.add(plain(look.clone(), Color::srgba(r, g, b, a))));
    let mark_looks = [looks(0.15, 0.95, 0.2, plain_looks), looks(0.95, 0.12, 0.08, plain_looks)];
    let mark_mesh = models.meshes.add(Rectangle::new(1.0, 1.0));

    // The values' plates.
    let values = nvf_play::terminal::screen::glyph_coverage(&models.data).and_then(|(font, size, coverage)| {
        let ink = Ink { font, size, coverage };
        let sheet = models.images.add(picture(CELL * UVec2::new(4, 2), paint_values(&ink, &[]))?);
        let look = plain_looks.add(plain(Some(sheet.clone()), Color::WHITE));
        let cells = std::array::from_fn(|i| {
            let mesh = models.meshes.add(plate_mesh(i));
            commands.spawn((Name::new("Caravan value"), Mesh3d(mesh), MeshMaterial3d(look.clone()), Transform::default(), Visibility::Hidden, eyes_only(), ChildOf(space))).id()
        });
        Some(Values { ink, sheet, cells, painted: Vec::new() })
    });
    if values.is_none() {
        warn!("VR: the terminal's font could not be read: no values on the Caravan table");
    }
    Built {
        entities,
        place: p,
        space: holder_at.compute_affine() * space_at.compute_affine(),
        table,
        motions: HashMap::new(),
        marks: Vec::new(),
        mark_mesh,
        mark_looks,
        values,
        piles,
        foe: Foe::default(),
        buttons: TableButtons::pressed(),
        before,
        centre,
        held: [true; 2],
        active: 1,
        chosen: None,
        by_stick: false,
        throw_away: None,
    }
}

/// The deck builder's rows as cards on the mat: the player's cards, the deck's face up in the
/// far row and the others in the near one.
fn builder_cards(s: &Session) -> Vec<(TableCard, usize, usize)> {
    let mut out = Vec::new();
    for (row, y) in ROWS.into_iter().enumerate() {
        for i in builder_row(s, ROW_SHOWN) {
            let form = s.owned[i];
            let off = i as f32 - s.cursor as f32;
            let aside = if off == 0.0 { 0.0 } else { off.signum() * (0.5 * CARD.x * ROW_CHOSEN) };
            let x = ROW_MIDDLE + off * ROW_STEP + aside;
            let card = TableCard { key: format!("b{row}:{:08X}", form.0), form, face_up: (row == 0) == s.in_deck(form), at: Vec2::new(x, y) - CARD / 2.0, size: CARD, raised: i == s.cursor };
            out.push((card, row, i));
        }
    }
    out
}

/// The cards on the table at the menu's stage.
fn cards_of(s: &Session) -> Vec<TableCard> {
    match s.stage {
        Stage::Deck => builder_cards(s).into_iter().map(|c| c.0).collect(),
        Stage::Play => table_cards(s),
        _ => Vec::new(),
    }
}

/// Opens the table with the menu and puts it away after it, and keeps what lies on it.
#[allow(clippy::too_many_arguments)]
pub fn table_in_room(
    mut commands: Commands,
    mut room: ResMut<RoomTable>,
    screen: Res<CaravanScreen>,
    mut state: ResMut<VrState>,
    (player, mut phys, mut script): (Option<Res<nvf_play::player::Player>>, Option<ResMut<nvf_play::phys::PhysState>>, Option<ResMut<nvf_play::script::ScriptState>>),
    mut models: ModelCtx,
    mut plain_looks: ResMut<Assets<StandardMaterial>>,
    (time, real): (AidTime, Res<Time<Real>>),
    rigs: Query<(Entity, &ActorRig, &GlobalTransform)>,
    held: Query<&crate::anim_objects::HeldObjects>,
    mut transforms: Query<&mut Transform>,
    mut visible: Query<&mut Visibility>,
) {
    let room = &mut *room;
    let now = time.elapsed_secs();
    let dt = real.delta_secs().min(0.1);
    let session = screen.0.as_ref();
    let mut game = script.as_deref_mut().and_then(|s| s.rt.as_mut()).map(|rt| &mut rt.game);
    room.fade = (room.fade - dt / FADE_IN).max(0.0);

    let Some(s) = session else {
        if let Some(b) = room.built.take() {
            for e in b.entities {
                commands.entity(e).despawn();
            }
            if let Some(e) = b.foe.actor {
                commands.entity(e).try_remove::<crate::head_look::LookOverride>();
            }
            // Back where the player stood, as they stood in the room; a new middle of the
            // room taken meanwhile stays.
            if state.center == Some(b.centre) {
                (state.yaw_base, state.center) = (b.before.0, Some(b.before.1));
            } else {
                state.center = None;
            }
            state.seat = None;
            room.fade = 1.0;
            (room.hand, room.rows, room.moving) = default();
            (room.takes_triggers, room.takes_buttons) = default();
            info!("VR: the Caravan table is put away: back where you stood");
        }
        // The menu to come draws for the room (or not: no headset on, the flat table).
        nvf_play::caravan::set_in_room(state.tracking && state.center.is_some() && player.is_some());
        return;
    };
    if !nvf_play::caravan::in_room() {
        return;
    }
    if room.built.is_none() {
        let (Some(player), Some(centre)) = (player.as_ref(), state.center) else { return };
        let feet = Vec3::from_array(player.feet);
        let other = rigs.iter().find(|(_, r, _)| r.reference == s.opponent.0).map(|(e, _, g)| (e, Vec3::from_array(to_game(g.translation()))));
        let head = state.to_world(&state.head);
        let facing = {
            let g = to_game(head.rotation * Vec3::NEG_Z);
            Vec2::new(g[0], g[1]).normalize_or(Vec2::Y)
        };
        let mut top = |at: Vec2| {
            let p = phys.as_deref_mut()?;
            let mut filter = p.player.as_ref().map_or_else(fnv_phys::Filter::default, |c| fnv_phys::Filter::excluding(c.key()));
            // Bottles and plates do not make a counter uneven.
            (filter.no_actors, filter.no_dynamic) = (true, true);
            for l in [fnv_phys::layers::TRIGGER, fnv_phys::layers::NON_COLLIDABLE, fnv_phys::layers::INVISIBLE_WALL, fnv_phys::layers::ACTOR_ZONE] {
                filter.exclude_layers.insert(l);
            }
            let (from, down, far) = ([at.x, at.y, feet.z + RAY_TOP], [0.0, 0.0, -1.0], RAY_TOP - SURFACE.0);
            let z = p.world.queries_for_ray(from, down, far, &filter).ray(from, down, far, &filter)?.point[2];
            (z - feet.z <= SURFACE.1).then_some(z)
        };
        let p = lay(feet, other.map(|o| o.1), flat(head.translation), facing, &mut top);
        // The player at its near edge: the head there, looking across it, as high as it is.
        let before = (state.yaw_base, centre);
        let seat = to_bevy(p.point(Vec3::new(0.0, SEAT, 0.0)).to_array());
        let (yaw, _, _) = state.head.rotation.to_euler(EulerRot::YXZ);
        let at_table = Vec3::new(state.head.translation.x, centre.y, state.head.translation.z);
        state.seat = Some(Vec2::new(seat.x, seat.z));
        state.center = Some(at_table);
        state.yaw_base = p.turn().to_euler(EulerRot::YXZ).0 - yaw;
        let mut b = build(&mut commands, &mut models, &mut plain_looks, p, before, at_table);
        b.foe.actor = other.map(|o| o.0);
        info!(
            "VR: the Caravan table stands {} ({:.2} of its size, {:.0} units over the feet), {} {}",
            if p.own_table { "on the game's diner table" } else { "on a surface of the world" },
            p.scale,
            p.origin.z - feet.z,
            game.as_ref().map_or_else(|| s.opponent_name.clone(), |g| g.data.name(s.opponent)),
            other.map_or("not in sight".into(), |o| format!("{:.0} units away", (o.1 - feet).truncate().length())),
        );
        room.built = Some(b);
        room.fade = 1.0;
    }
    let Some(b) = room.built.as_mut() else { return };
    if s.leaving.is_some() {
        // Black by the time the menu is gone.
        let left = s.fade(now) * nvf_play::caravan::LEAVE_SECONDS;
        room.fade = room.fade.max(1.0 - left / FADE_OUT);
    }

    // The cards and the bets.
    let cards = cards_of(s);
    place_cards(&mut commands, &mut models, &mut b.table, s, &cards, now);
    b.table.leaving.retain(|c| {
        let keep = now - c.gone.unwrap_or(now) <= GONE_SECONDS;
        if !keep {
            commands.entity(c.root).despawn();
        }
        keep
    });
    let live: std::collections::HashSet<Entity> = b.table.cards.values().chain(&b.table.leaving).map(|c| c.root).collect();
    b.motions.retain(|e, _| live.contains(e));
    // Those in the player's hand are drawn over the world, as the hand is.
    b.table.draw_over(&mut commands, &mut models, s, |root| b.motions.get(&root).is_some_and(|m| m.anchor == Anchor::Hand));
    let pot = if matches!(s.stage, Stage::Bet | Stage::Deck | Stage::Play) { s.bet.pot() } else { 0 };
    place_money(&mut commands, &mut models, &mut b.table, pot, sign_ground);
    move_money(&mut models, &mut b.table, &mut transforms, &mut visible, dt);

    let mut show = |e: Entity, on: bool| {
        if let Ok(mut v) = visible.get_mut(e) {
            v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        }
    };
    let g = s.game.as_ref().filter(|_| s.stage == Stage::Play);
    for (side, e) in b.piles.iter().enumerate() {
        let left = g.map_or(0, |g| g.sides[side].deck.len());
        show(*e, left > 1);
        if let (Some(d), Ok(mut t)) = (cards.iter().find(|c| c.key == format!("d{side}")), transforms.get_mut(*e)) {
            let high = PILE_CARD * left as f32;
            *t = Transform::from_translation(on_table(d.at + d.size / 2.0).extend(0.5 * high)).with_rotation(turn(&d.key, true)).with_scale(Vec3::new(1.0, 1.0, high.max(0.1)));
        }
    }

    // The places the chosen card can go to, or the caravans to throw away.
    let mine = s.players_turn() && s.stage == Stage::Play;
    let spots = if mine { places(s) } else { Vec::new() };
    let (shown, red) = match &s.pick {
        Pick::Place { at, .. } => (*at, 0),
        Pick::Track { at, .. } => (*at, 1),
        Pick::Hand => (0, 0),
    };
    while b.marks.len() < spots.len() {
        let mark = (Name::new("Caravan place"), Mesh3d(b.mark_mesh.clone()), MeshMaterial3d(b.mark_looks[0][0].clone()), Transform::default(), Visibility::Hidden, eyes_only(), ChildOf(b.table.space));
        b.marks.push(commands.spawn(mark).id());
    }
    for (i, e) in b.marks.iter().enumerate() {
        let Some((at, size, under)) = spots.get(i).filter(|p| p.1.x > 0.0) else {
            show(*e, false);
            continue;
        };
        let z = LAYER * (*under as f32 + 2.0) + if i == shown { 1.0 } else { 0.0 };
        commands.entity(*e).insert((
            Transform::from_translation(on_table(*at + *size / 2.0).extend(z)).with_scale(size.extend(1.0)),
            MeshMaterial3d(b.mark_looks[red][usize::from(i != shown)].clone()),
            Visibility::Inherited,
        ));
    }

    // The values.
    if let Some(v) = &mut b.values {
        let preview = active_preview(s);
        let words = |text: String, colour: Color| {
            let c = colour.to_srgba();
            Some((text, [c.red, c.green, c.blue].map(|x| (x * 255.0).round().clamp(0.0, 255.0) as u8)))
        };
        let mut cells: Vec<Option<(String, [u8; 3])>> = vec![None; 8];
        if let Some(g) = g {
            for (side, row) in VALUES_Y.iter().enumerate() {
                for t in 0..3 {
                    if g.sides[side].caravans[t].cards.is_empty() {
                        continue;
                    }
                    let (text, colour) = value_display(g, side, t, preview.as_ref(), s.better.highlight_winning_caravans);
                    let i = side * 4 + t;
                    cells[i] = words(text, colour);
                    if let Ok(mut at) = transforms.get_mut(v.cells[i]) {
                        let x = place(side, t, 0).x + CARD.x / 2.0;
                        *at = Transform::from_xyz(x, on_frame(Vec2::new(0.0, *row)).y, 8.0);
                    }
                }
                cells[side * 4 + 3] = words(g.sides[side].deck.len().to_string(), nvf_play::interface::amber(255.0));
                if let Ok(mut at) = transforms.get_mut(v.cells[side * 4 + 3]) {
                    *at = Transform::from_translation(on_frame(PILES_AT[side]).extend(3.0));
                }
            }
        }
        for (e, c) in v.cells.iter().zip(&cells) {
            show(*e, c.is_some());
        }
        if v.painted != cells {
            if let Some(mut image) = models.images.get_mut(&v.sheet) {
                image.data = Some(paint_values(&v.ink, &cells));
            }
            v.painted = cells;
        }
    }

    // The challenger: a hand raised with its cards while the game is on, its eyes on the
    // player or, while cards move or it thinks, on the table.
    let on = s.stage == Stage::Play && s.over_at.is_none() && s.leaving.is_none();
    if let Some(game) = game.as_mut() {
        if on && b.foe.actor.is_some() {
            if game.idle_playing(s.opponent) != Some(RAISE_HAND) && now >= b.foe.ask_at {
                b.foe.ask_at = now + ASK_AGAIN;
                let asked = game.ask_idle(s.opponent, RAISE_HAND, fnv_game::idles::IdleSource::Script);
                if !std::mem::replace(&mut b.foe.asked, true) {
                    info!("VR: the Caravan challenger is asked to hold its cards up: {}", if asked { "the idle is there" } else { "the game has no such idle" });
                }
            }
        } else if std::mem::take(&mut b.foe.asked) {
            game.gaps.idle_stops.push(s.opponent);
        }
    }
    if let Some(e) = b.foe.actor {
        for root in held.get(e).iter().flat_map(|h| h.roots()) {
            show(*root, false);
        }
        let table = on && (room.moving || !s.players_turn());
        if b.foe.looks_at_table != Some(table) {
            b.foe.looks_at_table = Some(table);
            let at = if table { crate::head_look::LookAt::Point(b.place.point(MAT_MIDDLE.extend(0.0)).to_array()) } else { crate::head_look::LookAt::Player };
            commands.entity(e).try_insert(crate::head_look::LookOverride(at));
        }
    }
}

/// The lasers on the table, and its buttons: before the menu reads its input.
pub fn point_at_table(
    mut room: ResMut<RoomTable>,
    mut laser: ResMut<VrLaser>,
    (vr, state, time): (Res<VrInput>, Res<VrState>, Res<Time<Real>>),
    mut screen: ResMut<CaravanScreen>,
    mut out: MessageWriter<CaravanInput>,
) {
    laser.blocked = [None; 2];
    let RoomTable { built, hand, rows, takes_triggers, takes_buttons, .. } = &mut *room;
    let (Some(b), Some(s)) = (built.as_mut(), screen.0.as_mut()) else { return };
    let playing = s.stage == Stage::Play && s.leaving.is_none() && s.help.is_none();
    *takes_buttons = playing;
    let dt = time.delta_secs().min(0.1);

    // What each laser meets.
    let into = b.space.inverse();
    let mut met: [Option<(Met, f32)>; 2] = [None; 2];
    for (i, aim) in [vr.hand_l, vr.hand_r].into_iter().enumerate() {
        let Some(aim) = aim.filter(|_| state.tracking) else { continue };
        let aim = state.to_world(&aim);
        let (o, d) = (aim.translation, aim.rotation * Vec3::NEG_Z);
        let mut best: Option<(Met, f32, Quat)> = None;
        let mut take = |m: Met, t: f32, q: Quat| {
            if best.is_none_or(|(_, u, _)| t < u) {
                best = Some((m, t, q));
            }
        };
        match s.stage {
            // The cards in the left hand are the right one's to take.
            Stage::Play if i == 1 => {
                for (k, card) in hand.iter().enumerate() {
                    if let Some(t) = ray_card(o, d, card) {
                        take(Met::Card(k), t, card.to_scale_rotation_translation().1);
                    }
                }
            }
            Stage::Deck => {
                for (row, k, card) in rows.iter() {
                    if let Some(t) = ray_card(o, d, card) {
                        take(Met::Row(*row, *k), t, card.to_scale_rotation_translation().1);
                    }
                }
            }
            _ => {}
        }
        let (lo, ld) = (into.transform_point3(o), into.transform_vector3(d));
        if ld.z < -1e-9 {
            let t = -lo.z / ld.z;
            let at = on_scene((lo + ld * t).truncate());
            if t > 0.0 && at.x >= MAT[0] && at.x <= MAT[2] && at.y >= MAT[1] && at.y <= MAT[3] {
                take(Met::Mat(at), t, b.space.to_scale_rotation_translation().1);
            }
        }
        let Some((m, t, q)) = best else { continue };
        let far = t / UNITS_PER_METER;
        // The panel nearer than that keeps the laser.
        if laser.beams[i].is_some_and(|l| l.2.is_some_and(|p| p < far)) {
            continue;
        }
        met[i] = Some((m, far));
        laser.blocked[i] = Some(far);
        if let Some(l) = laser.beams[i].as_mut() {
            l.2 = Some(far);
        }
        // The dot lies on it, turned to the eyes.
        let q = Quat::from_rotation_y(-state.yaw_base) * q;
        let up = (q * Vec3::Z).dot(state.head.translation - (state.to_stage(o + d * t)));
        laser.lying[i] = Some(if up < 0.0 { q * Quat::from_rotation_y(PI) } else { q });
    }

    let squeezed = [vr.trigger_l, vr.trigger_r];
    let now: [bool; 2] = std::array::from_fn(|i| squeezed[i] > if b.held[i] { RELEASE } else { PRESS });
    let fresh: [bool; 2] = std::array::from_fn(|i| now[i] && !b.held[i]);
    b.held = now;
    *takes_triggers = table_has_triggers(s.stage, met.iter().any(Option::is_some), *takes_triggers && now.contains(&true));
    let tick = |i: usize, strength: f32| super::haptics::pulse(if i == 1 { super::haptics::RIGHT } else { super::haptics::LEFT }, strength, 15);
    let stick = vr.move_stick.length() > STICK || vr.dpad.iter().any(|d| *d);
    for i in 0..2 {
        if fresh[i] && met[i].is_some() {
            b.active = i;
        }
    }

    if s.stage == Stage::Deck && s.leaving.is_none() {
        for i in [b.active, 1 - b.active] {
            let Some((Met::Row(row, k), _)) = met[i] else { continue };
            if b.chosen != Some(Met::Row(row, k)) {
                b.chosen = Some(Met::Row(row, k));
                tick(i, 0.15);
            }
            if let (true, Some(form)) = (fresh[i], s.owned.get(k).copied()) {
                if k != s.cursor {
                    out.write(CaravanInput::CursorTo(k));
                }
                match (row, s.in_deck(form)) {
                    (0, true) => drop(out.write(CaravanInput::Remove)),
                    (1, false) => drop(out.write(CaravanInput::Add)),
                    _ => {}
                }
                tick(i, 0.3);
            }
            break;
        }
        return;
    }

    let mine = playing && s.players_turn();
    let choosing = matches!(s.pick, Pick::Place { .. } | Pick::Track { .. });
    if playing {
        match b.buttons.update(vr.b, vr.y, choosing, dt) {
            Some(Command::DiscardCard) => drop(out.write(CaravanInput::Discard)),
            Some(Command::Cancel) => drop(out.write(CaravanInput::Cancel)),
            Some(Command::DiscardTrack) => {
                // The caravan the laser is on goes at once, else one is chosen.
                let columns: Vec<(Vec2, Vec2)> = (0..3).map(|t| (on_scene(on_table(place(PLAYER, t, 0) + CARD / 2.0)), Vec2::new(0.5 * CARD.x / UNIT, f32::MAX))).collect();
                let at = [b.active, 1 - b.active].into_iter().find_map(|i| if let Some((Met::Mat(p), _)) = met[i] { Some(p) } else { None });
                let row = on_scene(on_table(place(PLAYER, 0, 0))).y;
                b.throw_away = at.filter(|p| p.y <= row).and_then(|p| nearest(&columns, p, None, 0.0)).map(|t| (t, 0));
                out.write(CaravanInput::DiscardTrack);
                tick(1, 0.5);
            }
            None => {}
        }
    }
    if !mine {
        b.throw_away = None;
        return;
    }
    if let Some((track, waited)) = b.throw_away {
        if let Pick::Track { tracks, .. } = &s.pick {
            if let Some(n) = tracks.iter().position(|t| *t == track) {
                out.write(CaravanInput::Place(n));
            }
            b.throw_away = None;
            return;
        }
        // (The menu takes the request this frame or the next.)
        b.throw_away = (waited < 3).then_some((track, waited + 1));
    }

    // A place on the mat, by whichever laser meets it.
    let spots: Vec<(Vec2, Vec2)> = places(s)
        .into_iter()
        .map(|(at, size, _)| (on_scene(on_table(at + size / 2.0)), if matches!(s.pick, Pick::Track { .. }) { size / (2.0 * UNIT) } else { Vec2::ZERO }))
        .collect();
    let opening = s.game.as_ref().is_some_and(|g| g.phase == fnv_game::caravan::Phase::Opening);
    let current = match &s.pick {
        Pick::Place { at, .. } | Pick::Track { at, .. } => Some(*at),
        Pick::Hand => None,
    };
    let mut target: Option<(usize, Met)> = None;
    for i in [b.active, 1 - b.active] {
        let found = match met[i].map(|m| m.0) {
            Some(Met::Card(k)) => Some(Met::Card(k)),
            Some(Met::Mat(p)) if choosing => nearest(&spots, p, current, if opening { f32::MAX } else { SNAP }).map(|n| Met::Row(2, n)),
            _ => None,
        };
        if let Some(m) = found {
            target = Some((i, m));
            break;
        }
    }
    // The stick has the choice until the laser moves on or clicks.
    if stick {
        (b.by_stick, b.chosen) = (true, target.map(|t| t.1));
    }
    let Some((i, m)) = target else {
        if !stick {
            b.chosen = None;
            b.by_stick = false;
        }
        return;
    };
    if b.by_stick && b.chosen == Some(m) && !fresh[i] {
        return;
    }
    b.by_stick = false;
    let new = b.chosen != Some(m);
    b.chosen = Some(m);
    match m {
        Met::Card(k) => {
            if !choosing && s.hand != k {
                s.hand = k;
                tick(i, 0.15);
            } else if new {
                tick(i, 0.15);
            }
            if fresh[i] {
                out.write(CaravanInput::PickCard(k));
                tick(i, 0.3);
            }
        }
        Met::Row(_, n) => {
            if let Pick::Place { at, .. } | Pick::Track { at, .. } = &mut s.pick {
                if *at != n {
                    *at = n;
                    tick(i, 0.15);
                }
            }
            if fresh[i] {
                out.write(CaravanInput::Place(n));
                tick(i, 0.3);
            }
        }
        Met::Mat(_) => {}
    }
}

/// The entities of a rig's arm: upper arm, forearm, hand.
fn arm(rig: &ActorRig, side: usize) -> Option<[Entity; 3]> {
    let s = if side == 0 { "L" } else { "R" };
    let node = |name: &str| rig.skel.names.iter().position(|n| n.as_deref() == Some(name)).and_then(|i| rig.nodes.get(i).copied());
    Some([node(&format!("Bip01 {s} UpperArm"))?, node(&format!("Bip01 {s} Forearm"))?, node(&format!("Bip01 {s} Hand"))?])
}

/// The arm bent so that the fingers' ends come to `card` (world), by `weight`; the elbow stays
/// on the side it bends to (Reborn's `vrArmReach`, twice: the hand turns with the arm).
fn reach_for(root: Entity, [upper, fore, hand]: [Entity; 3], card: Vec3, weight: f32, parents: &Query<&ChildOf>, transforms: &mut Query<&mut Transform>, globals: &Query<&GlobalTransform>) -> Option<()> {
    let above = parents.get(upper).ok()?.parent();
    let gp = world_of(above, root, parents, transforms, globals)?;
    let (lu0, lf0, lh) = (*transforms.get(upper).ok()?, *transforms.get(fore).ok()?, *transforms.get(hand).ok()?);
    let (mut lu, mut lf) = (lu0, lf0);
    for _ in 0..2 {
        let gu = gp.mul_transform(lu);
        let gf = gu.mul_transform(lf);
        let gh = gf.mul_transform(lh);
        let (s, e0, h0) = (gu.translation(), gf.translation(), gh.translation());
        let target = h0 + card - gh.transform_point(FOE_FINGERS);
        let (e, h) = solve(s, e0, h0, target, e0 - s);
        let rp = rot(&gp);
        let ru = rp * lu.rotation;
        let du = Quat::from_rotation_arc((e0 - s).normalize_or(Vec3::X), (e - s).normalize_or(Vec3::X));
        let ru2 = du * ru;
        let df = Quat::from_rotation_arc((du * (h0 - e0)).normalize_or(Vec3::X), (h - e).normalize_or(Vec3::X));
        lf.rotation = (ru2.inverse() * df * ru2 * lf.rotation).normalize();
        lu.rotation = (rp.inverse() * ru2).normalize();
    }
    transforms.get_mut(upper).ok()?.rotation = lu0.rotation.slerp(lu.rotation, weight);
    transforms.get_mut(fore).ok()?.rotation = lf0.rotation.slerp(lf.rotation, weight);
    Some(())
}

/// Every card where it lies this frame: on the mat, in the hands as they are now, or on its
/// way; and the challenger's arm to the one it lays down. After the head is placed.
#[allow(clippy::too_many_arguments)]
pub fn pose_table(
    mut room: ResMut<RoomTable>,
    screen: Res<CaravanScreen>,
    (state, vr, time): (Res<VrState>, Res<VrInput>, Res<Time<Real>>),
    rigs: Query<&ActorRig>,
    parents: Query<&ChildOf>,
    globals: Query<&GlobalTransform>,
    mut transforms: Query<&mut Transform>,
    mut said: Local<[bool; 2]>,
) {
    let RoomTable { built, hand, rows, moving, .. } = &mut *room;
    let (Some(b), Some(s)) = (built.as_mut(), screen.0.as_ref()) else { return };
    let dt = time.delta_secs().min(0.1);
    let into = b.space.inverse();
    let size = b.space.to_scale_rotation_translation().0.x;
    // A frame of the world in the table's space, sizes kept.
    let local = |at: Vec3, q: Quat| {
        let (_, r, t) = (into * Affine3A::from_scale_rotation_translation(Vec3::splat(size), q, at)).to_scale_rotation_translation();
        Transform::from_translation(t).with_rotation(r)
    };
    let mut fans = Fans { hand: vr.palm_l.filter(|_| state.tracking).map(|p| fan_in_hand(&state.to_world(&p))).map(|f| local(f.translation, f.rotation)), foe: None };

    // The challenger's hands.
    let rig = b.foe.actor.and_then(|e| rigs.get(e).ok().map(|r| (e, r)));
    let arms = rig.and_then(|(_, r)| arm(r, 0).zip(arm(r, 1))).map(|(l, r)| [l, r]);
    if let Some(((root, _), arms)) = rig.zip(arms) {
        let hands = [arms[0][2], arms[1][2]].map(|h| world_of(h, root, &parents, &transforms, &globals));
        if let [Some(l), Some(r)] = hands {
            let up = r.translation().y - l.translation().y;
            let raised = up.abs() > if b.foe.raised.is_some() { RAISED.1 } else { RAISED.0 };
            let was = b.foe.raised;
            b.foe.raised = (raised && s.stage == Stage::Play).then_some(usize::from(up > 0.0));
            if let Some(side) = b.foe.raised {
                let bone = if side == 1 { r } else { l };
                let q = rot(&bone);
                let up = q * FOE_TIPS;
                let backs = b.space.to_scale_rotation_translation().1 * FOE_BACKS;
                fans.foe = Some(local(bone.transform_point(FOE_GRIP), fan_frame(up, backs)));
            }
            if was.is_some() != b.foe.raised.is_some() && !std::mem::replace(&mut said[usize::from(raised)], true) {
                info!("VR: the Caravan challenger's cards are {}", if raised { "held in the raised hand" } else { "back on the table" });
            }
        }
    }

    let builder = if s.stage == Stage::Deck { builder_cards(s) } else { Vec::new() };
    let cards = if builder.is_empty() { cards_of(s) } else { builder.iter().map(|c| c.0.clone()).collect() };
    let count = |side: usize| s.game.as_ref().map_or(0, |g| g.sides[side].hand.len());
    let pile = |side: usize| s.game.as_ref().map_or(0, |g| g.sides[side].deck.len()) as f32 * PILE_CARD;
    let mut under: HashMap<String, usize> = HashMap::new();
    let (mut of_hand, mut dealt) = ([0usize; 2], 0usize);
    hand.clear();
    rows.clear();
    let mut in_hand = vec![None; count(PLAYER)];
    // The card just laid down starts the challenger's reach before the one drawn after it waits
    // for that.
    let mut order: Vec<usize> = (0..cards.len()).collect();
    order.sort_by_key(|i| !cards[*i].key.starts_with('c'));
    let mut index = vec![0usize; cards.len()];
    for (i, c) in cards.iter().enumerate() {
        if c.key.starts_with('h') {
            let side = usize::from(c.key.as_bytes()[1] == b'1');
            index[i] = of_hand[side];
            of_hand[side] += 1;
        } else {
            // How many of its caravan, or its row, lie under it.
            let group: String = c.key.split(':').take(if c.key.starts_with('c') { 2 } else { 1 }).collect::<Vec<_>>().join(":");
            let n = under.entry(group).or_default();
            index[i] = *n;
            *n += 1;
        }
    }
    for i in order {
        let c = &cards[i];
        let Some(root) = b.table.cards.get(&c.key).map(|d| d.root) else { continue };
        let kind = c.key.as_bytes()[0];
        let side = usize::from(c.key.as_bytes().get(1) == Some(&b'1'));
        let k = index[i];
        let on_mat = |z: f32| Transform::from_translation(on_table(c.at + c.size / 2.0).extend(z)).with_rotation(turn(&c.key, c.face_up));
        let (anchor, goal) = match kind {
            b'h' if side == PLAYER && fans.hand.is_some() => (Anchor::Hand, fan_card(k, count(PLAYER), c.raised)),
            b'h' if side == OPPONENT && fans.foe.is_some() => (Anchor::Foe, foe_card(k, count(OPPONENT), s.better.view_npc_cards)),
            b'h' => (Anchor::Mat, on_mat(LAYER * (k as f32 + 1.0) + if c.raised { 0.6 * UNIT } else { 0.0 })),
            b'd' => (Anchor::Mat, on_mat(pile(side) + LAYER)),
            // The middle one of the deck's rows stands out.
            b'b' if c.raised => (Anchor::Mat, on_mat(LAYER * (k as f32 + 1.0) + 0.3 * UNIT).with_scale(Vec3::splat(ROW_CHOSEN))),
            _ => (Anchor::Mat, on_mat(LAYER * (k as f32 + 1.0))),
        };
        match b.motions.get_mut(&root) {
            None => {
                let mut m = Motion::resting(anchor, goal);
                m.at = fans.place(anchor, &goal);
                if kind == b'h' {
                    // Drawn: off its side's pile, face down.
                    if let Some(d) = cards.iter().find(|d| d.key.as_bytes()[0] == b'd' && usize::from(d.key.as_bytes()[1] == b'1') == side) {
                        m.at = Transform::from_translation(on_table(d.at + d.size / 2.0).extend(pile(side) + 2.0 * LAYER)).with_rotation(turn(&c.key, false));
                    }
                    let laying = b.foe.laying.filter(|_| side == OPPONENT).map_or(0.0, |(_, t)| (REACH_TIME + CARRY_TIME - t).max(0.0));
                    m.fly(anchor, goal, None, laying + DEAL_GAP * dealt as f32, DRAW_TIME);
                    dealt += 1;
                }
                b.motions.insert(root, m);
            }
            Some(m) if m.anchor != anchor => match (m.anchor, kind) {
                // The challenger lays a card down: the last of its fan, until the other hand
                // has it.
                (Anchor::Foe, b'c') => {
                    let n = count(OPPONENT).max(1);
                    m.fly(anchor, goal, Some(foe_card(n - 1, n, s.better.view_npc_cards)), REACH_TIME, CARRY_TIME);
                    b.foe.laying = Some((root, 0.0));
                }
                (Anchor::Hand, b'c') => m.fly(anchor, goal, None, 0.0, OWN_TIME),
                _ => m.fly(anchor, goal, None, 0.0, DRAW_TIME),
            },
            // Laid down from the mat.
            Some(m) if kind == b'c' && m.flight.is_none() && m.local.translation.distance(goal.translation) > 1.5 * CARD.y => m.fly(anchor, goal, None, 0.0, CARRY_TIME),
            Some(_) => {}
        }
        let m = b.motions.get_mut(&root).expect("put there above");
        m.step(&fans, goal, dt);
        let at = Transform { scale: Vec3::new(CARD.x * m.at.scale.x, CARD.y * m.at.scale.y, 1.0), ..m.at };
        if let Ok(mut t) = transforms.get_mut(root) {
            *t = at;
        }
        let world = b.space * at.compute_affine();
        match kind {
            b'h' if side == PLAYER && k < in_hand.len() => in_hand[k] = Some(world),
            b'b' => rows.push((builder[i].1, builder[i].2, world)),
            _ => {}
        }
    }
    hand.extend(in_hand.into_iter().map(|w| w.unwrap_or(Affine3A::from_scale(Vec3::splat(1e-6)))));

    // Thrown away: off over the far left of the table, away from the bets.
    for d in &b.table.leaving {
        let Some(m) = b.motions.get_mut(&d.root) else { continue };
        let goal = Transform { scale: Vec3::splat(0.02), ..Transform::from_translation(on_frame(Vec2::new(MAT[0], 10.0)).extend(LAYER)).with_rotation(m.at.rotation) };
        if m.anchor != Anchor::Mat || m.flight.is_none() {
            m.fly(Anchor::Mat, goal, None, 0.0, GONE_SECONDS);
        }
        m.step(&fans, goal, dt);
        if let Ok(mut t) = transforms.get_mut(d.root) {
            *t = Transform { scale: Vec3::new(CARD.x * m.at.scale.x, CARD.y * m.at.scale.y, 1.0), ..m.at };
        }
    }
    *moving = b.motions.values().any(|m| m.flight.is_some());

    // The challenger's other hand, taking the card and laying it down.
    if let Some((card, t)) = b.foe.laying.as_mut() {
        *t += dt;
        let r = reach(*t);
        let at = b.motions.get(card).map(|m| b.space.transform_point3(m.at.translation));
        let free = b.foe.raised.map(|side| 1 - side);
        if let (Some(at), Some(free), Some(((root, _), arms))) = (at, free, rig.zip(arms)) {
            reach_for(root, arms[free], at, r.weight, &parents, &mut transforms, &globals);
        }
        if r.done || at.is_none() || free.is_none() {
            b.foe.laying = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trigger_begins_the_game_only_with_the_lasers_off_the_table() {
        assert!(table_has_triggers(Stage::Deck, true, false), "a card is taken");
        assert!(!table_has_triggers(Stage::Deck, false, false), "Play Caravan");
        assert!(table_has_triggers(Stage::Deck, false, true), "slid off a card, still pulled");
        assert!(table_has_triggers(Stage::Play, false, false));
        assert!(!table_has_triggers(Stage::Bet, true, true), "Raise");
    }

    const NORTH: Vec2 = Vec2::new(0.0, 1.0);

    /// A counter from `near` to `far` ahead (game y), `top` high.
    fn bar(near: f32, far: f32, top: f32) -> impl FnMut(Vec2) -> Option<f32> {
        move |p: Vec2| (p.y >= near && p.y <= far).then_some(top)
    }

    #[test]
    fn the_scene_and_the_frame_agree() {
        for p in [Vec2::ZERO, SIGN, Vec2::new(MAT[2], MAT[3])] {
            assert!(on_scene(on_frame(p)).distance(p) < 1e-3);
        }
        // The place's own point and the table's space under its holder are one map.
        let place = Place { origin: Vec3::new(100.0, 200.0, 70.0), towards: Vec2::new(0.6, 0.8), scale: 0.9, own_table: false };
        for p in [Vec3::ZERO, Vec3::new(10.0, -4.0, 2.0), Vec3::new(-28.0, 14.7, 0.0)] {
            let world = place.holder().mul_transform(space_in_holder()).transform_point(on_frame(p.truncate()).extend(p.z * UNIT));
            assert!(world.distance(to_bevy(place.point(p).to_array())) < 0.05, "{p}: {world} {}", to_bevy(place.point(p).to_array()));
        }
    }

    #[test]
    fn a_counter_between_the_two_takes_the_mat() {
        let feet = Vec3::new(0.0, 0.0, 10.0);
        let foe = Some(Vec3::new(0.0, 150.0, 10.0));
        let p = lay(feet, foe, Vec2::ZERO, NORTH, &mut bar(40.0, 110.0, 85.0));
        assert!(!p.own_table && p.scale == 1.0 && p.origin.z == 85.0);
        // Its middle on the counter's.
        let middle = p.point(Vec3::new(0.5 * (MAT[0] + MAT[2]), 0.5 * (MAT[1] + MAT[3]), 0.0));
        assert!((middle.y - 75.0).abs() < 1.0 && middle.x.abs() < 0.1, "{middle}");
        // A shallower one shrinks it, no further than it may.
        let depth = (MAT[3] - MAT[1]) * UNIT_GAME;
        let p = lay(feet, foe, Vec2::ZERO, NORTH, &mut bar(40.0, 40.0 + 0.9 * depth, 85.0));
        assert!(!p.own_table && (p.scale - 0.9).abs() < 0.02, "{}", p.scale);
        // A shelf is no counter: a table of its own.
        assert!(lay(feet, foe, Vec2::ZERO, NORTH, &mut bar(60.0, 70.0, 85.0)).own_table);
    }

    #[test]
    fn a_table_is_brought_where_none_stands() {
        let feet = Vec3::new(0.0, 0.0, 10.0);
        let p = lay(feet, Some(Vec3::new(0.0, 120.0, 10.0)), Vec2::ZERO, NORTH, &mut |_| None);
        assert!(p.own_table && p.origin.z == 10.0 + DINER_TOP);
        // Its far edge just before the challenger.
        assert!((p.point(Vec3::new(0.0, MAT[3], 0.0)).y - 100.0).abs() < 0.1);
        // Nobody there, or too far off: before the eye, the way it faces.
        for foe in [None, Some(Vec3::new(0.0, 900.0, 10.0)), Some(Vec3::new(0.0, 100.0, 300.0))] {
            let p = lay(feet, foe, Vec2::new(5.0, 6.0), Vec2::X, &mut bar(-1e6, 1e6, 80.0));
            assert!(p.own_table && p.towards == Vec2::X);
            let near = p.point(Vec3::new(0.0, MAT[1], 0.0));
            assert!((near.x - 5.0 - 10.0 * UNIT_GAME).abs() < 0.1, "25 cm before the eye: {near}");
        }
    }

    #[test]
    fn the_nearest_place_is_chosen_and_kept() {
        let spots = [(Vec2::ZERO, Vec2::splat(0.5)), (Vec2::new(4.0, 0.0), Vec2::splat(0.5))];
        assert_eq!(nearest(&spots, Vec2::new(1.9, 0.0), None, SNAP), Some(0));
        assert_eq!(nearest(&spots, Vec2::new(2.1, 0.0), None, SNAP), Some(1));
        assert_eq!(nearest(&spots, Vec2::new(2.1, 0.0), Some(0), SNAP), Some(0), "it keeps the choice a little");
        assert_eq!(nearest(&spots, Vec2::new(2.4, 0.0), Some(0), SNAP), Some(1));
        assert_eq!(nearest(&spots, Vec2::new(0.0, 9.0), Some(0), SNAP), None);
    }

    #[test]
    fn b_and_y_do_what_reborn_s_do() {
        let mut b = TableButtons::default();
        assert_eq!(b.update(true, false, false, 0.1), None);
        assert_eq!(b.update(false, false, false, 0.1), Some(Command::DiscardCard), "a tap");
        let held: Vec<_> = (0..10).filter_map(|_| b.update(true, false, false, 0.1)).collect();
        assert_eq!(held, [Command::DiscardTrack], "held, once");
        assert_eq!(b.update(false, false, false, 0.1), None);
        // While a place is chosen it goes back, and no more until it is let go.
        assert_eq!(b.update(true, false, true, 0.1), Some(Command::Cancel));
        assert_eq!((0..10).find_map(|_| b.update(true, false, false, 0.1)), None);
        assert_eq!(b.update(false, false, false, 0.1), None);
        assert_eq!(b.update(false, true, false, 0.1), Some(Command::Cancel));
        assert_eq!(b.update(false, true, false, 0.1), None);
        // Held as the table comes up.
        let mut b = TableButtons::pressed();
        assert_eq!((0..10).find_map(|_| b.update(true, true, false, 0.1)), None);
        assert_eq!(b.update(false, false, false, 0.1), None);
    }

    #[test]
    fn the_challenger_s_hand_goes_out_and_back() {
        assert_eq!(reach(0.0), Reaching { weight: 0.0, done: false });
        assert_eq!(reach(REACH_TIME + 0.5 * CARRY_TIME).weight, 1.0);
        let back = reach(REACH_TIME + CARRY_TIME + 0.5 * RETURN_TIME);
        assert!((back.weight - 0.5).abs() < 1e-5 && !back.done);
        assert!(reach(REACH_TIME + CARRY_TIME + RETURN_TIME).done);
    }

    #[test]
    fn the_fans_are_spread_and_turned_the_right_way() {
        // The first card left, the last right, the chosen one further out.
        let (a, b) = (fan_card(0, 5, false), fan_card(4, 5, false));
        assert!(a.translation.x < 0.0 && (a.translation.x + b.translation.x).abs() < 1e-3);
        assert!((a.rotation * Vec3::Y).x < 0.0);
        assert!(fan_card(2, 5, true).translation.y > fan_card(2, 5, false).translation.y);
        // Faces out of the frame's +z; the challenger's away from it, unless laid open.
        assert!((fan_card(1, 5, false).rotation * Vec3::Z).z > 0.99);
        assert!((foe_card(1, 5, false).rotation * Vec3::Z).z < -0.99);
        assert!((foe_card(1, 5, true).rotation * Vec3::Z).z > 0.99);
        // Held up before the eyes, the faces are towards them: the controller a little down and
        // ahead, pointing ahead.
        let f = fan_in_hand(&Transform::from_xyz(0.0, 0.0, 0.0).with_rotation(Quat::from_rotation_x(GRIP_TURN_DEG.to_radians())));
        assert!((f.rotation * Vec3::Y).dot(TIPS.normalize()) > 0.999 && (f.rotation * Vec3::Z).dot(FACES.normalize()) > 0.8);
        // A frame along its own face still is one.
        assert!((fan_frame(Vec3::Y, Vec3::Y) * Vec3::Y).distance(Vec3::Y) < 1e-5);
    }

    #[test]
    fn a_card_flies_in_an_arc_and_lies_down() {
        let fans = Fans::default();
        let mut m = Motion::resting(Anchor::Mat, Transform::default());
        let goal = Transform::from_xyz(100.0, 0.0, 0.0);
        m.fly(Anchor::Mat, goal, None, 0.1, 0.5);
        m.step(&fans, goal, 0.05);
        assert_eq!(m.at.translation, Vec3::ZERO, "it waits");
        m.step(&fans, goal, 0.05);
        let mut top = 0.0f32;
        for _ in 0..12 {
            m.step(&fans, goal, 0.05);
            top = top.max(m.at.translation.z);
        }
        assert!(m.flight.is_none() && m.at.translation.distance(goal.translation) < 0.1);
        assert!((top - ARC * UNIT).abs() < 0.1 * ARC * UNIT, "{top}");
        // In the hand it goes with the hand.
        let hand = Transform::from_xyz(5.0, 5.0, 5.0);
        let mut m = Motion::resting(Anchor::Hand, Transform::default());
        m.step(&Fans { hand: Some(hand), foe: None }, Transform::default(), 0.1);
        assert_eq!(m.at.translation, hand.translation);
    }

    #[test]
    fn a_ray_meets_a_card_from_either_side() {
        let card = Affine3A::from_scale_rotation_translation(Vec3::new(2.0, 3.0, 1.0), Quat::IDENTITY, Vec3::new(0.0, 0.0, -5.0));
        assert_eq!(ray_card(Vec3::ZERO, Vec3::NEG_Z, &card), Some(5.0));
        assert_eq!(ray_card(Vec3::new(0.0, 0.0, -10.0), Vec3::Z, &card), Some(5.0));
        assert_eq!(ray_card(Vec3::new(1.1, 0.0, 0.0), Vec3::NEG_Z, &card), None);
        assert_eq!(ray_card(Vec3::ZERO, Vec3::Z, &card), None, "behind");
        assert_eq!(ray_card(Vec3::ZERO, Vec3::X, &card), None);
    }
}
