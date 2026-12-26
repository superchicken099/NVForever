//! NVForever change: windows that never start one of Windows' own message loops.
//!
//! Windows runs a loop of its own (the application's stands still) while a title bar is
//! dragged, a border is pulled, a window button is held down or the window's menu is open,
//! which a press of Alt alone, Alt+Space and a right click on the title bar do as well. A
//! game drawn on a monitor pauses with that; one drawn in a headset freezes before the
//! player's eyes [observed: rig 2026-12-23, SC_KEYMENU posted to the VR game's window: the
//! picture stood still until the menu was closed].
//!
//! While on ([`set_modeless`], off by default) the window's menu does not open and its borders
//! do not move; the title bar still drags the window and its buttons still work, done here by
//! the messages that come through the application's loop.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, IsZoomed, PostMessageW, SetWindowPos, HTCAPTION, HTCLOSE,
    HTMAXBUTTON, HTMINBUTTON, SC_CLOSE, SC_KEYMENU, SC_MAXIMIZE, SC_MINIMIZE, SC_MOUSEMENU,
    SC_MOVE, SC_RESTORE, SC_SIZE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WM_CAPTURECHANGED,
    WM_CONTEXTMENU, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
    WM_NCLBUTTONUP, WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_SYSCOMMAND,
};

static ON: AtomicBool = AtomicBool::new(false);
/// The part of the title bar the left button went down on.
static PRESSED: AtomicUsize = AtomicUsize::new(0);
/// While the title bar is dragged: where the cursor and the window's corner were.
static DRAG: Mutex<Option<((i32, i32), (i32, i32))>> = Mutex::new(None);

/// Opens the window's menu from the taskbar button; not in the SDK's headers.
const WM_POPUPSYSTEMMENU: u32 = 0x0313;

/// Turns the windows' modal loops off (`true`) or leaves them to Windows (the default).
pub fn set_modeless(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// What a message does in place of Windows' own handling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    /// Windows' and winit's own handling.
    Usual,
    Nothing,
    StartDrag,
    Drag,
    EndDrag,
    /// The window button let go of where it was pressed.
    Button(u32),
}

fn does(msg: u32, wparam: WPARAM, pressed: usize, dragging: bool) -> Does {
    let part = wparam as u32;
    match msg {
        // The low four bits are Windows' own.
        WM_SYSCOMMAND => match part & 0xfff0 {
            SC_KEYMENU | SC_MOUSEMENU | SC_MOVE | SC_SIZE => Does::Nothing,
            _ => Does::Usual,
        },
        WM_NCRBUTTONDOWN | WM_NCRBUTTONUP | WM_CONTEXTMENU | WM_POPUPSYSTEMMENU => Does::Nothing,
        WM_NCLBUTTONDOWN if part == HTCAPTION => Does::StartDrag,
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => Does::Nothing,
        WM_NCLBUTTONUP if wparam == pressed && matches!(part, HTCLOSE | HTMINBUTTON | HTMAXBUTTON) => Does::Button(part),
        WM_NCLBUTTONUP => Does::Nothing,
        WM_MOUSEMOVE if dragging => Does::Drag,
        WM_LBUTTONUP | WM_CAPTURECHANGED if dragging => Does::EndDrag,
        _ => Does::Usual,
    }
}

/// The message handled here, or `None` for the usual handling.
pub(super) unsafe fn handle(window: HWND, msg: u32, wparam: WPARAM, _lparam: LPARAM) -> Option<LRESULT> {
    if !ON.load(Ordering::Relaxed) {
        return None;
    }
    let drag = *DRAG.lock().unwrap();
    let does = does(msg, wparam, PRESSED.load(Ordering::Relaxed), drag.is_some());
    if msg == WM_NCLBUTTONDOWN {
        PRESSED.store(wparam, Ordering::Relaxed);
    } else if msg == WM_NCLBUTTONUP {
        PRESSED.store(0, Ordering::Relaxed);
    }
    let cursor = || {
        let mut p = POINT { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
    };
    match does {
        Does::Usual => return None,
        Does::Nothing => {},
        Does::StartDrag => {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if let (Some(at), true) = (cursor(), unsafe { GetWindowRect(window, &mut r) } != 0) {
                *DRAG.lock().unwrap() = Some((at, (r.left, r.top)));
                unsafe { SetCapture(window) };
            }
        },
        Does::Drag => {
            if let (Some((from, corner)), Some(at)) = (drag, cursor()) {
                let (x, y) = (corner.0 + at.0 - from.0, corner.1 + at.1 - from.1);
                let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                unsafe { SetWindowPos(window, 0, x, y, 0, 0, flags) };
            }
        },
        Does::EndDrag => {
            // Before the capture goes: letting it go sends WM_CAPTURECHANGED.
            *DRAG.lock().unwrap() = None;
            if msg == WM_LBUTTONUP {
                unsafe { ReleaseCapture() };
            }
        },
        Does::Button(part) => {
            let command = match part {
                HTCLOSE => SC_CLOSE,
                HTMINBUTTON => SC_MINIMIZE,
                _ if unsafe { IsZoomed(window) } != 0 => SC_RESTORE,
                _ => SC_MAXIMIZE,
            };
            unsafe { PostMessageW(window, WM_SYSCOMMAND, command as WPARAM, 0) };
        },
    }
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{HTLEFT, HTSYSMENU, WM_KEYDOWN};

    #[test]
    fn nothing_that_starts_a_loop_of_windows_reaches_it() {
        // Alt alone, Alt+Space, a drag (with Windows' own low bits), a border.
        for c in [SC_KEYMENU, SC_MOUSEMENU, SC_MOVE | 2, SC_SIZE | 1] {
            assert_eq!(does(WM_SYSCOMMAND, c as WPARAM, 0, false), Does::Nothing);
        }
        for c in [SC_CLOSE, SC_MINIMIZE, SC_MAXIMIZE, SC_RESTORE] {
            assert_eq!(does(WM_SYSCOMMAND, c as WPARAM, 0, false), Does::Usual);
        }
        for part in [HTLEFT, HTSYSMENU, HTCLOSE] {
            assert_eq!(does(WM_NCLBUTTONDOWN, part as WPARAM, 0, false), Does::Nothing);
        }
        assert_eq!(does(WM_NCRBUTTONUP, HTCAPTION as WPARAM, 0, false), Does::Nothing);
    }

    #[test]
    fn the_title_bar_drags_and_its_buttons_work_where_they_were_pressed() {
        assert_eq!(does(WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0, false), Does::StartDrag);
        assert_eq!(does(WM_MOUSEMOVE, 0, 0, true), Does::Drag);
        assert_eq!(does(WM_MOUSEMOVE, 0, 0, false), Does::Usual);
        assert_eq!(does(WM_LBUTTONUP, 0, 0, true), Does::EndDrag);
        assert_eq!(does(WM_LBUTTONUP, 0, 0, false), Does::Usual);
        let close = HTCLOSE as usize;
        assert_eq!(does(WM_NCLBUTTONUP, close, close, false), Does::Button(HTCLOSE));
        assert_eq!(does(WM_NCLBUTTONUP, close, HTMINBUTTON as usize, false), Does::Nothing);
        assert_eq!(does(WM_KEYDOWN, 0, 0, true), Does::Usual);
    }
}
