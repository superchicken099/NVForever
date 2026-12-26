//! The parts of a grenade the left hand acts on, drawn where the hands have them, as FNVVR
//! Reborn draws them [observed: the fork owner's FNVVR fork, src/d3d9/vr/vr_weapon_hand.cpp
//! `updateThrown`, `placeThrownPin`, `placeLighter`, `emitSparks`, `measureIdleLighter`,
//! `thrownHeldPart`; vr_throw_animation.cpp]. vr/throw_arm.rs decides; this reads the model
//! and the game's own attack clip, and draws:
//!
//! - **The lighter** of the dynamite (a part named `Lighter` in its model) is in the left
//!   hand: as the game's idle holds it when that has it within 12 cm of the hand bone, else
//!   as the attack clip does where the two are nearest, hand and lighter turned together so
//!   that it stands up; else upright in the fist at a fixed place. Its flame burns, its cap
//!   open, while the left trigger is held.
//! - **The fuse** is the largest mesh besides the lighter; from when it is lit until the
//!   weapon leaves the hand its particle system sparks, at the attack clip's rate, else 30 a
//!   second (`crate::player_body::HandFuse`).
//! - **The pin** taken stays in the left hand as it was taken, and is gone when let go of.
//! - A button is left as the attack clip leaves it, and a mine's light is lit, once armed.
//! - The attack clip also says when the left hand acts (the flame, or the hand bone, nearest
//!   its part): the sounds before that are the preparing's, those from then to the release
//!   the arming's.

use bevy::camera::primitives::Aabb;
use bevy::math::Affine3A;
use bevy::prelude::*;
use nvf_assets::actor::ShapeName;
use nvf_assets::anim_play::Clip;
use std::collections::HashMap;

use super::input::VrInput;
use super::magazine::{pose_at, sound_keys, under_root};
use super::throw_arm::{part_kind, throw_sounds, Arming, Part, ThrowArm, SETTLED};
use super::{VrState, UNITS_PER_METER};

/// The lighter's meshes are in the hand up to this far from its bone, metres [observed:
/// `VrLighterReach`].
const LIGHTER_REACH: f32 = 0.12;
/// Without a pose of the game's: the lighter's node in the left controller's frame (ahead, up,
/// right), metres [observed: `LighterInHand`].
const LIGHTER_AT: Vec3 = Vec3::new(-0.035, 0.015, -0.02);
/// Sparks a second without the clip's own rate [observed: `DefaultSparkRate`].
const SPARK_RATE: f32 = 30.0;
/// How finely the clip is looked through, per second.
const SAMPLES: f32 = 60.0;

/// How the left hand holds the lighter: its node in the hand bone's frame, its meshes' middle
/// there, the way to its flame, and the fingers' turns.
#[derive(Debug, Clone)]
struct Hold {
    in_hand: Affine3A,
    centre: Vec3,
    up: Vec3,
    fingers: Vec<(String, Quat)>,
}

/// What the attack clip says of the left hand.
#[derive(Default)]
struct Read {
    lighter: Option<Hold>,
    /// The fingers as the hand acts, the lighter's parts then, and the button's at the release.
    fingers: Vec<(String, Quat)>,
    lit: Vec<(Entity, Transform)>,
    pressed: Vec<(Entity, Transform)>,
    sparks: Option<f32>,
}

/// A part moved here: where the game has it, and where it was last put.
struct Kept {
    rest: Transform,
    written: Transform,
}

#[derive(Default)]
pub struct Found {
    model: Option<Entity>,
    pin: Option<Entity>,
    lighter: Option<Entity>,
    flame: Option<Entity>,
    button: Option<Entity>,
    /// A mine's lights: lit, or not.
    lights: Vec<(Entity, bool)>,
    /// The mesh the flame lights.
    fuse: Option<Entity>,
    kept: HashMap<Entity, Kept>,
    read: Option<Read>,
    idle: Option<Hold>,
    /// The pin in the left controller's frame.
    pin_in_hand: Option<Affine3A>,
    said: [bool; 3],
}

impl Found {
    fn put(&mut self, transforms: &mut Query<&mut Transform>, e: Entity, t: Transform) {
        let Ok(mut now) = transforms.get_mut(e) else { return };
        let k = self.kept.entry(e).or_insert(Kept { rest: *now, written: *now });
        if *now != k.written {
            k.rest = *now;
        }
        k.written = t;
        now.set_if_neq(t);
    }

    /// Back where the game has it.
    fn back(&mut self, transforms: &mut Query<&mut Transform>, e: Entity) {
        let Some(k) = self.kept.remove(&e) else { return };
        if let Ok(mut now) = transforms.get_mut(e) {
            if *now == k.written {
                *now = k.rest;
            }
        }
    }

    fn rest(&self, transforms: &Query<&mut Transform>, e: Entity) -> Option<Transform> {
        let now = *transforms.get(e).ok()?;
        Some(self.kept.get(&e).filter(|k| k.written == now).map_or(now, |k| k.rest))
    }
}

type Nodes<'w, 's> = Query<'w, 's, (Option<&'static Name>, Option<&'static ShapeName>, Option<&'static Children>)>;

/// `e` and all under it, parents first.
fn below(e: Entity, nodes: &Nodes) -> Vec<Entity> {
    let mut all = vec![e];
    let mut i = 0;
    while i < all.len() && all.len() < 4096 {
        if let Ok((_, _, Some(c))) = nodes.get(all[i]) {
            all.extend(c.iter());
        }
        i += 1;
    }
    all
}

fn name_of(e: Entity, nodes: &Nodes) -> Option<String> {
    let (n, s, _) = nodes.get(e).ok()?;
    n.map(|n| n.as_str().to_string()).or_else(|| s.map(|s| s.0.clone()))
}

fn rotation(a: &Affine3A) -> Quat {
    a.to_scale_rotation_translation().1
}

/// The hand (`hand`: its bone, game space) and the lighter in it (`hold`) turned together about
/// the lighter's middle so that its flame points along `up`: the hand bone's and the lighter's
/// poses.
fn stood_up(hand: Affine3A, hold: &Hold, up: Vec3) -> (Affine3A, Affine3A) {
    let centre = hand.transform_point3(hold.centre);
    let now = (rotation(&hand) * hold.up).normalize_or(up);
    let turn = Affine3A::from_translation(centre) * Affine3A::from_quat(Quat::from_rotation_arc(now, up)) * Affine3A::from_translation(-centre);
    (turn * hand, turn * hand * hold.in_hand)
}

/// After the hands are placed (vr/free_hands.rs), before the transforms are propagated.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn throw_parts(
    mut arm: ResMut<ThrowArm>,
    (vr, state, free): (Res<VrInput>, Res<VrState>, Res<super::free_hands::FreeHands>),
    body: Option<Res<crate::player_body::PlayerBody>>,
    mut fuse_out: ResMut<crate::player_body::HandFuse>,
    nodes: Nodes,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
    mut vis: Query<&mut Visibility>,
    shapes: Query<&Aabb, With<Mesh3d>>,
    mut found: Local<Found>,
) {
    let (a, f) = (&mut *arm, &mut *found);
    let rig = body.as_ref().and_then(|b| b.first_person_placed());
    let model = a.model.filter(|m| rig.is_some_and(|r| r.3 == Some(*m)));
    if f.model != model {
        for e in f.kept.keys().copied().collect::<Vec<_>>() {
            f.back(&mut transforms, e);
        }
        *f = Found { model, said: f.said, ..default() };
        if let Some(m) = model {
            for e in below(m, &nodes) {
                let Some(name) = name_of(e, &nodes) else { continue };
                match part_kind(&name) {
                    Part::Pin if f.pin.is_none() => f.pin = Some(e),
                    Part::Lighter if f.lighter.is_none() => f.lighter = Some(e),
                    Part::Flame if f.flame.is_none() => f.flame = Some(e),
                    Part::Button if f.button.is_none() => f.button = Some(e),
                    Part::LightOn => f.lights.push((e, true)),
                    Part::LightOff => f.lights.push((e, false)),
                    _ => {}
                }
            }
        }
    }
    a.hold_fingers = None;
    let (Some(model), Some(body), Some((root_e, _, posed, _))) = (model, body.as_ref(), rig) else {
        fuse_out.set_if_neq(crate::player_body::HandFuse(None));
        a.places = default();
        return;
    };
    let Ok(root) = transforms.get(root_e).map(|t| t.compute_affine()) else { return };
    let to_bevy = crate::world::game_to_bevy().rotation;
    let upm = UNITS_PER_METER;
    let mut show = |e: Entity, on: bool| {
        if let Ok(mut v) = vis.get_mut(e) {
            v.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        }
    };

    // The meshes under a node as one: their middle and size there (the bounds come a frame
    // after the model).
    let lighter_all = f.lighter.map(|l| below(l, &nodes)).unwrap_or_default();
    let mesh = |f: &Found, transforms: &Query<&mut Transform>, e: Entity| -> Option<(Vec3, f32)> {
        let list: Vec<(Vec3, f32)> = below(e, &nodes)
            .into_iter()
            .filter_map(|x| {
                let b = shapes.get(x).ok()?;
                let m = if x == e { Affine3A::IDENTITY } else { under_root(x, e, &parents, transforms, &|y| f.rest(transforms, y))? };
                Some((m.transform_point3(Vec3::from(b.center)), Vec3::from(b.half_extents).length() * m.matrix3.x_axis.length()))
            })
            .collect();
        let middle = list.iter().map(|x| x.0).sum::<Vec3>() / list.len().max(1) as f32;
        let size = list.iter().map(|(c, r)| c.distance(middle) + r).fold(0.0, f32::max);
        (!list.is_empty()).then_some((middle, size))
    };
    if f.fuse.is_none() && f.lighter.is_some() {
        f.fuse = below(model, &nodes)
            .into_iter()
            .filter(|e| !lighter_all.contains(e))
            .filter_map(|e| Some((e, Vec3::from(shapes.get(e).ok()?.half_extents).length())))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0);
    }
    let light = f.lights.iter().find(|(_, on)| *on == a.armed).map(|l| l.0);
    let target = match a.kind {
        Arming::Pin => f.pin,
        Arming::Fuse => f.fuse,
        _ => f.button.or(light),
    }
    .unwrap_or(model);

    // The attack clip, once the weapon has settled in the hand.
    if f.read.is_none() && a.age >= SETTLED {
        if let Some(clip) = body.attack_clip() {
            let read = read_clip(f, &clip, a, body, (root_e, target), &nodes, &parents, &transforms, &|f, e| mesh(f, &transforms, e));
            f.read = Some(read);
        }
    }
    let settled = a.age >= SETTLED;
    if let (Some(lighter), true, false, false) = (f.lighter, settled, a.lit, a.armed) {
        f.idle = idle_hold(f, body, lighter, &parents, &transforms, &|f, e| mesh(f, &transforms, e));
    }

    let left = vr.frame(0).filter(|_| state.tracking).map(|l| state.to_world(&l));
    // The left controller in game space: ahead, up, right.
    let controller = left.map(|l| {
        let r = to_bevy.inverse() * l.rotation;
        Affine3A::from_mat3_translation(Mat3::from_cols(r * Vec3::NEG_Z, r * Vec3::Y, r * Vec3::X), to_bevy.inverse() * l.translation)
    });
    let hand = free.left_hand.filter(|_| free.placed[0]);

    // The lighter in the left hand.
    if let (Some(lighter), Some(c)) = (f.lighter, controller) {
        let hold = f.idle.clone().or_else(|| f.read.as_ref().and_then(|r| r.lighter.clone()));
        let parent = parents.get(lighter).ok().and_then(|p| under_root(p.parent(), root_e, &parents, &transforms, &|_| None));
        let own = f.rest(&transforms, lighter);
        if let (Some(parent), Some(own)) = (parent, own) {
            let frame = root * parent;
            let at = match (hold.as_ref(), hand) {
                (Some(h), Some(hand)) => {
                    let (hand, lighter) = stood_up(hand, h, Vec3::from(c.matrix3.y_axis).normalize_or(Vec3::Z));
                    super::free_hands::place_left_hand(body, &mut transforms, root, posed.compute_affine(), Mat3::from_quat(rotation(&hand)), hand.translation.into());
                    a.hold_fingers = Some(h.fingers.clone());
                    lighter
                }
                _ => {
                    if hand.is_some() {
                        a.hold_fingers = f.read.as_ref().map(|r| r.fingers.clone()).filter(|x| !x.is_empty());
                    }
                    let scale = (frame * own.compute_affine()).matrix3.x_axis.length();
                    c * Affine3A::from_scale_rotation_translation(Vec3::splat(scale), Quat::IDENTITY, LIGHTER_AT * upm)
                }
            };
            f.put(&mut transforms, lighter, Transform::from_matrix(Mat4::from(frame.inverse() * at)));
            for e in &lighter_all {
                show(*e, Some(*e) != f.flame || a.lit);
            }
            // Lit, its cap is open.
            for (e, t) in f.read.as_ref().map(|r| r.lit.clone()).unwrap_or_default() {
                if a.lit {
                    f.put(&mut transforms, e, t);
                } else {
                    f.back(&mut transforms, e);
                }
            }
            if !f.said[0] && settled {
                f.said[0] = true;
                let how = match (&f.idle, &hold) {
                    (Some(_), _) => "as the game's idle holds it",
                    (None, Some(_)) => "as the attack clip holds it",
                    _ => "upright at a fixed place",
                };
                info!("VR: the lighter is in the left hand, {how}");
            }
        }
    }

    // The pin: on the grenade, in the hand that took it, or gone.
    let pin_rest = f.pin.and_then(|p| {
        let place = under_root(p, root_e, &parents, &transforms, &|e| f.rest(&transforms, e))?;
        Some((p, root * place))
    });
    if let Some((p, place)) = pin_rest {
        match controller.filter(|_| a.pin_held) {
            Some(c) => {
                let in_hand = *f.pin_in_hand.get_or_insert(c.inverse() * place);
                if let Some(parent) = parents.get(p).ok().and_then(|q| under_root(q.parent(), root_e, &parents, &transforms, &|_| None)) {
                    f.put(&mut transforms, p, Transform::from_matrix(Mat4::from((root * parent).inverse() * c * in_hand)));
                }
                a.hold_fingers = f.read.as_ref().map(|r| r.fingers.clone()).filter(|x| !x.is_empty() && hand.is_some());
            }
            None => {
                f.pin_in_hand = None;
                f.back(&mut transforms, p);
            }
        }
        show(p, a.pin_held || !a.pin_out);
    }

    // Pressed, a switch stays as the clip leaves it, and a mine's light goes on.
    for (e, t) in f.read.as_ref().map(|r| r.pressed.clone()).unwrap_or_default() {
        if a.armed {
            f.put(&mut transforms, e, t);
        } else {
            f.back(&mut transforms, e);
        }
    }
    for (e, on) in &f.lights {
        for x in below(*e, &nodes) {
            show(x, *on == a.armed);
        }
    }

    // The lit fuse.
    let rate = f.read.as_ref().and_then(|r| r.sparks).unwrap_or(SPARK_RATE);
    fuse_out.set_if_neq(crate::player_body::HandFuse((a.kind == Arming::Fuse).then_some(a.armed.then_some(rate))));

    // Where the left hand has to go, for the next frame's arming (world).
    let world = |f: &Found, e: Entity, rest: bool| -> Option<(Vec3, f32)> {
        let place = root * under_root(e, root_e, &parents, &transforms, &|x| if rest { f.rest(&transforms, x) } else { None })?;
        let (c, r) = mesh(f, &transforms, e)?;
        Some((to_bevy * place.transform_point3(c), r * place.matrix3.x_axis.length()))
    };
    a.places.pin = f.pin.and_then(|p| world(f, p, true));
    a.places.button = f.button.or(light).and_then(|p| world(f, p, true));
    a.places.fuse = f.fuse.and_then(|p| world(f, p, true));
    a.places.model = world(f, model, true);
    a.places.flame = f.flame.or(f.lighter).filter(|_| f.lighter.is_some()).and_then(|e| under_root(e, root_e, &parents, &transforms, &|_| None)).map(|m| to_bevy * Vec3::from((root * m).translation));
    if let (false, Some(flame), Some((at, r)), true) = (f.said[1], a.places.flame, a.places.fuse, settled) {
        f.said[1] = true;
        info!("VR: the lighter's flame is {:.1} cm from the fuse's middle, lit within {:.1} cm", flame.distance(at) / upm * 100.0, (r / upm + super::throw_arm::FUSE_REACH) * 100.0);
    }
    if a.armed && a.kind == Arming::Fuse && !f.said[2] {
        f.said[2] = true;
        info!("VR: the lit fuse sparks, {rate:.0} a second");
    }
}

/// The lighter in the left hand as the game's idle has it, when it is there at all.
fn idle_hold(f: &Found, body: &crate::player_body::PlayerBody, lighter: Entity, parents: &Query<&ChildOf>, transforms: &Query<&mut Transform>, mesh: &dyn Fn(&Found, Entity) -> Option<(Vec3, f32)>) -> Option<Hold> {
    let (_, hand, _) = body.first_person_bone("Bip01 L Hand")?;
    let weapon_e = body.first_person_weapon_node()?;
    let (_, weapon, _) = body.first_person_bone("Weapon")?;
    let place = weapon * under_root(lighter, weapon_e, parents, transforms, &|e| f.rest(transforms, e))?;
    let (middle, _) = mesh(f, lighter)?;
    let flame = f.flame.and_then(|e| Some(under_root(e, lighter, parents, transforms, &|x| f.rest(transforms, x))?.translation.into()));
    let names = body.first_person_bone_names()?;
    let fingers = || {
        names.values().filter(|n| finger(n)).filter_map(|n| body.first_person_bone(n).map(|(_, m, parent)| (n.clone(), rotation(&(parent.inverse() * m))))).collect()
    };
    held(hand, place, middle, flame, fingers)
}

fn finger(n: &str) -> bool {
    n.starts_with("Bip01 L Finger") || n.starts_with("Bip01 L Thumb")
}

/// The lighter (`place`) in the hand bone (`hand`), both in one frame, when its meshes' middle
/// (`middle`, in its own) is within the hand's reach.
fn held(hand: Affine3A, place: Affine3A, middle: Vec3, flame: Option<Vec3>, fingers: impl FnOnce() -> Vec<(String, Quat)>) -> Option<Hold> {
    let centre = place.transform_point3(middle);
    if centre.distance(hand.translation.into()) > LIGHTER_REACH * UNITS_PER_METER {
        return None;
    }
    let up = flame.map(|p| place.transform_point3(p) - centre).and_then(|d| d.try_normalize()).unwrap_or_else(|| Vec3::from(place.matrix3.y_axis).normalize_or(Vec3::Y));
    Some(Hold { in_hand: hand.inverse() * place, centre: hand.inverse().transform_point3(centre), up: rotation(&hand).inverse() * up, fingers: fingers() })
}

/// What the attack clip does with the left hand; its sounds go to `a`.
#[allow(clippy::too_many_arguments)]
fn read_clip(
    f: &Found,
    clip: &Clip,
    a: &mut ThrowArm,
    body: &crate::player_body::PlayerBody,
    (root, target): (Entity, Entity),
    nodes: &Nodes,
    parents: &Query<&ChildOf>,
    transforms: &Query<&mut Transform>,
    mesh: &dyn Fn(&Found, Entity) -> Option<(Vec3, f32)>,
) -> Read {
    let mut read = Read::default();
    let bones = body.first_person_bone_names().unwrap_or_default();
    let tracks: HashMap<String, _> = clip.tracks.iter().map(|(n, t)| (n.to_ascii_lowercase(), t)).collect();
    let track = |e: Entity| bones.get(&e).cloned().or_else(|| name_of(e, nodes)).and_then(|n| tracks.get(&n.to_ascii_lowercase()).copied());
    let local = |e: Entity, t: f32| Some(pose_at(track(e)?, t, f.rest(transforms, e)?));
    let at = |e: Entity, t: f32| under_root(e, root, parents, transforms, &|x| local(x, t).or_else(|| f.rest(transforms, x)));
    let key = |name: &str| clip.text_keys.iter().find(|(_, k)| k.trim().eq_ignore_ascii_case(name)).map(|(t, _)| *t);
    let release = key("release").or_else(|| key("hit")).unwrap_or(clip.stop);
    let hand = body.first_person_node("Bip01 L Hand");
    let actor = if a.kind == Arming::Fuse { f.flame.or(f.lighter) } else { hand };
    let middle = |e: Entity| mesh(f, e).map_or(Vec3::ZERO, |m| m.0);
    let times: Vec<f32> = (0..=((release - clip.start).max(0.0) * SAMPLES) as usize).map(|i| clip.start + i as f32 / SAMPLES).collect();
    let nearest = |one: Entity, p: Vec3, other: Entity, q: Vec3| -> Option<(f32, f32)> {
        times.iter().filter_map(|&t| Some((t, at(one, t)?.transform_point3(p).distance(at(other, t)?.transform_point3(q))))).min_by(|x, y| x.1.total_cmp(&y.1))
    };
    let act = actor.and_then(|x| nearest(x, Vec3::ZERO, target, middle(target)));
    let fingers = |t: f32| -> Vec<(String, Quat)> {
        bones.iter().filter(|(_, n)| finger(n)).filter_map(|(e, n)| track(*e)?.rotation_at(t).and(local(*e, t)).map(|p| (n.clone(), p.rotation))).collect()
    };
    let act_at = act.map_or(release, |x| x.0);
    read.fingers = fingers(act_at);
    if let Some(l) = f.lighter {
        read.lit = below(l, nodes).into_iter().skip(1).filter_map(|e| Some((e, local(e, act_at)?))).collect();
        if let Some(h) = hand {
            let m = middle(l);
            if let Some((t, _)) = nearest(l, m, h, Vec3::ZERO) {
                let flame = f.flame.and_then(|e| at(e, t).zip(at(l, t)).map(|(e, l)| Vec3::from((l.inverse() * e).translation)));
                read.lighter = at(h, t).zip(at(l, t)).and_then(|(h, l)| held(h, l, m, flame, || fingers(t)));
            }
        }
    }
    if let Some(b) = f.button.filter(|_| a.kind == Arming::Button) {
        read.pressed = below(b, nodes).into_iter().filter_map(|e| Some((e, local(e, release)?))).collect();
    }
    read.sparks = clip.emitters.iter().find_map(|e| times.iter().find_map(|&t| if let (true, Some(r)) = e.at(t) { (r > 0.0).then_some(r) } else { None }));
    if !a.sounds_read {
        a.sounds_read = true;
        (a.prepare, a.arm_sounds) = throw_sounds(&sound_keys(clip), &clip.text_keys, act.map(|x| x.0));
    }
    info!(
        "VR: the throw's clip lets go at {release:.2} s; the left hand acts at {act_at:.2} s{}; {} finger bones, {} parts of the lighter moved lit, sparks {:?}; {} sounds on the way, {} when armed",
        act.map_or(String::new(), |x| format!(" ({:.1} cm from its part)", x.1 / UNITS_PER_METER * 100.0)),
        read.fingers.len(),
        read.lit.len(),
        read.sparks,
        a.prepare.len(),
        a.arm_sounds.len(),
    );
    read
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_and_lighter_stand_up_together_about_the_lighter() {
        let hold = Hold { in_hand: Affine3A::from_translation(Vec3::new(5.0, 1.0, 0.0)), centre: Vec3::new(6.0, 1.0, 0.0), up: Vec3::X, fingers: Vec::new() };
        let hand = Affine3A::from_rotation_translation(Quat::from_rotation_z(0.4), Vec3::new(10.0, 20.0, 30.0));
        let (h, l) = stood_up(hand, &hold, Vec3::Z);
        // The lighter's middle stays, its flame's way is up, and the hand still holds it so.
        assert!(h.transform_point3(hold.centre).distance(hand.transform_point3(hold.centre)) < 1e-4);
        assert!((rotation(&h) * hold.up).distance(Vec3::Z) < 1e-4);
        assert!((h.inverse() * l).abs_diff_eq(hold.in_hand, 1e-4));
    }

    #[test]
    fn a_lighter_out_of_the_hand_s_reach_is_not_held() {
        let far = Affine3A::from_translation(Vec3::X * 0.2 * UNITS_PER_METER);
        assert!(held(Affine3A::IDENTITY, far, Vec3::ZERO, None, Vec::new).is_none());
        let near = Affine3A::from_translation(Vec3::X * 0.1 * UNITS_PER_METER);
        let h = held(Affine3A::IDENTITY, near, Vec3::ZERO, Some(Vec3::Z * 2.0), Vec::new).unwrap();
        assert!(h.up.distance(Vec3::Z) < 1e-5);
    }
}
