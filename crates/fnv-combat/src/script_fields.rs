//! What scripts change of the records combat reads (SetWeaponFireRate, SetProjectileFlag,
//! SetProjectileExplosion, SetExplosionTraitNumeric, SetBodyPartTraitNumeric and their like,
//! docs/spec-notes/script-record-changes.md): the changes of a form, each a field as the
//! schema names it and its new value, are put over the entry as the record has it, so a
//! change taken back, or made in any order, leaves nothing behind. A form TempCloneForm made
//! gets an entry of its own.

use crate::data::{AmmoEffect, AmmoStats, BodyPart, BodyPartData, CombatForms, ExplosionStats, ProjectileStats, WeaponMod, WeaponStats};
use fnv_sim::FormId;
use std::collections::HashMap;
use std::hash::Hash;

/// A script's value for a record field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FieldValue {
    Num(f64),
    /// `None`: the form was taken off.
    Form(Option<FormId>),
}

impl FieldValue {
    /// The value of a form field: a setter may have kept the form ID as a number.
    fn form(self) -> Option<FormId> {
        match self {
            FieldValue::Form(f) => f,
            FieldValue::Num(n) => (n >= 1.0 && n <= f64::from(u32::MAX)).then_some(FormId(n as u32)),
        }
    }

    fn number(self) -> Option<f64> {
        match self {
            FieldValue::Num(n) if n.is_finite() => Some(n),
            _ => None,
        }
    }
}

/// DNAM "Effect - Mod N" by its number [documented: xEdit wbDefinitionsFNV.pas, as the
/// schema's `WeaponModEffect`].
const MOD_EFFECTS: [&str; 17] = [
    "None",
    "Increase Weapon Damage",
    "Increase Clip Capacity",
    "Decrease Spread",
    "Decrease Weight",
    "Regenerate Ammo (shots)",
    "Regenerate Ammo (seconds)",
    "Decrease Equip Time",
    "Increase Rate of Fire",
    "Increase Projectile Speed",
    "Increase Max. Condition",
    "Silence",
    "Split Beam",
    "VATS Bonus",
    "Increase Zoom",
    "Unknown 15",
    "Suppressor",
];

/// The actor values a weapon's hits can be resisted with, by code (`DNAM/resist_type`)
/// [documented: xEdit's actor value enumeration, `schemas/fnv/common.json`].
const RESISTANCES: [(i32, &str); 8] = [
    (18, "Damage Resistance"),
    (19, "Poison Resistance"),
    (20, "Rad Resistance"),
    (52, "Fire Resistance"),
    (58, "Electric Resistance"),
    (59, "Frost Resistance"),
    (60, "Energy Resistance"),
    (61, "EMP Resistance"),
];

/// EXPL `DATA/flags` by bit [documented: xEdit EXPL DATA, `schemas/fnv/combat.json`].
const EXPLOSION_FLAGS: [&str; 7] = [
    "Radius in BS Units",
    "Always Uses World Orientation",
    "Knock Down - Always",
    "Knock Down - By Formula",
    "Ignore LOS Check",
    "Push Explosion Source Ref Only",
    "Ignore Image Space Swap",
];

/// `BPND/flags` by bit [documented: xEdit BPTD, `schemas/fnv/combat.json`].
const BODY_PART_FLAGS: [&str; 7] =
    ["Severable", "IK Data", "IK Data - Biped Data", "Explodable", "IK Data - Is Head", "IK Data - Headtracking", "To Hit Chance - Absolute"];

const SOUND_LEVELS: [&str; 3] = ["Loud", "Normal", "Silent"];

fn named(names: &[&str], v: f64) -> Option<String> {
    (v >= 0.0).then(|| names.get(v as usize)).flatten().map(|n| (*n).to_string())
}

fn flags(names: &[&str], v: f64) -> Vec<String> {
    let bits = v.max(0.0) as u32;
    names.iter().enumerate().filter(|(i, _)| bits & (1 << i) != 0).map(|(_, n)| (*n).to_string()).collect()
}

impl WeaponStats {
    /// Put a script's change of the weapon's record into the stats: `field` as the schema
    /// names it (`DNAM/fire_rate`, `CRDT/flags`, `NAM0/`), `value` its new number or form.
    /// False for a field that is not here: a name, a sound, a model, the sights' zoom and
    /// what an item carries of its own (its value, weight and condition) have their own ways
    /// [design].
    pub fn set_field(&mut self, field: &str, value: FieldValue) -> bool {
        let Some((sub, path)) = field.split_once('/') else { return false };
        match (value, sub, path) {
            (_, "NAM0", "") => self.ammo = value.form(),
            (_, "DNAM", "projectile") => self.projectile = value.form(),
            (_, "CRDT", "effect") => self.crit_effect = value.form(),
            (FieldValue::Num(v), _, _) if v.is_finite() => return self.set_number(sub, path, v),
            _ => return false,
        }
        true
    }

    fn set_number(&mut self, sub: &str, path: &str, v: f64) -> bool {
        let (float, whole) = (v as f32, v.trunc().max(0.0) as u32);
        // `effect_mod1`, `value_a_mod2`: the slot is the last letter.
        let slot = path.as_bytes().last().filter(|b| (b'1'..=b'3').contains(b)).map(|b| b - b'0');
        match (sub, path) {
            ("DATA", "base_damage") => self.base_damage = v.trunc() as i32,
            ("DATA", "clip_size") => self.clip_size = whole,
            ("CRDT", "critical_damage") => self.crit_damage = whole,
            ("CRDT", "crit_percent_mult") => self.crit_mult = float,
            ("CRDT", "flags") => self.crit_on_death = whole & 1 != 0,
            ("DNAM", "ammo_use") => self.ammo_use = whole,
            ("DNAM", "override_action_points") if self.action_points.is_some() => self.action_points = Some(float),
            ("DNAM", "aim_arc") => self.aim_arc = float,
            ("DNAM", "animation_attack_multiplier") => self.attack_mult = float,
            ("DNAM", "animation_multiplier") => self.anim_mult = float,
            ("DNAM", "attack_shots_per_sec") => self.attack_shots_per_sec = float,
            ("DNAM", "base_vats_to_hit_chance") => self.base_vats_to_hit = whole,
            ("DNAM", "fire_rate") => self.fire_rate = float,
            ("DNAM", "flags1") => self.apply_flags1(whole as u8),
            ("DNAM", "impulse_dist") => self.impulse_dist = float,
            ("DNAM", "jam_time") => self.jam_time = float,
            ("DNAM", "kill_impulse") => self.kill_impulse = float,
            ("DNAM", "limb_dmg_mult") => self.limb_dmg_mult = float,
            ("DNAM", "max_range") => self.max_range = float,
            ("DNAM", "min_range") => self.min_range = float,
            ("DNAM", "min_spread") => self.min_spread = float,
            ("DNAM", "projectile_count") => self.projectile_count = whole,
            ("DNAM", "reach") => self.reach = float,
            ("DNAM", "regen_rate") => self.regen_rate = float,
            ("DNAM", "reload_time") => self.reload_time = float,
            ("DNAM", "resist_type") => self.resist = RESISTANCES.iter().find(|(n, _)| f64::from(*n) == v).map(|(_, l)| (*l).to_string()),
            ("DNAM", "semi_automatic_fire_delay_min") => self.semi_auto_fire_delay[0] = float,
            ("DNAM", "semi_automatic_fire_delay_max") => self.semi_auto_fire_delay[1] = float,
            ("DNAM", "sight_usage") => self.sight_usage = float,
            ("DNAM", "skill_req") => self.skill_req = whole,
            ("DNAM", "strength_req") => self.strength_req = whole,
            ("DNAM", p) if slot.is_some() && (p.starts_with("effect_mod") || p.starts_with("value_a_mod") || p.starts_with("value_b_mod")) => {
                let slot = slot.unwrap_or(1);
                let i = self.mods.iter().position(|m| m.slot == slot).unwrap_or_else(|| {
                    self.mods.push(WeaponMod { slot, item: None, effect: None, value_a: 0.0, value_b: 0.0 });
                    self.mods.len() - 1
                });
                let m = &mut self.mods[i];
                match p.as_bytes()[6] {
                    b'_' => m.effect = MOD_EFFECTS.get(whole as usize).map(|n| (*n).to_string()),
                    b'a' => m.value_a = float,
                    _ => m.value_b = float,
                }
            }
            _ => return false,
        }
        true
    }
}

impl ProjectileStats {
    /// As [`WeaponStats::set_field`], for a PROJ. The sounds, the light and the model are
    /// the effects' ([`crate::fx`]).
    pub fn set_field(&mut self, field: &str, value: FieldValue) -> bool {
        match field {
            "DATA/explosion" => self.explosion = value.form(),
            "DATA/muzzle_flash_light" => self.muzzle_flash_light = value.form(),
            "DATA/default_weapon_source" => self.default_weapon = value.form(),
            _ => {
                let Some(v) = value.number() else { return false };
                let float = v as f32;
                match field {
                    "DATA/flags" => self.apply_flags(v.max(0.0) as u16),
                    "DATA/type" => {
                        let kind = [(1.0, "Missile"), (2.0, "Lobber"), (4.0, "Beam"), (8.0, "Flame"), (16.0, "Continuous Beam")];
                        self.kind = kind.iter().find(|(n, _)| *n == v).map(|(_, l)| (*l).to_string());
                    }
                    "DATA/gravity" => self.gravity = float,
                    "DATA/speed" => self.speed = float,
                    "DATA/range" => self.range = float,
                    "DATA/tracer_chance" => self.tracer_chance = float,
                    "DATA/explosion_alt_trigger_proximity" => self.alt_trigger_proximity = float,
                    "DATA/explosion_alt_trigger_timer" => self.alt_trigger_timer = float,
                    "DATA/muzzle_flash_duration" => self.muzzle_flash_duration = float,
                    "DATA/fade_duration" => self.fade_duration = float,
                    "DATA/impact_force" => self.impact_force = float,
                    "DATA/bouncy_mult" => self.bouncy_mult = float,
                    "VNAM/" => self.sound_level = named(&SOUND_LEVELS, v),
                    _ => return false,
                }
            }
        }
        true
    }
}

impl ExplosionStats {
    /// As [`WeaponStats::set_field`], for an EXPL.
    pub fn set_field(&mut self, field: &str, value: FieldValue) -> bool {
        match field {
            "DATA/impact_dataset" => self.impact_dataset = value.form(),
            "EITM/" => self.enchantment = value.form(),
            "INAM/" => self.placed_object = value.form(),
            "MNAM/" => self.image_space_modifier = value.form(),
            _ => {
                let Some(v) = value.number() else { return false };
                let float = v as f32;
                match field {
                    "DATA/force" => self.force = float,
                    "DATA/damage" => self.damage = float,
                    "DATA/radius" => self.radius = float,
                    "DATA/is_radius" => self.is_radius = float,
                    "DATA/radiation_level" => self.radiation_level = float,
                    "DATA/radiation_dissipation_time" => self.radiation_dissipation_time = float,
                    "DATA/radiation_radius" => self.radiation_radius = float,
                    "DATA/flags" => self.flags = flags(&EXPLOSION_FLAGS, v),
                    "DATA/sound_level" => self.sound_level = named(&SOUND_LEVELS, v),
                    _ => return false,
                }
            }
        }
        true
    }
}

impl AmmoStats {
    /// As [`WeaponStats::set_field`], for an AMMO.
    pub fn set_field(&mut self, field: &str, value: FieldValue) -> bool {
        let whole = value.number().map(|v| v.max(0.0) as u32);
        match (field, whole) {
            ("DAT2/projectile", _) => self.projectile = value.form(),
            ("DAT2/consumed_ammo", _) => {
                let chance = self.consumed.map_or(0.0, |(_, c)| c);
                self.consumed = value.form().map(|f| (f, chance));
            }
            ("DAT2/consumed_percentage", Some(_)) => {
                if let (Some((_, chance)), Some(v)) = (self.consumed.as_mut(), value.number()) {
                    *chance = v as f32;
                }
            }
            ("DAT2/projectiles_per_shot", Some(n)) => self.projectiles_per_shot = n,
            ("DATA/clip_rounds", Some(n)) => self.clip_rounds = n,
            ("DATA/flags", Some(n)) => self.flags = flags(&["Ignores Normal Weapon Resistance", "Non-Playable"], f64::from(n)),
            _ => return false,
        }
        true
    }
}

impl AmmoEffect {
    /// As [`WeaponStats::set_field`], for an AMEF.
    pub fn set_field(&mut self, field: &str, value: FieldValue) -> bool {
        let Some(v) = value.number() else { return false };
        match field {
            "DATA/type" => self.kind = named(&["Damage Mod", "DR Mod", "DT Mod", "Spread Mod", "Weapon Condition Mod", "Fatigue Mod"], v),
            "DATA/operation" => self.operation = named(&["Add", "Multiply", "Subtract"], v),
            "DATA/value" => self.value = v as f32,
            _ => return false,
        }
        true
    }
}

impl BodyPart {
    fn set_field(&mut self, path: &str, value: FieldValue) -> bool {
        match path {
            "severable_explosion" => self.severable_explosion = value.form(),
            "explodable_explosion" => self.explodable_explosion = value.form(),
            "severable_debris" => self.severable_debris = value.form(),
            "explodable_debris" => self.explodable_debris = value.form(),
            "severable_impact_dataset" => self.severable_impact_dataset = value.form(),
            "explodable_impact_dataset" => self.explodable_impact_dataset = value.form(),
            _ => {
                let Some(v) = value.number() else { return false };
                let (float, whole) = (v as f32, v.max(0.0) as u32);
                match path {
                    "damage_mult" => self.damage_mult = float,
                    "flags" => self.flags = flags(&BODY_PART_FLAGS, v),
                    "health_percent" => self.health_percent = whole,
                    "to_hit_chance" => self.to_hit_chance = whole,
                    "tracking_max_angle" => self.tracking_max_angle = float,
                    "limb_replacement_scale" => self.limb_replacement_scale = float,
                    "severable_debris_count" => self.severable_debris_count = whole,
                    "severable_debris_scale" => self.severable_debris_scale = float,
                    "severable_decal_count" => self.severable_decal_count = whole,
                    "explodable_explosion_chance_percent" => self.explodable_chance_percent = whole,
                    "explodable_debris_count" => self.explodable_debris_count = whole,
                    "explodable_debris_scale" => self.explodable_debris_scale = float,
                    "explodable_decal_count" => self.explodable_decal_count = whole,
                    _ => {
                        let Some(axis) = path.as_bytes().last().and_then(|b| b"xyz".iter().position(|a| a == b)) else { return false };
                        match path.rsplit_once('.').map(|(p, _)| p) {
                            Some("gore_effects_positioning.position") => self.gore_translate[axis] = float,
                            Some("gore_effects_positioning.rotation_radians") => self.gore_rotate[axis] = float,
                            _ => return false,
                        }
                    }
                }
            }
        }
        true
    }
}

impl BodyPartData {
    /// As [`WeaponStats::set_field`], for a BPTD: `BPND#1/damage_mult`, the part by its
    /// location's number ([`BodyPart::location`]).
    pub fn set_field(&mut self, field: &str, value: FieldValue) -> bool {
        let Some((part, path)) = field.strip_prefix("BPND#").and_then(|f| f.split_once('/')) else { return false };
        let Ok(part) = part.parse::<i32>() else { return false };
        self.parts.iter_mut().find(|p| p.location() == part).is_some_and(|p| p.set_field(path, value))
    }
}

/// The tables' entries as the records have them, of the forms scripts changed. A clone's
/// is what it was copied from.
#[derive(Default)]
pub(crate) struct AsAuthored {
    weapons: HashMap<FormId, WeaponStats>,
    ammo: HashMap<FormId, AmmoStats>,
    ammo_effects: HashMap<FormId, AmmoEffect>,
    projectiles: HashMap<FormId, ProjectileStats>,
    explosions: HashMap<FormId, ExplosionStats>,
    body_parts: HashMap<FormId, BodyPartData>,
}

/// The fields a script changed of a form.
type Changes<'a> = [(&'a str, FieldValue)];

/// `form`'s entry with `changes` over it, put in its place: the number of changes taken, or
/// `None` when neither it nor its original is in the table.
fn put<T: Clone, K: Copy + Eq + Hash>(
    live: Option<&T>,
    original: Option<&T>,
    authored: &mut HashMap<K, T>,
    (form, original_form): (K, K),
    changes: &Changes<'_>,
    set: fn(&mut T, &str, FieldValue) -> bool,
) -> Option<(T, usize)> {
    if !authored.contains_key(&form) {
        let before = live.or_else(|| authored.get(&original_form)).or(original)?.clone();
        authored.insert(form, before);
    }
    let mut now = authored.get(&form)?.clone();
    let taken = changes.iter().filter(|(field, value)| set(&mut now, field, *value)).count();
    Some((now, taken))
}

impl CombatForms {
    /// Put every change scripts have made to `form`'s record (or to the clone `form`, made
    /// from `original`) into its entry here. Called again with what stands whenever that
    /// changes. The number of changes that are combat's; `None` for a form of no table here.
    ///
    /// A clone starts from its original's record; a weapon's clone from the weapon as it
    /// stands when the clone is first seen here, since a weapon's own fields read through to
    /// the original's changes (`fnv_game::nvse`) while the others' are kept with the clone
    /// when it is made.
    pub fn put_script_changes(&mut self, form: FormId, original: FormId, changes: &Changes<'_>) -> Option<usize> {
        let ids = (form, original);
        let sig = *self.sigs.get(&original)?;
        macro_rules! table {
            ($table:ident, $of:ty) => {{
                let (now, taken) = put(self.$table.get(&form), self.$table.get(&original), &mut self.as_authored.$table, ids, changes, <$of>::set_field)?;
                self.$table.insert(form, now);
                taken
            }};
        }
        let taken = match &sig {
            b"WEAP" => {
                if form != original && !self.as_authored.weapons.contains_key(&form) {
                    let as_it_is = self.weapons.get(&original)?.clone();
                    self.as_authored.weapons.insert(form, as_it_is);
                }
                table!(weapons, WeaponStats)
            }
            b"AMMO" => table!(ammo, AmmoStats),
            b"AMEF" => table!(ammo_effects, AmmoEffect),
            b"PROJ" => table!(projectiles, ProjectileStats),
            b"EXPL" => table!(explosions, ExplosionStats),
            b"BPTD" => table!(body_parts, BodyPartData),
            _ => return None,
        };
        if form != original {
            self.sigs.insert(form, sig);
        }
        Some(taken)
    }
}

#[cfg(test)]
mod tests {
    use super::FieldValue::{Form, Num};
    use super::*;

    #[test]
    fn script_changes_of_a_weapon_reach_its_stats() {
        let mut w = WeaponStats { fire_rate: 5.0, crit_on_death: true, crit_effect: Some(FormId(1)), base_damage: 50, ..Default::default() };
        for (field, v) in [("DNAM/fire_rate", 1.0), ("CRDT/flags", 0.0), ("CRDT/critical_damage", 50.0), ("DNAM/effect_mod2", 1.0), ("DNAM/value_a_mod2", 10.0), ("DNAM/flags1", 2.0)] {
            assert!(w.set_field(field, Num(v)), "{field}");
        }
        assert_eq!((w.fire_rate, w.crit_on_death, w.crit_damage, w.automatic), (1.0, false, 50, true));
        assert_eq!((w.modded(0).base_damage, w.modded(2).base_damage), (50, 60));
        assert!(w.set_field("CRDT/effect", Form(None)) && w.set_field("NAM0/", Form(Some(FormId(7)))));
        assert_eq!((w.crit_effect, w.ammo), (None, Some(FormId(7))));
        assert!(w.set_field("DNAM/resist_type", Num(60.0)));
        assert_eq!(w.resist.as_deref(), Some("Energy Resistance"));
        assert!(w.set_field("DNAM/resist_type", Num(-1.0)) && w.resist.is_none());
        // Not of the stats, or not a number.
        assert!(!w.set_field("DNAM/sight_fov", Num(40.0)) && !w.set_field("DNAM/fire_rate", Num(f64::NAN)) && !w.set_field("CRDT/flags", Form(None)));
        assert_eq!(w.fire_rate, 1.0);
    }

    fn forms() -> CombatForms {
        let mut f = CombatForms::default();
        f.projectiles.insert(FormId(1), ProjectileStats { explosion: Some(FormId(2)), flags: vec!["Explosion".into(), "Muzzle Flash".into()], speed: 900.0, ..Default::default() });
        f.explosions.insert(FormId(2), ExplosionStats { radius: 300.0, damage: 90.0, ..Default::default() });
        f.weapons.insert(FormId(3), WeaponStats { crit_damage: 40, base_damage: 20, ..Default::default() });
        let part = |t: &str, damage_mult| BodyPart { part_type: Some(t.into()), damage_mult, ..Default::default() };
        f.body_parts.insert(FormId(4), BodyPartData { edid: None, model: None, parts: vec![part("Head 1", 2.0), part("Torso", 1.0)], ragdoll: None });
        f.sigs.extend([(FormId(1), *b"PROJ"), (FormId(2), *b"EXPL"), (FormId(3), *b"WEAP"), (FormId(4), *b"BPTD")]);
        f
    }

    /// A mod takes the explosion off a projectile and gives it back, over and over.
    #[test]
    fn a_change_taken_back_leaves_the_record_as_it_was() {
        let (mut f, p) = (forms(), FormId(1));
        assert_eq!(f.put_script_changes(p, p, &[("DATA/flags", Num(8.0)), ("DATA/explosion", Form(None)), ("DATA/speed", Num(100.0))]), Some(3));
        assert_eq!((f.projectiles[&p].explodes(), f.projectiles[&p].has("Muzzle Flash"), f.projectiles[&p].speed), (None, true, 100.0));
        assert_eq!(f.put_script_changes(p, p, &[("DATA/flags", Num(10.0)), ("DATA/explosion", Form(Some(FormId(2))))]), Some(2));
        assert_eq!((f.projectiles[&p].explodes(), f.projectiles[&p].speed), (Some(FormId(2)), 900.0));
        // Not combat's: nothing taken, and no table has the form.
        assert_eq!(f.put_script_changes(p, p, &[("DATA/sound", Form(None))]), Some(0));
        assert_eq!(f.put_script_changes(FormId(9), FormId(9), &[("DATA/flags", Num(1.0))]), None);
    }

    #[test]
    fn a_clone_has_an_entry_of_its_own() {
        let mut f = forms();
        let (proj, clone) = (FormId(1), FormId(0xFF00_0001));
        // The original was changed before the clone was seen: the clone's own changes say
        // what it was made with, the rest is the record's.
        f.put_script_changes(proj, proj, &[("DATA/speed", Num(5.0)), ("DATA/explosion", Form(None))]);
        assert_eq!(f.put_script_changes(clone, proj, &[("DATA/explosion", Form(Some(FormId(2))))]), Some(1));
        assert_eq!((f.projectiles[&clone].explodes(), f.projectiles[&clone].speed), (Some(FormId(2)), 900.0));
        assert_eq!((f.projectiles[&proj].explosion, f.sigs[&clone]), (None, *b"PROJ"));
        // A weapon's clone goes by the weapon as it stands.
        let (gun, copy) = (FormId(3), FormId(0xFF00_0002));
        f.put_script_changes(gun, gun, &[("DATA/base_damage", Num(30.0))]);
        assert_eq!(f.put_script_changes(copy, gun, &[("CRDT/critical_damage", Num(0.0))]), Some(1));
        assert_eq!((f.weapons[&copy].crit_damage, f.weapons[&copy].base_damage, f.weapons[&gun].crit_damage), (0, 30, 40));
        assert_eq!(f.put_script_changes(copy, gun, &[]), Some(0));
        assert_eq!((f.weapons[&copy].crit_damage, f.weapons[&copy].base_damage), (40, 30));
    }

    #[test]
    fn explosions_and_body_parts_change_too() {
        let mut f = forms();
        f.put_script_changes(FormId(2), FormId(2), &[("DATA/radius", Num(120.0)), ("DATA/flags", Num(4.0)), ("EITM/", Form(Some(FormId(8))))]);
        let x = &f.explosions[&FormId(2)];
        assert_eq!((x.radius, x.damage, x.enchantment, x.flags.as_slice()), (120.0, 90.0, Some(FormId(8)), ["Knock Down - Always".to_string()].as_slice()));
        let b = FormId(4);
        assert_eq!(f.put_script_changes(b, b, &[("BPND#0/damage_mult", Num(2.0)), ("BPND#5/damage_mult", Num(2.0))]), Some(1), "no arm here");
        let mult = |i: usize| f.body_parts[&b].parts[i].damage_mult;
        assert_eq!((mult(0), mult(1)), (2.0, 2.0));
    }
}
