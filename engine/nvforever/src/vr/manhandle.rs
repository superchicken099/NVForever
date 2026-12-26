//! What the hands do to a living actor beyond holding its limb (vr/limb_hold.rs), as FNVVR
//! Reborn handles actors [observed: the fork owner's FNVVR fork, src/d3d9/vr/vr_npc_reaction.h,
//! vr_npc_temper.h/.cpp, vr_npc_drag.h/.cpp, vr_npc_manhandle.h/.cpp, vr_physics_grab.cpp
//! `updateShoves`, `shove`, the yank on letting go; the numbers are Reborn's, which follow the
//! Skyrim VR mod PLANCK]:
//!
//! - **Temper** (`vrNpcGrabResponse`): grabbed, a foolhardy (Confidence 4), at least
//!   aggressive (Aggression 1) actor that is no companion and not fighting, with nothing to
//!   say, goes into combat with the player at once (as StartCombat); any other that can
//!   speak now says a complaint at once, unless it complained a moment ago (each actor its own
//!   cooldown, `VrNpcComplaintCooldown`).
//! - **Anger** (`VrNpcAnger`): seconds held count up, and a yank adds 10, a shove 2.5; above
//!   half a second the held actor complains again as often as it may, above nine it takes it
//!   for an assault once (as SendAssaultAlarm); left alone ten seconds it calms down again,
//!   and a fight starts it afresh.
//! - **Grip** (`vrNpcGripMargin`): the player's Strength, plus 1 with both hands, against the
//!   actor's. Above it, the hands keep the actor from walking away and drag it where they
//!   take it (`VrNpcDrag`): it starts once a hand has taken the held point 15 cm away or the
//!   player moves, stops once back within 4 cm, closing the gap in about an eighth of a
//!   second, with 80 % of the player's own move at once, its speed eased over 0.1 s and no
//!   faster than the grip allows (`vrNpcGripSpeedLimit`: 0.7 m/s and 0.7 more per point of
//!   margin, at most 4; faster for a hurt actor and a companion, slower for a player out of
//!   breath, at most 6). It turns to where it is dragged, its back to a move behind it, or
//!   with both hands twisting it; one not fighting keeps its heading meanwhile. The player
//!   goes no faster than that either, and gets its own pace back over 5 seconds after
//!   letting go (`VrNpcPlayerBrake`). [design: the actor is moved and turned by the residents
//!   as a code mod's root motion moves one (nvf_play `codemod_p4a::RootMotionOverride`).]
//! - **Small creatures** (base Health under 6) are knocked down as soon as they are
//!   grabbed (`vrNpcKnockedDownByGrip`), and the hand lets go.
//! - **A yank** (`vrNpcYankIsFast`): a hand letting go faster than 4 m/s (its fastest of the
//!   last five frames, apart from the player's own move) knocks the actor down along the
//!   hand's motion (45 % of it across, 35 % up), for 30 action points (50 against an actor
//!   fighting); both hands let go within 0.25 s add up.
//! - **A shove** (`updateShoves`): an open hand, the weapon holstered, moving faster than
//!   2.5 m/s (its mean over five frames) into a standing living actor pushes it 35 cm along
//!   the hand's motion over 0.3 s, for 40 action points, then nothing for 2 s.
//! - **Holding costs** action points: 3 a second (10 against an actor fighting), 80 % of it
//!   by the actor's share of its Health (`vrNpcGripCost`). Without the points a yank or a
//!   shove does nothing.
//!
//! The complaint is a line of the game's comments on a weapon aimed at an actor or a shot
//! fired near it, in turn (Reborn takes them from the game's topic table): the topics
//! `PLAYERINIRONSITES` and `PLAYERFIREWEAPON` [documented: GECK wiki Topics Tab;
//! docs/spec-notes/packages.md §7.6b]. The start of play logs which exist.

use std::collections::HashMap;

use bevy::prelude::*;
use fnv_nav::follow::{heading_delta, heading_of, turn_towards};
use fnv_phys::{layers, Filter, Owner};
use fnv_sim::FormId;

use super::input::VrInput;
use super::limb_hold::Hold;
use super::{UNITS_PER_METER as UPM, VrState};

// ---- Temper (vr_npc_temper) --------------------------------------------------------------

/// What decides a grabbed actor's response (Reborn's `VrNpcTemper`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Temper {
    pub aggression: f32,
    pub confidence: f32,
    pub teammate: bool,
    pub in_combat: bool,
    /// Has a line of its own to say when handled ([`has_complaint`]).
    pub voiced_line: bool,
    pub idolized: bool,
    pub can_comment: bool,
    pub complaining: bool,
    pub cooling_down: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    None,
    Complain,
    Attack,
}

/// `ACTOR_AGGRESSION_AGGRESSIVE` and `ACTOR_CONFIDENCE_FOOLHARDY`.
pub const AGGRESSIVE: f32 = 1.0;
pub const FOOLHARDY: f32 = 4.0;

/// Reborn's `vrNpcHotTempered`.
pub fn hot_tempered(t: &Temper) -> bool {
    !t.teammate && !t.in_combat && t.aggression >= AGGRESSIVE && t.confidence >= FOOLHARDY
}

/// Reborn's `vrNpcGrabResponse`.
pub fn response(t: &Temper) -> Response {
    if hot_tempered(t) && !t.voiced_line && !t.idolized {
        return Response::Attack;
    }
    if t.can_comment && !t.complaining && !t.cooling_down {
        return Response::Complain;
    }
    Response::None
}

/// Whether the player is idolized by a reputation at `fame` and `infamy` of its `scale`: the
/// best level of the one and none of the other (Reborn's `factionIdolizesPlayer`; the levels:
/// fnv_game `functions/reputation.rs` `LEVEL_FRACTIONS`, 1.0 and 0.15 of the scale).
pub fn idolizes([infamy, fame]: [f64; 2], scale: f64) -> bool {
    scale > 0.0 && fame >= scale && infamy < 0.15 * scale
}

/// Whether one of `actor`'s factions idolizes the player.
fn idolized(g: &fnv_game::Game, actor: FormId) -> bool {
    fnv_game::functions::reputations_of(g, actor).iter().any(|(r, _)| {
        let scale = g.data.reputations.get(r).copied().unwrap_or(0.0) as f64;
        idolizes(g.player.reputation.get(r).copied().unwrap_or([0.0; 2]), scale)
    })
}

/// Whether `actor` has a line it can say now among the complaint `topics` (Reborn's
/// `hasAnyVoicedLine` [design: that its recording is there is not checked]).
fn has_complaint(g: &mut fnv_game::Game, actor: FormId, topics: &[FormId]) -> bool {
    let data = g.data;
    topics.iter().any(|&t| data.lines_tried(t).iter().any(|&i| g.can_say(actor, Some(FormId::PLAYER_REF), i)))
}

/// Each actor's silence after a complaint (Reborn's `VrNpcComplaintCooldown`).
#[derive(Debug, Default)]
pub struct Cooldown(HashMap<u32, f64>);

impl Cooldown {
    pub fn cooling_down(&self, actor: u32, now: f64) -> bool {
        self.0.get(&actor).is_some_and(|until| now < *until)
    }

    pub fn start(&mut self, actor: u32, now: f64, seconds: f64) {
        self.0.retain(|_, until| now < *until);
        self.0.insert(actor, now + seconds);
    }
}

/// Strength both hands add to the player's (Reborn's `VrNpcTwoHandsStrength`).
pub const TWO_HANDS_STRENGTH: f32 = 1.0;

/// Reborn's `vrNpcGripMargin`.
pub fn grip_margin(player: f32, actor: f32, hands: u32, factor: f32) -> f32 {
    player + if hands > 1 { TWO_HANDS_STRENGTH } else { 0.0 } - actor * factor
}

// ---- Drag (vr_npc_drag) -----------------------------------------------------------------

const START_PULL: f32 = 0.15 * UPM;
const STOP_PULL: f32 = 0.04 * UPM;
const PULL_GAIN: f32 = 8.0;
const PLAYER_SHARE: f32 = 0.8;
const PLAYER_MIN_SPEED: f32 = 0.15 * UPM;
const SPEED_SMOOTHING: f32 = 0.1;
const MIN_MOVE_SPEED: f32 = 0.3 * UPM;
const MIN_GRIP_SPEED: f32 = 0.7 * UPM;
const GRIP_SPEED_PER_POINT: f32 = 0.7 * UPM;
const MAX_GRIP_SPEED: f32 = 4.0 * UPM;

/// Reborn's `vrNpcDragMaxSpeed`, game units a second.
pub fn drag_max_speed(margin: f32) -> f32 {
    (MIN_GRIP_SPEED + GRIP_SPEED_PER_POINT * margin.max(0.0)).min(MAX_GRIP_SPEED)
}

/// Radians a second of the turn to the move or with the hands' twist.
const TURN_SPEED: f32 = 2.0;
/// A move farther than this from the front turns the actor's back to it.
const FRONT_ANGLE: f32 = 2.0;
/// Both hands' twist that starts a turn, and the one that stops it.
const START_TWIST: f32 = 0.7;
const STOP_TWIST: f32 = 0.1;
/// Hands (and the points they hold) nearer each other than this do not twist, game units.
const MIN_TWIST_GRIP: f32 = 0.15 * UPM;
/// Seconds the player takes to get its own pace back after letting go.
const BRAKE_FADE: f32 = 5.0;

/// The turn that brings the held points' line onto the hands' (`grip` and `hands`: from one
/// hand's to the other's, on the ground); none too close together.
pub fn twist_of(grip: Vec2, hands: Vec2) -> f32 {
    if grip.length() < MIN_TWIST_GRIP || hands.length() < MIN_TWIST_GRIP {
        return 0.0;
    }
    heading_delta(heading_of(grip.to_array()), heading_of(hands.to_array()))
}

/// Walks an actor where the hands holding it take it (Reborn's `VrNpcDrag`): ground
/// vectors, game x and y, headings clockwise from north.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Drag {
    pub velocity: Vec2,
    pub translating: bool,
    twisting: bool,
    /// Its heading while held.
    pub heading: Option<f32>,
}

impl Drag {
    /// `pull`: from the held point to the hands (mean); `player`: the player's velocity.
    pub fn update(&mut self, pull: Vec2, player: Vec2, max_speed: f32, dt: f32) {
        let follows = player.length() >= PLAYER_MIN_SPEED;
        if !self.translating && (pull.length() >= START_PULL || follows) {
            self.translating = true;
        } else if self.translating && pull.length() < STOP_PULL && !follows {
            self.translating = false;
        }
        let wanted = if self.translating { (pull * PULL_GAIN + player * PLAYER_SHARE).clamp_length_max(max_speed) } else { Vec2::ZERO };
        let blend = 1.0 - (-dt / SPEED_SMOOTHING).exp();
        self.velocity += (wanted - self.velocity) * blend;
        if !self.translating && self.velocity.length() < MIN_MOVE_SPEED {
            self.velocity = Vec2::ZERO;
        }
    }

    /// Turns it from `current`, its own heading now, by the hands' `twist` or towards the
    /// move, after [`Drag::update`]; the heading to give it. One fighting faces its target
    /// when the hands do not turn it.
    pub fn turn(&mut self, current: f32, twist: f32, fighting: bool, dt: f32) -> Option<f32> {
        let from = if fighting { current } else { self.heading.unwrap_or(current) };
        if !self.twisting && twist.abs() >= START_TWIST {
            self.twisting = true;
        } else if self.twisting && twist.abs() < STOP_TWIST {
            self.twisting = false;
        }
        let mut change = None;
        if self.twisting {
            change = Some(twist);
        } else if self.velocity.length() >= MIN_MOVE_SPEED {
            let to_move = heading_delta(from, heading_of(self.velocity.to_array()));
            change = Some(if to_move.abs() >= FRONT_ANGLE { heading_delta(std::f32::consts::PI, to_move) } else { to_move });
        }
        let heading = change.map_or(from, |c| turn_towards(from, from + c, TURN_SPEED * dt));
        self.heading = Some(heading);
        (change.is_some() || !fighting).then_some(heading)
    }
}

// ---- Manhandling (vr_npc_manhandle) ------------------------------------------------------

pub const YANK_COST: f32 = 30.0;
pub const YANK_FIGHTING_COST: f32 = 50.0;
pub const SHOVE_COST: f32 = 40.0;
pub const YANK_WINDOW: f32 = 0.25;
pub const SHOVE_COOLDOWN: f32 = 2.0;
pub const KNOCK_DOWN_ANGER: f32 = 10.0;
pub const SHOVE_ANGER: f32 = 2.5;
const YANK_SPEED: f32 = 4.0 * UPM;
const SHOVE_SPEED: f32 = 2.5 * UPM;
const YANK_HORIZONTAL: f32 = 0.45;
const YANK_VERTICAL: f32 = 0.35;
const SMALL_MAX_HEALTH: f32 = 6.0;
const GRIP_COST_CALM: f32 = 3.0;
const GRIP_COST_FIGHTING: f32 = 10.0;
const GRIP_COST_HEALTH_SHARE: f32 = 0.8;
const LIMIT_HEALTH_SHARE: f32 = 0.5;
const LIMIT_ACTION_SHARE: f32 = 0.5;
const TEAMMATE_SPEED_FACTOR: f32 = 2.5;
const MAX_SPEED_LIMIT: f32 = 6.0 * UPM;
const ANGER_COMPLAIN: f32 = 0.5;
const ANGER_ASSAULT: f32 = 9.0;
const ANGER_MAXIMUM: f32 = 20.0;
const ANGER_FORGET_AFTER: f32 = 10.0;
/// How far and how long a shove moves an actor (Reborn's `ShoveDistance`, `ShoveSeconds`).
const SHOVE_DISTANCE: f32 = 0.35 * UPM;
const SHOVE_SECONDS: f32 = 0.3;
/// How far ahead along its motion an open hand finds what it shoves, metres [design: the
/// reach of the hands' grip probe].
const SHOVE_REACH: f32 = 0.15;

/// How fast a hand has moved lately, apart from the player's own move (Reborn's
/// `VrHandMotion`): the last five frames.
#[derive(Debug, Clone, Copy, Default)]
pub struct HandMotion {
    velocities: [Vec3; 5],
    next: usize,
}

impl HandMotion {
    pub fn update(&mut self, step: Vec3, dt: f32) {
        if dt > 0.0 {
            self.velocities[self.next] = step / dt;
            self.next = (self.next + 1) % 5;
        }
    }

    pub fn reset(&mut self) {
        *self = HandMotion::default();
    }

    fn recent(&self, age: usize) -> Vec3 {
        self.velocities[(self.next + 5 - 1 - age) % 5]
    }

    /// The fastest frame's, smoothed with its neighbours.
    pub fn peak(&self) -> Vec3 {
        let fastest = (0..5).max_by(|a, b| self.recent(*a).length().total_cmp(&self.recent(*b).length())).unwrap_or(0);
        if fastest == 0 || fastest == 4 {
            return self.recent(fastest);
        }
        (self.recent(fastest - 1) + self.recent(fastest) + self.recent(fastest + 1)) / 3.0
    }

    pub fn average(&self) -> Vec3 {
        self.velocities.iter().sum::<Vec3>() / 5.0
    }
}

pub fn yank_is_fast(v: Vec3) -> bool {
    v.length() > YANK_SPEED
}

pub fn shove_is_fast(v: Vec3) -> bool {
    v.length() > SHOVE_SPEED
}

/// What a yank gives the actor's body as it goes down, game units a second (Reborn's
/// `vrNpcYankPush`, the hand's motion's share).
pub fn yank_push(v: Vec3) -> Vec3 {
    Vec3::new(v.x * YANK_HORIZONTAL, v.y * YANK_HORIZONTAL, v.z * YANK_VERTICAL)
}

pub fn knocked_down_by_grip(max_health: f32) -> bool {
    max_health > 0.0 && max_health < SMALL_MAX_HEALTH
}

/// Action points a second of holding an actor (Reborn's `vrNpcGripCost`).
pub fn grip_cost(fighting: bool, health: f32) -> f32 {
    let cost = if fighting { GRIP_COST_FIGHTING } else { GRIP_COST_CALM };
    cost * (health.clamp(0.0, 1.0) * GRIP_COST_HEALTH_SHARE + (1.0 - GRIP_COST_HEALTH_SHARE))
}

/// Reborn's `vrNpcGripSpeedLimit`, game units a second.
pub fn grip_speed_limit(margin: f32, health: f32, action_points: f32, teammate: bool) -> f32 {
    let resistance = health.clamp(0.0, 1.0) * LIMIT_HEALTH_SHARE + (1.0 - LIMIT_HEALTH_SHARE);
    let breath = action_points.clamp(0.0, 1.0) * LIMIT_ACTION_SHARE + (1.0 - LIMIT_ACTION_SHARE);
    let limit = drag_max_speed(margin) / resistance * breath;
    (if teammate { limit * TEAMMATE_SPEED_FACTOR } else { limit }).min(MAX_SPEED_LIMIT)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AngerAction {
    None,
    Complain,
    Assault,
}

/// An actor's growing anger at being handled (Reborn's `VrNpcAnger`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Anger {
    pub anger: f32,
    added: f32,
    left_alone: f32,
    fought: bool,
    assaulted: bool,
}

impl Anger {
    pub fn add(&mut self, a: f32) {
        self.added += a;
    }

    pub fn update(&mut self, held: bool, fighting: bool, dt: f32) -> AngerAction {
        let handled = held || self.added > 0.0;
        self.anger += self.added + if held { dt } else { 0.0 };
        self.added = 0.0;
        if handled {
            self.left_alone = 0.0;
        } else {
            self.left_alone += dt;
            if self.left_alone >= ANGER_FORGET_AFTER {
                self.anger -= dt;
            }
        }
        self.anger = self.anger.clamp(0.0, ANGER_MAXIMUM);
        if fighting {
            self.fought = true;
            return AngerAction::None;
        }
        if self.fought {
            self.fought = false;
            self.assaulted = false;
            self.anger = 0.0;
            return AngerAction::None;
        }
        if self.anger <= ANGER_ASSAULT {
            self.assaulted = false;
        } else if !self.assaulted {
            self.assaulted = true;
            return AngerAction::Assault;
        }
        if held && self.anger > ANGER_COMPLAIN { AngerAction::Complain } else { AngerAction::None }
    }
}

// ---- The system -----------------------------------------------------------------------

/// The topics a handled actor complains with, tried in turn (see the module's doc).
pub const COMPLAINT_TOPICS: [&str; 2] = ["PLAYERINIRONSITES", "PLAYERFIREWEAPON"];
/// Seconds an actor stays silent after a complaint [design: Reborn uses the game's interval
/// for comments on the player's actions, not read here].
pub const COMPLAINT_SILENCE: f64 = 8.0;

/// One actor the hands have handled.
#[derive(Debug, Default)]
struct Handled {
    anger: Anger,
    drag: Drag,
    /// Read when grabbed, then every second: in combat, its Strength, its Health share, base
    /// Health, a companion.
    fighting: bool,
    strength: f32,
    health: f32,
    teammate: bool,
    read_at: f64,
    /// Last frame some hand held it.
    held: bool,
}

#[derive(Resource, Default)]
pub struct Manhandle {
    motion: [HandMotion; 2],
    last_hand: [Option<Vec3>; 2],
    last_feet: Option<Vec3>,
    actors: HashMap<u32, Handled>,
    cooldown: Cooldown,
    clock: f64,
    /// Action points owed for holding, spent a whole point at a time.
    owed: f32,
    /// The player's brake: the speed it is kept to, and how much of that applies.
    brake: [f32; 2],
    shove_wait: f32,
    /// A hand let go of an actor: when, its motion, for a yank with both hands.
    let_go: [Option<(u32, f32, Vec3)>; 2],
    topics: Option<Vec<FormId>>,
    next_topic: usize,
    logged: u32,
}

fn hex(a: u32) -> String {
    format!("{a:08X}")
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn manhandle(
    mut m: ResMut<Manhandle>,
    mut hold: ResMut<Hold>,
    vr: Res<VrInput>,
    state: Res<VrState>,
    time: Res<Time<Real>>,
    (control, player, grabs): (Option<Res<nvf_play::control::PlayerControl>>, Option<Res<nvf_play::player::Player>>, Option<Res<nvf_play::hand_grab::HandGrabs>>),
    (script, sim, phys, root): (
        Option<ResMut<nvf_play::script::ScriptState>>,
        Option<ResMut<nvf_play::sim::SimState>>,
        Option<ResMut<nvf_play::phys::PhysState>>,
        Option<ResMut<nvf_play::codemod_p4a::RootMotionOverride>>,
    ),
    (play, paused): (Option<Res<State<nvf_play::PlayState>>>, Option<Res<nvf_play::pause::Paused>>),
    mut knocks: MessageWriter<nvf_play::combat::Knockback>,
    own: Res<super::hands::VrHands>,
) {
    let m = &mut *m;
    let dt = time.delta_secs();
    m.clock += f64::from(dt);
    let now = m.clock;
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0);
    let (Some(mut script), Some(mut sim), Some(player)) = (script, sim, player) else { return };
    let Some(rt) = script.rt.as_mut() else { return };
    if !playing || !state.tracking {
        m.motion = Default::default();
        m.last_hand = [None; 2];
        m.last_feet = None;
        return;
    }
    // The hands' motion apart from the player's own move (game space).
    let feet = Vec3::from_array(player.feet);
    let player_step = m.last_feet.map_or(Vec3::ZERO, |l| feet - l);
    m.last_feet = Some(feet);
    let mut hands = [None; 2];
    for (i, hand) in hands.iter_mut().enumerate() {
        let at = vr.frame(i).map(|p| Vec3::from(nvf_play::space::to_game(state.to_world(&p).translation)));
        match (at, m.last_hand[i]) {
            (Some(a), Some(l)) => m.motion[i].update(a - l - player_step, dt),
            _ => m.motion[i].reset(),
        }
        m.last_hand[i] = at;
        *hand = at;
    }
    let player_velocity = if dt > 0.0 { Vec2::new(player_step.x, player_step.y) / dt } else { Vec2::ZERO };
    // The complaint topics, found once.
    if m.topics.is_none() {
        let data = rt.game.data;
        let found: Vec<(&str, FormId)> = COMPLAINT_TOPICS.iter().filter_map(|n| data.by_edid(n).filter(|t| data.topic_defs.contains_key(t)).map(|t| (*n, t))).collect();
        info!(
            "VR: handled actors complain with {}",
            if found.is_empty() { "nothing (none of the topics tried is in the load order)".to_string() } else { found.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ") }
        );
        m.topics = Some(found.into_iter().map(|(_, t)| t).collect());
    }
    let topics = m.topics.clone().unwrap_or_default();
    let ap_of = |rt: &mut nvf_play::script::Runtime, sim: &mut nvf_play::sim::SimState| -> (f32, f32) {
        nvf_play::script::with_world(rt, sim, |rt| {
            let now = fnv_game::functions::actor_value(&mut rt.game, FormId::PLAYER_REF, fnv_game::actor_values::ACTION_POINTS).unwrap_or(0.0);
            let base = rt.game.base_actor_value(FormId::PLAYER_REF, fnv_game::actor_values::ACTION_POINTS).unwrap_or(0.0);
            (now as f32, base as f32)
        })
    };
    let spend = |rt: &mut nvf_play::script::Runtime, sim: &mut nvf_play::sim::SimState, points: f32| -> bool {
        let (have, _) = ap_of(rt, sim);
        if have < points {
            return false;
        }
        nvf_play::script::with_world(rt, sim, |rt| fnv_game::functions::add_actor_value_damage(&mut rt.game, FormId::PLAYER_REF, fnv_game::actor_values::ACTION_POINTS, f64::from(points)));
        true
    };
    // A complaint: the next topic the actor has a line for.
    let complain = |m: &mut Manhandle, rt: &mut nvf_play::script::Runtime, sim: &mut nvf_play::sim::SimState, actor: u32| -> bool {
        if topics.is_empty() {
            return false;
        }
        let said = nvf_play::script::with_world(rt, sim, |rt| {
            (0..topics.len()).find_map(|k| {
                let t = topics[(m.next_topic + k) % topics.len()];
                rt.game.say(FormId(actor), Some(FormId::PLAYER_REF), t, false).map(|_| k)
            })
        });
        if let Some(k) = said {
            m.next_topic = (m.next_topic + k + 1) % topics.len();
            m.cooldown.start(actor, now, COMPLAINT_SILENCE);
        }
        said.is_some()
    };
    let read = |rt: &mut nvf_play::script::Runtime, sim: &mut nvf_play::sim::SimState, actor: u32, h: &mut Handled| -> f32 {
        nvf_play::script::with_world(rt, sim, |rt| {
            let g = &mut rt.game;
            let a = FormId(actor);
            h.fighting = g.awareness.get(a).is_some_and(|s| s.state.in_combat());
            h.strength = fnv_game::functions::actor_value(g, a, fnv_game::actor_values::STRENGTH).unwrap_or(5.0) as f32;
            let (health, max) = g.health_of(a);
            h.health = if max > 0.0 { (health / max) as f32 } else { 1.0 };
            h.teammate = g.is_teammate(a);
            max as f32
        })
    };
    let player_strength = nvf_play::script::with_world(rt, &mut sim, |rt| fnv_game::functions::actor_value(&mut rt.game, FormId::PLAYER_REF, fnv_game::actor_values::STRENGTH).unwrap_or(5.0)) as f32;
    // Newly grabbed actors: their temper.
    let held: [Option<u32>; 2] = [hold.holding(0), hold.holding(1)];
    for i in 0..2 {
        let Some(actor) = held[i] else { continue };
        if m.actors.get(&actor).is_some_and(|h| h.held) || (i == 1 && held[0] == Some(actor)) {
            continue;
        }
        let mut h = m.actors.remove(&actor).unwrap_or_default();
        let max_health = read(rt, &mut sim, actor, &mut h);
        h.read_at = now;
        if knocked_down_by_grip(max_health) {
            let down = nvf_play::script::with_world(rt, &mut sim, |rt| rt.game.knock_down(FormId(actor), Some(FormId::PLAYER_REF), [0.0; 3]));
            info!("VR: actor {} (base Health {max_health:.0}) is small: the grip {}", hex(actor), if down { "knocks it down" } else { "cannot knock it down" });
            if down {
                for (k, &h) in held.iter().enumerate() {
                    if h == Some(actor) {
                        hold.release(k);
                    }
                }
            }
        }
        let temper = nvf_play::script::with_world(rt, &mut sim, |rt| {
            let g = &mut rt.game;
            let a = FormId(actor);
            let talking = g.is_talking(a);
            let (voiced_line, idolized) = (has_complaint(g, a, &topics), idolized(g, a));
            Temper {
                aggression: g.aggression_of(a) as f32,
                confidence: fnv_game::functions::actor_value(g, a, fnv_game::actor_values::CONFIDENCE).unwrap_or(0.0) as f32,
                teammate: h.teammate,
                in_combat: h.fighting,
                voiced_line,
                idolized,
                can_comment: !h.fighting && !g.extra.get(&a).is_some_and(|e| e.dead || e.out_cold()),
                complaining: talking,
                cooling_down: m.cooldown.cooling_down(actor, now),
            }
        });
        let r = response(&temper);
        let what = match r {
            Response::Attack => {
                let started = nvf_play::script::with_world(rt, &mut sim, |rt| rt.game.start_combat(FormId(actor), FormId::PLAYER_REF));
                if started { "attacks the player" } else { "would attack the player, but cannot" }
            }
            Response::Complain => {
                if complain(m, rt, &mut sim, actor) { "complains" } else { "has nothing to say" }
            }
            Response::None if temper.complaining => "says nothing, it is still talking",
            Response::None if temper.cooling_down => "says nothing, it complained a moment ago",
            Response::None => "says nothing, it cannot comment now",
        };
        if m.logged < 100 {
            m.logged += 1;
            info!(
                "VR: grabbed actor {} (aggression {}, confidence {}, strength {} against the player's {}{}{}) {what}",
                hex(actor),
                temper.aggression,
                temper.confidence,
                h.strength,
                player_strength,
                if temper.teammate { ", companion" } else { "" },
                if temper.in_combat { ", in combat" } else { "" }
            );
        }
        m.actors.insert(actor, h);
    }
    // Each handled actor: anger, the hold's cost, the drag.
    let ids: Vec<u32> = m.actors.keys().copied().collect();
    let (ap, ap_base) = ap_of(rt, &mut sim);
    let ap_share = if ap_base > 0.0 { ap / ap_base } else { 1.0 };
    let mut root = root;
    let mut kept_to: Option<f32> = None;
    for actor in ids {
        let hands_on: Vec<usize> = (0..2).filter(|&i| held[i] == Some(actor)).collect();
        let is_held = !hands_on.is_empty();
        let mut h = m.actors.remove(&actor).unwrap_or_default();
        if is_held && now - h.read_at >= 1.0 {
            read(rt, &mut sim, actor, &mut h);
            h.read_at = now;
        }
        let action = h.anger.update(is_held, h.fighting, dt);
        match action {
            AngerAction::Complain => {
                let quiet = m.cooldown.cooling_down(actor, now) || nvf_play::script::with_world(rt, &mut sim, |rt| rt.game.is_talking(FormId(actor)));
                if !quiet && complain(m, rt, &mut sim, actor) && m.logged < 100 {
                    m.logged += 1;
                    info!("VR: held actor {} complains again (anger {:.1})", hex(actor), h.anger.anger);
                }
            }
            AngerAction::Assault => {
                let r = nvf_play::script::with_world(rt, &mut sim, |rt| rt.game.run_console_line("SendAssaultAlarm", fnv_game::game::RunCtx { self_ref: Some(FormId(actor)), ..default() }));
                info!("VR: actor {} takes its handling for an assault (anger {:.1}){}", hex(actor), h.anger.anger, r.err().map_or(String::new(), |e| format!(": {e}")));
            }
            AngerAction::None => {}
        }
        if is_held {
            m.owed += grip_cost(h.fighting, h.health) * dt;
            // The drag, while the grip is the stronger.
            let margin = grip_margin(player_strength, h.strength, hands_on.len() as u32, 1.0);
            for &i in &hands_on {
                hold.kept[i] = margin > 0.0;
            }
            if margin > 0.0 {
                let gaps: Vec<Vec3> = hands_on.iter().filter_map(|&i| hold.gaps[i].filter(|g| g.0 == actor).map(|g| g.1)).collect();
                let pull = if gaps.is_empty() { Vec3::ZERO } else { gaps.iter().sum::<Vec3>() / gaps.len() as f32 };
                let limit = grip_speed_limit(margin, h.health, ap_share, h.teammate);
                kept_to = Some(kept_to.map_or(limit, |k| k.min(limit)));
                h.drag.update(Vec2::new(pull.x, pull.y), player_velocity, limit, dt);
                let twist = match (hold.gaps[0], hold.gaps[1]) {
                    (Some((a, ga)), Some((b, gb))) if a == actor && b == actor => {
                        let hands = hold.targets[0] - hold.targets[1];
                        twist_of((hands - (ga - gb)).truncate(), hands.truncate())
                    }
                    _ => 0.0,
                };
                let current = sim.world.peek(FormId(actor)).map(|r| r.rot[2]);
                if let Some(root) = root.as_deref_mut() {
                    if let Some(heading) = current.and_then(|c| h.drag.turn(c, twist, h.fighting, dt)) {
                        root.headings.insert(actor, heading);
                    }
                    let v = h.drag.velocity;
                    root.npcs.insert(actor, v.to_array());
                    if v != Vec2::ZERO {
                        root.carried.insert(actor, (v * dt).to_array());
                    }
                }
            } else {
                h.drag = Drag::default();
            }
        } else {
            h.drag = Drag::default();
        }
        h.held = is_held;
        // Forgotten once calm and let go of.
        if is_held || h.anger.anger > 0.0 {
            m.actors.insert(actor, h);
        }
    }
    m.brake = match kept_to {
        Some(limit) => [limit, 1.0],
        None => [m.brake[0], (m.brake[1] - dt / BRAKE_FADE).max(0.0)],
    };
    if let Some(root) = root.as_deref_mut().filter(|_| m.brake[1] > 0.0) {
        root.player_brake = Some(m.brake);
    }
    if m.owed >= 1.0 {
        let points = m.owed.floor();
        m.owed -= points;
        let (have, _) = ap_of(rt, &mut sim);
        nvf_play::script::with_world(rt, &mut sim, |rt| fnv_game::functions::add_actor_value_damage(&mut rt.game, FormId::PLAYER_REF, fnv_game::actor_values::ACTION_POINTS, f64::from(points.min(have.max(0.0)))));
    }
    // Yanks: a hand let go fast; both hands within the window add up.
    for i in 0..2 {
        if let Some(actor) = hold.let_go[i] {
            m.let_go[i] = Some((actor, now as f32, m.motion[i].peak()));
        }
    }
    for i in 0..2 {
        let Some((actor, at, v)) = m.let_go[i] else { continue };
        if held.contains(&Some(actor)) {
            // Decided when the last hand lets go.
            m.let_go[i] = None;
            continue;
        }
        if hold.let_go[i].is_none() {
            m.let_go[i] = m.let_go[i].filter(|_| (now as f32) - at <= YANK_WINDOW);
            continue;
        }
        let other = m.let_go[1 - i].filter(|o| o.0 == actor && (now as f32) - o.1 <= YANK_WINDOW && hold.let_go[1 - i].is_none());
        let both = other.is_some();
        let velocity = v + other.map_or(Vec3::ZERO, |o| o.2);
        let fast = yank_is_fast(v) || other.is_some_and(|o| yank_is_fast(o.2));
        m.let_go[i] = None;
        if both {
            m.let_go[1 - i] = None;
        }
        if !fast {
            continue;
        }
        let fighting = m.actors.get(&actor).is_some_and(|h| h.fighting);
        let can = nvf_play::script::with_world(rt, &mut sim, |rt| rt.game.can_knock_down(FormId(actor)) && !rt.game.extra.get(&FormId(actor)).is_some_and(|e| e.out_cold()));
        if !can {
            continue;
        }
        let cost = if fighting { YANK_FIGHTING_COST } else { YANK_COST };
        if !spend(rt, &mut sim, cost) {
            info!("VR: no action points left to yank {}", hex(actor));
            continue;
        }
        let push = yank_push(velocity);
        let knocked = nvf_play::script::with_world(rt, &mut sim, |rt| rt.game.knock_down(FormId(actor), Some(FormId::PLAYER_REF), push.to_array()));
        if knocked {
            m.shove_wait = SHOVE_COOLDOWN;
            m.actors.entry(actor).or_default().anger.add(KNOCK_DOWN_ANGER);
        }
        info!("VR: a hand at {:.1} m/s{} {} {}, {cost} action points", velocity.length() / UPM, if both { ", both hands," } else { "" }, if knocked { "yanks" } else { "fails to yank" }, hex(actor));
    }
    // Shoves: an open hand, the weapon holstered, moving fast into a living actor.
    m.shove_wait = (m.shove_wait - dt).max(0.0);
    let weapon_out = control.as_ref().is_some_and(|c| c.weapon_out);
    if m.shove_wait <= 0.0 && !weapon_out && own.living() {
        if let Some(mut phys) = phys {
            for i in 0..2 {
                let grip = if i == 0 { vr.grip_l } else { vr.grip_r };
                let holds_object = grabs.as_ref().is_some_and(|g| g.held[i].is_some());
                let Some(at) = hands[i] else { continue };
                if held[i].is_some() || holds_object || grip > 0.4 || !own.takes(i) {
                    continue;
                }
                let v = m.motion[i].average();
                if !shove_is_fast(v) {
                    continue;
                }
                let dir = v.normalize_or_zero();
                let mut filter = phys.player.as_ref().map_or_else(Filter::default, |c| Filter::excluding(c.key()));
                filter.exclude_layers.insert(layers::TRIGGER);
                filter.exclude_layers.insert(layers::NON_COLLIDABLE);
                let from = at - dir * (0.05 * UPM);
                let Some(hit) = phys.ray(from.to_array(), dir.to_array(), (SHOVE_REACH + 0.05) * UPM, filter) else { continue };
                let actor = match hit.owner {
                    Owner::Actor { form_id, layer, .. } if layer != layers::DEAD_BIP => form_id,
                    Owner::Character { id } => id,
                    _ => continue,
                };
                let down = nvf_play::script::with_world(rt, &mut sim, |rt| rt.game.extra.get(&FormId(actor)).is_some_and(|e| e.dead || e.out_cold()));
                if down {
                    continue;
                }
                m.shove_wait = SHOVE_COOLDOWN;
                let spent = spend(rt, &mut sim, SHOVE_COST);
                if spent {
                    let ground = Vec2::new(v.x, v.y);
                    if ground.length() > 0.0 {
                        let d = ground.normalize();
                        knocks.write(nvf_play::combat::Knockback { form_id: actor, dir: d.to_array(), speed: 2.0 * SHOVE_DISTANCE / SHOVE_SECONDS, secs: SHOVE_SECONDS, attacker: 0, blow: 0, power: false });
                    }
                    m.actors.entry(actor).or_default().anger.add(SHOVE_ANGER);
                }
                let quiet = m.cooldown.cooling_down(actor, now) || nvf_play::script::with_world(rt, &mut sim, |rt| rt.game.is_talking(FormId(actor)));
                if !quiet {
                    complain(m, rt, &mut sim, actor);
                }
                info!("VR: the {} open hand at {:.1} m/s shoves {}{}", if i == 0 { "left" } else { "right" }, v.length() / UPM, hex(actor), if spent { "" } else { ", without moving it, no action points left" });
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_best_fame_without_infamy_idolizes() {
        assert!(idolizes([0.0, 100.0], 100.0));
        assert!(idolizes([14.0, 100.0], 100.0));
        assert!(!idolizes([15.0, 100.0], 100.0), "some infamy");
        assert!(!idolizes([0.0, 99.0], 100.0), "liked, not idolized");
        assert!(!idolizes([0.0, 0.0], 0.0), "no reputation at all");
    }

    #[test]
    fn a_foolhardy_aggressive_actor_with_nothing_to_say_attacks_others_complain() {
        let hot = Temper { aggression: 1.0, confidence: 4.0, can_comment: true, ..default() };
        assert_eq!(response(&hot), Response::Attack);
        assert_eq!(response(&Temper { voiced_line: true, ..hot }), Response::Complain);
        assert_eq!(response(&Temper { teammate: true, ..hot }), Response::Complain, "a companion never attacks");
        assert_eq!(response(&Temper { confidence: 3.0, cooling_down: true, ..hot }), Response::None);
        let mut c = Cooldown::default();
        c.start(7, 0.0, 8.0);
        assert!(c.cooling_down(7, 5.0) && !c.cooling_down(8, 5.0) && !c.cooling_down(7, 9.0));
        assert_eq!(grip_margin(6.0, 5.0, 2, 1.0), 2.0);
    }

    #[test]
    fn the_drag_starts_past_its_dead_band_and_follows_the_player() {
        let mut d = Drag::default();
        d.update(Vec2::new(0.1 * UPM, 0.0), Vec2::ZERO, 1000.0, 0.016);
        assert_eq!(d.velocity, Vec2::ZERO, "a still hand gives a still actor");
        for _ in 0..60 {
            d.update(Vec2::new(0.3 * UPM, 0.0), Vec2::ZERO, 1000.0, 0.016);
        }
        assert!((d.velocity.x - 0.3 * UPM * PULL_GAIN).abs() < 1.0, "{:?}", d.velocity);
        for _ in 0..60 {
            d.update(Vec2::new(0.3 * UPM, 0.0), Vec2::ZERO, 50.0, 0.016);
        }
        assert!((d.velocity.length() - 50.0).abs() < 0.5, "no faster than the grip allows");
        for _ in 0..120 {
            d.update(Vec2::new(0.01 * UPM, 0.0), Vec2::ZERO, 50.0, 0.016);
        }
        assert_eq!(d.velocity, Vec2::ZERO, "back within the band it stops");
        assert!(drag_max_speed(100.0) <= 4.0 * UPM + 1e-3);
    }

    #[test]
    fn a_dragged_actor_turns_to_the_move_or_with_both_hands() {
        use std::f32::consts::{FRAC_PI_2, PI};
        // Dragged east, facing north: it turns right, 2 radians a second.
        let mut d = Drag { velocity: Vec2::new(100.0, 0.0), ..default() };
        let h = d.turn(0.0, 0.0, false, 0.1).unwrap();
        assert!((h - 0.2).abs() < 1e-5, "{h}");
        for _ in 0..20 {
            d.turn(0.0, 0.0, false, 0.1);
        }
        assert!((d.heading.unwrap() - FRAC_PI_2).abs() < 1e-4);
        // Dragged backwards: its back to the move, it does not turn round.
        let mut d = Drag { velocity: Vec2::new(0.0, -100.0), ..default() };
        assert!(d.turn(0.0, 0.0, false, 0.1).unwrap().abs() < 1e-4);
        // Standing: held at its heading, a fighter left to face its target.
        let mut d = Drag::default();
        assert_eq!((d.turn(1.0, 0.0, false, 0.1), d.turn(2.0, 0.0, false, 0.1)), (Some(1.0), Some(1.0)));
        assert_eq!(Drag::default().turn(1.0, 0.0, true, 0.1), None);
        // Both hands: from side by side to one behind the other, a quarter turn right.
        let twist = twist_of(Vec2::new(-20.0, 0.0), Vec2::new(0.0, 20.0));
        assert!((twist - FRAC_PI_2).abs() < 1e-5);
        assert_eq!(twist_of(Vec2::new(-2.0, 0.0), Vec2::new(0.0, 20.0)), 0.0);
        assert!((Drag::default().turn(0.0, twist, true, 0.1).unwrap() - 0.2).abs() < 1e-5);
        assert!(heading_delta(0.0, PI).abs() > 3.0);
    }

    #[test]
    fn the_player_goes_no_faster_than_what_it_drags() {
        use nvf_play::codemod_p4a::braked;
        let near = |v: [f32; 2], want: f32| (v[0] - want).abs() < 1e-3 && v[1] == 0.0;
        assert!(near(braked([300.0, 0.0], Some([100.0, 1.0])), 100.0));
        assert!(near(braked([300.0, 0.0], Some([100.0, 0.5])), 200.0));
        assert_eq!(braked([60.0, 0.0], Some([100.0, 1.0])), [60.0, 0.0]);
        assert_eq!(braked([300.0, 0.0], None), [300.0, 0.0]);
    }

    #[test]
    fn anger_complains_then_assaults_once_and_a_fight_starts_it_afresh() {
        let mut a = Anger::default();
        assert_eq!(a.update(true, false, 0.4), AngerAction::None);
        assert_eq!(a.update(true, false, 0.2), AngerAction::Complain);
        a.add(KNOCK_DOWN_ANGER);
        assert_eq!(a.update(true, false, 0.1), AngerAction::Assault);
        assert_eq!(a.update(true, false, 0.1), AngerAction::Complain, "the assault once");
        assert_eq!(a.update(false, true, 0.1), AngerAction::None);
        assert_eq!(a.update(false, false, 0.1), AngerAction::None);
        assert_eq!(a.anger, 0.0);
    }

    #[test]
    fn hand_motion_yanks_and_shoves_by_its_speed() {
        let mut h = HandMotion::default();
        for v in [1.0, 1.0, 5.0, 1.0, 1.0] {
            h.update(Vec3::X * v * UPM * 0.01, 0.01);
        }
        assert!((h.peak().x - 7.0 / 3.0 * UPM).abs() < 1e-2, "the fastest frame, smoothed");
        assert!((h.average().x - 1.8 * UPM).abs() < 1e-2);
        assert!(!yank_is_fast(h.peak()) && shove_is_fast(Vec3::X * 2.6 * UPM));
        assert!(knocked_down_by_grip(5.0) && !knocked_down_by_grip(50.0) && !knocked_down_by_grip(0.0));
        assert!((grip_cost(false, 1.0) - 3.0).abs() < 1e-6 && (grip_cost(true, 0.0) - 2.0).abs() < 1e-6);
        assert!(grip_speed_limit(1.0, 1.0, 1.0, true) > grip_speed_limit(1.0, 1.0, 1.0, false));
    }
}
