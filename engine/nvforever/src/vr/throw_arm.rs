//! The left hand arms a grenade before the right hand throws it, as FNVVR Reborn arms them
//! [observed: the user's FNVVR fork, src/d3d9/vr/vr_throw.h `VrThrowArming`, `VrThrowPart`,
//! `VrThrowConfig`; vr_throw.cpp `GrenadeModels`, `PartNames`, `isPinName`]:
//!
//! - **Pin** (the frag grenade, any model with a part named `…pin`): the left grip taken
//!   within 6 cm of the pin and the hand pulled 8 cm further away pulls it out: the pin is
//!   no longer drawn.
//! - **Fuse** (dynamite): the left trigger held with the left hand within 6 cm of the
//!   weapon for 0.3 s lights it [design: Reborn holds the lighter's flame, a part of the
//!   left hand's model, to the fuse; here the left hand is the lighter].
//! - **Button** (plasma and pulse grenades, a part named button, switch, dial or plunger):
//!   the left trigger pressed with the left hand within 6 cm of the button, or of the
//!   weapon without one.
//! - **Mines** (the `1md` and `1lm` animations): as above by their parts, else by a button
//!   anywhere on them (the left trigger within 6 cm of the mine) [observed: `vrThrowArming`
//!   "without them mines are armed by a button anywhere on them"]. A mine leaves the hand at a
//!   press of the right trigger, as fast as the hand moves (vr/hands.rs).
//! - Anything else (thrown weapons, a grenade whose model shows nothing to act on) is armed
//!   from the start.
//! - **The attack animation's sounds** (Reborn's `VrThrowAnimation`): the sounds the game's
//!   attack clip plays up to the left hand's act are played as the hand gets near the part
//!   (12 cm), and those from the act to the release when it is armed, each at its delay after
//!   the first of its group. [design: Reborn takes the act's time from where the clip brings
//!   the left hand bone (or the lighter's flame) nearest the part; here it is the clip's last
//!   sound key before the release (its `Release` key, else `Hit`), so that sound and those
//!   after it are the arming's.]
//!
//! An unarmed grenade stays in the hand when the trigger is let go (vr/hands.rs); after a
//! throw the next one comes unarmed, its pin drawn again.

use bevy::prelude::*;

use super::input::VrInput;
use super::VrState;

/// How the left hand arms a thrown weapon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Arming {
    #[default]
    None,
    Pin,
    Fuse,
    Button,
}

/// What a part of a thrown weapon's model is, by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    None,
    Pin,
    Lighter,
    Flame,
    Button,
    LightOn,
    LightOff,
}

/// How far from the pin the left grip takes it, metres [observed: `pinReach`].
pub const PIN_REACH: f32 = 0.06;
/// How much further the hand pulls the pin out, metres [observed: `pinPull`].
pub const PIN_PULL: f32 = 0.08;
/// How long the flame is held to the fuse, seconds [observed: `fuseTime`].
pub const FUSE_TIME: f32 = 0.3;
/// How far from the button (or the weapon) the left trigger presses it, metres [observed:
/// `buttonReach`; also the fuse's here, design].
pub const BUTTON_REACH: f32 = 0.06;

/// A part's name in lower case without its leading `#` marks and its geometry index.
fn part_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let lower = lower.split(':').next().unwrap_or("");
    lower.trim_start_matches('#').to_string()
}

/// "pin" ending a name or followed by digits (the Nuka grenade's `NGPin`), not inside a word
/// ("spine", "spinner").
fn is_pin_name(name: &str) -> bool {
    let b = name.as_bytes();
    let mut from = 0;
    while let Some(i) = name[from..].find("pin") {
        let at = from + i;
        let after_s = at > 0 && b[at - 1] == b's';
        let end = at + 3;
        let word_end = end == b.len() || !b[end].is_ascii_alphabetic();
        if !after_s && word_end {
            return true;
        }
        from = at + 1;
    }
    false
}

/// What a part is, from its name [observed: vr_throw.cpp `vrThrowPartKind`].
pub fn part_kind(name: &str) -> Part {
    let p = part_name(name);
    let table: [(&str, bool, Part); 9] = [
        ("lighterflame", true, Part::Flame),
        ("lighter", false, Part::Lighter),
        ("lighter", true, Part::None),
        ("lighton", true, Part::LightOn),
        ("lightoff", true, Part::LightOff),
        ("button", true, Part::Button),
        ("switch", true, Part::Button),
        ("dial", true, Part::Button),
        ("plunger", true, Part::Button),
    ];
    for (word, contains, part) in table {
        if (contains && p.contains(word)) || (!contains && p == word) {
            return part;
        }
    }
    if is_pin_name(&p) { Part::Pin } else { Part::None }
}

/// How a grenade is armed: by the parts its model shows, else by its file name's words
/// [observed: vr_throw.cpp `vrThrowArming`, `GrenadeModels`]. `grenade`: a grenade or mine,
/// not a thrown weapon (a spear, a knife).
pub fn arming(grenade: bool, model: &str, parts: &[Part]) -> Arming {
    if !grenade {
        return Arming::None;
    }
    if parts.contains(&Part::Pin) {
        return Arming::Pin;
    }
    if parts.contains(&Part::Lighter) || parts.contains(&Part::Flame) {
        return Arming::Fuse;
    }
    if parts.contains(&Part::Button) {
        return Arming::Button;
    }
    let file = model.rsplit(['\\', '/']).next().unwrap_or(model).to_ascii_lowercase();
    for (word, a) in [("dynamite", Arming::Fuse), ("frag", Arming::Pin), ("plasma", Arming::Button), ("pulse", Arming::Button)] {
        if file.contains(word) {
            return a;
        }
    }
    Arming::None
}

/// How near the part the left hand plays the preparing sounds, metres [design: twice the reach].
pub const PREPARE_REACH: f32 = 2.0 * PIN_REACH;

/// A mine's arming: by its parts, else by a button anywhere on it, never by its file's name
/// [observed: `vrThrowArming`, "without them mines are armed by a button anywhere on them,
/// and grenades by their model's file name"].
pub fn mine_arming(parts: &[Part]) -> Arming {
    match arming(true, "", parts) {
        Arming::None => Arming::Button,
        a => a,
    }
}

/// The attack clip's sounds split at the left hand's act (see the module's doc): those before
/// it, and those from it to the release, each as (delay after its group's first, sound).
pub fn throw_sounds(keys: &[(f32, String)], text_keys: &[(f32, String)]) -> (Vec<(f32, String)>, Vec<(f32, String)>) {
    let key = |name: &str| text_keys.iter().find(|(_, k)| k.trim().eq_ignore_ascii_case(name)).map(|(t, _)| *t);
    let release = key("release").or_else(|| key("hit")).unwrap_or(f32::INFINITY);
    let before: Vec<&(f32, String)> = keys.iter().filter(|(t, _)| *t <= release).collect();
    let Some(act) = before.iter().map(|(t, _)| *t).fold(None, |m: Option<f32>, t| Some(m.map_or(t, |m| m.max(t)))) else {
        return (Vec::new(), Vec::new());
    };
    let group = |from: f32, to: f32, last: bool| -> Vec<(f32, String)> {
        let mut g: Vec<(f32, String)> = before.iter().filter(|(t, _)| *t >= from && (if last { *t <= to } else { *t < to })).map(|(t, s)| (*t, s.clone())).collect();
        g.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first = g.first().map_or(0.0, |f| f.0);
        g.into_iter().map(|(t, s)| (t - first, s)).collect()
    };
    (group(f32::NEG_INFINITY, act, false), group(act, release, true))
}

/// The grenade in the right hand and how far its arming is.
#[derive(Resource, Default, Debug)]
pub struct ThrowArm {
    /// The weapon model armed for, and how.
    model: Option<Entity>,
    pub kind: Arming,
    /// It can be thrown.
    pub armed: bool,
    /// Set by the hands when they throw: the next one comes unarmed.
    pub thrown: bool,
    pin: Option<Entity>,
    button: Option<Entity>,
    /// Where the left hand took the pin (world).
    pulling: Option<Vec3>,
    fuse: f32,
    grip_was: bool,
    trigger_was: bool,
    said: [bool; 4],
    /// The attack clip's sounds before and at the arming, and whether each group was played.
    prepare: Vec<(f32, String)>,
    arm_sounds: Vec<(f32, String)>,
    prepared: bool,
    /// Sounds waiting for their time (seconds left, sound).
    queued: Vec<(f32, String)>,
}

/// One frame of the arming (see the module's doc).
#[allow(clippy::too_many_arguments)]
pub fn arm_throw(
    mut arm: ResMut<ThrowArm>,
    vr: Res<VrInput>,
    state: Res<VrState>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    control: Option<Res<nvf_play::control::PlayerControl>>,
    names: Query<(&Name, &GlobalTransform)>,
    children: Query<&Children>,
    mut vis: Query<&mut Visibility>,
    time: Res<Time<Real>>,
    (sfx, mut sounds, mut sound_ids): (Option<Res<nvf_play::sfx::Sfx>>, MessageWriter<nvf_play::sfx::PlaySound>, Local<std::collections::HashMap<String, Option<fnv_sim::FormId>>>),
) {
    let a = &mut *arm;
    let prefix = body.as_ref().map_or("h2h", |b| b.weapon_prefix());
    let drawn = control.as_ref().is_some_and(|c| c.weapon_out);
    let mine = matches!(prefix, "1md" | "1lm");
    let model = body.as_ref().and_then(|b| b.first_person_placed()).and_then(|p| p.3).filter(|_| drawn && (prefix == "1gt" || mine) && state.tracking);
    let Some(model) = model else {
        *a = ThrowArm { said: a.said, ..default() };
        return;
    };
    // The animation's sounds whose time has come, at the weapon.
    let dt = time.delta_secs();
    let weapon_at = names.get(model).ok().map(|(_, g)| g.translation());
    if !a.queued.is_empty() {
        let mut due = Vec::new();
        a.queued.retain_mut(|(left, s)| {
            *left -= dt;
            if *left <= 0.0 {
                due.push(std::mem::take(s));
                false
            } else {
                true
            }
        });
        if let Some(sfx) = sfx.as_deref() {
            for s in due {
                let id = *sound_ids.entry(s.to_ascii_lowercase()).or_insert_with(|| sfx.sound_by_edid(&s));
                if let Some(sound) = id {
                    sounds.write(nvf_play::sfx::PlaySound { sound, at: weapon_at.map(nvf_play::space::to_game) });
                }
            }
        }
    }
    // A new grenade in the hand, or the next after a throw: unarmed, its pin back.
    if a.model != Some(model) || a.thrown {
        if let Some(p) = a.pin {
            if let Ok(mut v) = vis.get_mut(p) {
                *v = Visibility::Inherited;
            }
        }
        let mut parts = Vec::new();
        let (mut pin, mut button) = (None, None);
        for e in std::iter::once(model).chain(children.iter_descendants(model)) {
            if let Ok((n, _)) = names.get(e) {
                let k = part_kind(n.as_str());
                match k {
                    Part::Pin if pin.is_none() => pin = Some(e),
                    Part::Button if button.is_none() => button = Some(e),
                    _ => {}
                }
                parts.push(k);
            }
        }
        let path = names.get(model).map_or(String::new(), |(n, _)| n.as_str().to_string());
        // A thrown weapon (a spear, a knife) has its own model folder.
        let grenade = !path.to_ascii_lowercase().contains("thrown");
        let kind = if mine { mine_arming(&parts) } else { arming(grenade, &path, &parts) };
        let (prepare, arm_sounds) = body.as_ref().and_then(|b| b.attack_clip()).map_or_else(Default::default, |c| throw_sounds(&super::magazine::sound_keys(&c), &c.text_keys));
        *a = ThrowArm { model: Some(model), kind, armed: kind == Arming::None, pin, button, said: a.said, prepare, arm_sounds, ..default() };
        if !a.said[0] {
            a.said[0] = true;
            info!("VR: a {} in the hand is armed by the left hand ({kind:?}: {path}; {} sounds as the hand gets there, {} at the arming)", if mine { "mine" } else { "grenade" }, a.prepare.len(), a.arm_sounds.len());
        }
    }
    if a.armed {
        return;
    }
    let was_armed = a.armed;
    let left = vr.frame(0).map(|l| state.to_world(&l).translation);
    let grip = if a.grip_was { vr.grip_l > 0.4 } else { vr.grip_l > 0.6 };
    let trigger = if a.trigger_was { vr.trigger_l > 0.4 } else { vr.trigger_l > 0.55 };
    let (grip_pressed, trigger_pressed) = (grip && !a.grip_was, trigger && !a.trigger_was);
    a.grip_was = grip;
    a.trigger_was = trigger;
    let Some(hand) = left else { return };
    let at = |e: Option<Entity>| e.and_then(|e| names.get(e).ok()).map(|(_, g)| g.translation());
    // World units per metre: the eyes' space (state.to_world) is the game's.
    let metre = state.to_world(&Transform::from_translation(Vec3::X)).translation.distance(state.to_world(&Transform::IDENTITY).translation).max(1e-6);
    let weapon = at(Some(model));
    match a.kind {
        Arming::Pin => {
            let pin = at(a.pin).or(weapon);
            match (a.pulling, grip) {
                (None, true) if grip_pressed && pin.is_some_and(|p| p.distance(hand) <= PIN_REACH * metre) => a.pulling = Some(hand),
                (Some(from), true) if from.distance(hand) >= PIN_PULL * metre => {
                    a.armed = true;
                    if let Some(p) = a.pin {
                        if let Ok(mut v) = vis.get_mut(p) {
                            *v = Visibility::Hidden;
                        }
                    }
                    if !a.said[1] {
                        a.said[1] = true;
                        info!("VR: the left hand pulled the grenade's pin: armed");
                        super::haptics::pulse(super::haptics::LEFT, 0.6, 25);
                    }
                }
                (_, false) => a.pulling = None,
                _ => {}
            }
        }
        Arming::Fuse => {
            if trigger && weapon.is_some_and(|w| w.distance(hand) <= BUTTON_REACH * metre) {
                a.fuse += time.delta_secs();
                if a.fuse >= FUSE_TIME {
                    a.armed = true;
                    if !a.said[2] {
                        a.said[2] = true;
                        info!("VR: the left hand lit the fuse: armed");
                        super::haptics::pulse(super::haptics::LEFT, 0.6, 25);
                    }
                }
            } else {
                a.fuse = 0.0;
            }
        }
        Arming::Button => {
            let button = at(a.button).or(weapon);
            if trigger_pressed && button.is_some_and(|b| b.distance(hand) <= BUTTON_REACH * metre) {
                a.armed = true;
                if !a.said[3] {
                    a.said[3] = true;
                    info!("VR: the left hand pressed the grenade's button: armed");
                    super::haptics::pulse(super::haptics::LEFT, 0.6, 25);
                }
            }
        }
        Arming::None => a.armed = true,
    }
    // The animation's sounds: the preparing ones as the hand gets near the part, the
    // arming's once it is armed.
    let part = match a.kind {
        Arming::Pin => at(a.pin).or(weapon),
        Arming::Button => at(a.button).or(weapon),
        _ => weapon,
    };
    if !a.prepared && part.is_some_and(|p| p.distance(hand) <= PREPARE_REACH * metre) {
        a.prepared = true;
        a.queued.extend(a.prepare.iter().cloned());
    }
    if a.armed && !was_armed {
        a.queued.extend(a.arm_sounds.iter().cloned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_and_arming_are_told_by_their_names() {
        assert_eq!(part_kind("#FragPin:0"), Part::Pin);
        assert_eq!(part_kind("NGPin01"), Part::Pin);
        assert_eq!(part_kind("Bip01 Spine"), Part::None, "spine is no pin");
        assert_eq!(part_kind("spinner"), Part::None);
        assert_eq!(part_kind("LighterFlame"), Part::Flame);
        assert_eq!(part_kind("Lighter"), Part::Lighter);
        assert_eq!(part_kind("LighterSwitch"), Part::None, "the lighter's switch is the lighter's");
        assert_eq!(part_kind("ArmButton:1"), Part::Button);
        assert_eq!(arming(true, "weapons\\x\\fraggrenade.nif", &[]), Arming::Pin);
        assert_eq!(arming(true, "weapons\\x\\dynamite.nif", &[]), Arming::Fuse);
        assert_eq!(arming(true, "weapons\\x\\plasmagrenade.nif", &[]), Arming::Button);
        assert_eq!(arming(true, "weapons\\x\\other.nif", &[Part::Pin]), Arming::Pin);
        assert_eq!(arming(true, "weapons\\x\\other.nif", &[]), Arming::None);
        assert_eq!(arming(false, "weapons\\x\\fraggrenade.nif", &[Part::Pin]), Arming::None, "a thrown weapon");
        assert_eq!(mine_arming(&[]), Arming::Button, "a mine by a button anywhere on it");
        assert_eq!(mine_arming(&[Part::Pin]), Arming::Pin);
    }

    #[test]
    fn the_attack_clip_s_sounds_split_at_the_last_before_the_release() {
        let s = |t: f32, n: &str| (t, n.to_string());
        let keys = [s(0.2, "Open"), s(0.4, "Strike"), s(0.7, "Fuse"), s(1.5, "Whoosh")];
        let text = [s(0.9, "Release")];
        let (prepare, arm) = throw_sounds(&keys, &text);
        assert_eq!(prepare, [s(0.0, "Open"), s(0.2, "Strike")]);
        assert_eq!(arm, [s(0.0, "Fuse")], "after the release nothing");
        let (prepare, arm) = throw_sounds(&[], &text);
        assert!(prepare.is_empty() && arm.is_empty());
    }
}
