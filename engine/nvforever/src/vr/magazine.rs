//! The weapon's own magazine in the manual reload (vr/hands.rs `Reload`), as FNVVR Reborn
//! takes it [observed: the user's FNVVR fork, src/d3d9/vr/vr_magazine.h
//! `vrClassifyWeaponPart`, vr_manual_reload.h]: the part of the weapon's model named as its
//! magazine is where the weapon takes it (the well), the left hand takes that part out of the
//! weapon and holds it, as it held it when it took it, and puts it back in. A model with no
//! such part keeps the plain block and the well at the grip (vr/input.rs `hold_weapon`).
//!
//! A magazine is a part named "##…" (the ":n" suffix of its geometry ignored) that names a
//! clip, magazine, drum, cell, battery, ammo or canister, in any case, unless it also names
//! something beside the magazine (a release, latch, lock, spring, peg, bay or assembly) or a
//! magazine that stays in (a revolver's moon clip); the sniper rifle's second clip model and
//! the Tesla cannon's clamp are not. [design: Reborn also works the rack parts (slides,
//! bolts, levers), speed loaders, loading gates and single rounds; not here.]

use bevy::math::Affine3A;
use bevy::prelude::*;

use super::hands::{Reload, VrHands};
use super::input::RightHandHolds;

const MAGAZINE_WORDS: [&str; 7] = ["clip", "magazine", "drum", "cell", "battery", "ammo", "canister"];
const NOT_MAGAZINE_WORDS: [&str; 8] = ["release", "latch", "lock", "spring", "peg", "bay", "assembly", "moon"];
const NOT_MAGAZINES: [&str; 2] = ["srcliphigh", "tcclip"];

/// The part's name without its "##" and ":n", in lower case; none if not a part.
pub fn part_name(name: &str) -> Option<String> {
    let rest = name.strip_prefix("##")?;
    Some(rest.split(':').next().unwrap_or("").to_ascii_lowercase())
}

/// Whether a node of the weapon's model is its magazine (module notes).
pub fn is_magazine(name: &str) -> bool {
    let Some(part) = part_name(name) else { return false };
    !NOT_MAGAZINES.contains(&part.as_str()) && MAGAZINE_WORDS.iter().any(|w| part.contains(w)) && !NOT_MAGAZINE_WORDS.iter().any(|w| part.contains(w))
}

/// The magazine taken out: its node, its place on the weapon, and where it sits in the left
/// hand (the hand's frame).
#[derive(Default)]
pub struct Taken {
    node: Option<Entity>,
    rest: Transform,
    in_hand: Option<Affine3A>,
    said: [bool; 3],
}

/// The node's place under the weapon's root: the product of its and its parents' transforms
/// up to (not with) the root.
fn under_root(e: Entity, root: Entity, parents: &Query<&ChildOf>, transforms: &Query<&mut Transform>) -> Option<Affine3A> {
    let mut m = Affine3A::IDENTITY;
    let mut at = e;
    for _ in 0..64 {
        if at == root {
            return Some(m);
        }
        m = transforms.get(at).ok()?.compute_affine() * m;
        at = parents.get(at).ok()?.parent();
    }
    None
}

/// The first magazine part under the weapon's root, nearest the root first.
fn find_magazine(root: Entity, nodes: &Query<(Option<&Name>, Option<&Children>)>) -> Option<Entity> {
    let mut queue = std::collections::VecDeque::from([root]);
    let mut seen = 0;
    while let Some(e) = queue.pop_front() {
        seen += 1;
        if seen > 1024 {
            break;
        }
        let Ok((name, children)) = nodes.get(e) else { continue };
        if name.is_some_and(|n| is_magazine(n.as_str())) {
            return Some(e);
        }
        queue.extend(children.into_iter().flatten().copied());
    }
    None
}

/// After the weapon is put in the hand (vr/input.rs `hold_weapon`), before the transforms
/// are propagated.
#[allow(clippy::too_many_arguments)]
pub fn weapon_magazine(
    mut hands: ResMut<VrHands>,
    mut held: ResMut<RightHandHolds>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    nodes: Query<(Option<&Name>, Option<&Children>)>,
    parents: Query<&ChildOf>,
    mut transforms: Query<&mut Transform>,
    mut taken: Local<Taken>,
) {
    let t = &mut *taken;
    let rig = body.as_ref().filter(|_| held.1.well.is_some()).and_then(|b| b.first_person_held());
    let node = rig.as_ref().and_then(|r| find_magazine(r.root, &nodes));
    // A magazine moved into the hand goes back when the weapon changes or leaves the hand.
    if let Some(old) = t.node.filter(|o| Some(*o) != node) {
        if t.in_hand.take().is_some() {
            if let Ok(mut tr) = transforms.get_mut(old) {
                *tr = t.rest;
            }
        }
        t.node = None;
    }
    hands.own_magazine = node.is_some();
    let (Some(rig), Some(node)) = (rig, node) else { return };
    if t.node != Some(node) {
        t.node = Some(node);
        t.in_hand = None;
        if !t.said[0] {
            t.said[0] = true;
            info!("VR: the weapon's magazine is its part {}: the left hand takes it out", nodes.get(node).ok().and_then(|n| n.0).map_or("?", |n| n.as_str()));
        }
    }
    // Game space (Z up) from Bevy space, as `hold_weapon`: the rig's root is placed there.
    let to_game = crate::world::game_to_bevy().rotation.inverse();
    let Ok(root) = transforms.get(rig.root).map(|r| r.compute_affine()) else { return };
    let Some(at) = under_root(node, rig.root, &parents, &transforms) else { return };
    let parent = parents.get(node).ok().map(|p| p.parent());
    let Some(parent_at) = parent.and_then(|p| under_root(p, rig.root, &parents, &transforms)) else { return };
    let left = held.1.left.map(|l| Affine3A::from_rotation_translation(to_game * l.rotation, to_game * l.translation));
    let out = matches!(hands.reload, Reload::Out | Reload::Holding);
    match (out, left) {
        (true, Some(left)) => {
            let world = match t.in_hand {
                Some(grip) => left * grip,
                None => {
                    // Taken now: held as it sat on the weapon when the hand took it.
                    let on_weapon = root * at;
                    t.rest = transforms.get(node).copied().unwrap_or_default();
                    t.in_hand = Some(left.inverse() * on_weapon);
                    if !t.said[1] {
                        t.said[1] = true;
                        info!("VR: the left hand holds the weapon's own magazine");
                    }
                    on_weapon
                }
            };
            if let Ok(mut tr) = transforms.get_mut(node) {
                *tr = Transform::from_matrix(Mat4::from((root * parent_at).inverse() * world));
            }
            // The well stays where the magazine sat.
            let on_weapon = root * parent_at * t.rest.compute_affine();
            held.1.well = Some(to_game.inverse() * Vec3::from(on_weapon.translation));
        }
        _ => {
            if t.in_hand.take().is_some() {
                if let Ok(mut tr) = transforms.get_mut(node) {
                    *tr = t.rest;
                }
                if !t.said[2] {
                    t.said[2] = true;
                    info!("VR: the weapon's own magazine is back in it");
                }
            }
            // The well: where the magazine sits on the weapon (Bevy space).
            let on_weapon = root * at;
            held.1.well = Some(to_game.inverse() * Vec3::from(on_weapon.translation));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magazines_are_told_from_their_neighbours_by_name() {
        for m in ["##Clip", "##10mmClip:0", "##MAGAZINE", "##MinigunAmmoBox", "##TCECCell", "##RedGlareCanister", "##LaserRifleCell:1", "##Drum"] {
            assert!(is_magazine(m), "{m}");
        }
        for n in ["Clip", "##ClipRelease", "##MagazineLatch", "##MinigunAmmoLock", "##MoonClip", "##SRClipHigh", "##TCClip", "##Barrel", "##CellBay"] {
            assert!(!is_magazine(n), "{n}");
        }
    }
}
