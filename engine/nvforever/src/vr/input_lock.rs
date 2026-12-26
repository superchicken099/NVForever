//! In VR the headset's controllers are the game's only controls [the fork owner 2026-12-23: "when the
//! game is started in VR you cannot interact with the game via mouse and keyboard at all,
//! while preserving the flat experience"].
//!
//! - Every keyboard, mouse, touch and text event of the desktop's windows, and the raw mouse
//!   motion, is dropped before the game sees it, whichever window has the focus (bevy_winit
//!   `hardware_input::set_ignored`, made for split screen's second player). That holds from
//!   before the first window is made ([`lock`], once the runtime and a headset are there) to
//!   the end of the run, in play, in every menu, in the console and while loading. Alt+F4 is
//!   dropped too. The window's own close button and the taskbar still close the game: they
//!   are Windows' and not the game's.
//! - Neither dragging the title bar nor the window's menu, which Alt alone opens, stops the
//!   game: Windows holds a program up while it does those itself, and the picture then stood
//!   still before the eyes [observed: rig 2026-12-23]. The window's menu and borders are off,
//!   the title bar and its buttons work without that (`hardware_input::set_modeless`).
//! - The desktop's cursor is left alone: neither held in the window nor hidden
//!   (nvf_play `player::cursor`), nor moved by the game ([`lock`]'s virtual cursor).
//! - What the headset itself puts in is not touched: the lasers' clicks and wheel
//!   (vr/laser.rs) and the console's and the name's keyboards write their messages after that
//!   point, and the controllers are a gamepad of their own (vr/input.rs). Real gamepads are
//!   hidden there as well (`hide_real_pads`).
//! - The controls are the controllers' for the whole run (nvf_play `Bindings::flat_device`):
//!   nothing switches them to the keyboard and mouse, and the INI keeps the device the flat
//!   game plays with.
//! - `--vr` without a runtime or a headset starts the flat game, with its mouse and keyboard.

use bevy::prelude::*;

/// Drops this PC's keyboard and mouse from here on.
pub fn lock() {
    bevy::winit::hardware_input::set_ignored(true);
    bevy::winit::hardware_input::set_virtual_cursor(true);
    bevy::winit::hardware_input::set_modeless(true);
    info!("VR: the mouse and the keyboard are left to the desktop: the headset's controllers are the game's only controls");
}

pub struct InputLockPlugin;

impl Plugin for InputLockPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PreUpdate,
            controllers_only.after(bevy::input::InputSystems).before(nvf_play::pad::device::InputSwitchSystems::ReadActivity),
        )
        .add_systems(Last, count);
    }
}

/// Keeps the controllers the device that works the controls (see the module's doc).
fn controllers_only(bindings: Option<ResMut<nvf_play::bindings::Bindings>>) {
    let Some(mut b) = bindings else { return };
    let was = b.bypass_change_detection().headset_controls();
    if was {
        b.set_changed();
        info!("VR: the controllers work the controls; the flat game keeps its own ({})", b.saved_device().name());
    }
}

/// Says so in the log the first time the desktop's keyboard or mouse was used over the game.
fn count(mut said: Local<bool>) {
    if !*said && bevy::winit::hardware_input::dropped() > 0 {
        *said = true;
        info!("VR: the desktop's keyboard or mouse was used over the game's window; none of it reaches the game");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nvf_play::bindings::{Bindings, InputDevice};

    #[test]
    fn the_controllers_stay_and_the_flat_game_s_device_is_kept() {
        for flat in [InputDevice::KeyboardMouse, InputDevice::Controller] {
            let mut app = App::new();
            let mut bindings = Bindings::default();
            bindings.device = flat;
            app.insert_resource(bindings).add_systems(Update, controllers_only);
            app.update();
            let b = app.world().resource::<Bindings>();
            assert_eq!((b.device, b.saved_device()), (InputDevice::Controller, flat));
            let ini = nvf_play::bindings::with_controls("", b);
            assert!(ini.contains(&format!("Input Device={}", flat.name())), "{ini}");
            // Neither the settings' row nor a default brings the keyboard back.
            nvf_play::bindings::set_device(app.world_mut(), InputDevice::KeyboardMouse);
            app.world_mut().resource_mut::<Bindings>().choose_device(InputDevice::KeyboardMouse);
            app.update();
            let b = app.world().resource::<Bindings>();
            assert_eq!((b.device, b.saved_device()), (InputDevice::Controller, flat));
        }
    }
}
