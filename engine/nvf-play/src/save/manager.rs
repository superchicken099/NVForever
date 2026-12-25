//! Timed and rotating autosaves (docs/design/save-load.md): the part of the Auto-Save
//! Manager in Stewie's Tweaks that has no counterpart in the autosaves after a travel, a
//! rest or a script's call [documented: the tweak's public menu catalogue,
//! `MenuConfig/SaveManager.json`, and `nvse_stewie_tweaks.ini`'s `[Save Manager]`].
//!
//! - **The clock** ([`timed`]): every [`SaveConfig::autosave_minutes`] minutes of play
//!   without a save an autosave is asked for; time in menus, conversations and loading
//!   screens does not count, any save written starts the clock again, and in a fight the
//!   save waits until the player is out of it.
//! - **Rotation** ([`auto_name`]): with [`SaveConfig::autosave_slots`] above 1 every
//!   autosave, whatever asked for it, goes to the oldest of `autosave`, `autosave 2`, … up
//!   to that many; with 1 there is the one slot, as without this.
//! - **Before a level-up**: `crate::xp_meter` asks for one as the level-up's sound plays,
//!   before its menu opens.
//! - **Two keys** ([`keys`]), without an input until the player or the mod's file gives
//!   them one: Slot Save writes `Slot Save <n>`, rotating over [`SaveConfig::slot_saves`]
//!   files; within [`SaveConfig::slot_save_seconds`] of the first save in a slot it writes
//!   that one again. Reload Save loads the newest save whose player is alive, as the death
//!   recovery does.
//!
//! All off unless the player turns them on, here or in the mod's file.

use super::*;

/// The most rotating autosaves, and the longest time between two (minutes).
pub const MOST_SLOTS: u32 = 50;
pub const MOST_MINUTES: f32 = 30.0;

/// The Slot Save key's save names.
const SLOT_SAVE: &str = "Slot Save";

/// The rotating autosaves' names, first to last.
fn slot_name(k: u32) -> String {
    if k == 1 {
        fnv_save::AUTO_NAME.into()
    } else {
        format!("{} {k}", fnv_save::AUTO_NAME)
    }
}

/// The name the next autosave is written under: the first of the slots not taken yet, else
/// the one written longest ago.
pub fn auto_name(cfg: &SaveConfig) -> String {
    oldest(cfg, cfg.autosave_slots, slot_name)
}

/// Of `count` names the first with no file, else the one written longest ago.
fn oldest(cfg: &SaveConfig, count: u32, name: impl Fn(u32) -> String) -> String {
    let written = |k: &u32| {
        let path = cfg.path_of(&name(*k)).ok()?;
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    };
    // `None` (no such file) comes before every time; of equals the first is taken.
    name((1..=count.clamp(1, MOST_SLOTS)).min_by_key(written).unwrap_or(1))
}

/// The Slot Save key's slot now and when (seconds of the session) it was begun.
#[derive(Default)]
pub(super) struct SlotNow(Option<(String, f64)>);

impl SlotNow {
    /// The name to save under at `now`: the slot begun, while it is younger than the
    /// interval, else the next.
    fn name(&mut self, cfg: &SaveConfig, now: f64) -> String {
        if let Some((name, begun)) = self.0.as_ref().filter(|(_, begun)| now - begun < f64::from(cfg.slot_save_seconds)) {
            debug!("save: slot {name:?} begun {:.0} s ago", now - begun);
            return name.clone();
        }
        let name = oldest(cfg, cfg.slot_saves, |k| format!("{SLOT_SAVE} {k}"));
        self.0 = Some((name.clone(), now));
        name
    }
}

/// The Slot Save and Reload Save keys (module notes).
#[allow(clippy::too_many_arguments)]
pub(super) fn keys(
    input: crate::bindings::ControlInput,
    state: Res<State<PlayState>>,
    time: Res<Time<Real>>,
    cfg: Res<SaveConfig>,
    world: Option<Res<PlayWorld>>,
    mut slot: Local<SlotNow>,
    mut queue: ResMut<SaveQueue>,
    mut load: MessageWriter<LoadRequest>,
    mut log: ResMut<SaveLog>,
) {
    use crate::bindings::Control;
    if *state.get() != PlayState::Playing {
        return;
    }
    if input.just_pressed(Control::SlotSave) {
        let name = slot.name(&cfg, time.elapsed_secs_f64());
        info!("save: Slot Save key: {name:?}");
        queue.0.push(SaveRequest { name, kind: SaveKind::Manual });
    }
    if input.just_pressed(Control::ReloadSave) {
        match world.and_then(|w| death_recovery::latest_living(cfg.dir.as_deref(), &plugin_list(&w.0))) {
            Some(path) => {
                info!("load: Reload Save key: {}", path.display());
                load.write(LoadRequest { path });
            }
            None => log.0.push(tr("No save to load yet").into()),
        }
    }
}

/// Whether `path` is one of the autosaves' files, the rotating ones included.
pub fn is_auto(cfg: &SaveConfig, path: &std::path::Path) -> bool {
    (1..=MOST_SLOTS).any(|k| cfg.path_of(&slot_name(k)).is_ok_and(|p| p == path))
}

/// `[Save Manager]` under the tweak's switch (`bImprovedAutosave`) into `cfg`; how many
/// values it gave.
pub fn apply_stewie(ini: &fnv_game::stewie_inis::StewieIniMap, cfg: &mut SaveConfig) -> usize {
    const SECTION: &str = "Save Manager";
    if ini.get_bool("Tweaks", "bImprovedAutosave") != Some(true) {
        return 0;
    }
    let mut applied = 0;
    if let Some(s) = ini.get_f64(SECTION, "iAutoSaveTimer") {
        cfg.autosave_minutes = (s / 60.0).clamp(0.0, f64::from(MOST_MINUTES)) as f32;
        applied += 1;
    }
    if let Some(n) = ini.get_i32(SECTION, "iMaxAutoSaveCount") {
        cfg.autosave_slots = n.clamp(1, MOST_SLOTS as i32) as u32;
        applied += 1;
    }
    if let Some(on) = ini.get_bool(SECTION, "bSavePreLevelUp") {
        cfg.autosave_level_up = on;
        applied += 1;
    }
    if let Some(on) = ini.get_bool(SECTION, "bHideAutosaveMessage") {
        cfg.autosave_quiet = on;
        applied += 1;
    }
    if let Some(on) = ini.get_bool(SECTION, "bHighlightActiveSave") {
        cfg.mark_active = on;
        applied += 1;
    }
    if let Some(n) = ini.get_i32(SECTION, "iMaxIncrementalSaveCount") {
        cfg.slot_saves = n.clamp(1, MOST_SLOTS as i32) as u32;
        applied += 1;
    }
    if let Some(s) = ini.get_f64(SECTION, "iIncrementalSaveSlotChangeInterval") {
        cfg.slot_save_seconds = s.max(0.0) as f32;
        applied += 1;
    }
    applied
}

/// Whether the clock at `since` seconds asks for an autosave every `minutes` (0 never).
fn due(since: f32, minutes: f32) -> bool {
    minutes > 0.0 && since >= minutes * 60.0
}

/// The clock (module notes).
pub(super) fn timed(
    time: Res<Time>,
    state: Res<State<PlayState>>,
    cfg: Res<SaveConfig>,
    script: Option<Res<ScriptState>>,
    pending: Option<Res<PendingEngine>>,
    mut done: MessageReader<SaveDone>,
    mut queue: ResMut<SaveQueue>,
    mut since: Local<f32>,
) {
    if done.read().any(|d| d.result.is_ok()) {
        *since = 0.0;
    }
    if cfg.autosave_minutes <= 0.0 || *state.get() != PlayState::Playing || pending.is_some() {
        return;
    }
    *since += time.delta_secs();
    if !due(*since, cfg.autosave_minutes) {
        return;
    }
    let Some(rt) = script.as_ref().and_then(|s| s.rt.as_ref()) else { return };
    if crate::hud::sneak_now(&rt.game) == crate::hud::Sneak::Danger {
        return;
    }
    info!("save: autosave after {:.1} minute(s) of play", *since / 60.0);
    *since = 0.0;
    queue.0.push(SaveRequest { name: fnv_save::AUTO_NAME.into(), kind: SaveKind::Auto });
}

/// The rows of the Saving group.
pub(super) fn add_settings(app: &mut App) {
    use crate::settings::{add_setting, Setting, Slider};
    let slider = |key, label, note, slider: Slider| Setting::slider(key, GROUP, label, note, slider);
    add_setting(
        app,
        slider(
            "autosave-minutes",
            "Autosave every",
            "The game saves to the autosave slot after this long without a save, up to 30 minutes; not in a fight. Off: never. (Stewie's Tweaks Auto-Save Manager)",
            Slider {
                get: |w| (w.resource::<SaveConfig>().autosave_minutes / MOST_MINUTES).clamp(0.0, 1.0),
                set: |w, v| w.resource_mut::<SaveConfig>().autosave_minutes = (v * MOST_MINUTES).round(),
                min: 0.0,
                step: 1.0 / MOST_MINUTES,
                shown: Some(|v| if v <= 0.0 { fnv_util::words::tr("Off").to_string() } else { format!("{:.0} min", v * MOST_MINUTES) }),
            },
        ),
    );
    add_setting(
        app,
        slider(
            "autosave-slots",
            "Autosaves kept",
            "How many autosaves are kept, up to 50: each new one takes the place of the oldest. 1 keeps a single autosave. (Stewie's Tweaks Auto-Save Manager)",
            Slider {
                get: |w| (w.resource::<SaveConfig>().autosave_slots.clamp(1, MOST_SLOTS) - 1) as f32 / (MOST_SLOTS - 1) as f32,
                set: |w, v| w.resource_mut::<SaveConfig>().autosave_slots = 1 + (v * (MOST_SLOTS - 1) as f32).round() as u32,
                min: 0.0,
                step: 1.0 / (MOST_SLOTS - 1) as f32,
                shown: Some(|v| format!("{:.0}", 1.0 + v * (MOST_SLOTS - 1) as f32)),
            },
        ),
    );
    let switch = |key, label, note, get: fn(&World) -> bool, set: fn(&mut World, bool)| Setting { key, group: GROUP, label, note, switches: "", get, set, slider: None };
    add_setting(
        app,
        switch(
            "autosave-level-up",
            "Save before a level-up",
            "On: the game saves to the autosave slot as a new level is announced, before its menu opens. (Stewie's Tweaks Auto-Save Manager)",
            |w| w.resource::<SaveConfig>().autosave_level_up,
            |w, on| w.resource_mut::<SaveConfig>().autosave_level_up = on,
        ),
    );
    add_setting(
        app,
        switch(
            "autosave-quiet",
            "No autosave message",
            "On: an autosave shows no message; one that fails still does. (Stewie's Tweaks Auto-Save Manager)",
            |w| w.resource::<SaveConfig>().autosave_quiet,
            |w, on| w.resource_mut::<SaveConfig>().autosave_quiet = on,
        ),
    );
    add_setting(
        app,
        switch(
            "save-mark-active",
            "Mark the current save",
            "On: the save lists mark the save your game was last loaded from or saved to. (Stewie's Tweaks Auto-Save Manager)",
            |w| w.resource::<SaveConfig>().mark_active,
            |w, on| w.resource_mut::<SaveConfig>().mark_active = on,
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autosaves_rotate_over_the_slots_and_overwrite_the_oldest() {
        let dir = std::env::temp_dir().join(format!("nvf-rotating-autosaves-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = SaveConfig::with_dir(Some(dir.clone()));
        let start = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let write = |cfg: &SaveConfig, name: &str, at: u64| {
            let f = std::fs::File::create(cfg.path_of(name).unwrap()).unwrap();
            f.set_modified(start + std::time::Duration::from_secs(at)).unwrap();
        };
        // One slot: always it.
        write(&cfg, "autosave", 1);
        assert_eq!(auto_name(&cfg), "autosave");
        cfg.autosave_slots = 3;
        for (at, want) in [(2, "autosave 2"), (3, "autosave 3"), (4, "autosave"), (5, "autosave 2")] {
            assert_eq!(auto_name(&cfg), want);
            write(&cfg, want, at);
        }
        for (name, auto) in [("autosave", true), ("autosave 50", true), ("autosave 51", false), ("Save 2", false), ("quicksave", false)] {
            assert_eq!(is_auto(&cfg, &cfg.path_of(name).unwrap()), auto, "{name}");
        }
        // The Slot Save key: the slot begun for its interval, then the next.
        (cfg.slot_saves, cfg.slot_save_seconds) = (2, 60.0);
        let mut slot = SlotNow::default();
        for (now, want, at) in [(0.0, "Slot Save 1", 10), (59.0, "Slot Save 1", 11), (60.0, "Slot Save 2", 12), (130.0, "Slot Save 1", 13)] {
            assert_eq!(slot.name(&cfg, now), want, "at {now} s");
            write(&cfg, want, at);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_save_managers_file_sets_the_clock_the_slots_and_the_switches() {
        let text = "[Save Manager]\niAutoSaveTimer = 180\niMaxAutoSaveCount = 5\nbSavePreLevelUp = 1\nbHideAutosaveMessage = 1\nbHighlightActiveSave = 1\niMaxIncrementalSaveCount = 20\niIncrementalSaveSlotChangeInterval = 60\niIncrementalSaveKey = 64\niReloadCurrentSaveKey = 66\n[Hotkeys]\niOpenMapKey = 50\niExitGameKey = 0\n";
        let mut cfg = SaveConfig::none();
        let read = |t: &str| fnv_game::stewie_inis::start_values(Some(t), &[]).map;
        assert_eq!(apply_stewie(&read(text), &mut cfg), 0, "the tweak is not on");
        assert_eq!((cfg.autosave_minutes, cfg.autosave_slots), (0.0, 1));
        assert_eq!(apply_stewie(&read(&format!("[Tweaks]\nbImprovedAutoSave = 1\n{text}")), &mut cfg), 7);
        assert!(cfg.mark_active);
        assert_eq!((cfg.autosave_minutes, cfg.autosave_slots, cfg.autosave_level_up, cfg.autosave_quiet), (3.0, 5, true, true));
        assert_eq!((cfg.slot_saves, cfg.slot_save_seconds), (20, 60.0));
        // The keys: a control without one takes the file's, unless another control has it.
        use crate::bindings::{Bindings, Control};
        let mut b = Bindings::game_defaults();
        b.set(Control::ReloadSave, Default::default());
        let used = crate::bindings::dik_key(64).unwrap();
        b.rebind(Control::Jump, crate::bindings::Input::Key(used));
        let said = crate::bindings::take_stewie_keys(&read(&format!("[Tweaks]\nbImprovedAutoSave = 1\n{text}")), &mut b);
        assert_eq!(b.get(Control::ReloadSave).key, crate::bindings::dik_key(66), "{said:?}");
        assert_eq!(b.get(Control::OpenWorldMap).key, crate::bindings::dik_key(50));
        assert_eq!((b.get(Control::SlotSave).key, b.get(Control::ExitGame).key), (None, None), "{said:?}");
        assert!(!due(179.0, 3.0) && due(180.0, 3.0) && !due(1e6, 0.0));
    }
}
