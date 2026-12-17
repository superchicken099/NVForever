//! The Pip-Boy on the left wrist (vr/mod.rs), as FNVVR Reborn opens and holds it [observed:
//! the user's FNVVR fork, src/d3d9/vr/vr_pipboy_gaze.h and .cpp, vr_pipboy_float.h and .cpp,
//! vr_stereo_renderer.cpp `updatePipBoyGaze`]:
//!
//! - Looking at the left wrist opens the Pip-Boy: its screen within 25° of the head's
//!   forward axis, at most 0.7 m away, facing the head within 75°, for 0.3 s. After the
//!   Pip-Boy was open the player must look away before the gaze opens it again.
//! - Once open it floats: it stays where it came up, still in the room, while the head moves
//!   and the real hand goes down (Reborn's default, `d3d9.vrPipBoyFloat`). Bringing the
//!   wrist back up to where the gaze opens it (after it has left there, held 0.3 s, the
//!   Pip-Boy open at least 1 s) closes it, as do the controllers' back and Pip-Boy buttons;
//!   the gaze then opens nothing for 1 s.
//! - The right hand's grip pressed at the left wrist (within 20 cm of the screen) switches
//!   the Pip-Boy light, and grabs nothing.
//!
//! The screen's place on the left controller is Reborn's measure of the game's arm on it:
//! 0.221 m behind the controller, 0.038 m down and 0.080 m to the left, facing left and a
//! little down [observed: Reborn's log, FalloutNV_d3d9.log, "The Pip-Boy screen is
//! -0.221268 m forward, -0.0384744 m up and -0.0795749 m right of the left controller,
//! facing 0.0382759, -0.241239, -0.969711"]. The controller's frame is the grip's position
//! with the aim's orientation (vr/input.rs `VrInput::frame`).
//!
//! In NVForever the Pip-Boy comes up on the first-person arms' own clip in front of the
//! view; floating holds the arms' root where it was when the Pip-Boy began to come up,
//! with the view's pitch level, so the Pip-Boy rises ahead along the head's heading and not
//! at the feet [design: Reborn floats it 0.45 m ahead, 0.10 m below the eyes, along the
//! heading].

use bevy::prelude::*;

use super::VrState;

/// The screen's centre in the left controller's frame (x right, y up, z back; metres).
pub const SCREEN: Vec3 = Vec3::new(-0.079_575, -0.038_474, 0.221_268);
/// The way the screen faces, in the same frame.
pub const FACING: Vec3 = Vec3::new(-0.969_711, -0.241_239, -0.038_276);

/// Largest angle between the head's forward axis and the screen, radians (25°).
pub const MAX_ANGLE: f32 = 0.436_332;
/// Largest distance between the head and the screen, metres.
pub const MAX_DISTANCE: f32 = 0.7;
/// Largest angle between the way the screen faces and the way to the head (75°).
pub const MAX_FACING: f32 = 1.308_997;
/// Seconds the screen is looked at before the Pip-Boy opens.
pub const OPEN_DELAY: f32 = 0.3;
/// Seconds looking away before a Pip-Boy that does not float closes.
pub const CLOSE_DELAY: f32 = 0.6;
/// Largest distance between a hand and the screen for the hand to be at the Pip-Boy, metres.
pub const HAND_REACH: f32 = 0.20;

/// Shortest time the Pip-Boy floats before the wrist can close it, seconds.
pub const MIN_OPEN: f32 = 1.0;
/// Time the wrist stays up before the Pip-Boy closes, seconds.
pub const CLOSE_HOLD: f32 = 0.3;
/// Time after a close before the gaze may open the Pip-Boy again, seconds.
pub const REOPEN_DELAY: f32 = 1.0;

/// How long the button is held for one tap, and the shortest time between taps, seconds.
const TAP: f32 = 0.1;
const TAP_EVERY: f32 = 0.6;

/// The game's Pip-Boy, as far as opening and closing it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PipState {
    #[default]
    Closed,
    Open,
    /// Coming up or going down.
    Changing,
}

/// What the gaze asks of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    None,
    Open,
    Close,
}

/// `point` within `max_angle` of the head's forward axis and `max_distance` of it.
pub fn looking_at(head: &Transform, point: Vec3, max_angle: f32, max_distance: f32) -> bool {
    let d = point - head.translation;
    let len = d.length();
    if len > max_distance || len < 1e-4 {
        return false;
    }
    (head.rotation * Vec3::NEG_Z).dot(d) >= max_angle.cos() * len
}

/// A surface at `point` facing `normal` faces the head within `max_angle`.
pub fn facing(head: &Transform, point: Vec3, normal: Vec3, max_angle: f32) -> bool {
    let to_head = head.translation - point;
    normal.dot(to_head) >= max_angle.cos() * to_head.length()
}

/// The screen's centre and the way it faces, for the left controller's frame `hand`.
pub fn screen_of(hand: &Transform) -> (Vec3, Vec3) {
    (hand.translation + hand.rotation * SCREEN, hand.rotation * FACING)
}

/// Opens the Pip-Boy when the player looks at it (Reborn's `VrPipBoyGaze`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Gaze {
    pub looking: bool,
    armed: bool,
    look: f32,
    away: f32,
}

impl Gaze {
    /// One frame: the head and the screen (centre, facing) when known.
    pub fn update(&mut self, head: Option<&Transform>, screen: Option<(Vec3, Vec3)>, state: PipState, can_open: bool, can_close: bool, dt: f32) -> Request {
        self.looking = match (head, screen) {
            (Some(h), Some((p, n))) => looking_at(h, p, MAX_ANGLE, MAX_DISTANCE) && facing(h, p, n, MAX_FACING),
            _ => false,
        };
        if self.looking {
            self.look += dt;
            self.away = 0.0;
        } else {
            self.look = 0.0;
            self.away += dt;
        }
        match state {
            PipState::Closed => {
                if !self.looking {
                    self.armed = true;
                }
                if self.armed && self.looking && can_open && self.look >= OPEN_DELAY {
                    return Request::Open;
                }
                Request::None
            }
            PipState::Open => {
                self.armed = false;
                if !self.looking && can_close && self.away >= CLOSE_DELAY {
                    return Request::Close;
                }
                Request::None
            }
            PipState::Changing => {
                self.armed = false;
                Request::None
            }
        }
    }
}

/// Keeps the open Pip-Boy still in front of the face (Reborn's `VrPipBoyFloat`).
#[derive(Debug, Clone, Copy)]
pub struct Float {
    pub floating: bool,
    armed: bool,
    time: f32,
    hold: f32,
    since_close: f32,
    last: PipState,
}

impl Default for Float {
    fn default() -> Self {
        Self { floating: false, armed: false, time: 0.0, hold: 0.0, since_close: REOPEN_DELAY, last: PipState::Closed }
    }
}

impl Float {
    /// One frame; true when the wrist asks the Pip-Boy to close. `in_zone`: the real wrist is
    /// where the gaze opens the Pip-Boy from.
    pub fn update(&mut self, state: PipState, hand_tracked: bool, in_zone: bool, can_close: bool, dt: f32) -> bool {
        let last = self.last;
        self.last = state;
        if !self.floating {
            self.since_close = (self.since_close + dt).min(REOPEN_DELAY);
            // The gaze or the game starts opening the Pip-Boy.
            if last == PipState::Closed && state != PipState::Closed && hand_tracked {
                *self = Self { floating: true, last: state, since_close: self.since_close, ..default() };
            }
            return false;
        }
        // Closed by the game, or closing from a menu button.
        if state == PipState::Closed || (last == PipState::Open && state == PipState::Changing) {
            self.end();
            return false;
        }
        self.time += dt;
        if !in_zone {
            self.armed = true;
            self.hold = 0.0;
        } else if self.armed {
            self.hold += dt;
        }
        if self.armed && self.hold >= CLOSE_HOLD && self.time >= MIN_OPEN && can_close {
            self.end();
            return true;
        }
        false
    }

    fn end(&mut self) {
        self.floating = false;
        self.since_close = 0.0;
    }

    /// The gaze may not open the Pip-Boy yet.
    pub fn blocks_open(&self) -> bool {
        self.since_close < REOPEN_DELAY
    }
}

/// The wrist's state between frames, and what it presses this frame.
#[derive(Resource, Default)]
pub struct VrPipBoy {
    pub gaze: Gaze,
    pub float: Float,
    /// Press the game's Pip-Boy button this frame (vr/input.rs `feed_gamepad`): to open it, or
    /// as the back button to close it.
    pub press: bool,
    /// The right hand is at the left wrist: its grip is the light's, not Grab's.
    pub right_at_wrist: bool,
    /// The tap of the button under way (seconds left held) and the wait before another.
    tap: (f32, f32),
    /// The arms' root as it came up (its turn and size are kept while floating).
    pub pinned: Option<Transform>,
    /// Where the screen floats (stage, metres), fixed as the Pip-Boy opened.
    pub float_at: Option<Vec3>,
    grip_was: bool,
    said: [bool; 4],
}

/// The game's Pip-Boy phase as the wrist sees it.
fn state_of(phase: nvf_play::pipboy::Phase) -> PipState {
    use nvf_play::pipboy::Phase;
    match phase {
        Phase::Down => PipState::Closed,
        Phase::Up => PipState::Open,
        Phase::Raising | Phase::Lowering => PipState::Changing,
    }
}

/// Before the pad is fed: the gaze, the float, and the light (module notes).
#[allow(clippy::too_many_arguments)]
pub fn wrist(
    mut wrist: ResMut<VrPipBoy>,
    vr: Res<super::input::VrInput>,
    state: Res<VrState>,
    pip: Option<Res<nvf_play::pipboy::PipBoy>>,
    play: Option<Res<State<nvf_play::PlayState>>>,
    paused: Option<Res<nvf_play::pause::Paused>>,
    vats: Option<Res<nvf_play::vats_mode::VatsMode>>,
    mut light: Option<ResMut<nvf_play::flashlight::Flashlight>>,
    time: Res<Time<Real>>,
) {
    let w = &mut *wrist;
    let dt = time.delta_secs();
    let Some(pip) = pip else { return };
    let pip_state = state_of(pip.phase);
    let left = vr.frame(0).filter(|_| state.tracking);
    let screen = left.as_ref().map(screen_of);
    let head = state.tracking.then_some(&state.head);
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0) && !vats.is_some_and(|v| v.holds_input());
    // The right hand at the Pip-Boy reaches for its light, not its screen; nor does a left
    // hand gripping (Reborn's two-handed hold).
    w.right_at_wrist = match (vr.frame(1).filter(|_| state.tracking), screen) {
        (Some(r), Some((p, _))) => r.translation.distance(p) <= HAND_REACH,
        _ => false,
    };
    let gripped = vr.grip_l > 0.6;
    let can_open = playing && !gripped && !w.right_at_wrist && !w.float.blocks_open();
    let can_close = pip.open() && !w.float.floating;
    let request = w.gaze.update(head, screen, pip_state, can_open, can_close, dt);
    let float_close = w.float.update(pip_state, left.is_some(), w.gaze.looking, pip.open(), dt);
    // The game's Pip-Boy button is a tap: the game opens the Pip-Boy when it is let go, and
    // held a second it is the light's (nvf_play `flashlight`). A request repeats until the
    // game's state changes, a tap at most every 0.6 s.
    let wants = matches!(request, Request::Open | Request::Close) || float_close;
    w.tap.0 -= dt;
    w.tap.1 -= dt;
    if wants && w.tap.1 <= 0.0 {
        w.tap = (TAP, TAP_EVERY);
    }
    w.press = w.tap.0 > 0.0;
    let say = |i: usize, s: &mut [bool; 4], text: &str| {
        if !s[i] {
            s[i] = true;
            info!("VR: {text}");
        }
    };
    match request {
        Request::Open => say(0, &mut w.said, "the left forearm is looked at: the Pip-Boy opens"),
        Request::Close => say(1, &mut w.said, "the left forearm is looked at no more: the Pip-Boy closes"),
        Request::None => {}
    }
    if float_close {
        say(2, &mut w.said, "the left wrist came back up: the floating Pip-Boy closes");
    }
    if !w.float.floating {
        w.pinned = None;
    }
    // The light: the right grip pressed at the left wrist while playing.
    let grip = vr.grip_r > 0.6;
    if grip && !w.grip_was && w.right_at_wrist && playing {
        if let Some(l) = light.as_deref_mut() {
            l.toggle();
            say(3, &mut w.said, "the right hand at the left wrist switches the Pip-Boy light");
        }
    }
    w.grip_was = grip;
}

/// While the Pip-Boy floats: the arms' root stays where it was when the Pip-Boy began to come
/// up, and the view's pitch is level then (module notes). After the body placed the arms
/// (player_body.rs), before the transforms propagate.
pub fn hold_floating(
    mut wrist: ResMut<VrPipBoy>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    mut player: Option<ResMut<nvf_play::player::Player>>,
    mut transforms: Query<&mut Transform>,
    (globals, parents, screens): (Query<&GlobalTransform>, Query<&ChildOf>, Query<(&crate::pipboy_arm::PipBoyPart, &GlobalTransform, Option<&bevy::camera::primitives::Aabb>)>),
    vr: Res<VrState>,
    comfort: Res<super::comfort::VrComfort>,
) {
    if !wrist.float.floating {
        wrist.pinned = None;
        wrist.float_at = None;
        return;
    }
    let Some(root) = body.as_ref().and_then(|b| b.first_person_root()) else { return };
    let (Some(pinned), Some(at)) = (wrist.pinned, wrist.float_at) else {
        // The first frame: the pitch levelled (the player looked down at the wrist), the arms'
        // root as the body placed it, and the place ahead of the eyes (stage) fixed.
        if let Ok(t) = transforms.get(root) {
            if let Some(p) = player.as_deref_mut() {
                p.pitch = 0.0;
            }
            wrist.pinned = Some(*t);
            wrist.float_at = Some(float_target(&vr.head));
            let bones = body.as_ref().and_then(|b| b.first_person_bones(FOREARM));
            info!("VR: the Pip-Boy floats in front of the face{}", if bones.is_none() { " (no forearm bones in the arms: the angle is not applied)" } else { "" });
        }
        return;
    };
    // The screen's middle and the root, as drawn last frame (both a frame late alike).
    let Ok(root_now) = globals.get(root) else { return };
    let root_at = root_now.translation();
    let Some(screen) = screens
        .iter()
        .filter(|(p, ..)| **p == crate::pipboy_arm::PipBoyPart::Screen)
        .map(|(_, g, aabb)| aabb.map_or(g.translation(), |b| g.transform_point(Vec3::from(b.center))))
        .min_by(|a, b| a.distance_squared(root_at).total_cmp(&b.distance_squared(root_at)))
    else {
        return;
    };
    let target = vr.to_world(&Transform::from_translation(at)).translation;
    let want = root_for_screen(target, screen, root_at);
    let parent = parents.get(root).ok().and_then(|c| globals.get(c.parent()).ok()).map_or(bevy::math::Affine3A::IDENTITY, |g| g.affine());
    let Ok(mut t) = transforms.get_mut(root) else { return };
    // The game's raised pose, turned as it came up and grown by the VR tab's size about the
    // screen; moved so the screen's middle is where it floats.
    // Turned about the forearm by the VR tab's angle (Reborn's `vrPlaceAboutAxis` about the
    // elbow-to-wrist line): the axis is the same before and after the turn, so last frame's
    // bones give it; the screen is put back on its spot below.
    let parent_turn = parent.to_scale_rotation_translation().1;
    let axis = body.as_ref().and_then(|b| b.first_person_bones(FOREARM)).and_then(|[elbow, hand]| root_now.affine().transform_vector3(hand - elbow).try_normalize());
    let turn = axis.filter(|_| comfort.pipboy_angle != 0.0).map_or(Quat::IDENTITY, |a| Quat::from_axis_angle(a, comfort.pipboy_angle.to_radians()));
    t.rotation = parent_turn.inverse() * turn * parent_turn * pinned.rotation;
    t.scale = pinned.scale * comfort.pipboy_scale;
    t.translation = parent.inverse().transform_point3(want);
}

/// The bones the Pip-Boy angle turns about: the forearm's line from the elbow to the wrist
/// [observed: vr_weapon_hand.cpp, `nodes.forearm` to `nodes.hand`].
const FOREARM: [&str; 2] = ["Bip01 L Forearm", "Bip01 L Hand"];

/// Where the open Pip-Boy's screen floats from the eyes, metres ahead along the heading and
/// below [observed: vr_pipboy_float.h `VrPipBoyFloatConfig`, distance 0.45, height -0.10].
pub const FLOAT_AHEAD: f32 = 0.45;
pub const FLOAT_BELOW: f32 = 0.10;

/// The point (stage) the screen floats at for the head as the Pip-Boy opens: along the
/// head's heading, so a look down at the wrist does not put it at the feet [observed:
/// vr_pipboy_float.h `vrPipBoyFloatTarget`].
pub fn float_target(head: &Transform) -> Vec3 {
    let (yaw, _, _) = head.rotation.to_euler(EulerRot::YXZ);
    head.translation + Quat::from_rotation_y(yaw) * Vec3::new(0.0, -FLOAT_BELOW, -FLOAT_AHEAD)
}

/// Where the arms' root goes so the screen, `screen` while the root is at `root`, lands on
/// `target` (all in one space).
pub fn root_for_screen(target: Vec3, screen: Vec3, root: Vec3) -> Vec3 {
    target - (screen - root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_floats_ahead_along_the_heading_and_the_root_follows_it() {
        // A head at 1.7 m looking down 60° while turned 90° left: the screen 0.45 m along the
        // heading (-X), 0.10 m below the eyes, not at the feet.
        let head = Transform::from_xyz(0.0, 1.7, 0.0).with_rotation(Quat::from_euler(EulerRot::YXZ, std::f32::consts::FRAC_PI_2, -1.0, 0.0));
        let at = float_target(&head);
        assert!((at - Vec3::new(-0.45, 1.6, 0.0)).length() < 1e-5, "{at}");
        // The root moves by what puts the screen there.
        assert_eq!(root_for_screen(Vec3::new(5.0, 0.0, 0.0), Vec3::new(2.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 1.0)), Vec3::new(4.0, 0.0, 1.0));
    }

    fn head_at(p: Vec3, looking: Vec3) -> Transform {
        Transform::from_translation(p).looking_to(looking, Vec3::Y)
    }

    #[test]
    fn the_screen_is_on_the_left_wrist_and_faces_left() {
        let hand = Transform::default();
        let (p, n) = screen_of(&hand);
        assert!(p.z > 0.2 && p.x < 0.0, "behind the controller, to its left: {p}");
        assert!(n.x < -0.9, "facing left: {n}");
        assert!((n.length() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn looking_at_the_wrist_opens_after_a_third_of_a_second() {
        let head = head_at(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, -1.0, -1.0));
        let screen = (Vec3::new(0.0, 1.3, -0.3), Vec3::new(0.0, 0.7, 0.7).normalize());
        let mut g = Gaze::default();
        assert_eq!(g.update(Some(&head), None, PipState::Closed, true, false, 0.1), Request::None);
        for _ in 0..2 {
            assert_eq!(g.update(Some(&head), Some(screen), PipState::Closed, true, false, 0.1), Request::None);
        }
        assert_eq!(g.update(Some(&head), Some(screen), PipState::Closed, true, false, 0.11), Request::Open);
        // Turned away from the head: not looked at.
        let away = (screen.0, -screen.1);
        let mut g = Gaze::default();
        for _ in 0..10 {
            assert_eq!(g.update(Some(&head), Some(away), PipState::Closed, true, false, 0.1), Request::None);
        }
        // Too far, or off to the side.
        assert!(!looking_at(&head, Vec3::new(0.0, 0.8, -0.8), MAX_ANGLE, MAX_DISTANCE));
        assert!(!looking_at(&head, Vec3::new(0.4, 1.3, -0.3), MAX_ANGLE, MAX_DISTANCE));
    }

    #[test]
    fn after_it_was_open_the_gaze_must_leave_before_it_opens_again() {
        let head = head_at(Vec3::new(0.0, 1.6, 0.0), Vec3::new(0.0, -1.0, -1.0));
        let screen = Some((Vec3::new(0.0, 1.3, -0.3), Vec3::new(0.0, 0.7, 0.7).normalize()));
        let mut g = Gaze::default();
        g.update(Some(&head), screen, PipState::Open, true, true, 0.5);
        for _ in 0..10 {
            assert_eq!(g.update(Some(&head), screen, PipState::Closed, true, false, 0.1), Request::None, "still looking: not armed");
        }
        g.update(Some(&head), None, PipState::Closed, true, false, 0.1);
        let opened = (0..10).any(|_| g.update(Some(&head), screen, PipState::Closed, true, false, 0.1) == Request::Open);
        assert!(opened);
        // Open and not floating: looking away 0.6 s closes it.
        let mut g = Gaze::default();
        let closes: Vec<_> = (0..7).map(|_| g.update(Some(&head), None, PipState::Open, true, true, 0.1)).collect();
        assert_eq!(closes.last(), Some(&Request::Close));
        assert!(closes[..5].iter().all(|r| *r == Request::None));
    }

    #[test]
    fn the_floating_pip_boy_closes_when_the_wrist_comes_back_up() {
        let mut f = Float::default();
        assert!(!f.update(PipState::Changing, true, true, true, 0.1));
        assert!(f.floating);
        // Still at the wrist as it opens: not armed until the wrist left.
        for _ in 0..20 {
            assert!(!f.update(PipState::Open, true, true, true, 0.1));
        }
        assert!(!f.update(PipState::Open, true, false, true, 0.1), "the wrist went down");
        assert!(!f.update(PipState::Open, true, true, true, 0.1));
        assert!(!f.update(PipState::Open, true, true, true, 0.1));
        assert!(f.update(PipState::Open, true, true, true, 0.11), "back up 0.3 s: closes");
        assert!(!f.floating && f.blocks_open());
        for _ in 0..11 {
            f.update(PipState::Closed, true, false, false, 0.1);
        }
        assert!(!f.blocks_open());
        // Closed by a button: no longer floats.
        let mut f = Float::default();
        f.update(PipState::Changing, true, false, true, 0.1);
        f.update(PipState::Open, true, false, true, 0.1);
        assert!(!f.update(PipState::Changing, true, false, true, 0.1));
        assert!(!f.floating);
        // Not before a second.
        let mut f = Float::default();
        f.update(PipState::Changing, true, false, true, 0.1);
        f.update(PipState::Open, true, false, true, 0.1);
        for _ in 0..5 {
            assert!(!f.update(PipState::Open, true, true, true, 0.1));
        }
    }
}
