//! The settings page's VR tab (vr/mod.rs): FNVVR Reborn's VR options page as NVForever's own
//! rows [design, owner 2026-12-15: "re-implement the VR settings section similar to how F:NV
//! Reborn has it"]. Reborn adds a VR entry to the game's Settings list with Turning (Snap or
//! Smooth) and Smooth turn speed (30 to 360 degrees a second in steps of 30, 120 at first)
//! first [observed: the user's FNVVR fork, src/d3d9/vr/vr_options_menu.cpp and vr_options.h];
//! those two are here as Reborn has them. Snap turn angle, Interface distance and Interface
//! size are this port's own (the snap step and the interface panel, vr/input.rs and
//! vr/stereo.rs), and so is Foveated rendering, which draws the edges into a smaller image
//! (vr/fovea.rs) where Reborn's row of that name lowers their shading rate (not in wgpu, and
//! not wanted: docs/design/vr-foveated-rendering.md). Reborn's performance mode is the
//! Graphics tab's World decal limit, and its DLSS row is the Graphics tab's Upscaling rows
//! here.
//!
//! The rows register only in a VR run, on the table's VR tab after Controls, where Reborn's
//! VR entry stands (nvf_settings_layout `VR_TAB`, its sections and the Simple view's list);
//! a run on the monitor has no VR rows and the page leaves the tab off [design]. The values
//! are kept in the INI as every row's are (nvf_play::settings).

use bevy::prelude::*;
use nvf_play::settings::{add_choice_list, add_setting, choice_index, choice_part, ChoiceList, Setting, Slider};

/// The rows' group: the VR tab.
pub const GROUP_VR: &str = nvf_play::settings_layout::VR_TAB;

/// The comfort settings the VR tab sets.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct VrComfort {
    /// Turn continuously with the right stick instead of in steps.
    pub smooth_turn: bool,
    /// Smooth turning at full deflection, degrees a second.
    pub smooth_speed: f32,
    /// One snap turn, degrees.
    pub snap_degrees: f32,
    /// The interface panel's distance ahead of the head, metres.
    pub panel_distance: f32,
    /// The interface panel's width, metres.
    pub panel_width: f32,
    /// Sneak by a real crouch rather than the stick's click (vr/body.rs).
    pub real_crouch: bool,
    /// The player's capsule follows the head walking in the room (vr/body.rs).
    pub roomscale: bool,
    /// The stick moved with the thumb off it is a walking aid's (VR StrideS writes it while
    /// the player jogs in place), sent as a full push; a hand's push stays under it
    /// (vr/input.rs `walking_aid`).
    pub jog_in_place: bool,
    /// The HUD split over the right hand while playing (vr/hand_hud.rs); off, all of it on
    /// the panel in front of the head.
    pub hand_hud: bool,
    /// The wrist Pip-Boy's size, 1 to 2 (vr/pipboy.rs).
    pub pipboy_scale: f32,
    /// The open Pip-Boy's turn about the forearm, degrees, 0 to 90: a positive turn takes the
    /// screen toward the thumb (vr/pipboy.rs) [observed: Reborn's Pip-Boy angle row,
    /// vr_options.h `VrPipBoyAngleStep` 15 over 7 steps, vr_weapon_hand.cpp].
    pub pipboy_angle: f32,
    /// Reload by hand, the magazine out and a new one in (vr/hands.rs); X reloads either way.
    pub manual_reload: bool,
    /// Real gamepads are hidden from the game while the headset drives it, so a pad left on
    /// the desk (or Steam's own) cannot drift the view or take the prompts (vr/input.rs).
    pub hide_gamepad: bool,
    /// Scopes show the magnified world in their lens (vr/mod.rs `scopes`); off, the model's
    /// own glass, for a slower GPU.
    pub scope_lens: bool,
    /// The casino's tables and slot machines, Caravan, and the vigor tester each keep the
    /// world going around the player (vr/mod.rs `live_minigames`), as Reborn's three options
    /// vrRealTimeCasino, vrRealTimeCaravan and vrRealTimeVigorTester.
    pub live_casino: bool,
    pub live_caravan: bool,
    pub live_vigor: bool,
    /// The gun's reticle in the headset (vr/hand_hud.rs).
    pub reticle: Reticle,
    /// Amber shapes over the places the hands work (vr/highlights.rs).
    pub highlight: Highlights,
    /// The middle of each eye drawn sharp, its edges coarser (vr/fovea.rs).
    pub foveation: Foveation,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Foveation {
    #[default]
    Off,
    /// The sharp middle stays about the lens axis.
    Fixed,
}

const FOVEATION_NAMES: [&str; 2] = ["Off", "Fixed"];

fn foveation_chosen(w: &World) -> String {
    FOVEATION_NAMES[comfort(w).foveation as usize].to_string()
}

fn take_foveation(w: &mut World, name: &str) -> bool {
    let Some(i) = FOVEATION_NAMES.iter().position(|n| n.eq_ignore_ascii_case(name.trim())) else { return false };
    with_comfort(w, |c| c.foveation = [Foveation::Off, Foveation::Fixed][i]);
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Highlights {
    #[default]
    Off,
    /// The holster and the ammunition pouch.
    Holsters,
    /// Those, the magazine in the weapon and the left hand's grip.
    All,
}

const HIGHLIGHT_NAMES: [&str; 3] = ["Off", "Pouch and holster", "All"];

fn highlight_chosen(w: &World) -> String {
    HIGHLIGHT_NAMES[comfort(w).highlight as usize].to_string()
}

fn take_highlight(w: &mut World, name: &str) -> bool {
    let Some(i) = HIGHLIGHT_NAMES.iter().position(|n| n.eq_ignore_ascii_case(name.trim())) else { return false };
    with_comfort(w, |c| c.highlight = [Highlights::Off, Highlights::Holsters, Highlights::All][i]);
    true
}

/// The reticle hung where the gun points: the crosshair as the player set it, a dot, or none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reticle {
    #[default]
    Full,
    Dot,
    Off,
}

const RETICLE_NAMES: [&str; 3] = ["Reticle", "Dot", "Off"];

fn reticle_chosen(w: &World) -> String {
    RETICLE_NAMES[comfort(w).reticle as usize].to_string()
}

fn take_reticle(w: &mut World, name: &str) -> bool {
    let Some(r) = RETICLE_NAMES.iter().position(|n| n.eq_ignore_ascii_case(name.trim())) else { return false };
    with_comfort(w, |c| c.reticle = [Reticle::Full, Reticle::Dot, Reticle::Off][r]);
    true
}

impl Default for VrComfort {
    fn default() -> Self {
        // Reborn's defaults for turning [observed: vr_options.h, smoothTurn false,
        // DefaultSmoothTurnSpeed 120]; this port's snap step and panel as they were.
        // Sneaking by the stick and room-scale off, as Reborn's [observed: vr_options.h,
        // physicalSneak false, roomscale false].
        // The Pip-Boy at its own size [observed: vr_options.h, pipBoyScale 1]; the HUD on
        // the hand as Reborn always shows it.
        Self {
            smooth_turn: false,
            smooth_speed: 120.0,
            snap_degrees: 30.0,
            panel_distance: 1.6,
            panel_width: 1.3,
            real_crouch: false,
            roomscale: false,
            jog_in_place: false,
            hand_hud: true,
            pipboy_scale: 1.0,
            // [observed: vr_options.h, pipBoyAngle 0]
            pipboy_angle: 0.0,
            // [observed: vr_options.h, manualReload true]
            manual_reload: true,
            // [observed: README, `d3d9.vrHideGamepad` on; vr_system.cpp `hidePad` true]
            hide_gamepad: true,
            // [observed: vr_options.h `scopeLens` true]
            scope_lens: true,
            // [observed: vr_system.cpp, `d3d9.vrRealTimeCasino`, `d3d9.vrRealTimeVigorTester`
            // and `d3d9.vrRealTimeCaravan` all true]
            live_casino: true,
            live_caravan: true,
            live_vigor: true,
            reticle: Reticle::Full,
            highlight: Highlights::Off,
            foveation: Foveation::Off,
        }
    }
}

/// Smooth turn speeds: 30 to 360 degrees a second in steps of 30, Reborn's slider.
pub const SPEEDS: [f32; 12] = [30.0, 60.0, 90.0, 120.0, 150.0, 180.0, 210.0, 240.0, 270.0, 300.0, 330.0, 360.0];
/// Snap turn angles, degrees.
pub const SNAPS: [f32; 6] = [15.0, 22.5, 30.0, 45.0, 60.0, 90.0];
/// Panel distances, metres.
pub const DISTANCES: [f32; 9] = [1.0, 1.25, 1.5, 1.6, 1.75, 2.0, 2.25, 2.5, 3.0];
/// Panel widths, metres.
pub const WIDTHS: [f32; 9] = [0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.5, 1.75, 2.0];
/// The Pip-Boy's sizes, Reborn's 100 to 200 % in steps of 25 [observed: vr_options.h].
pub const PIPBOY_SCALES: [f32; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];
/// The Pip-Boy's angles, Reborn's 0 to 90 degrees in steps of 15 [observed: vr_options.h].
pub const PIPBOY_ANGLES: [f32; 7] = [0.0, 15.0, 30.0, 45.0, 60.0, 75.0, 90.0];


const TURN_NAMES: [&str; 2] = ["Snap", "Smooth"];
/// Reborn's Sneak row's choices [observed: vr_options_menu.cpp, "Stick click", "Real crouch"].
const SNEAK_NAMES: [&str; 2] = ["Stick click", "Real crouch"];

/// The index of the value of `list` nearest `v`.
fn nearest(list: &[f32], v: f32) -> usize {
    list.iter().enumerate().min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs())).map_or(0, |(i, _)| i)
}

fn comfort(w: &World) -> VrComfort {
    w.get_resource::<VrComfort>().copied().unwrap_or_default()
}

fn with_comfort(w: &mut World, f: impl FnOnce(&mut VrComfort)) {
    let mut c = comfort(w);
    f(&mut c);
    w.insert_resource(c);
}

fn degrees(v: f32) -> String {
    if v.fract().abs() < 1e-3 { format!("{v:.0}°") } else { format!("{v:.1}°") }
}

fn metres(v: f32) -> String {
    format!("{} m", format!("{v:.2}").trim_end_matches('0').trim_end_matches('.'))
}

/// A slider row over the values of a list, as Reborn's turn speed slider (one position a value).
macro_rules! list_slider {
    ($list:expr, $field:ident, $shown:expr) => {
        Slider::choice(
            $list.len(),
            |w| choice_part(nearest(&$list, comfort(w).$field), $list.len()),
            |w, v| with_comfort(w, |c| c.$field = $list[choice_index(v, $list.len())]),
            |v| $shown($list[choice_index(v, $list.len())]),
        )
    };
}

/// The VR tab's rows (a VR run only: vr/mod.rs `VrPlugin` and the settings' `register`).
pub fn register(app: &mut App) {
    app.init_resource::<VrComfort>();
    add_choice_list(
        app,
        Setting {
            key: "vr-turning",
            group: GROUP_VR,
            label: "Turning",
            note: "How the right stick turns you: Snap, in steps, or Smooth, continuously.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: None,
        },
        ChoiceList {
            names: |_| TURN_NAMES.iter().map(|s| s.to_string()).collect(),
            chosen: turning_chosen,
            pick: take_turning,
            save: turning_chosen,
            load: take_turning,
            ask_keep: false,
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-smooth-turn-speed",
            group: GROUP_VR,
            label: "Smooth turn speed",
            note: "How fast Smooth turning turns with the stick pushed all the way, in degrees a second.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: Some(list_slider!(SPEEDS, smooth_speed, |v: f32| format!("{v:.0}°/s"))),
        },
    );
    // A list: six values are too few for a slider (nvf_play::settings, docs/design/settings-page.md).
    add_choice_list(
        app,
        Setting {
            key: "vr-snap-turn-angle",
            group: GROUP_VR,
            label: "Snap turn angle",
            note: "How far one push of the stick turns you while Turning is Snap.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: None,
        },
        ChoiceList { names: |_| SNAPS.iter().map(|&v| degrees(v)).collect(), chosen: snap_chosen, pick: take_snap, save: snap_chosen, load: take_snap, ask_keep: false },
    );
    add_setting(
        app,
        Setting {
            key: "vr-interface-distance",
            group: GROUP_VR,
            label: "Interface distance",
            note: "How far ahead of you the HUD and the menus float.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: Some(list_slider!(DISTANCES, panel_distance, metres)),
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-interface-size",
            group: GROUP_VR,
            label: "Interface size",
            note: "How wide the HUD and the menus are. Wider at the same distance reads more easily.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: Some(list_slider!(WIDTHS, panel_width, metres)),
        },
    );
    // The body in the room (vr/body.rs), Reborn's Sneak and Room-scale walking rows.
    add_choice_list(
        app,
        Setting {
            key: "vr-sneak",
            group: GROUP_VR,
            label: "Sneak",
            note: "Stick click: the left stick's click sneaks. Real crouch: crouch down to sneak, stand up to stop.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: None,
        },
        ChoiceList { names: |_| SNEAK_NAMES.iter().map(|s| s.to_string()).collect(), chosen: sneak_chosen, pick: take_sneak, save: sneak_chosen, load: take_sneak, ask_keep: false },
    );
    add_setting(
        app,
        Setting {
            key: "vr-roomscale",
            group: GROUP_VR,
            label: "Room-scale walking",
            note: "Your character follows you when you walk in your room. Walls stop the view as they stop you.",
            switches: "",
            get: |w| comfort(w).roomscale,
            set: |w, on| with_comfort(w, |c| c.roomscale = on),
            slider: None,
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-jog-in-place",
            group: GROUP_VR,
            label: "Jog in place (VR StrideS)",
            note: "For VR StrideS and other walking aids: jogging counts as a full push of the left stick, your thumb as a little less.",
            switches: "",
            get: |w| comfort(w).jog_in_place,
            set: |w, on| with_comfort(w, |c| c.jog_in_place = on),
            slider: None,
        },
    );
    // The HUD on the hand (vr/hand_hud.rs) and the wrist Pip-Boy (vr/pipboy.rs), Reborn's
    // Pip-Boy size and angle rows.
    add_setting(
        app,
        Setting {
            key: "vr-hand-hud",
            group: GROUP_VR,
            label: "HUD on the hand",
            note: "Health and compass on the back of your right hand, action points and ammunition under them, the prompt above your finger.",
            switches: "",
            get: |w| comfort(w).hand_hud,
            set: |w, on| with_comfort(w, |c| c.hand_hud = on),
            slider: None,
        },
    );
    add_choice_list(
        app,
        Setting {
            key: "vr-reticle",
            group: GROUP_VR,
            label: "Gun reticle",
            note: "The mark where your gun points. Reticle: your crosshair. Dot: a small dot. Off: none.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: None,
        },
        ChoiceList { names: |_| RETICLE_NAMES.iter().map(|s| s.to_string()).collect(), chosen: reticle_chosen, pick: take_reticle, save: reticle_chosen, load: take_reticle, ask_keep: false },
    );
    add_choice_list(
        app,
        Setting {
            key: "vr-highlight",
            group: GROUP_VR,
            label: "Highlight hand spots",
            note: "Amber shapes where your hands work: the holster and ammo pouch, or All, with the magazine and the gun's grip too.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: None,
        },
        ChoiceList { names: |_| HIGHLIGHT_NAMES.iter().map(|s| s.to_string()).collect(), chosen: highlight_chosen, pick: take_highlight, save: highlight_chosen, load: take_highlight, ask_keep: false },
    );
    add_setting(
        app,
        Setting {
            key: "vr-manual-reload",
            group: GROUP_VR,
            label: "Manual reload",
            note: "Take the magazine out with the left trigger, reach behind your left shoulder for a new one and bring it to the weapon. X still reloads.",
            switches: "",
            get: |w| comfort(w).manual_reload,
            set: |w, on| with_comfort(w, |c| c.manual_reload = on),
            slider: None,
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-scope-lens",
            group: GROUP_VR,
            label: "Scope lens",
            note: "Scopes show the magnified view in their lens. Off, a scope keeps its plain glass, which is lighter on the GPU.",
            switches: "",
            get: |w| comfort(w).scope_lens,
            set: |w, on| with_comfort(w, |c| c.scope_lens = on),
            slider: None,
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-live-casino",
            group: GROUP_VR,
            label: "Casino in real time",
            note: "The casino's tables and slot machines keep the world going around you while you play them.",
            switches: "",
            get: |w| comfort(w).live_casino,
            set: |w, on| with_comfort(w, |c| c.live_casino = on),
            slider: None,
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-live-caravan",
            group: GROUP_VR,
            label: "Caravan in real time",
            note: "A game of Caravan keeps the world going around you; your opponent stays at the table.",
            switches: "",
            get: |w| comfort(w).live_caravan,
            set: |w, on| with_comfort(w, |c| c.live_caravan = on),
            slider: None,
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-live-vigor",
            group: GROUP_VR,
            label: "Vigor tester in real time",
            note: "The vigor tester keeps the world going around you while you use it.",
            switches: "",
            get: |w| comfort(w).live_vigor,
            set: |w, on| with_comfort(w, |c| c.live_vigor = on),
            slider: None,
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-hide-gamepad",
            group: GROUP_VR,
            label: "Hide gamepads",
            note: "Real gamepads are ignored while you play in the headset, so a pad left connected cannot move you or change the button prompts.",
            switches: "",
            get: |w| comfort(w).hide_gamepad,
            set: |w, on| with_comfort(w, |c| c.hide_gamepad = on),
            slider: None,
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-pipboy-size",
            group: GROUP_VR,
            label: "Pip-Boy size",
            note: "How large the Pip-Boy on your wrist grows while it is open.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: Some(list_slider!(PIPBOY_SCALES, pipboy_scale, percent)),
        },
    );
    add_setting(
        app,
        Setting {
            key: "vr-pipboy-angle",
            group: GROUP_VR,
            label: "Pip-Boy angle",
            note: "How far the open Pip-Boy is turned about your forearm, its screen toward your thumb.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: Some(list_slider!(PIPBOY_ANGLES, pipboy_angle, degrees)),
        },
    );
    add_choice_list(
        app,
        Setting {
            key: "vr-foveation",
            group: GROUP_VR,
            label: "Foveated rendering",
            note: "Fixed: the middle of each eye is drawn sharper, the edges softer. DLSS and FSR upscale both parts, at about the cost of the mode you chose. Other upscalers are not used meanwhile.",
            switches: "",
            get: |_| false,
            set: |_, _| {},
            slider: None,
        },
        ChoiceList { names: |_| FOVEATION_NAMES.iter().map(|s| s.to_string()).collect(), chosen: foveation_chosen, pick: take_foveation, save: foveation_chosen, load: take_foveation, ask_keep: false },
    );
}

fn percent(v: f32) -> String {
    if v == 1.0 { "Normal".into() } else { format!("{:.0}%", v * 100.0) }
}

fn sneak_chosen(w: &World) -> String {
    SNEAK_NAMES[comfort(w).real_crouch as usize].to_string()
}

fn take_sneak(w: &mut World, name: &str) -> bool {
    match SNEAK_NAMES.iter().position(|n| n.eq_ignore_ascii_case(name.trim())) {
        Some(i) => {
            with_comfort(w, |c| c.real_crouch = i == 1);
            true
        }
        None => false,
    }
}

fn snap_chosen(w: &World) -> String {
    degrees(SNAPS[nearest(&SNAPS, comfort(w).snap_degrees)])
}

fn take_snap(w: &mut World, name: &str) -> bool {
    let v = name.trim().trim_end_matches('°').trim();
    match v.parse::<f32>().ok().filter(|v| SNAPS.contains(v)) {
        Some(v) => {
            with_comfort(w, |c| c.snap_degrees = v);
            true
        }
        None => false,
    }
}

fn turning_chosen(w: &World) -> String {
    TURN_NAMES[comfort(w).smooth_turn as usize].to_string()
}

fn take_turning(w: &mut World, name: &str) -> bool {
    match TURN_NAMES.iter().position(|n| n.eq_ignore_ascii_case(name.trim())) {
        Some(i) => {
            with_comfort(w, |c| c.smooth_turn = i == 1);
            true
        }
        None => false,
    }
}

/// A push of the stick past this turns by a snap [observed: the user's FNVVR fork,
/// src/d3d9/vr/vr_turn_input.h, as the three below].
const SNAP_PRESS: f32 = 0.7;
/// The stick back under this makes the next snap ready.
const SNAP_RELEASE: f32 = 0.3;
/// The smooth turn's dead zone.
const DEAD_ZONE: f32 = 0.15;
/// A stick pushed in a menu turns nothing after it until it has been centred this long,
/// seconds.
const HELD_OVER_RELEASE: f32 = 0.1;

/// The right stick's turning (Reborn's `VrTurnInput`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Turning {
    /// A snap was made: the stick must come back before the next one.
    snapped: bool,
    /// The stick last served something else (a menu, the quick wheel): it turns nothing
    /// until it has been centred for a moment.
    held_over: bool,
    centred: f32,
}

impl Turning {
    /// While the stick serves something else.
    pub fn reset(&mut self) {
        *self = Turning { snapped: false, held_over: true, centred: 0.0 };
    }

    /// The turn (radians, to subtract from the stage's yaw) of the stick's `x` this frame.
    pub fn update(&mut self, c: &VrComfort, x: f32, dt: f32) -> f32 {
        let centred = if c.smooth_turn { x.abs() <= DEAD_ZONE } else { x.abs() < SNAP_RELEASE };
        if self.held_over {
            self.centred = if centred { self.centred + dt } else { 0.0 };
            if self.centred < HELD_OVER_RELEASE {
                return 0.0;
            }
            self.held_over = false;
        }
        if c.smooth_turn {
            // The speed in proportion to the push beyond the dead zone.
            let push = ((x.abs() - DEAD_ZONE) / (1.0 - DEAD_ZONE)).clamp(0.0, 1.0) * x.signum();
            self.snapped = false;
            return c.smooth_speed.to_radians() * push * dt;
        }
        if centred {
            self.snapped = false;
        }
        if self.snapped || x.abs() <= SNAP_PRESS {
            return 0.0;
        }
        self.snapped = true;
        c.snap_degrees.to_radians() * x.signum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_reborns_turning_and_this_ports_panel() {
        let c = VrComfort::default();
        assert!(!c.smooth_turn);
        assert_eq!(c.smooth_speed, 120.0);
        assert_eq!((c.snap_degrees, c.panel_distance, c.panel_width), (30.0, 1.6, 1.3));
        // Each default is a value its slider reaches.
        for (list, v) in [(&SPEEDS[..], c.smooth_speed), (&SNAPS[..], c.snap_degrees), (&DISTANCES[..], c.panel_distance), (&WIDTHS[..], c.panel_width)] {
            assert_eq!(list[nearest(list, v)], v);
        }
    }

    #[test]
    fn snap_turns_once_a_push_and_smooth_turns_with_the_push() {
        let mut c = VrComfort::default();
        let mut t = Turning::default();
        assert!((t.update(&c, 1.0, 0.01) - 30f32.to_radians()).abs() < 1e-6);
        // Held: no second step until the stick comes back.
        assert_eq!(t.update(&c, 1.0, 0.01), 0.0);
        assert_eq!(t.update(&c, 0.5, 0.01), 0.0);
        assert_eq!(t.update(&c, 1.0, 0.01), 0.0, "not back far enough");
        assert_eq!(t.update(&c, 0.1, 0.01), 0.0);
        assert!((t.update(&c, -0.9, 0.01) + 30f32.to_radians()).abs() < 1e-6);
        c.smooth_turn = true;
        c.smooth_speed = 90.0;
        assert!((t.update(&c, 1.0, 0.5) - 45f32.to_radians()).abs() < 1e-5);
        assert_eq!(t.update(&c, 0.15, 0.5), 0.0);
        assert!(t.update(&c, -0.6, 0.5) < 0.0);
    }

    #[test]
    fn a_stick_pushed_in_a_menu_turns_nothing_until_it_was_let_go() {
        let mut c = VrComfort::default();
        for smooth in [false, true] {
            c.smooth_turn = smooth;
            let mut t = Turning::default();
            t.reset();
            for _ in 0..50 {
                assert_eq!(t.update(&c, 1.0, 0.02), 0.0, "still pushed from the menu");
            }
            // Flicking through the middle is not letting go.
            assert_eq!(t.update(&c, 0.0, 0.02), 0.0);
            assert_eq!(t.update(&c, 1.0, 0.02), 0.0);
            for _ in 0..6 {
                assert_eq!(t.update(&c, 0.0, 0.02), 0.0);
            }
            assert!(t.update(&c, 1.0, 0.02) > 0.0);
        }
    }

    #[test]
    fn the_rows_take_and_show_their_values() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        register(&mut app);
        let w = app.world_mut();
        assert_eq!(turning_chosen(w), "Snap");
        assert!(take_turning(w, "smooth"));
        assert!(w.resource::<VrComfort>().smooth_turn);
        assert!(!take_turning(w, "Fast"));
        assert_eq!(foveation_chosen(w), "Off");
        assert!(take_foveation(w, "fixed") && !take_foveation(w, "Moving"));
        assert_eq!((foveation_chosen(w).as_str(), w.resource::<VrComfort>().foveation), ("Fixed", Foveation::Fixed));
        let speed = list_slider!(SPEEDS, smooth_speed, |v: f32| format!("{v:.0}°/s"));
        assert_eq!(speed.text((speed.get)(w)), "120°/s");
        (speed.set)(w, 1.0);
        assert_eq!(w.resource::<VrComfort>().smooth_speed, 360.0);
        let distance = list_slider!(DISTANCES, panel_distance, metres);
        assert_eq!(distance.text((distance.get)(w)), "1.6 m");
        (distance.set)(w, 0.0);
        assert_eq!(w.resource::<VrComfort>().panel_distance, 1.0);
        assert_eq!(distance.text(0.0), "1 m");
        assert_eq!(degrees(22.5), "22.5°");
        assert_eq!(snap_chosen(w), "30°");
        assert!(take_snap(w, "45°") && take_snap(w, "22.5"));
        assert_eq!(w.resource::<VrComfort>().snap_degrees, 22.5);
        assert!(!take_snap(w, "50°"));
        assert_eq!(sneak_chosen(w), "Stick click");
        assert!(take_sneak(w, "real crouch"));
        assert!(w.resource::<VrComfort>().real_crouch);
        assert!(!take_sneak(w, "Hold"));
        let size = list_slider!(PIPBOY_SCALES, pipboy_scale, percent);
        assert_eq!(size.text((size.get)(w)), "Normal");
        (size.set)(w, 1.0);
        assert_eq!(w.resource::<VrComfort>().pipboy_scale, 2.0);
        assert_eq!(size.text(0.25), "125%");
        let angle = list_slider!(PIPBOY_ANGLES, pipboy_angle, degrees);
        assert_eq!(angle.text((angle.get)(w)), "0°");
        (angle.set)(w, 0.5);
        assert_eq!(w.resource::<VrComfort>().pipboy_angle, 45.0);
        assert_eq!(angle.text(1.0), "90°");
    }
}
