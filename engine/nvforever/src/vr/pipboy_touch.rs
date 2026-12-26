//! The right index finger on the Pip-Boy's glass as a phone's touch screen, as FNVVR Reborn
//! has it [observed: the fork owner's FNVVR fork, src/d3d9/vr/vr_pipboy_touch.h `VrPipBoyTouch`]:
//!
//! - **Tap**: a touch lifted without sliding clicks where it touched (the left button pressed
//!   and let go on two frames), on the screen or its tab buttons.
//! - **Slide**: sliding along the glass past 12 mm scrolls, a wheel notch each 8 mm, as on a
//!   phone (the finger up scrolls the list down).
//! - **Long press**: a touch held still (within 5 mm) for 0.6 s is the right button: the
//!   Pip-Boy's own use of it (a note's challenge, a map marker where the page takes one).
//! - **Map**: on DATA's maps a slide drags the map (the left button held from the touch,
//!   the game's own drag), and a touch within 0.35 s and 2.5 cm of a tap zooms it as it
//!   slides, a step each 10 mm: down zooms in, up zooms out (the wheel).
//!
//! The finger's place on the glass is the point the hand's ray met it (game units, from
//! `HandPointer`), turned to metres; the slide's up and down is the canvas's (its y grows
//! down). [design: Reborn measures on the screen's fitted surface; the hit point on the drawn
//! model is the same place.]

use bevy::prelude::*;

/// Slide that turns a touch into a scroll, and one wheel notch of slide, metres.
pub const SCROLL_START: f32 = 0.012;
pub const SCROLL_STEP: f32 = 0.008;
/// A touch held this long is a long press, seconds, if it slid no further than the slop.
pub const LONG_PRESS_TIME: f32 = 0.6;
pub const LONG_PRESS_SLOP: f32 = 0.005;
/// A touch this soon after a tap and this close to it is a double tap.
pub const DOUBLE_TAP_TIME: f32 = 0.35;
pub const DOUBLE_TAP_REACH: f32 = 0.025;
/// Slide of one zoom step, metres.
pub const ZOOM_STEP: f32 = 0.01;

/// The finger on the glass this frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct TouchInput {
    /// It touches the glass (vr/laser.rs `finger_touches`).
    pub touching: bool,
    /// Where on the glass (metres, any fixed frame) and on the canvas (pixels, y down).
    pub at: Option<(Vec3, Vec2)>,
    /// The screen shows a map.
    pub map: bool,
    pub dt: f32,
}

/// What the touch does to the pointer this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TouchOut {
    /// The left button is held.
    pub left: bool,
    /// The right button is held (a long press: this frame only).
    pub right: bool,
    /// Wheel notches, positive up (a list towards its top, a map zoomed in).
    pub wheel: i32,
    /// What the touch just became, for the log.
    pub said: Option<&'static str>,
}

/// The touch between frames.
#[derive(Debug, Clone, Default)]
pub struct FingerTouch {
    touching: bool,
    start: Option<(Vec3, Vec2)>,
    time: f32,
    scrolled: bool,
    slid: bool,
    long_pressed: bool,
    drags_map: bool,
    zooms: bool,
    /// The slide's up (metres) at the last notch.
    anchor: f32,
    /// A click's left button, let go on the next frame.
    click: bool,
    since_tap: f32,
    tap_at: Option<Vec3>,
}

impl FingerTouch {
    /// The slide since the touch began: along the glass (metres) and its up share
    /// (metres, the finger up positive).
    fn slide(&self, at: Option<(Vec3, Vec2)>) -> (f32, f32) {
        match (self.start, at) {
            (Some((p0, c0)), Some((p, c))) => {
                let along = p.distance(p0);
                let dc = c - c0;
                let up = if dc.length() > 1e-3 { along * (-dc.y / dc.length()) } else { 0.0 };
                (along, up)
            }
            _ => (0.0, 0.0),
        }
    }

    pub fn update(&mut self, i: TouchInput) -> TouchOut {
        let mut out = TouchOut::default();
        self.since_tap += i.dt;
        // A click's press is let go one frame later.
        if std::mem::take(&mut self.click) {
            out.left = false;
        }
        match (self.touching, i.touching) {
            (false, true) => {
                self.touching = true;
                self.start = i.at;
                self.time = 0.0;
                self.scrolled = false;
                self.slid = false;
                self.long_pressed = false;
                self.anchor = 0.0;
                let near_tap = matches!((self.tap_at, i.at), (Some(t), Some((p, _))) if t.distance(p) <= DOUBLE_TAP_REACH);
                self.zooms = i.map && self.since_tap <= DOUBLE_TAP_TIME && near_tap;
                self.drags_map = i.map && !self.zooms;
                out.left = self.drags_map;
                if self.zooms {
                    out.said = Some("a double tap on the map: the slide zooms it");
                }
            }
            (true, true) => {
                self.time += i.dt;
                if self.start.is_none() {
                    self.start = i.at;
                }
                let (along, up) = self.slide(i.at);
                self.slid |= along > LONG_PRESS_SLOP;
                if self.zooms {
                    let steps = ((up - self.anchor) / ZOOM_STEP).trunc();
                    if steps != 0.0 {
                        // Down zooms in: the wheel up.
                        out.wheel = -(steps as i32);
                        self.anchor += steps * ZOOM_STEP;
                    }
                } else if !self.drags_map {
                    if !self.scrolled && along >= SCROLL_START {
                        self.scrolled = true;
                        self.anchor = up;
                        out.said = Some("the finger slides on the glass: it scrolls");
                    }
                    if self.scrolled {
                        let notches = ((up - self.anchor) / SCROLL_STEP).trunc();
                        if notches != 0.0 {
                            // The finger up carries the list up: the wheel down.
                            out.wheel = -(notches as i32);
                            self.anchor += notches * SCROLL_STEP;
                        }
                    }
                }
                if !self.long_pressed && !self.scrolled && !self.slid && !self.zooms && self.time >= LONG_PRESS_TIME {
                    self.long_pressed = true;
                    out.right = true;
                    out.said = Some("a long press: the right button");
                }
                out.left = self.drags_map;
            }
            (true, false) => {
                self.touching = false;
                let tapped = !self.scrolled && !self.long_pressed && !self.zooms && !(self.drags_map && self.slid);
                if !self.drags_map && tapped {
                    // A tap clicks where it touched: pressed now, let go next frame.
                    out.left = true;
                    self.click = true;
                    out.said = Some("a tap clicks");
                }
                if tapped {
                    self.since_tap = 0.0;
                    self.tap_at = self.start.map(|s| s.0);
                } else {
                    self.tap_at = None;
                }
                self.start = None;
                self.drags_map = false;
                self.zooms = false;
            }
            (false, false) => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 90.0;

    fn at(y_m: f32) -> Option<(Vec3, Vec2)> {
        // 1 mm of glass is 2 canvas pixels; up on the glass is up on the canvas (y down).
        Some((Vec3::new(0.0, y_m, 0.0), Vec2::new(100.0, 300.0 - y_m * 2000.0)))
    }

    fn frame(t: &mut FingerTouch, touching: bool, y: f32, map: bool) -> TouchOut {
        t.update(TouchInput { touching, at: at(y), map, dt: DT })
    }

    #[test]
    fn a_tap_clicks_when_the_finger_lifts() {
        let mut t = FingerTouch::default();
        assert!(!frame(&mut t, true, 0.0, false).left, "not on the touch");
        assert!(!frame(&mut t, true, 0.001, false).left);
        let lift = frame(&mut t, false, 0.001, false);
        assert!(lift.left && lift.said == Some("a tap clicks"));
        assert!(!frame(&mut t, false, 0.001, false).left, "let go on the next frame");
    }

    #[test]
    fn a_slide_scrolls_a_notch_each_8_mm_and_does_not_click() {
        let mut t = FingerTouch::default();
        frame(&mut t, true, 0.0, false);
        let mut wheel = 0;
        for i in 1..=40 {
            wheel += frame(&mut t, true, i as f32 * 0.001, false).wheel;
        }
        // 40 mm up: past the 12 mm start, (40 - 12) / 8 = 3 notches, the list down.
        assert_eq!(wheel, -3);
        assert!(!frame(&mut t, false, 0.04, false).left, "a scroll is no tap");
    }

    #[test]
    fn a_still_touch_of_0_6_s_is_the_right_button_and_no_click() {
        let mut t = FingerTouch::default();
        let mut right = 0;
        for _ in 0..60 {
            right += frame(&mut t, true, 0.0, false).right as i32;
        }
        assert_eq!(right, 1, "once, at 0.6 s");
        assert!(!frame(&mut t, false, 0.0, false).left);
    }

    #[test]
    fn on_a_map_a_touch_holds_the_button_to_drag_and_a_double_tap_slide_zooms() {
        let mut t = FingerTouch::default();
        assert!(frame(&mut t, true, 0.0, true).left, "the drag holds the button");
        assert!(frame(&mut t, true, 0.02, true).left);
        assert!(!frame(&mut t, false, 0.02, true).left);
        // A tap, then a touch at once beside it, sliding 30 mm down: zooms in 3 steps.
        frame(&mut t, true, 0.0, true);
        frame(&mut t, false, 0.0, true);
        let first = frame(&mut t, true, 0.005, true);
        assert!(!first.left && first.said.is_some());
        let mut wheel = 0;
        for i in 1..=30 {
            wheel += frame(&mut t, true, 0.005 - i as f32 * 0.001, true).wheel;
        }
        assert_eq!(wheel, 3);
    }
}
