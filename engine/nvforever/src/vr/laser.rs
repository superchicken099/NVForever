//! The right controller's laser on the interface (vr/mod.rs), as FNVVR Reborn drives its
//! menus, dialogue and terminals [observed: the user's FNVVR fork, README "Menus, dialogues
//! ... on panels in front of you, driven by the controllers' lasers"; vr_menu_pointer.h].
//!
//! - In a menu the laser's point on the interface panel (vr/stereo.rs, the runtime's quad
//!   layer) is the game's pointer: the window's cursor position is set there, so every menu
//!   that follows the mouse follows the laser (hover, the rows, the buttons), and the right
//!   trigger is the mouse's left button. The vendored window glue then neither moves the
//!   desktop's cursor nor lets it move the game's (bevy_winit `hardware_input::
//!   set_virtual_cursor`), and the pointer stays awake whatever the controllers press
//!   (nvf_play `pad::pointer::PadPointer::set_laser`). The trigger is not the pad's right
//!   trigger meanwhile.
//! - With the Pip-Boy on the arm, the laser's ray in the world is its pointer (nvf_play
//!   `HandPointer`, nvforever `pipboy_arm`), the trigger again the left button. The ray
//!   leaves from just behind the right index fingertip, so the finger also works the
//!   screen and its buttons by touch, as Reborn's Pip-Boy touch [observed: README "the
//!   right index finger works its screen and buttons"; vr_pipboy_touch.h `TouchDistance`
//!   0.008, `ReleaseDistance` 0.015, `HoverDistance` 0.08, vr_pipboy_touch_game.h `RayBack`
//!   0.05]: within 8 mm of the glass it touches, 15 mm away it lets go, and the touch is a
//!   phone's (vr/pipboy_touch.rs): a tap clicks, a slide scrolls, a long press is the right
//!   button, a slide on a map drags it and a double tap's slide zooms it.
//! - The press goes into the game's mouse buttons after the input device is chosen
//!   (nvf_play `pad::device::automatic`), so the trigger keeps the device the controller.
//! - The laser is drawn only while a menu is open, in the interface's colour; during play
//!   the right hand shows no line [owner 2026-12-21] (vr/input.rs).

use bevy::input::mouse::{MouseButton, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::window::{CursorMoved, PrimaryWindow};

use openxr as xr;

use super::input::VrInput;
use super::{UNITS_PER_METER, VrState};

/// The trigger presses past this and lets go under the second (Reborn's 55 % and 40 %).
const PRESS: f32 = 0.55;
const RELEASE: f32 = 0.4;

/// The Pip-Boy touch's distances from the glass (metres), and how far behind the fingertip
/// the ray starts (module notes).
const TOUCH: f32 = 0.008;
const TOUCH_RELEASE: f32 = 0.015;
const RAY_BACK: f32 = 0.05;
/// How far the laser moves on the panel (a share of it) before it takes the pointer back
/// from the stick and the buttons (Reborn's `MoveThreshold`).
const MOVE_THRESHOLD: f32 = 0.03;

/// Whether the finger touches the Pip-Boy's glass this frame: `distance` from it (metres,
/// negative behind it), `touching` last frame.
pub fn finger_touches(distance: Option<f32>, touching: bool) -> bool {
    distance.is_some_and(|d| if touching { d <= TOUCH_RELEASE } else { d <= TOUCH })
}

/// The laser this frame.
#[derive(Resource, Default)]
pub struct VrLaser {
    /// Each hand's laser on the panel this frame (left, right), stage space: its origin,
    /// direction and the distance to the panel where it meets it.
    pub beams: [Option<(Vec3, Vec3, Option<f32>)>; 2],
    /// The hand that has the pointer (0 left, 1 right); 1 until the left one clicks.
    pub hand: Option<usize>,
    /// The triggers were held last frame (left, right).
    held: [bool; 2],
    /// Where the pointer rested when the stick or the buttons took over.
    rest: Option<Vec2>,
    /// Points at the interface panel in a menu.
    pub on_panel: bool,
    /// Points the Pip-Boy's pointer on the arm.
    pub on_pipboy: bool,
    /// A menu is open (the panel's, or the Pip-Boy on the arm): the laser is drawn.
    pub menus: bool,
    /// Where on the panel (metres from its centre, x right, y up), for the laser's length.
    pub hit: Option<(Vec2, f32)>,
    at: Option<Vec2>,
    pressed: bool,
    owned: bool,
    said: bool,
    /// The trigger is held past its press (the laser's click).
    trigger: bool,
    /// The right index finger touches the Pip-Boy's glass.
    pub touching: bool,
    said_touch: bool,
    /// The touch's gestures, and the right button a long press holds for a frame.
    touch: super::pipboy_touch::FingerTouch,
    right: bool,
    said_gestures: Vec<&'static str>,
}

/// Where a ray (stage space) meets the panel (pose and size, stage space, metres): the point
/// on it from its centre (x right, y up, metres) and the distance along the ray, when within.
pub fn panel_hit(origin: Vec3, dir: Vec3, pose: &Transform, size: Vec2) -> Option<(Vec2, f32)> {
    let normal = pose.rotation * Vec3::Z;
    let denom = dir.dot(normal);
    if denom.abs() < 1e-5 {
        return None;
    }
    let t = (pose.translation - origin).dot(normal) / denom;
    if t <= 0.0 {
        return None;
    }
    let local = pose.rotation.inverse() * (origin + dir * t - pose.translation);
    (local.x.abs() <= size.x * 0.5 && local.y.abs() <= size.y * 0.5).then(|| (Vec2::new(local.x, local.y), t))
}

/// The laser's width and its dot's side (metres), and its length with nothing to meet.
const WIDTH: f32 = 0.004;
const DOT: f32 = 0.014;
const FREE_LENGTH: f32 = 1.5;

/// The laser as quads (stage space, metres): a ribbon from `origin` along `dir` to where it
/// meets the panel (`hit`, the distance) turned to face the `head`, and a dot on the panel
/// there, lying as the panel (`panel`) does.
pub fn quads(origin: Vec3, dir: Vec3, hit: Option<f32>, head: Vec3, panel: Quat) -> Vec<super::render::PanelQuad> {
    let length = hit.unwrap_or(FREE_LENGTH);
    let along = dir.normalize_or(Vec3::NEG_Z);
    let mid = origin + along * (length * 0.5);
    let towards = head - mid;
    let normal = (towards - along * towards.dot(along)).normalize_or(Vec3::Y);
    // A quad's own x along the ray, z towards the viewer.
    let rot = Quat::from_mat3(&Mat3::from_cols(along, normal.cross(along), normal)).normalize();
    let posef = |at: Vec3, q: Quat| xr::Posef { orientation: xr::Quaternionf { x: q.x, y: q.y, z: q.z, w: q.w }, position: xr::Vector3f { x: at.x, y: at.y, z: at.z } };
    let quad = |at, q, size| super::render::PanelQuad { pose: posef(at, q), size, crop: None, solid: true };
    let mut out = vec![quad(mid, rot, Vec2::new(length, WIDTH))];
    if let Some(t) = hit {
        out.push(quad(origin + along * t, panel, Vec2::splat(DOT)));
    }
    out
}

/// The window's point (logical pixels, from the top left) for a point on the panel.
pub fn window_point(at: Vec2, size: Vec2, window: Vec2) -> Vec2 {
    Vec2::new((at.x / size.x + 0.5) * window.x, (0.5 - at.y / size.y) * window.y)
}

/// After the device is chosen, before the pointer is read (vr/input.rs registers it).
#[allow(clippy::too_many_arguments)]
pub fn point(
    mut laser: ResMut<VrLaser>,
    vr: Res<VrInput>,
    state: Res<VrState>,
    info: Res<super::XrFrameInfo>,
    (play, paused, vats, pip): (
        Option<Res<State<nvf_play::PlayState>>>,
        Option<Res<nvf_play::pause::Paused>>,
        Option<Res<nvf_play::vats_mode::VatsMode>>,
        Option<Res<nvf_play::pipboy::PipBoy>>,
    ),
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut moved: MessageWriter<CursorMoved>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut pad_pointer: Option<ResMut<nvf_play::pad::pointer::PadPointer>>,
    mut hand: ResMut<nvf_play::HandPointer>,
    (time, mut wheel): (Res<Time<Real>>, MessageWriter<MouseWheel>),
) {
    let l = &mut *laser;
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0);
    let choosing = vats.is_some_and(|v| v.phase == nvf_play::vats_mode::Phase::Marking);
    let on_arm = pip.as_ref().is_some_and(|p| p.open() && p.frame == nvf_play::pipboy::Frame::Device);
    let menus = !playing || choosing;
    let loading = play.as_ref().is_some_and(|s| *s.get() == nvf_play::PlayState::Loading);
    l.menus = (!playing && !loading) || on_arm;
    // The Pip-Boy on the arm: the ray in the world, from just behind the index fingertip
    // (vr/hand_hud.rs `FINGERTIP`) along the hand; the finger's distance to the glass is
    // where the ray met it last frame, less the step back.
    let finger = vr.frame(1).filter(|_| state.tracking);
    let distance = hand.ray.and(hand.hit).map(|t| t / UNITS_PER_METER - RAY_BACK);
    // Where the finger is on the glass (metres) and on the canvas, from last frame's ray.
    let on_glass = hand.ray.zip(hand.hit).zip(hand.at).map(|(((o, d), t), c)| ((o + d * t) / UNITS_PER_METER, c));
    hand.ray = None;
    l.on_pipboy = false;
    if let (true, Some(r)) = (on_arm, finger) {
        let yaw = Quat::from_rotation_y(state.yaw_base);
        let c = state.center.unwrap_or(Vec3::ZERO);
        let dir = r.rotation * Vec3::NEG_Z;
        let tip = r.translation + r.rotation * super::hand_hud::FINGERTIP;
        let origin = state.eye_base() + yaw * ((tip - dir * RAY_BACK - c) * UNITS_PER_METER);
        hand.ray = Some((origin, yaw * dir));
        l.on_pipboy = true;
    }
    l.touching = l.on_pipboy && finger_touches(distance, l.touching);
    if l.touching && !l.said_touch {
        l.said_touch = true;
        info!("VR: the right index finger touches the Pip-Boy's screen");
    }
    // A menu on the panel: the window's pointer, from the laser of the hand that last
    // pulled its trigger on it (Reborn's two lasers, `VrMenuPointer`).
    l.hit = None;
    l.beams = [None; 2];
    let mut active = l.hand.unwrap_or(1);
    let squeezed = [vr.trigger_l, vr.trigger_r];
    let now: [bool; 2] = std::array::from_fn(|i| if l.held[i] { squeezed[i] > RELEASE } else { squeezed[i] > PRESS });
    let fresh: [bool; 2] = std::array::from_fn(|i| now[i] && !l.held[i]);
    l.held = now;
    let pip_up = pip.as_ref().is_some_and(|p| p.phase != nvf_play::pipboy::Phase::Down);
    if let (false, true, false, Some((pose, size))) = (on_arm, menus, pip_up || loading, info.panel) {
        let pose = Transform::from_translation(Vec3::new(pose.position.x, pose.position.y, pose.position.z))
            .with_rotation(Quat::from_xyzw(pose.orientation.x, pose.orientation.y, pose.orientation.z, pose.orientation.w));
        let mut hits = [None; 2];
        for (i, h) in [vr.hand_l, vr.hand_r].into_iter().enumerate() {
            let Some(h) = h.filter(|_| state.tracking) else { continue };
            let dir = h.rotation * Vec3::NEG_Z;
            hits[i] = panel_hit(h.translation, dir, &pose, size);
            l.beams[i] = Some((h.translation, dir, hits[i].map(|(_, t)| t)));
        }
        for i in 0..2 {
            if fresh[i] && hits[i].is_some() {
                active = i;
            }
        }
        if hits[active].is_none() && hits[1 - active].is_some() {
            active = 1 - active;
        }
        l.hand = Some(active);
        l.hit = hits[active];
        // The stick or a button moving the menu's selection leaves the pointer where it is
        // until the laser moves or clicks.
        let pad = vr.move_stick.length() >= 0.5 || vr.a || vr.b || vr.x || vr.y || vr.dpad.iter().any(|d| *d);
        if let Some((at, _)) = l.hit {
            let uv = at / size;
            if pad {
                l.rest = Some(uv);
            } else if l.rest.is_some_and(|r| r.distance(uv) >= MOVE_THRESHOLD) || fresh[active] {
                l.rest = None;
            }
        }
        if let (Some((at, _)), None, Ok((entity, mut window))) = (l.hit, l.rest, windows.single_mut()) {
            let logical = Vec2::new(window.width(), window.height());
            let p = window_point(at, size, logical);
            if !l.owned {
                l.owned = true;
                bevy::winit::hardware_input::set_virtual_cursor(true);
            }
            if l.at.is_none_or(|a| a.distance(p) > 0.25) {
                let delta = l.at.map(|a| p - a);
                window.set_cursor_position(Some(p));
                moved.write(CursorMoved { window: entity, position: p, delta });
                l.at = Some(p);
            }
        }
    }
    l.on_panel = l.hit.is_some();
    if !l.on_panel && l.owned {
        // Off the panel: the pointer points at nothing; out of the menus the desktop's
        // mouse has the window's cursor again.
        if let Ok((_, mut window)) = windows.single_mut() {
            if l.at.take().is_some() {
                window.set_cursor_position(None);
            }
        }
        if !menus || l.beams == [None; 2] {
            l.owned = false;
            bevy::winit::hardware_input::set_virtual_cursor(false);
        }
    }
    let aims = l.on_panel || l.on_pipboy;
    if let Some(p) = pad_pointer.as_deref_mut() {
        p.set_laser(aims);
    }
    // The trigger, or the finger on the Pip-Boy's glass: the mouse's left button, pressed
    // only while aiming.
    l.trigger = now[if l.on_pipboy { 1 } else { active }];
    let gesture = l.touch.update(super::pipboy_touch::TouchInput { touching: l.touching, at: on_glass, map: hand.map, dt: time.delta_secs() });
    if let Some(s) = gesture.said.filter(|s| !l.said_gestures.contains(s)) {
        l.said_gestures.push(s);
        info!("VR: Pip-Boy touch: {s}");
    }
    // Reborn's pulses in the pointing hand: a tap, a wheel notch, a long press.
    if gesture.right {
        super::haptics::pulse(super::haptics::RIGHT, 0.6, 15);
    } else if gesture.wheel != 0 {
        super::haptics::pulse(super::haptics::RIGHT, 0.15, 15);
    } else if gesture.left && !l.pressed {
        super::haptics::pulse(super::haptics::RIGHT, 0.35, 15);
    }
    let down = l.trigger || gesture.left;
    // A long press: the right button for a frame.
    if gesture.right && l.on_pipboy {
        mouse.press(MouseButton::Right);
        l.right = true;
    } else if std::mem::take(&mut l.right) {
        mouse.release(MouseButton::Right);
    }
    if gesture.wheel != 0 && l.on_pipboy {
        if let Ok((entity, _)) = windows.single() {
            wheel.write(MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y: gesture.wheel as f32, window: entity, phase: TouchPhase::Moved });
        }
    }
    if down && !l.pressed && aims {
        mouse.press(MouseButton::Left);
        l.pressed = true;
        if let Some(p) = l.at {
            info!("VR: the laser clicks at {:.0},{:.0} of the window", p.x, p.y);
        }
    } else if !down && l.pressed {
        mouse.release(MouseButton::Left);
        l.pressed = false;
    }
    if aims && !l.said {
        l.said = true;
        info!("VR: a controller's laser points at the {}", if l.on_pipboy { "Pip-Boy" } else { "interface" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_finger_touches_the_glass_at_8_mm_and_lets_go_at_15() {
        assert!(!finger_touches(None, false));
        assert!(!finger_touches(Some(0.012), false), "hovering");
        assert!(finger_touches(Some(0.007), false));
        assert!(finger_touches(Some(0.012), true), "kept until 15 mm");
        assert!(!finger_touches(Some(0.02), true));
        assert!(finger_touches(Some(-0.03), true), "pressed into the glass, still touching");
        assert!(!finger_touches(None, true), "through the screen and past it: let go");
    }

    #[test]
    fn the_laser_ends_on_the_panel_with_a_dot() {
        let q = quads(Vec3::ZERO, Vec3::NEG_Z, Some(1.2), Vec3::new(0.0, 0.4, 0.2), Quat::IDENTITY);
        assert_eq!(q.len(), 2);
        assert!((q[0].size.x - 1.2).abs() < 1e-6 && (q[0].pose.position.z + 0.6).abs() < 1e-6, "half way");
        let r = &q[0].pose.orientation;
        let r = Quat::from_xyzw(r.x, r.y, r.z, r.w);
        assert!((r * Vec3::X).abs_diff_eq(Vec3::NEG_Z, 1e-5), "along the ray");
        assert!((r * Vec3::Z).y > 0.9, "facing the head above it");
        assert!((q[1].pose.position.z + 1.2).abs() < 1e-6);
        assert_eq!(quads(Vec3::ZERO, Vec3::NEG_Z, None, Vec3::Y, Quat::IDENTITY).len(), 1);
    }

    #[test]
    fn a_ray_meets_the_panel_where_it_points_and_the_window_point_follows() {
        // The panel 1.6 m ahead (-Z) of the origin, 1.3 by 0.73 m, facing back.
        let pose = Transform::from_translation(Vec3::new(0.0, 1.6, -1.6));
        let size = Vec2::new(1.3, 0.73);
        let (at, t) = panel_hit(Vec3::new(0.0, 1.6, 0.0), Vec3::NEG_Z, &pose, size).unwrap();
        assert!(at.length() < 1e-5 && (t - 1.6).abs() < 1e-5);
        let up_right = Vec3::new(0.5, 0.3, -1.6).normalize();
        let (at, _) = panel_hit(Vec3::new(0.0, 1.6, 0.0), up_right, &pose, size).unwrap();
        assert!((at - Vec2::new(0.5, 0.3)).length() < 1e-4);
        let win = Vec2::new(1920.0, 1080.0);
        let p = window_point(at, size, win);
        assert!(p.x > 960.0 && p.y < 540.0, "right and up of the middle: {p}");
        assert_eq!(window_point(Vec2::new(-0.65, 0.365), size, win), Vec2::ZERO);
        // Past its edge, behind, or along it: nothing.
        assert!(panel_hit(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.9, 0.0, -1.0).normalize(), &pose, size).is_none());
        assert!(panel_hit(Vec3::new(0.0, 1.6, 0.0), Vec3::Z, &pose, size).is_none());
        assert!(panel_hit(Vec3::new(0.0, 1.6, 0.0), Vec3::X, &pose, size).is_none());
    }
}
