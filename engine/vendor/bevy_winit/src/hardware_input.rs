//! NVForever change: a process may ignore this machine's keyboard and mouse altogether
//! (split screen's player 2, whose controller is relayed to it by player 1's game; nvforever
//! `split.rs`). While [`set_ignored`] is on, the event loop drops the keyboard, mouse,
//! touch, gesture and text-input window events and the raw mouse motion before they become
//! Bevy messages, so nothing in the app reads them, whichever window has the focus. Input
//! an app writes as messages itself (test aids, a VR laser and its keyboards) is untouched.
//! Alt+F4 is the keyboard's too: Windows turns it into a request to close the window, which
//! is dropped with the keys ([`drops`]); a close from the window's own button or the taskbar
//! is not input to the app and is kept.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use winit::event::WindowEvent;
use winit::keyboard::{KeyCode, PhysicalKey};

static IGNORED: AtomicBool = AtomicBool::new(false);
/// F4 as last seen while ignoring, for [`closes_by_key`].
static F4_DOWN: AtomicBool = AtomicBool::new(false);
static VIRTUAL_CURSOR: AtomicBool = AtomicBool::new(false);

/// NVForever change (VR, nvforever `vr/laser.rs`): while on, the app owns the windows' cursor
/// position (a controller's laser on the interface panel). A position the app sets is not
/// warped onto the OS cursor, and the OS cursor's moves and leaving do not change it; the
/// app writes the `CursorMoved` messages itself. Off by default.
pub fn set_virtual_cursor(on: bool) {
    VIRTUAL_CURSOR.store(on, Ordering::Relaxed);
}

/// Whether the app owns the cursor position ([`set_virtual_cursor`]).
pub fn virtual_cursor() -> bool {
    VIRTUAL_CURSOR.load(Ordering::Relaxed)
}
static KEEP_SIZE: AtomicBool = AtomicBool::new(false);

/// NVForever change (VR, nvforever `vr/stereo.rs`): while on, the windows keep the size and
/// scale they have in Bevy whatever the OS does to them (made full screen, maximised,
/// minimised, moved to another monitor), so an interface drawn elsewhere at that size (the
/// headset's panel) that lays out and reads its pointer by the window's size stays matched
/// to it. The window's surface is not drawn to meanwhile (no camera targets it). Off by
/// default.
pub fn set_keep_size(on: bool) {
    KEEP_SIZE.store(on, Ordering::Relaxed);
}

/// Whether the windows keep their size ([`set_keep_size`]).
pub fn keep_size() -> bool {
    KEEP_SIZE.load(Ordering::Relaxed)
}
static DROPPED: AtomicU64 = AtomicU64::new(0);

/// Turns ignoring this machine's keyboard and mouse on or off.
pub fn set_ignored(on: bool) {
    IGNORED.store(on, Ordering::Relaxed);
}

/// NVForever change (VR, nvforever `vr/input_lock.rs`): while on, neither the title bar, a
/// border nor the window's menu (Alt alone opens it) holds the program up in a loop of
/// Windows' own (vendored winit, `platform_impl/windows/modeless.rs`). Off by default; nothing
/// on other systems.
pub fn set_modeless(on: bool) {
    #[cfg(windows)]
    winit::platform::windows::set_modeless(on);
    #[cfg(not(windows))]
    let _ = on;
}

/// Whether this machine's keyboard and mouse are ignored.
pub fn ignored() -> bool {
    IGNORED.load(Ordering::Relaxed)
}

/// How many keyboard and mouse events were dropped so far.
pub fn dropped() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}

/// Whether `event` is keyboard, mouse, touch or text input.
pub fn is_hardware_input(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::KeyboardInput { .. }
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::Ime(_)
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::Touch(_)
            | WindowEvent::TouchpadPressure { .. }
            | WindowEvent::PinchGesture { .. }
            | WindowEvent::PanGesture { .. }
            | WindowEvent::RotationGesture { .. }
            | WindowEvent::DoubleTapGesture { .. }
    )
}

/// Follows F4 while the keyboard is ignored.
fn note_key(key: PhysicalKey, down: bool) {
    if key == PhysicalKey::Code(KeyCode::F4) {
        F4_DOWN.store(down, Ordering::Relaxed);
    }
}

/// Whether a request to close the window comes from the ignored keyboard: F4 is down. Alt is not
/// asked for, as it may have gone down over another window (Alt+Tab, then F4).
fn closes_by_key() -> bool {
    F4_DOWN.load(Ordering::Relaxed)
}

/// True (and counted) when `event` is to be dropped.
pub(crate) fn drops(event: &WindowEvent) -> bool {
    if !ignored() {
        return false;
    }
    match event {
        WindowEvent::KeyboardInput { event, .. } => note_key(event.physical_key, event.state.is_pressed()),
        // The lifts of held keys may never come once another window has the keyboard.
        WindowEvent::Focused(false) => {
            F4_DOWN.store(false, Ordering::Relaxed);
        }
        _ => {}
    }
    let drop = is_hardware_input(event) || (matches!(event, WindowEvent::CloseRequested) && closes_by_key());
    if drop {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
    drop
}

/// True (and counted) when raw mouse motion is to be dropped.
pub(crate) fn drops_motion() -> bool {
    let drop = ignored();
    if drop {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
    drop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_f4_is_the_keyboard_s_and_the_close_button_is_not() {
        set_ignored(true);
        assert!(!drops(&WindowEvent::CloseRequested), "the window's own button");
        note_key(PhysicalKey::Code(KeyCode::F4), true);
        assert!(drops(&WindowEvent::CloseRequested), "Alt+F4");
        note_key(PhysicalKey::Code(KeyCode::F4), false);
        assert!(!drops(&WindowEvent::CloseRequested));
        note_key(PhysicalKey::Code(KeyCode::F4), true);
        assert!(!drops(&WindowEvent::Focused(false)));
        assert!(!drops(&WindowEvent::CloseRequested), "the keys' lifts went to another window");
        set_ignored(false);
        assert!(!drops(&WindowEvent::CloseRequested));
    }
}
