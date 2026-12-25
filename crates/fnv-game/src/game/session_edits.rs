//! The changes scripts made to the plugins' forms, which outlast a load
//! ([`Game::take_session`]).
//!
//! The extenders' setters write into the forms the original holds in memory, which its
//! saves do not have and a load does not read again: a mod makes them once, in the frame
//! GetGameRestarted is true in the start menu [documented: their pages, "not saved", "for
//! the session"; observed: mods for the original, Ammo Script Fixes, Critical Effect Fixes
//! and Desert Natural Weathers among them, make them there and nowhere else]. NVForever
//! keeps them beside the records, in the stores below.
//!
//! Here are the stores by plugin form (a weapon, an effect, a weather). What is by
//! reference or by actor belongs to the game played and goes with it [design], and so does
//! a change to a form a script made.

use super::*;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hash};

/// The changes, each to be put in the game a load made.
#[derive(Default)]
pub(super) struct SessionEdits(Vec<Box<dyn for<'g, 'a> FnOnce(&'g mut Game<'a>)>>);

/// The keys, controls and gamepad inputs scripts switched off. The extenders keep them
/// outside the game a load replaces, and of what they hold only DisablePlayerControlsAlt's
/// is named as cleared by one [documented: ext-save.md §1; that these stay: hypothesis]. A
/// mod that notes in its quest "the button is off" finds it off after a quick load.
#[derive(Default)]
pub(super) struct InputsOff {
    keys: std::collections::BTreeSet<u16>,
    controls: std::collections::BTreeSet<u8>,
    buttons: u32,
    triggers: [bool; 2],
    sticks: [bool; 2],
}

/// Where a store is in the game.
type Place<T> = for<'g, 'a> fn(&'g mut Game<'a>) -> &'g mut T;

/// A store's key: the form it is about, `None` for one that is about no form.
trait OfForm {
    fn form(&self) -> Option<FormId>;
}

impl OfForm for FormId {
    fn form(&self) -> Option<FormId> {
        Some(*self)
    }
}

impl<A> OfForm for (FormId, A) {
    fn form(&self) -> Option<FormId> {
        Some(self.0)
    }
}

impl<A, B> OfForm for (FormId, A, B) {
    fn form(&self) -> Option<FormId> {
        Some(self.0)
    }
}

/// Generic*Form's lists.
impl OfForm for (i64, FormId) {
    fn form(&self) -> Option<FormId> {
        Some(self.1)
    }
}

/// SetNthDefaultForm's places, SetMoonTexture's phases and settings by name.
macro_rules! of_no_form {
    ($($key:ty),*) => {
        $(impl OfForm for $key {
            fn form(&self) -> Option<FormId> {
                None
            }
        })*
    };
}
of_no_form!(usize, u8, (String, String));

trait Store: Default + 'static {
    /// Keep the entries `loaded` says are about a plugin's form; whether any is left.
    fn keep(&mut self, loaded: impl Fn(FormId) -> bool) -> bool;
    fn put(&mut self, kept: Self);
}

macro_rules! map_store {
    ($map:ident, $($bound:path),*) => {
        impl<K: OfForm $(+ $bound)* + 'static, V: 'static> Store for $map<K, V> {
            fn keep(&mut self, loaded: impl Fn(FormId) -> bool) -> bool {
                self.retain(|k, _| k.form().is_none_or(&loaded));
                !self.is_empty()
            }
            fn put(&mut self, kept: Self) {
                self.extend(kept);
            }
        }
    };
}
map_store!(HashMap, Eq, Hash);
map_store!(BTreeMap, Ord);

impl<K: OfForm + Eq + Hash + 'static, S: BuildHasher + Default + 'static> Store for HashSet<K, S> {
    fn keep(&mut self, loaded: impl Fn(FormId) -> bool) -> bool {
        self.retain(|k| k.form().is_none_or(&loaded));
        !self.is_empty()
    }
    fn put(&mut self, kept: Self) {
        self.extend(kept);
    }
}

impl Game<'_> {
    pub(super) fn take_session_edits(&mut self) -> SessionEdits {
        // An added effect that is a script's own form has nothing behind it after a load.
        for (front, back) in self.other.jip14.added_effects.values_mut() {
            front.retain(|e| self.data.sigs.contains_key(&e.effect));
            back.retain(|e| self.data.sigs.contains_key(&e.effect));
        }
        let mut out = SessionEdits::default();
        macro_rules! take {
            ($($($field:ident).+;)*) => { $(self.take_edits(&mut out, |g| &mut g.$($field).+);)* };
        }
        take! {
            // Magic items and effects.
            effect_overrides;
            gaps.effect_bases;
            other.jip8.actor_effects;
            other.jip8.base_effect_flags;
            other.jip8.base_effect_scripts;
            other.jip11.removed_effects;
            other.jip11.stage_effects;
            other.jip11.unarmed;
            other.jip14.added_effects;
            other.jip14.added_effect_traits;
            jip2.stage_thresholds;
            // Items.
            gaps.sounds.flags;
            gaps.unique_items;
            gaps.weapon_sounds;
            one111.vectors;
            other.jg7.barter_hidden;
            other.jip7.ammo_effects;
            pp.degradation;
            showoff.hotkey_icons;
            // Recipes, challenges, casinos, terminals, perks, messages.
            gaps.recipe_categories;
            jip2.perk_values;
            other.casino_chips;
            other.jg7.reputation_icons;
            other.jip6.disabled_messages;
            other.jip12.recipe_conditions;
            other.lutana.casinos;
            other.lutana.challenges;
            other.lutana.recipe_levels;
            other.lutana.recipes;
            other.terminal_items;
            other.unlisted2.casino_deck_textures;
            // Actors.
            jip2.keywords;
            other.animations;
            other.itr.eye_meshes;
            other.jip6.creature_models;
            other.jip11.base_ranks;
            other.lev_actors;
            other.lev_flags;
            other.lutana.services;
            other.package_lists;
            other.ranks;
            other.unlisted2.race_sets;
            // The world: weathers, climates, image spaces, water, land.
            other.idle_marker_flags;
            other.idle_markers;
            other.jg5.camera_shots;
            other.jg5.region_maps;
            other.jg5.shot_codes;
            other.jg6.template_cells;
            other.jip7.climate_weathers;
            other.jip7.impact_flags;
            other.jip8.water_effects;
            other.jip12.moons;
            other.ltex_grasses;
            other.region_weathers;
            traits.ism;
            traits.sources;
            traits.values;
            // Any form.
            other.defaults;
            other.edids;
            other.generic;
            other.jg5.alt_textures;
            other.jip12.internal;
            other.scripts;
            // New Vegas Reloaded's settings.
            small.nvr_float_settings;
            small.nvr_string_settings;
        }
        out
    }

    pub(super) fn inputs_off(&self) -> InputsOff {
        let pad = &self.jip2.told.pad;
        InputsOff {
            keys: self.input.disabled_keys.clone(),
            controls: self.input.disabled_controls.clone(),
            buttons: pad.disabled_buttons,
            triggers: pad.disabled_triggers,
            sticks: pad.disabled_sticks,
        }
    }

    pub(super) fn put_inputs_off(&mut self, off: InputsOff) {
        self.input.disabled_keys = off.keys;
        self.input.disabled_controls = off.controls;
        let pad = &mut self.jip2.told.pad;
        pad.disabled_buttons = off.buttons;
        pad.disabled_triggers = off.triggers;
        pad.disabled_sticks = off.sticks;
    }

    fn take_edits<T: Store>(&mut self, out: &mut SessionEdits, place: Place<T>) {
        let data = self.data;
        let mut kept = std::mem::take(place(self));
        if kept.keep(|form| data.sigs.contains_key(&form)) {
            out.0.push(Box::new(move |g| place(g).put(kept)));
        }
    }

    pub(super) fn put_session_edits(&mut self, edits: SessionEdits) {
        if edits.0.is_empty() {
            return;
        }
        for put in edits.0 {
            put(self);
        }
        // The engine reads these when their count changes.
        self.traits.note_image_space_change();
        self.traits.note_weather_fog_change();
        self.traits.note_weather_visual_change();
    }
}
