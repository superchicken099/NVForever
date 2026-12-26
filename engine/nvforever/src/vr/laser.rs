//! The right controller's laser on the interface (vr/mod.rs), as FNVVR Reborn drives its
//! menus, dialogue and terminals [observed: the fork owner's FNVVR fork, README "Menus, dialogues
//! ... on panels in front of you, driven by the controllers' lasers"; vr_menu_pointer.h].
//!
//! - In a menu the laser's point on the interface panel (vr/stereo.rs, the runtime's quad
//!   layer) is the game's pointer: the window's cursor position is set there, so every menu
//!   that follows the mouse follows the laser (hover, the rows, the buttons), and the right
//!   trigger is the mouse's left button. The vendored window glue neither moves the
//!   desktop's cursor nor lets it move the game's (bevy_winit `hardware_input::
//!   set_virtual_cursor`, on for the whole VR run: vr/input_lock.rs), and the pointer stays
//!   awake whatever the controllers press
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
//! - The laser is drawn only while a menu is open, in the interface's colour, with a round dot
//!   where it points ([`draw`]); during play the right hand shows no line [the fork owner 2026-12-21] (vr/input.rs).

use bevy::input::mouse::{MouseButton, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::window::{CursorMoved, PrimaryWindow};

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
    pub beams: [Option<Beam>; 2],
    /// How a dot off the panel lies, on what the laser meets there (stage space: the Caravan
    /// table's cards, vr/caravan_table.rs), and how far that is (metres), as of last frame:
    /// the panel behind it is not pointed at.
    pub lying: [Option<Quat>; 2],
    pub blocked: [Option<f32>; 2],
    /// The hand that has the pointer (0 left, 1 right); 1 until the left one clicks.
    pub hand: Option<usize>,
    /// The triggers were held last frame (left, right).
    held: [bool; 2],
    /// Where the pointer rested when the stick or the buttons took over.
    rest: Option<Vec2>,
    /// Points at the interface panel in a menu, or at what the menu has standing in the room
    /// (vr/room_menu.rs).
    pub on_panel: bool,
    /// What of the room's it points at, and where on it.
    room: Option<(super::room_menu::Thing, Vec2)>,
    /// Points the Pip-Boy's pointer on the arm.
    pub on_pipboy: bool,
    /// Points at Roulette's felt: its trigger is the stake's, not the pointer's click.
    pub keeps_triggers: bool,
    staked: bool,
    /// A trigger that closed at the slot machine's lever, until it opens (left, right): it
    /// clicks nothing and changes no bet (vr/slot_lever.rs; Reborn's `keepsTrigger`).
    pub at_lever: [bool; 2],
    /// Nothing under the pointer takes a click, in a menu whose own buttons the triggers are
    /// ([`over_nothing`]).
    over_nothing: bool,
    /// A trigger pulled over nothing to click is the pad's until it opens (left, right): the
    /// slot machine's bets, a side of the barter (Reborn's `m_padTriggers`; its changelog,
    /// "a trigger pressed over nothing to click acts as the gamepad's trigger").
    pub pads: [bool; 2],
    /// X is the left laser's click this frame (in a conversation or on the companion wheel),
    /// and A the right one's (on the wheel), not the pad's buttons (Reborn's `xClicks`,
    /// `aClicks`).
    pub x_clicks: bool,
    pub a_clicks: bool,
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

/// A controller's laser: where it starts, where it goes (stage space, metres) and how far it
/// is to what it meets.
pub type Beam = (Vec3, Vec3, Option<f32>);

/// The beam's width and the dot's across (metres), and the beam's length with nothing to meet.
const WIDTH: f32 = 0.004;
const DOT: f32 = 0.009;
const FREE_LENGTH: f32 = 1.5;
/// A beam passing the eyes nearer than this is not drawn (metres): a few millimetres wide, it
/// would cover much of the view there.
const NEAR_EYES: f32 = 0.10;

/// The lasers' picture (pixels): a strip for each hand's beam, and under them the dot and an
/// empty square as large.
pub const SHEET: UVec2 = UVec2::new(1024, 56);
const STRIP: u32 = 8;
const SQUARE: u32 = 32;
const SQUARE_TOP: u32 = 20;
/// A pixel of a strip and of the dot's square (metres): 2 m of beam, and a square of 24 mm.
const STRIP_PIXEL: f32 = 0.002;
const DOT_PIXEL: f32 = 0.024 / SQUARE as f32;

/// What the lasers' picture shows this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sheet {
    /// sRGB, premultiplied by its alpha.
    pub color: [u8; 4],
    /// Each hand's beam: how far along its strip it goes, and how wide it is (pixels).
    beams: [(u32, f32); 2],
}

impl Sheet {
    /// Its pixels, row by row from the top.
    pub fn paint(&self) -> Vec<u8> {
        let mut pixels = vec![0u8; (SHEET.x * SHEET.y * 4) as usize];
        let mut put = |x: u32, y: u32, share: f32| {
            let at = ((y * SHEET.x + x) * 4) as usize;
            for (p, c) in pixels[at..at + 4].iter_mut().zip(self.color) {
                *p = (f32::from(c) * share).round() as u8;
            }
        };
        // How much of a pixel lies within `half` of the middle, `off` pixels away.
        let within = |off: f32, half: f32| (half + 0.5 - off.abs()).clamp(0.0, 1.0);
        for (hand, (end, wide)) in (0u32..).zip(self.beams) {
            for y in 0..STRIP {
                let share = within(y as f32 + 0.5 - STRIP as f32 / 2.0, wide / 2.0);
                for x in 0..end.min(SHEET.x) {
                    put(x, hand * STRIP + y, share);
                }
            }
        }
        let middle = Vec2::splat(SQUARE as f32 / 2.0);
        for y in 0..SQUARE {
            for x in 0..SQUARE {
                let off = (Vec2::new(x as f32, y as f32) + 0.5 - middle).length();
                put(x, SQUARE_TOP + y, within(off, DOT / 2.0 / DOT_PIXEL));
            }
        }
        pixels
    }
}

/// Both lasers as quads and the picture they show: for each hand a ribbon from its controller
/// to what it meets, turned to face the `head`, and a round dot there, lying as that does
/// (`lying`).
///
/// Always the same four quads in the same order, each with its picture's own proportions: a
/// beam ends where its strip is no longer painted, and what is not to be seen shows nothing.
/// In the first playtest in a headset (2026-12-25) the lasers sometimes covered much of the
/// view for a moment. A dot came and went with what its beam met, and the layers after it
/// moved up one place; a runtime that shows a layer with the last one's size or picture for a
/// frame draws a beam's 1.5 m by 4 mm as a square of 1.5 m [hypothesis].
pub fn draw(beams: [Option<Beam>; 2], lying: [Quat; 2], head: Vec3, color: [u8; 4]) -> ([super::render::PanelQuad; 4], Sheet) {
    let mut sheet = Sheet { color, ..default() };
    let quads = [0, 1].map(|i| {
        let (origin, dir, hit) = beams[i].unwrap_or((head + Vec3::NEG_Y, Vec3::NEG_Y, None));
        let along = dir.normalize_or(Vec3::NEG_Z);
        let length = hit.unwrap_or(FREE_LENGTH);
        // A beam longer than the strip has it stretched whole times, both ways.
        let pixel = STRIP_PIXEL * (length / (SHEET.x as f32 * STRIP_PIXEL)).ceil().max(1.0);
        let size = Vec2::new(SHEET.x as f32, STRIP as f32) * pixel;
        if beams[i].is_some() && super::reload::distance_to_segment(head, origin, along, length) > NEAR_EYES {
            sheet.beams[i] = ((length / pixel).round() as u32, WIDTH / pixel);
        }
        let mid = origin + along * (length * 0.5);
        let towards = (head - mid).reject_from_normalized(along);
        let normal = towards.try_normalize().unwrap_or_else(|| along.any_orthonormal_vector());
        // A quad's own x along the ray, z towards the viewer.
        let turn = Quat::from_mat3(&Mat3::from_cols(along, normal.cross(along), normal)).normalize();
        let quad = |at: Vec3, turn: Quat, size: Vec2, [x, y, w, h]: [u32; 4]| super::render::PanelQuad {
            pose: super::hand_hud::posef(&Transform::from_translation(at).with_rotation(turn)),
            size,
            crop: Some([x, y, w, h].map(|v| v as i32)),
            laser: true,
        };
        let dot = if hit.is_some() { 0 } else { SQUARE };
        [
            quad(origin + along * (size.x * 0.5), turn, size, [0, i as u32 * STRIP, SHEET.x, STRIP]),
            quad(origin + along * length, lying[i], Vec2::splat(SQUARE as f32 * DOT_PIXEL), [dot, SQUARE_TOP, SQUARE, SQUARE]),
        ]
    });
    let [[a, b], [c, d]] = quads;
    ([a, b, c, d], sheet)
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
    (time, mut wheel, script, companions): (Res<Time<Real>>, MessageWriter<MouseWheel>, Option<Res<nvf_play::script::ScriptState>>, Option<Res<nvf_play::companion_wheel::WheelScreen>>),
    (roulette, felt, mut room, message, lever): (
        Option<Res<nvf_play::roulette::RouletteScreen>>,
        Option<Res<nvf_play::roulette::RoulettePointer>>,
        ResMut<super::room_menu::RoomMenu>,
        Option<Res<nvf_play::message_menu::MessagePanel>>,
        Res<super::slot_lever::LeverHands>,
    ),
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
    l.room = None;
    let mut active = l.hand.unwrap_or(1);
    // X stands for the left laser's trigger while it points at the panel; A stays the pad's
    // away from the companion wheel.
    let companions = menus && companions.is_some_and(|w| w.0.is_some());
    let talking = menus && script.as_ref().and_then(|s| s.rt.as_ref()).is_some_and(|rt| rt.game.dialogue.is_some());
    let points = |i: usize| l.beams[i].is_some_and(|b| b.2.is_some());
    l.x_clicks = (companions || talking) && points(0);
    l.a_clicks = companions && points(1);
    let squeezed = [if l.x_clicks && vr.x { 1.0 } else { vr.trigger_l }, if l.a_clicks && vr.a { 1.0 } else { vr.trigger_r }];
    for (i, s) in [vr.trigger_l, vr.trigger_r].into_iter().enumerate() {
        l.at_lever[i] = s > RELEASE && (l.at_lever[i] || (!l.held[i] && lever.near[i]));
    }
    let squeezed: [f32; 2] = std::array::from_fn(|i| if l.at_lever[i] { 0.0 } else { squeezed[i] });
    l.beams = [None; 2];
    l.lying = [None; 2];
    let now: [bool; 2] = std::array::from_fn(|i| if l.held[i] { squeezed[i] > RELEASE } else { squeezed[i] > PRESS });
    let fresh: [bool; 2] = std::array::from_fn(|i| now[i] && !l.held[i]);
    l.held = now;
    let pip_up = pip.as_ref().is_some_and(|p| p.phase != nvf_play::pipboy::Phase::Down);
    if let (false, true, false, Some((pose, size))) = (on_arm, menus, pip_up || loading, info.panel) {
        let pose = Transform::from_translation(Vec3::new(pose.position.x, pose.position.y, pose.position.z))
            .with_rotation(Quat::from_xyzw(pose.orientation.x, pose.orientation.y, pose.orientation.z, pose.orientation.w));
        let mut hits = [None; 2];
        let mut met = [None; 2];
        let boxed = message.is_some_and(|m| m.view.is_some());
        for (i, h) in [vr.hand_l, vr.hand_r].into_iter().enumerate() {
            let Some(h) = h.filter(|_| state.tracking) else { continue };
            let dir = h.rotation * Vec3::NEG_Z;
            hits[i] = panel_hit(h.translation, dir, &pose, size).filter(|(_, t)| l.blocked[i].is_none_or(|b| *t < b) && (!room.alone || boxed));
            // What the menu has in the room, when it is nearer; none of it under a message box.
            met[i] = room.meet(h.translation, dir).filter(|m| !boxed && l.blocked[i].is_none_or(|b| m.far < b) && hits[i].is_none_or(|(_, t)| m.far < t));
            if let Some(m) = met[i] {
                hits[i] = None;
                l.lying[i] = Some(m.lying);
            }
            l.beams[i] = Some((h.translation, dir, met[i].map(|m| m.far).or(hits[i].map(|(_, t)| t))));
        }
        for i in 0..2 {
            if fresh[i] && (hits[i].is_some() || met[i].is_some()) {
                active = i;
            }
        }
        let points = |i: usize| hits[i].is_some() || met[i].is_some();
        if !points(active) && points(1 - active) {
            active = 1 - active;
        }
        for i in 0..2 {
            l.pads[i] = now[i] && (l.pads[i] || (fresh[i] && hits[i].is_some() && l.over_nothing));
        }
        l.hand = Some(active);
        l.hit = hits[active];
        l.room = met[active].map(|m| (m.thing, m.uv));
        // The stick or a button moving the menu's selection leaves the pointer where it is
        // until the laser moves or clicks.
        let pad = l.pads != [false; 2] || vr.move_stick.length() >= 0.5 || (vr.a && !l.a_clicks) || vr.b || (vr.x && !l.x_clicks) || vr.y || vr.dpad.iter().any(|d| *d);
        if let Some(uv) = l.hit.map(|(at, _)| at / size).or(l.room.map(|(_, uv)| uv)) {
            if pad {
                l.rest = Some(uv);
            } else if l.rest.is_some_and(|r| r.distance(uv) >= MOVE_THRESHOLD) || fresh[active] {
                l.rest = None;
            }
        }
        if let (Some((at, _)), None, Ok((entity, mut window))) = (l.hit, l.rest, windows.single_mut()) {
            let logical = Vec2::new(window.width(), window.height());
            let p = window_point(at, size, logical);
            l.owned = true;
            if l.at.is_none_or(|a| a.distance(p) > 0.25) {
                let delta = l.at.map(|a| p - a);
                window.set_cursor_position(Some(p));
                moved.write(CursorMoved { window: entity, position: p, delta });
                l.at = Some(p);
            }
        }
    }
    l.on_panel = l.hit.is_some() || l.room.is_some();
    let there = l.room.filter(|_| l.rest.is_none());
    if room.at != there {
        room.at = there;
    }
    // On Roulette's felt the laser moves the chip's marker and the triggers stay the stake's
    // (right raises, left lowers); A places the chip and Y takes it back (Reborn's
    // `surfaceKeepsTriggers`).
    l.keeps_triggers = l.on_panel && roulette.is_some_and(|r| r.0.as_ref().is_some_and(|s| s.help.is_none())) && felt.is_some_and(|f| f.point.is_some());
    if l.hit.is_none() && l.owned {
        // Off the panel the pointer points at nothing. The desktop's mouse never has the
        // window's cursor in VR (vr/input_lock.rs).
        if let Ok((_, mut window)) = windows.single_mut() {
            if l.at.take().is_some() {
                window.set_cursor_position(None);
            }
        }
        l.pads = [false; 2];
        if !menus || l.beams == [None; 2] {
            l.owned = false;
        }
    }
    let aims = l.on_panel || l.on_pipboy;
    if let Some(p) = pad_pointer.as_deref_mut() {
        p.set_laser(aims);
    }
    // The trigger, or the finger on the Pip-Boy's glass: the mouse's left button, pressed
    // only while aiming.
    l.trigger = if l.on_pipboy { now[1] } else { now[active] && !l.pads[active] };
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
    // A trigger pulled for the stake clicks nothing the laser comes to while it is held.
    l.staked = down && (l.staked || (l.keeps_triggers && !l.pressed));
    if down && !l.pressed && aims && !l.staked {
        mouse.press(MouseButton::Left);
        l.pressed = true;
        if let Some((thing, uv)) = l.room {
            info!("VR: the laser clicks {thing:?} at {:.2},{:.2}", uv.x, uv.y);
        } else if let Some(p) = l.at {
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

/// Whether the pointer is over nothing that takes a click, in the menus that bind the pad's
/// triggers to buttons of their own: the casino's games, Caravan, the containers and
/// traders and the tutorials' pages (`pad::menu_buttons`). At the frame's end, for the next frame's laser.
#[allow(clippy::type_complexity)]
pub fn over_nothing(
    mut laser: ResMut<VrLaser>,
    (blackjack, roulette, slots, caravan, menu): (
        Option<Res<nvf_play::blackjack::BlackjackScreen>>,
        Option<Res<nvf_play::roulette::RouletteScreen>>,
        Option<Res<nvf_play::slots::SlotsScreen>>,
        Option<Res<nvf_play::caravan::CaravanScreen>>,
        Option<Res<nvf_play::menu::ActiveMenu>>,
    ),
    script: Option<Res<nvf_play::script::ScriptState>>,
    nodes: Query<&nvf_play::ui_pointer::PointerState, Without<nvf_play::tiles::menus::ModalSheet>>,
) {
    let binds = blackjack.is_some_and(|s| s.0.is_some())
        || roulette.is_some_and(|s| s.0.is_some())
        || slots.is_some_and(|s| s.0.is_some())
        || caravan.is_some_and(|s| s.0.is_some())
        || menu.is_some_and(|m| m.0.is_some())
        || script.as_ref().and_then(|s| s.rt.as_ref()).is_some_and(|rt| !rt.game.tutorial.is_empty());
    let over = || nodes.iter().any(|p| *p != nvf_play::ui_pointer::PointerState::None) || script.as_ref().and_then(|s| s.rt.as_ref()).is_some_and(|rt| rt.game.ui_pointer.over.is_some());
    let nothing = binds && !over();
    if laser.over_nothing != nothing {
        laser.over_nothing = nothing;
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

    const COLOR: [u8; 4] = [200, 100, 50, 217];

    fn at(q: &super::super::render::PanelQuad) -> Transform {
        super::super::xr::pose_to_transform(&q.pose, 1.0)
    }

    /// The alpha of a pixel of the picture.
    fn alpha(sheet: &Sheet, x: u32, y: u32) -> u8 {
        sheet.paint()[((y * SHEET.x + x) * 4 + 3) as usize]
    }

    #[test]
    fn the_laser_ends_on_the_panel_with_a_dot() {
        let head = Vec3::new(0.0, 0.4, 0.2);
        let (q, sheet) = draw([None, Some((Vec3::ZERO, Vec3::NEG_Z, Some(1.2)))], [Quat::IDENTITY; 2], head, COLOR);
        // The right hand's: the ribbon from the controller, along the ray, facing the head above it.
        let beam = at(&q[2]);
        assert!((beam.translation + beam.rotation * Vec3::NEG_X * (q[2].size.x / 2.0)).length() < 1e-5, "from the controller");
        assert!((beam.rotation * Vec3::X).abs_diff_eq(Vec3::NEG_Z, 1e-5), "along the ray");
        assert!((beam.rotation * Vec3::Z).y > 0.9, "facing the head above it");
        assert_eq!(sheet.beams, [(0, 0.0), (600, 2.0)], "1.2 m of 2 mm pixels, 4 mm wide");
        assert_eq!((alpha(&sheet, 599, STRIP + 3), alpha(&sheet, 600, STRIP + 3), alpha(&sheet, 599, STRIP + 1)), (217, 0, 0));
        assert_eq!(alpha(&sheet, 10, 3), 0, "no beam of the left hand");
        // The dot, where the beam ends.
        assert!(at(&q[3]).translation.abs_diff_eq(Vec3::new(0.0, 0.0, -1.2), 1e-6));
        assert_eq!(q[3].crop, Some([0, SQUARE_TOP as i32, 32, 32]));
        assert_eq!(q[1].crop, Some([32, SQUARE_TOP as i32, 32, 32]), "the empty square");
    }

    #[test]
    fn the_dot_is_round_and_small() {
        let sheet = Sheet { color: COLOR, ..default() };
        let across = |y: u32| (0..SQUARE).filter(|&x| alpha(&sheet, x, SQUARE_TOP + y) > 108).count() as f32 * DOT_PIXEL;
        assert!((across(16) - DOT).abs() < 0.001, "{} m across the middle", across(16));
        assert!(across(11) < 0.8 * DOT && across(11) > 0.0, "narrower towards its top: {}", across(11));
        for i in 0..SQUARE {
            assert_eq!((alpha(&sheet, i, SQUARE_TOP), alpha(&sheet, 0, SQUARE_TOP + i)), (0, 0), "nothing at the square's edges");
            assert_eq!(alpha(&sheet, SQUARE + i, SQUARE_TOP + 16), 0, "the empty square");
        }
    }

    #[test]
    fn the_lasers_layers_never_change_their_order_or_their_proportions() {
        let head = Vec3::new(0.0, 1.6, 0.0);
        let hand = Vec3::new(0.2, 1.2, -0.3);
        let ahead = Vec3::NEG_Z;
        for left in [None, Some((-hand, ahead, None)), Some((hand, ahead, Some(0.9))), Some((hand, ahead, Some(5.0)))] {
            for right in [None, Some((hand, ahead, None)), Some((hand, ahead, Some(0.0))), Some((hand, (head - hand).normalize(), Some(1.0)))] {
                let (q, sheet) = draw([left, right], [Quat::IDENTITY; 2], head, COLOR);
                assert_eq!(sheet.paint().len(), (SHEET.x * SHEET.y * 4) as usize);
                for (i, q) in q.iter().enumerate() {
                    let c = q.crop.unwrap();
                    assert!((q.size.x / q.size.y - c[2] as f32 / c[3] as f32).abs() < 1e-3, "{i}: as its picture");
                    assert!(q.size.y < 0.1, "{i}: {:?}", q.size);
                    assert_eq!(c[3], if i % 2 == 0 { STRIP as i32 } else { SQUARE as i32 }, "{i}: a beam, then its dot");
                    let p = at(q);
                    assert!(p.translation.is_finite() && p.rotation.is_normalized(), "{i}: {p:?}");
                }
            }
        }
    }

    #[test]
    fn a_beam_across_the_eyes_is_not_drawn_but_its_dot_is() {
        let head = Vec3::new(0.0, 1.6, 0.0);
        // The controller beside the face, pointing ahead past the eyes.
        let (q, sheet) = draw([Some((Vec3::new(0.05, 1.6, 0.1), Vec3::NEG_Z, Some(1.7))), None], [Quat::IDENTITY; 2], head, COLOR);
        assert_eq!(sheet.beams[0], (0, 0.0));
        assert_eq!(q[1].crop.unwrap()[0], 0);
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
