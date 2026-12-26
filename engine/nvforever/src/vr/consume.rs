//! Consuming an aid item by hand with its own animation, as FNVVR Reborn does it [observed:
//! the fork owner's FNVVR fork, src/d3d9/vr/vr_consumables.cpp, vr_consumable_gesture.cpp]. It
//! needs the player's own copy of "Hit - B42 Inject Anim Pack" (vr/use_anim.rs reads it); an
//! item without a clip there is held and used as vr/aid.rs has it.
//!
//! - An item chosen on the quick wheel comes into the left hand: the weapon (or the fists) is
//!   put away first, waited for up to 3 s. The clip's prop is in the hand as the clip holds it
//!   while it is used, the fingers around it.
//! - **A cap** is taken off first: the right grip closed within 12 cm of it takes it, and it
//!   stays in that hand until the grip opens. A cork whose clip has a sound of spitting may be
//!   bitten off instead, within 6 cm of the mouth; it is spat out 2.5 m/s ahead and 1 m/s up,
//!   turning, and falls for 0.6 s.
//! - Then the item is brought where it is used (vr/aid.rs has the zones) and held there while
//!   the use clock runs. Away, the clock waits. The prop's moving parts and the clip's sounds
//!   follow the clock. The right hand still closed on the cap is not the arm a needle goes
//!   into.
//! - At the clock's end the item is used as its hotkey uses it, without its own sound (the
//!   clip has its own), a line says so for 2 s, and the weapon comes back.
//! - A menu opening puts the item back.

use bevy::camera::primitives::Aabb;
use bevy::math::Affine3A;
use bevy::prelude::*;
use fnv_util::words::trf;
use nvf_assets::{NifMaterial, SpawnCtx};
use nvf_play::weapon_wheel::HandWheel;
use std::collections::HashMap;
use std::sync::Arc;

use super::aid::{where_used, AidGesture, LEAVE_MARGIN, MOUTH_AHEAD, MOUTH_BELOW};
use super::haptics::{pulse, LEFT, RIGHT};
use super::input::VrInput;
use super::magazine::{pose_at, under_root};
use super::use_anim::{self, Sound, UseAnim};
use super::{VrState, UNITS_PER_METER};

/// How long the weapon may take to be put away, seconds.
const HOLSTER_WAIT: f32 = 3.0;
/// How near the cap the right controller takes it; how near the mouth the teeth do, metres.
const CAP_REACH: f32 = 0.12;
const BITE_REACH: f32 = 0.06;
/// The largest item radius counted, metres.
const LARGEST: f32 = 0.15;
/// The message's time, seconds.
const MESSAGE: f32 = 2.0;
/// A cork spat out: ahead and up m/s, down m/s², turning rad/s, for so many seconds.
const SPIT_AHEAD: f32 = 2.5;
const SPIT_UP: f32 = 1.0;
const SPIT_FALL: f32 = 9.81;
const SPIT_SPIN: f32 = 15.0;
const SPIT_SECONDS: f32 = 0.6;

/// What a frame of the gesture brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    None,
    /// The right hand took the cap, or the teeth did; the right hand let it go.
    CapTaken,
    CapBitten,
    CapDropped,
    /// The item came where it is used, or left.
    Arrived,
    Left,
    Consumed,
}

/// The hands and the item (stage, metres).
#[derive(Debug, Clone, Copy, Default)]
pub struct Moment {
    pub head: Transform,
    pub centre: Vec3,
    pub radius: f32,
    pub cap: Vec3,
    pub other: Option<Vec3>,
    pub other_grip: bool,
    pub dt: f32,
}

/// The gesture: the cap, then the use clock where the item is used.
#[derive(Debug, Clone, Default)]
pub struct Gesture {
    kind: AidGesture,
    has_cap: bool,
    bites: bool,
    taken: bool,
    held: bool,
    grip_was: bool,
    there: bool,
    seconds: f32,
    pub clock: f32,
}

/// Where the mouth is (stage, metres).
pub fn mouth(head: &Transform) -> Vec3 {
    head.translation + head.rotation * Vec3::new(0.0, -MOUTH_BELOW, -MOUTH_AHEAD)
}

impl Gesture {
    pub fn new(kind: AidGesture, has_cap: bool, bites: bool, seconds: f32) -> Self {
        Gesture { kind, has_cap, bites: has_cap && bites, seconds: seconds.max(0.0), ..default() }
    }

    pub fn cap_on(&self) -> bool {
        self.has_cap && !self.taken
    }

    pub fn step(&mut self, m: &Moment) -> Event {
        let pressed = m.other_grip && !self.grip_was;
        self.grip_was = m.other_grip;
        if self.cap_on() {
            if pressed && m.other.is_some_and(|o| o.distance(m.cap) <= CAP_REACH) {
                (self.taken, self.held) = (true, true);
                return Event::CapTaken;
            }
            if self.bites && m.cap.distance(mouth(&m.head)) <= BITE_REACH {
                self.taken = true;
                return Event::CapBitten;
            }
            return Event::None;
        }
        if self.held && !m.other_grip {
            self.held = false;
            return Event::CapDropped;
        }
        // A right hand still closed is not the arm a needle goes into.
        let arm = m.other.filter(|_| !m.other_grip);
        let there = where_used(self.kind, &m.head, m.centre, m.radius.min(LARGEST), arm, if self.there { LEAVE_MARGIN } else { 0.0 });
        if there != self.there {
            self.there = there;
            return if there { Event::Arrived } else { Event::Left };
        }
        if !there {
            return Event::None;
        }
        self.clock += m.dt;
        if self.clock < self.seconds {
            return Event::None;
        }
        self.clock = self.seconds;
        Event::Consumed
    }
}

/// The prop as spawned: its holder (the prop's frame, in the world), its cap and moving parts.
struct Prop {
    holder: Entity,
    cap: Option<Entity>,
    parts: Vec<(Entity, usize, Transform)>,
    /// Its materials are drawn over the world, as the hand around it is.
    dressed: bool,
    /// Its meshes' middle and size in the holder's frame, and the cap's middle in its own.
    bound: Option<(Vec3, f32)>,
    cap_middle: Option<Vec3>,
}

enum Step {
    Holstering(f32),
    Holding(Prop),
}

/// The cap off the item: in the right hand (its place in the controller's frame), or taken by
/// the teeth (seconds since, and where it left the mouth and how, in the world).
enum Cap {
    On,
    Held(Affine3A),
    Bitten { time: f32, after: f32, from: Option<(Vec3, Vec3, Vec3)> },
    Gone,
}

struct Running {
    item: u32,
    name: String,
    anim: Arc<UseAnim>,
    step: Step,
    gesture: Gesture,
    cap: Cap,
    /// The next of the use's sounds.
    next: usize,
    holstered: bool,
}

/// The item consumed by hand.
#[derive(Resource, Default)]
pub struct ConsumeByHand {
    /// The item in the hand whose clip this plays: vr/hands.rs leaves its use to it.
    pub drives: Option<u32>,
    /// The left hand's fingers around the prop (vr/fingers.rs).
    pub hold_fingers: Option<Vec<(String, Quat)>>,
    looked: Option<u32>,
    running: Option<Running>,
    /// The clips read, by path; none for a file that is not the pack's.
    clips: HashMap<String, Option<Arc<UseAnim>>>,
    picks: usize,
    /// Sounds yet to play: after so many seconds, the file (none: the item's own), the item.
    pending: Vec<(f32, Option<String>, u32)>,
}

impl ConsumeByHand {
    fn queue(&mut self, sounds: &[Sound], item: u32) {
        self.pending.extend(sounds.iter().map(|(t, p)| (*t, p.clone(), item)));
    }

    /// The clip for the item of this editor ID, the pack's files for it in turn.
    fn find(&mut self, data: &nvf_assets::GameData, edid: &str) -> Option<Arc<UseAnim>> {
        let folder = format!("{}{}\\", use_anim::FOLDER, edid.to_ascii_lowercase());
        let files: Vec<String> = data.vfs.loose_paths_under(&folder).into_iter().filter(|p| p.ends_with(".kf") && !p[folder.len()..].contains('\\')).collect();
        if files.is_empty() {
            return None;
        }
        let path = &files[self.picks % files.len()];
        self.picks += 1;
        if let Some(known) = self.clips.get(path) {
            return known.clone();
        }
        let name = &path[folder.len()..path.len() - 3];
        let read = match nvf_assets::actor::read_game_clip(data, path) {
            Ok(clip) => use_anim::read(name, &clip.tracks, &clip.text_keys, clip.stop),
            Err(e) => {
                warn!("VR: {path}: {e}");
                None
            }
        };
        match &read {
            Some(a) => info!(
                "VR: read {path}: {}{}, {} moving parts, {} finger bones, {:.2} s of use, {} sounds",
                a.prop.as_deref().unwrap_or("the item's own model"),
                a.cap.as_ref().map_or(String::new(), |c| format!(", cap {}{}", c.0.node, if a.spit_sounds.is_empty() { "" } else { " (a cork for the teeth)" })),
                a.parts.len(),
                a.fingers.len(),
                a.use_seconds(),
                a.draw_sounds.len() + a.cap_sounds.len() + a.spit_sounds.len() + a.use_sounds.len()
            ),
            None => warn!("VR: {path} is not a clip of B42 Inject: the item is used without it"),
        }
        let read = read.map(Arc::new);
        self.clips.insert(path.clone(), read.clone());
        read
    }
}

/// All under `e`, itself first.
fn below(e: Entity, children: &Query<&Children>) -> Vec<Entity> {
    let mut all = vec![e];
    let mut i = 0;
    while i < all.len() && all.len() < 4096 {
        if let Ok(c) = children.get(all[i]) {
            all.extend(c.iter());
        }
        i += 1;
    }
    all
}

/// The meshes among `list` as one, in the frame of `root`: their middle and size; none while a
/// mesh has no bounds yet.
fn bound(list: &[Entity], root: Entity, meshes: &Query<(Option<&Aabb>, &mut MeshMaterial3d<NifMaterial>), With<Mesh3d>>, parents: &Query<&ChildOf>, transforms: &Query<&mut Transform>) -> Option<(Vec3, f32)> {
    let mut found: Vec<(Vec3, f32)> = Vec::new();
    for &e in list {
        let Ok((b, _)) = meshes.get(e) else { continue };
        let b = b?;
        let m = if e == root { Affine3A::IDENTITY } else { under_root(e, root, parents, transforms, &|_| None)? };
        found.push((m.transform_point3(Vec3::from(b.center)), Vec3::from(b.half_extents).length() * m.matrix3.x_axis.length()));
    }
    let middle = found.iter().map(|f| f.0).sum::<Vec3>() / found.len().max(1) as f32;
    (!found.is_empty()).then(|| (middle, found.iter().map(|(c, r)| c.distance(middle) + r).fold(0.0, f32::max)))
}

/// A cork `time` seconds after it left the mouth at `from` with `speed` (world, units): where
/// it is, and how far it has turned about the head's right.
fn spat(from: Vec3, speed: Vec3, right: Vec3, time: f32) -> (Vec3, Quat) {
    (from + speed * time - Vec3::Y * (0.5 * SPIT_FALL * UNITS_PER_METER * time * time), Quat::from_axis_angle(right, -SPIT_SPIN * time))
}

/// A model's path under the meshes folder, as the game's files have it.
fn model_file(path: &str) -> String {
    let p = path.replace('/', "\\").to_ascii_lowercase();
    if p.starts_with("meshes\\") { p } else { format!("meshes\\{}", p.trim_start_matches('\\')) }
}

/// After the hands are placed (vr/free_hands.rs), before the transforms are propagated.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn consume_by_hand(
    mut consume: ResMut<ConsumeByHand>,
    (wheel, control, mut kept): (Option<ResMut<HandWheel>>, Option<ResMut<nvf_play::control::PlayerControl>>, ResMut<super::weapon_drawn::WeaponDrawn>),
    (vr, state, free): (Res<VrInput>, Res<VrState>, Res<super::free_hands::FreeHands>),
    (play, paused, vats): (Option<Res<State<nvf_play::PlayState>>>, Option<Res<nvf_play::pause::Paused>>, Option<Res<nvf_play::vats_mode::VatsMode>>),
    (world, sim): (Option<Res<nvf_play::PlayWorld>>, Option<Res<nvf_play::sim::SimState>>),
    mut ctx: SpawnCtx,
    (parents, children): (Query<&ChildOf>, Query<&Children>),
    mut transforms: Query<&mut Transform>,
    mut vis: Query<&mut Visibility>,
    mut meshes: Query<(Option<&Aabb>, &mut MeshMaterial3d<NifMaterial>), With<Mesh3d>>,
    (mut files, mut sounds, own): (MessageWriter<nvf_play::sfx::PlaySoundPath>, MessageWriter<nvf_play::sfx::PlaySound>, Option<Res<nvf_play::ui_sounds::UiSounds>>),
    corner: Option<ResMut<nvf_play::corner_messages::CornerMessages>>,
    time: Res<Time<Real>>,
) {
    let c = &mut *consume;
    let dt = time.delta_secs();
    c.hold_fingers = None;
    // The sounds waiting for their time.
    let mut play_now = Vec::new();
    c.pending.retain_mut(|(t, path, item)| {
        *t -= dt;
        let wait = *t > 0.0;
        if !wait {
            play_now.push((path.take(), *item));
        }
        wait
    });
    let (Some(mut wheel), Some(mut control)) = (wheel, control) else { return };

    // Used: the line for it, and the item in the hand is another or none.
    if let Some((name, read)) = wheel.used.take() {
        let text = if read { trf("Read: {item}", &[("item", &name)]) } else { trf("Consumed: {item}", &[("item", &name)]) };
        info!("VR: {text} (by hand)");
        if let Some(mut corner) = corner {
            corner.push(nvf_play::script_events::Note { text, seconds: Some(MESSAGE), ..default() });
        }
    }
    let item = wheel.in_hand.and(wheel.in_hand_item);
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0) && !vats.is_some_and(|v| v.holds_input()) && state.tracking;
    if c.looked != item {
        c.looked = item;
        c.drives = None;
        if let Some(item) = item {
            let edid = wheel.in_hand_edid.clone();
            if let Some(anim) = edid.and_then(|e| c.find(&ctx.data, &e)) {
                c.drives = Some(item);
                if anim.gesture == AidGesture::Instant {
                    // Reborn uses it at once, as without a clip.
                    wheel.consume = true;
                } else if c.running.is_none() {
                    let name = sim.as_ref().map_or_else(String::new, |s| nvf_play::menu::model::display_name(&s.world, fnv_sim::FormId(item)));
                    info!("VR: {name} comes into the left hand to be consumed");
                    let gesture = Gesture::new(anim.gesture, anim.cap.is_some(), !anim.spit_sounds.is_empty(), anim.use_seconds());
                    c.running = Some(Running { item, name, anim, step: Step::Holstering(0.0), gesture, cap: Cap::On, next: 0, holstered: false });
                }
            }
        }
    }

    let mut done = None;
    if let Some(mut run) = c.running.take() {
        let own_item = item == Some(run.item);
        if !own_item || !playing {
            if own_item {
                wheel.drop = true;
            }
            info!("VR: {} goes back to the inventory", run.name);
            pulse(LEFT, 0.5, 60);
            done = Some(run);
        } else if let Step::Holstering(waited) = &mut run.step {
            if control.weapon_out {
                control.weapon_out = false;
                kept.for_item = true;
                run.holstered = true;
            }
            *waited += dt;
            let waited = *waited;
            // The hand is there and holds nothing: the arms drawn, the weapon away.
            if let (Some(hand), true) = (free.left_hand.filter(|_| free.placed[0]), free.placed[1]) {
                let prop = run.anim.prop.as_deref().map(model_file).or_else(|| nvf_play::dropped::model_path(world.as_deref()?, fnv_sim::FormId(run.item), 0));
                let spawned = prop.as_ref().ok_or_else(|| "it has no model".to_string()).and_then(|p| ctx.spawn_nif(p, None));
                match spawned {
                    Ok(report) => {
                        let at = Transform::from_matrix(Mat4::from(placed(hand, &run.anim.in_hand)));
                        let holder = ctx.commands.spawn((Name::new("VR consumed item"), at, Visibility::Hidden)).id();
                        if let Some(root) = report.root {
                            ctx.commands.entity(root).insert((ChildOf(holder), Transform::IDENTITY));
                        }
                        let node = |name: &str| report.nodes.get(name).copied().or_else(|| report.nodes.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, e)| *e));
                        let cap = run.anim.cap.as_ref().and_then(|x| node(&x.0.node));
                        let parts: Vec<_> = run.anim.parts.iter().enumerate().filter_map(|(i, p)| Some((node(&p.node)?, i, report.bind.get(&node(&p.node)?).copied().unwrap_or_default()))).collect();
                        info!(
                            "VR: {} is in the left hand ({}), {} of {} moving parts found{}",
                            run.name,
                            prop.as_deref().unwrap_or("?"),
                            parts.len(),
                            run.anim.parts.len(),
                            if run.anim.cap.is_some() && cap.is_none() { ", its cap was not found in the model" } else { "" }
                        );
                        // Without the cap's node there is none to take off (Reborn's `m_cap`).
                        run.gesture = Gesture::new(run.anim.gesture, cap.is_some(), !run.anim.spit_sounds.is_empty(), run.anim.use_seconds());
                        if cap.is_none() {
                            run.cap = Cap::Gone;
                        }
                        c.queue(&run.anim.draw_sounds, run.item);
                        run.step = Step::Holding(Prop { holder, cap, parts, dressed: false, bound: None, cap_middle: None });
                        pulse(LEFT, 0.25, 15);
                        c.running = Some(run);
                    }
                    Err(e) => {
                        warn!("VR: the model of {} was not made ({e}): it is used at once", run.name);
                        wheel.consume = true;
                        done = Some(run);
                    }
                }
            } else if waited >= HOLSTER_WAIT {
                warn!("VR: the hands were not free, {} goes back to the inventory", run.name);
                wheel.drop = true;
                pulse(LEFT, 0.5, 60);
                done = Some(run);
            } else {
                c.running = Some(run);
            }
        } else {
            let event = hold(&mut run, &vr, &state, &free, &mut ctx, &parents, &children, &mut transforms, &mut vis, &mut meshes, dt);
            c.hold_fingers = Some(run.anim.fingers.clone()).filter(|f| !f.is_empty() && free.placed[0]);
            match event {
                Event::CapTaken => {
                    info!("VR: the right hand took the cap of {} off", run.name);
                    c.queue(&run.anim.cap_sounds, run.item);
                    pulse(RIGHT, 0.25, 15);
                }
                Event::CapBitten => {
                    info!("VR: the teeth took the cork of {} off", run.name);
                    c.queue(&run.anim.cap_sounds, run.item);
                    c.queue(&run.anim.spit_sounds, run.item);
                    pulse(LEFT, 0.25, 15);
                }
                Event::Arrived | Event::Left => {
                    let how = if event == Event::Arrived { "is where it is used, the clock runs from" } else { "left where it is used, the clock waits at" };
                    info!("VR: {} {how} {:.2} s", run.name, run.gesture.clock);
                }
                _ => {}
            }
            // The use's sounds as the clock comes to them; those after its end follow on.
            let clock = run.gesture.clock;
            let last = event == Event::Consumed;
            while let Some((t, path)) = run.anim.use_sounds.get(run.next).filter(|s| s.0 <= clock || last) {
                c.pending.push(((*t - clock).max(0.0), path.clone(), run.item));
                run.next += 1;
            }
            if last {
                wheel.consume = true;
                wheel.silent = true;
                wheel.read = run.anim.gesture == AidGesture::Read;
                pulse(LEFT, 0.5, 30);
                done = Some(run);
            } else {
                c.running = Some(run);
            }
        }
    }
    if let Some(run) = done {
        if let Step::Holding(p) = &run.step {
            ctx.commands.entity(p.holder).despawn();
        }
        kept.for_item = false;
        if run.holstered {
            control.weapon_out = true;
        }
    }
    for (path, item) in play_now {
        match path {
            Some(path) => {
                files.write(nvf_play::sfx::PlaySoundPath { path, at: None });
            }
            None => {
                if let Some(sound) = own.as_ref().and_then(|o| o.consume_sound(item)) {
                    sounds.write(nvf_play::sfx::PlaySound { sound, at: None });
                }
            }
        }
    }
}

/// The prop in the hand (`hand`: its bone, game space), in the world.
fn placed(hand: Affine3A, in_hand: &Transform) -> Affine3A {
    Affine3A::from_quat(crate::world::game_to_bevy().rotation) * hand * in_hand.compute_affine()
}

/// A frame with the item in the hand: the prop, its parts and its cap are placed, and the
/// gesture goes on.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn hold(
    run: &mut Running,
    vr: &VrInput,
    state: &VrState,
    free: &super::free_hands::FreeHands,
    ctx: &mut SpawnCtx,
    parents: &Query<&ChildOf>,
    children: &Query<&Children>,
    transforms: &mut Query<&mut Transform>,
    vis: &mut Query<&mut Visibility>,
    meshes: &mut Query<(Option<&Aabb>, &mut MeshMaterial3d<NifMaterial>), With<Mesh3d>>,
    dt: f32,
) -> Event {
    let anim = run.anim.clone();
    let Step::Holding(prop) = &mut run.step else { return Event::None };
    let Some(hand) = free.left_hand.filter(|_| free.placed[0]) else { return Event::None };
    let root = placed(hand, &anim.in_hand);
    let set = |transforms: &mut Query<&mut Transform>, e: Entity, t: Transform| {
        if let Ok(mut now) = transforms.get_mut(e) {
            now.set_if_neq(t);
        }
    };
    set(transforms, prop.holder, Transform::from_matrix(Mat4::from(root)));
    let clip = anim.time(run.gesture.clock);
    for (e, i, rest) in &prop.parts {
        set(transforms, *e, pose_at(&anim.parts[*i].track, clip, *rest));
    }
    if !prop.dressed {
        let all = below(prop.holder, children);
        let cap_all = prop.cap.map(|e| below(e, children)).unwrap_or_default();
        let mut any = false;
        for e in &all {
            if let Ok((_, mut m)) = meshes.get_mut(*e) {
                m.0 = crate::player_body::arms_material(&mut ctx.materials, &m.0);
                any = true;
            }
        }
        if any {
            prop.dressed = true;
            if let Ok(mut v) = vis.get_mut(prop.holder) {
                *v = Visibility::Inherited;
            }
        }
        debug!("VR: the prop's {} nodes, {} of them the cap's", all.len(), cap_all.len());
    }
    if prop.bound.is_none() {
        prop.bound = bound(&below(prop.holder, children), prop.holder, meshes, parents, transforms);
        prop.cap_middle = prop.cap.and_then(|e| bound(&below(e, children), e, meshes, parents, transforms)).map(|b| b.0);
    }

    // Where the cap is: on, and the frame it is moved in.
    let on = anim.cap.as_ref().map_or(Transform::IDENTITY, |x| x.1);
    let cap_parent = prop.cap.and_then(|e| parents.get(e).ok()).and_then(|p| under_root(p.parent(), prop.holder, parents, transforms, &|_| None)).map(|m| root * m);
    let cap_middle = prop.cap_middle.unwrap_or(Vec3::ZERO);
    if let (Some(e), Cap::On) = (prop.cap, &run.cap) {
        set(transforms, e, on);
    }
    let cap_place = cap_parent.map(|p| p * on.compute_affine());
    let right = vr.frame(1).map(|r| state.to_world(&r).compute_affine());

    let (middle, size) = prop.bound.unwrap_or((Vec3::ZERO, 0.0));
    let moment = Moment {
        head: state.head,
        centre: state.to_stage(root.transform_point3(middle)),
        radius: size * root.matrix3.x_axis.length() / UNITS_PER_METER,
        cap: cap_place.map_or(Vec3::splat(1.0e6), |m| state.to_stage(m.transform_point3(cap_middle))),
        other: vr.frame(1).map(|r| r.translation),
        other_grip: vr.grip_r > 0.6,
        dt,
    };
    let pressed = moment.other_grip && !run.gesture.grip_was;
    if let (true, true, Some(o)) = (pressed, run.gesture.cap_on(), moment.other) {
        info!("VR: the right grip closed {:.0} cm from the cap, which it takes within {:.0} cm", o.distance(moment.cap) * 100.0, CAP_REACH * 100.0);
    }
    let event = run.gesture.step(&moment);
    match event {
        Event::CapTaken => run.cap = right.zip(cap_place).map_or(Cap::Gone, |(r, c)| Cap::Held(r.inverse() * c)),
        Event::CapBitten => run.cap = Cap::Bitten { time: 0.0, after: anim.spit_sounds.first().map_or(0.0, |s| s.0), from: None },
        Event::CapDropped => run.cap = Cap::Gone,
        _ => {}
    }
    // The cap off the item: with the right hand, or in the air.
    let Some((e, parent)) = prop.cap.zip(cap_parent) else { return event };
    let at = match &mut run.cap {
        Cap::On => Some(None),
        Cap::Held(rel) => right.map(|r| Some(r * *rel)),
        Cap::Bitten { time, after, from } => {
            let t = *time - *after;
            *time += dt;
            if t < 0.0 {
                None
            } else {
                let head = state.to_world(&state.head);
                let (from, speed, axis) = *from.get_or_insert_with(|| {
                    let lips = state.to_world(&Transform::from_translation(mouth(&state.head))).translation;
                    (lips, (head.rotation * Vec3::NEG_Z * SPIT_AHEAD + Vec3::Y * SPIT_UP) * UNITS_PER_METER, head.rotation * Vec3::X)
                });
                let (at, turn) = spat(from, speed, axis, t);
                let start = parent * on.compute_affine();
                let turned = Affine3A::from_quat(turn) * Affine3A { matrix3: start.matrix3, translation: default() };
                (t <= SPIT_SECONDS).then(|| Some(Affine3A::from_translation(at - turned.transform_vector3(cap_middle)) * turned))
            }
        }
        Cap::Gone => None,
    };
    if let Some(Some(m)) = at {
        set(transforms, e, Transform::from_matrix(Mat4::from(parent.inverse() * m)));
    }
    if matches!(&run.cap, Cap::Bitten { time, after, .. } if time - after > SPIT_SECONDS) {
        run.cap = Cap::Gone;
    }
    if let Ok(mut v) = vis.get_mut(e) {
        v.set_if_neq(if at.is_some() { Visibility::Inherited } else { Visibility::Hidden });
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment() -> Moment {
        Moment { head: Transform::from_xyz(0.0, 1.7, 0.0), centre: Vec3::new(0.0, 1.2, -0.4), radius: 0.05, cap: Vec3::new(0.0, 1.3, -0.4), other: Some(Vec3::new(0.5, 1.0, 0.0)), other_grip: false, dt: 0.1 }
    }

    #[test]
    fn a_bottle_is_drunk_after_its_cap_is_off() {
        let mut g = Gesture::new(AidGesture::Mouth, true, false, 1.0);
        let at_mouth = |m: Moment| Moment { centre: mouth(&m.head), cap: mouth(&m.head), ..m };
        assert_eq!(g.step(&at_mouth(moment())), Event::None, "not with the cap on, nor bitten off");
        // A grip closed away from it, held, and brought to it takes nothing; pressed there it does.
        let near = Some(Vec3::new(0.05, 1.3, -0.4));
        assert_eq!(g.step(&Moment { other_grip: true, ..moment() }), Event::None);
        assert_eq!(g.step(&Moment { other_grip: true, other: near, ..moment() }), Event::None);
        assert_eq!(g.step(&Moment { other: near, ..moment() }), Event::None);
        assert_eq!(g.step(&Moment { other_grip: true, other: near, ..moment() }), Event::CapTaken);
        assert!(!g.cap_on());
        // Drunk with the cap still in the hand; the clock waits while it is away.
        let closed = |m: Moment| Moment { other_grip: true, ..m };
        assert_eq!(g.step(&closed(at_mouth(moment()))), Event::Arrived);
        for _ in 0..5 {
            assert_eq!(g.step(&closed(at_mouth(moment()))), Event::None);
        }
        assert_eq!(g.step(&at_mouth(moment())), Event::CapDropped);
        assert_eq!(g.step(&moment()), Event::Left);
        for _ in 0..20 {
            assert_eq!(g.step(&moment()), Event::None);
        }
        assert!((g.clock - 0.5).abs() < 1e-5);
        assert_eq!(g.step(&at_mouth(moment())), Event::Arrived);
        let steps = (0..20).position(|_| g.step(&at_mouth(moment())) == Event::Consumed).unwrap();
        assert!((4..=5).contains(&steps), "{steps}");
        assert_eq!(g.clock, 1.0);
    }

    #[test]
    fn a_cork_may_be_bitten_off() {
        let mut g = Gesture::new(AidGesture::Mouth, true, true, 1.0);
        let m = moment();
        let cap = mouth(&m.head) + Vec3::new(0.0, 0.0, -0.05);
        assert_eq!(g.step(&Moment { cap: cap + Vec3::new(0.0, 0.0, -0.02), ..m }), Event::None);
        assert_eq!(g.step(&Moment { cap, ..m }), Event::CapBitten);
        assert!(!g.cap_on());
        // No hand holds it: letting a grip go drops nothing.
        assert_eq!(g.step(&Moment { other_grip: true, ..m }), Event::None);
        assert_eq!(g.step(&m), Event::None);
    }

    #[test]
    fn the_hand_with_the_cap_is_no_arm_for_a_needle() {
        let mut g = Gesture::new(AidGesture::Body, false, false, 0.3);
        // Away from the body, at the right forearm.
        let at = Vec3::new(0.7, 1.7, -0.6);
        let m = Moment { centre: at, other: Some(at + Vec3::X * 0.1), ..moment() };
        assert_eq!(g.step(&Moment { other_grip: true, ..m }), Event::None);
        assert_eq!(g.step(&m), Event::Arrived);
        // A wide item counts no more than 15 cm.
        let mut g = Gesture::new(AidGesture::Body, false, false, 0.3);
        assert_eq!(g.step(&Moment { radius: 2.0, other: Some(at + Vec3::X * 0.3), ..m }), Event::None);
    }

    #[test]
    fn a_cork_flies_ahead_and_falls() {
        let (a, turn) = spat(Vec3::ZERO, (Vec3::NEG_Z * SPIT_AHEAD + Vec3::Y * SPIT_UP) * UNITS_PER_METER, Vec3::X, 0.1);
        assert!(a.z < 0.0 && a.y > 0.0);
        assert!((turn.to_axis_angle().1 - 1.5).abs() < 1e-3);
        let (b, _) = spat(Vec3::ZERO, (Vec3::NEG_Z * SPIT_AHEAD + Vec3::Y * SPIT_UP) * UNITS_PER_METER, Vec3::X, SPIT_SECONDS);
        assert!((b.z / UNITS_PER_METER + 1.5).abs() < 1e-3 && b.y < 0.0);
        assert_eq!((model_file("B42Inject\\x.NIF"), model_file("meshes\\a.nif")), ("meshes\\b42inject\\x.nif".into(), "meshes\\a.nif".into()));
    }
}
