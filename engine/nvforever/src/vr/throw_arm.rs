//! The left hand arms a grenade before the right hand throws it, as FNVVR Reborn arms them
//! [observed: the fork owner's FNVVR fork, src/d3d9/vr/vr_throw.h `VrThrowArming`, `VrThrowPart`,
//! `VrThrowConfig`; vr_throw.cpp `GrenadeModels`, `PartNames`, `isPinName`]:
//!
//! - **Pin** (the frag grenade, any model with a part named `…pin`): the left grip taken
//!   (or trigger) within 6 cm of the pin and the hands pulled 8 cm further apart pulls it
//!   out; it stays in the hand until that lets go.
//! - **Fuse** (dynamite): the model's lighter is in the left hand, the trigger strikes its
//!   flame, and the flame held within 3 cm of the fuse for 0.3 s lights it. A model with no
//!   lighter: the left hand itself within 6 cm of the weapon, the trigger held.
//! - **Button** (plasma and pulse grenades, a part named button, switch, dial or plunger):
//!   the left index fingertip within 2 cm of it, or the left trigger pressed with the hand
//!   within 6 cm; of the weapon without one.
//! - Those distances are from the part's surface, its bounding sphere's.
//! - **Mines** (the `1md` and `1lm` animations): as above by their parts, else by a button
//!   anywhere on them (the left trigger within 6 cm of the mine) [observed: `vrThrowArming`
//!   "without them mines are armed by a button anywhere on them"]. A mine leaves the hand at a
//!   press of the right trigger, as fast as the hand moves (vr/hands.rs).
//! - Anything else (thrown weapons, a grenade whose model shows nothing to act on) is armed
//!   from the start.
//! - **The attack animation's sounds** (Reborn's `VrThrowAnimation`): the sounds the game's
//!   attack clip plays up to the left hand's act are played as the hand takes the pin or
//!   strikes the lighter, and those from the act to the release when it is armed, each at its
//!   delay after the first of its group. The act is where the clip brings the left hand bone
//!   (or the lighter's flame) nearest the part (vr/throw_parts.rs, which also draws the parts
//!   where the hands have them).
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
/// How far from the fuse the flame lights it, metres [observed: `fuseReach`].
pub const FUSE_REACH: f32 = 0.03;
/// How far from the button (or the weapon) the left trigger presses it, metres [observed:
/// `buttonReach`; also the hand's to a fuse without a lighter, design], and the fingertip
/// [observed: `buttonTouch`].
pub const BUTTON_REACH: f32 = 0.06;
pub const BUTTON_TOUCH: f32 = 0.02;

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
/// Without its time (`act`) the last sound before the release is the act's [design].
pub fn throw_sounds(keys: &[(f32, String)], text_keys: &[(f32, String)], act: Option<f32>) -> (Vec<(f32, String)>, Vec<(f32, String)>) {
    let key = |name: &str| text_keys.iter().find(|(_, k)| k.trim().eq_ignore_ascii_case(name)).map(|(t, _)| *t);
    let release = key("release").or_else(|| key("hit")).unwrap_or(f32::INFINITY);
    let before: Vec<&(f32, String)> = keys.iter().filter(|(t, _)| *t <= release).collect();
    let Some(act) = act.or_else(|| before.iter().map(|(t, _)| *t).fold(None, |m: Option<f32>, t| Some(m.map_or(t, |m| m.max(t))))) else {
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

/// Frames a weapon new in the hand has before its attack clip is read: it is there a frame
/// before combat names its attack, and its idle eases in (Reborn's draw settle) [design].
pub const SETTLED: u32 = 24;

/// Where the parts of the grenade in the hand are (world): each one's middle and radius, and
/// the lighter's flame (vr/throw_parts.rs).
#[derive(Default, Debug, Clone, Copy)]
pub struct Places {
    pub pin: Option<(Vec3, f32)>,
    pub button: Option<(Vec3, f32)>,
    pub fuse: Option<(Vec3, f32)>,
    pub model: Option<(Vec3, f32)>,
    pub flame: Option<Vec3>,
}

/// The grenade in the right hand and how far its arming is.
#[derive(Resource, Default, Debug)]
pub struct ThrowArm {
    /// The weapon model armed for, and how.
    pub model: Option<Entity>,
    pub kind: Arming,
    /// A weapon thrown as it is, not a grenade or a mine.
    pub blade: bool,
    /// It can be thrown.
    pub armed: bool,
    /// Set by the hands when they throw: the next one comes unarmed.
    pub thrown: bool,
    pub places: Places,
    /// The left hand's fingers on the lighter or the pin (vr/fingers.rs).
    pub hold_fingers: Option<Vec<(String, Quat)>>,
    /// The pin is in the left hand; and out of the grenade. The lighter burns.
    pub pin_held: bool,
    pub pin_out: bool,
    pub lit: bool,
    /// How far from the pin's place the left hand took it.
    taken: f32,
    fuse: f32,
    grip_was: bool,
    trigger_was: bool,
    said: [bool; 4],
    /// The attack clip's sounds before and at the arming.
    pub prepare: Vec<(f32, String)>,
    pub arm_sounds: Vec<(f32, String)>,
    /// Frames the weapon has been in the hand, and whether its sounds were read.
    pub age: u32,
    pub sounds_read: bool,
    /// Sounds waiting for their time (seconds left, sound).
    queued: Vec<(f32, String)>,
}

impl ThrowArm {
    /// The left hand has the pin between its fingers or the lighter burning.
    pub fn left_busy(&self) -> bool {
        self.pin_held || self.lit
    }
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
    shape_names: Query<&nvf_assets::actor::ShapeName>,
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
        let parts: Vec<Part> = std::iter::once(model)
            .chain(children.iter_descendants(model))
            .filter_map(|e| names.get(e).map(|(n, _)| part_kind(n.as_str())).or_else(|_| shape_names.get(e).map(|n| part_kind(&n.0))).ok())
            .collect();
        let path = names.get(model).map_or(String::new(), |(n, _)| n.as_str().to_string());
        // By the weapon's own type, as Reborn (`vrThrowArming`): the game keeps the throwing
        // spear's model in the grenades' folder [observed: rig 2026-12-23].
        let grenade = !body.as_ref().is_some_and(|b| b.weapon_thrown());
        let kind = if mine { mine_arming(&parts) } else { arming(grenade, &path, &parts) };
        // The next of the same model: its clip was read, and what the triggers hold stays held.
        let same = a.model == Some(model);
        let kept = if same { (std::mem::take(&mut a.prepare), std::mem::take(&mut a.arm_sounds), a.sounds_read, a.age, a.places) } else { default() };
        let queued = std::mem::take(&mut a.queued);
        *a = ThrowArm { model: Some(model), kind, blade: !grenade && !mine, armed: kind == Arming::None, said: a.said, grip_was: a.grip_was, trigger_was: a.trigger_was, queued, ..default() };
        (a.prepare, a.arm_sounds, a.sounds_read, a.age, a.places) = kept;
        if !a.said[0] {
            a.said[0] = true;
            info!("VR: a {} in the hand is armed by the left hand ({kind:?}: {path})", if mine { "mine" } else if grenade { "grenade" } else { "thrown weapon" });
        }
    }
    a.age = a.age.saturating_add(1);
    let left_pose = vr.frame(0).map(|l| state.to_world(&l));
    let left = left_pose.map(|l| l.translation);
    let grip = if a.grip_was { vr.grip_l > 0.4 } else { vr.grip_l > 0.6 };
    let trigger = if a.trigger_was { vr.trigger_l > 0.4 } else { vr.trigger_l > 0.55 };
    let (grip_pressed, trigger_pressed) = (grip && !a.grip_was, trigger && !a.trigger_was);
    a.grip_was = grip;
    a.trigger_was = trigger;
    // The lighter burns while the trigger is held; struck, it is heard.
    let lit = trigger && a.kind == Arming::Fuse && left.is_some();
    if lit && !std::mem::replace(&mut a.lit, lit) {
        a.queued.extend(a.prepare.iter().cloned());
    }
    a.lit = lit;
    // The pin stays in the hand until that lets go of it.
    a.pin_held &= grip || trigger;
    if a.armed {
        return;
    }
    let Some(hand) = left else { return };
    // World units per metre: the eyes' space (state.to_world) is the game's.
    let metre = state.to_world(&Transform::from_translation(Vec3::X)).translation.distance(state.to_world(&Transform::IDENTITY).translation).max(1e-6);
    let model_at = a.places.model.or(weapon_at.map(|w| (w, 0.0)));
    // How far a point is from a part's surface, metres.
    let from = |p: Vec3, part: Option<(Vec3, f32)>| part.map_or(f32::INFINITY, |(c, r)| (p.distance(c) - r) / metre);
    let step = match a.kind {
        Arming::Pin => {
            let pin = a.places.pin.or(model_at);
            let far = pin.map_or(0.0, |(c, _)| c.distance(hand) / metre);
            if a.pin_held && far >= a.taken + PIN_PULL {
                a.pin_out = true;
                Some((1, "the left hand pulled the grenade's pin: armed"))
            } else {
                if !a.pin_held && (grip_pressed || trigger_pressed) && from(hand, pin) <= PIN_REACH {
                    (a.pin_held, a.taken) = (true, far);
                    a.queued.extend(a.prepare.iter().cloned());
                    super::haptics::pulse(super::haptics::LEFT, 0.3, 15);
                }
                None
            }
        }
        Arming::Fuse => {
            let there = match a.places.flame {
                Some(flame) => from(flame, a.places.fuse.or(model_at)) <= FUSE_REACH,
                None => weapon_at.is_some_and(|w| w.distance(hand) <= BUTTON_REACH * metre),
            };
            if !(trigger && there) {
                a.fuse = 0.0;
                None
            } else {
                a.fuse += dt;
                (a.fuse >= FUSE_TIME).then_some((2, "the left hand lit the fuse: armed"))
            }
        }
        Arming::Button => {
            let button = a.places.button.or(model_at);
            let tip = left_pose.map(|l| l.translation + l.rotation * super::hand_hud::FINGERTIP * metre);
            let touched = a.places.button.is_some() && tip.is_some_and(|t| from(t, button) <= BUTTON_TOUCH);
            (touched || (trigger_pressed && from(hand, button) <= BUTTON_REACH)).then_some((3, "the left hand pressed the grenade's button: armed"))
        }
        Arming::None => {
            a.armed = true;
            None
        }
    };
    if let Some((k, what)) = step {
        a.armed = true;
        if !std::mem::replace(&mut a.said[k], true) {
            info!("VR: {what}");
        }
        super::haptics::pulse(super::haptics::LEFT, 0.6, 25);
        // A button's sounds all come before the hand is on it in some clips.
        let sounds = if a.arm_sounds.is_empty() && a.kind == Arming::Button { &a.prepare } else { &a.arm_sounds };
        a.queued.extend(sounds.iter().cloned());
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
        let (prepare, arm) = throw_sounds(&keys, &text, None);
        assert_eq!(prepare, [s(0.0, "Open"), s(0.2, "Strike")]);
        assert_eq!(arm, [s(0.0, "Fuse")], "after the release nothing");
        let (prepare, arm) = throw_sounds(&[], &text, None);
        assert!(prepare.is_empty() && arm.is_empty());
        let (prepare, arm) = throw_sounds(&keys, &text, Some(0.3));
        assert_eq!(prepare, [s(0.0, "Open")]);
        assert_eq!(arm.len(), 2, "from the act on: {arm:?}");
    }
}
