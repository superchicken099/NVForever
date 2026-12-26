//! The Pip-Boy on the left wrist (vr/mod.rs), as FNVVR Reborn opens and holds it [observed:
//! the fork owner's FNVVR fork, src/d3d9/vr/vr_pipboy_gaze.h and .cpp, vr_pipboy_float.h and .cpp,
//! vr_stereo_renderer.cpp `updatePipBoyGaze`]:
//!
//! - Looking at the left wrist opens the Pip-Boy: its screen within 25° of the head's
//!   forward axis, at most 0.7 m away, facing the head within 75°, for 0.3 s. After the
//!   Pip-Boy was open the player must look away before the gaze opens it again.
//! - Open, it stays on the wrist: the game's left arm, its Pip-Boy with it, is drawn at the
//!   left controller as when the Pip-Boy is down (vr/free_hands.rs), and looking away from
//!   it for 0.6 s closes it, as do the controllers' back and Pip-Boy buttons. One opened by
//!   the button stays until it has been looked at once: the look-away rule closed it 0.6 s
//!   after it opened, before the player saw it [the fork owner 2026-12-21: "when i press select it
//!   seems like the game menu opens but i never see it"].
//! - The VR tab's Pip-Boy size grows the device while it is open, over 0.25 s, and shrinks it
//!   back once it closes; its angle turns the device about the forearm's line (elbow to
//!   wrist) through the point nearest the screen, a positive angle taking the screen on the
//!   back of the wrist towards the thumb [observed: vr_weapon_hand.cpp `placePipBoy`,
//!   vr_pipboy_size.h `vrPlaceAboutAxis`, `VrPipBoyGrowth`] ([`place_device`]).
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
//! [Removed 2026-12-20, the owner's call: a floating Pip-Boy held 0.45 m before the face,
//! which was not Reborn's (its files are an untracked addition to the fork, absent from the
//! releases the owner played).]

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
/// Seconds looking away before the open Pip-Boy closes.
pub const CLOSE_DELAY: f32 = 0.6;
/// Largest distance between a hand and the screen for the hand to be at the Pip-Boy, metres.
pub const HAND_REACH: f32 = 0.20;

/// Seconds the Pip-Boy takes to grow to the VR tab's size or back (Reborn's
/// `VrPipBoyGrowth::GrowTime`).
pub const GROW_TIME: f32 = 0.25;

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
    /// Looked at since it opened: only then does looking away close it.
    seen: bool,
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
                self.seen = false;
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
                self.seen |= self.looking;
                if self.seen && !self.looking && can_close && self.away >= CLOSE_DELAY {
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

/// The device's size: towards the VR tab's while the Pip-Boy opens and is open, back to the
/// game's once it closes, each change over [`GROW_TIME`] (Reborn's `VrPipBoyGrowth`).
#[derive(Debug, Clone, Copy)]
pub struct Growth {
    pub factor: f32,
    target: f32,
    rate: f32,
}

impl Default for Growth {
    fn default() -> Self {
        Self { factor: 1.0, target: 1.0, rate: 0.0 }
    }
}

impl Growth {
    /// One frame: the size, `grown` towards `scale` (at least 1), else towards 1.
    pub fn update(&mut self, grown: bool, scale: f32, dt: f32) -> f32 {
        let target = if grown { scale.max(1.0) } else { 1.0 };
        if target != self.target {
            self.target = target;
            self.rate = (target - self.factor).abs() / GROW_TIME;
        }
        let step = self.rate * dt.max(0.0);
        self.factor = if self.factor < target { (self.factor + step).min(target) } else { (self.factor - step).max(target) };
        self.factor
    }
}

/// The wrist's state between frames, and what it presses this frame.
#[derive(Resource, Default)]
pub struct VrPipBoy {
    pub gaze: Gaze,
    /// The device's size this frame ([`place_device`]).
    pub growth: Growth,
    /// Press the game's Pip-Boy button this frame (vr/input.rs `feed_gamepad`): to open it, or
    /// as the back button to close it.
    pub press: bool,
    /// The right hand is at the left wrist: its grip is the light's, not Grab's.
    pub right_at_wrist: bool,
    /// The tap of the button under way (seconds left held) and the wait before another.
    tap: (f32, f32),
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

/// The right grip and the left stick for the Pip-Boy's hotkeys (nvf_play `hotkey_panel`).
pub fn hotkey_hand(vr: Res<super::input::VrInput>, mut hold: ResMut<nvf_play::pipboy::hotkey_panel::HotkeyHold>) {
    let hand = nvf_play::pipboy::hotkey_panel::HandWheel { grip: vr.grip_r > 0.4, stick: vr.move_stick };
    if hold.hand != Some(hand) {
        hold.hand = Some(hand);
    }
}

/// Before the pad is fed: the gaze, the size, and the light (module notes).
#[allow(clippy::too_many_arguments)]
pub fn wrist(
    mut wrist: ResMut<VrPipBoy>,
    vr: Res<super::input::VrInput>,
    state: Res<VrState>,
    pip: Option<Res<nvf_play::pipboy::PipBoy>>,
    play: Option<Res<State<nvf_play::PlayState>>>,
    paused: Option<Res<nvf_play::pause::Paused>>,
    (vats, wheel): (Option<Res<nvf_play::vats_mode::VatsMode>>, Option<Res<nvf_play::weapon_wheel::HandWheel>>),
    (reload, arm): (Res<super::magazine::VrReload>, Res<super::throw_arm::ThrowArm>),
    mut light: Option<ResMut<nvf_play::flashlight::Flashlight>>,
    time: Res<Time<Real>>,
    comfort: Res<super::comfort::VrComfort>,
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
    // An aid item in the left hand is looked at, and its cap is near the wrist (Reborn's
    // `m_consumables->busy()`): neither the screen nor the light.
    let item = wheel.is_some_and(|w| w.in_hand.is_some());
    // Nor is a left hand bringing a magazine or rounds, on the slide, or arming a throw (Reborn's
    // two `leftHandBusy`): holding a magazine up to look at it opened the Pip-Boy over the reload.
    let at_work = reload.manual.left_busy() || arm.left_busy();
    let can_open = playing && !gripped && !w.right_at_wrist && !item && !at_work;
    let can_close = pip.open();
    let request = w.gaze.update(head, screen, pip_state, can_open, can_close, dt);
    // It grows while it opens and is open, and goes back once the player looks away and it
    // closes (Reborn's `grown`).
    let grown = pip_state == PipState::Open || (pip_state == PipState::Changing && w.gaze.looking);
    w.growth.update(grown, comfort.pipboy_scale, dt);
    // The game's Pip-Boy button is a tap: the game opens the Pip-Boy when it is let go, and
    // held a second it is the light's (nvf_play `flashlight`). A request repeats until the
    // game's state changes, a tap at most every 0.6 s.
    let wants = matches!(request, Request::Open | Request::Close);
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
    // The light: the right grip pressed at the left wrist while playing.
    let grip = vr.grip_r > 0.6;
    if grip && !w.grip_was && w.right_at_wrist && playing && !item {
        if let Some(l) = light.as_deref_mut() {
            l.toggle();
            say(3, &mut w.said, "the right hand at the left wrist switches the Pip-Boy light");
        }
    }
    w.grip_was = grip;
}

/// The Pip-Boy device's nodes: the children of the arms' bones that hold its parts, their
/// parent bone, and their own placement and the one last written (Reborn's
/// `m_pipBoyOwnPlacement`, `m_pipBoyWrittenPlacement`): a node the game placed anew is taken
/// at its new placement.
#[derive(Default)]
pub struct Device {
    nodes: Vec<(Entity, Entity, Transform, Transform)>,
    looked: u32,
    told: bool,
}

/// After the hands are placed (vr/free_hands.rs), before the transforms propagate: the
/// device turned about the forearm by the VR tab's angle and grown by [`Growth`] (module
/// notes). Last frame's world poses give the forearm's line and the screen in the parent
/// bone's frame, where neither moves.
#[allow(clippy::type_complexity)]
pub fn place_device(
    wrist: Res<VrPipBoy>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    comfort: Res<super::comfort::VrComfort>,
    mut transforms: Query<&mut Transform>,
    (globals, parents, shapes, screens): (
        Query<&GlobalTransform>,
        Query<&ChildOf>,
        Query<(Entity, &crate::player_body::FirstPersonShape)>,
        Query<(Entity, &crate::pipboy_arm::PipBoyPart, Option<&bevy::camera::primitives::Aabb>)>,
    ),
    mut device: Local<Device>,
) {
    let Some(body) = body else { return };
    let (Some((elbow_e, ..)), Some((wrist_e, ..))) = (body.first_person_bone(FOREARM[0]), body.first_person_bone(FOREARM[1])) else {
        device.nodes.clear();
        return;
    };
    // The nodes, looked for again while there are none, or now and then (a Pip-Boy put on).
    device.looked += 1;
    if device.nodes.is_empty() || device.looked >= 120 || device.nodes.iter().any(|(n, p, ..)| parents.get(*n).map(|c| c.parent()) != Ok(*p)) {
        device.looked = 0;
        let Some(bones) = body.first_person_bone_names() else { return };
        let mut found: Vec<(Entity, Entity)> = Vec::new();
        for (e, shape) in &shapes {
            if !shape.pipboy {
                continue;
            }
            let mut at = e;
            for _ in 0..32 {
                let Ok(up) = parents.get(at).map(|c| c.parent()) else { break };
                if bones.contains_key(&up) {
                    if !found.iter().any(|(n, _)| *n == at) {
                        found.push((at, up));
                    }
                    break;
                }
                at = up;
            }
        }
        let old = std::mem::take(&mut device.nodes);
        for (n, p) in found {
            let Ok(t) = transforms.get(n) else { continue };
            let kept = old.iter().find(|(o, ..)| *o == n).filter(|(.., written)| written == &*t).map(|(_, _, own, _)| *own);
            let own = kept.unwrap_or(*t);
            device.nodes.push((n, p, own, *t));
        }
        if !device.told && !device.nodes.is_empty() {
            device.told = true;
            info!("VR: the Pip-Boy device: {} node(s) on the arm's bones; size x{:.2} while open, turned {:.0} degrees about the forearm", device.nodes.len(), comfort.pipboy_scale.max(1.0), comfort.pipboy_angle);
        }
    }
    let factor = wrist.growth.factor;
    let radians = comfort.pipboy_angle.to_radians();
    // The screen's middle in the world, last frame.
    let screen_world = screens
        .iter()
        .find(|(_, p, _)| **p == crate::pipboy_arm::PipBoyPart::Screen)
        .and_then(|(e, _, aabb)| globals.get(e).ok().map(|g| aabb.map_or(g.translation(), |b| g.transform_point(Vec3::from(b.center)))));
    let (Ok(elbow_g), Ok(wrist_g)) = (globals.get(elbow_e), globals.get(wrist_e)) else { return };
    for i in 0..device.nodes.len() {
        let (n, p, own, written) = device.nodes[i];
        let Ok(t) = transforms.get(n) else { continue };
        // Placed anew by the game (a model attached again): that is its own placement now.
        let own = if *t != written { *t } else { own };
        let want = if factor == 1.0 && radians == 0.0 {
            own
        } else {
            let (Ok(parent_g), Ok(node_g)) = (globals.get(p), globals.get(n)) else { continue };
            let to_parent = parent_g.affine().inverse();
            let elbow = to_parent.transform_point3(elbow_g.translation());
            let wrist_at = to_parent.transform_point3(wrist_g.translation());
            // The screen in the parent's frame at the node's own placement.
            let screen = screen_world.map_or(own.translation, |w| own.compute_affine().transform_point3(node_g.affine().inverse().transform_point3(w)));
            place_about_axis(own, closest_on_line(elbow, wrist_at, screen), wrist_at - elbow, radians, factor)
        };
        if let Ok(mut t) = transforms.get_mut(n) {
            if *t != want {
                *t = want;
            }
        }
        device.nodes[i] = (n, p, own, want);
    }
}

/// The bones of the forearm's line: from the elbow to the wrist [observed:
/// vr_weapon_hand.cpp, `nodes.forearm` to `nodes.hand`].
const FOREARM: [&str; 2] = ["Bip01 L Forearm", "Bip01 L Hand"];

/// The point of the line through `a` and `b` nearest `point` (`a` when they are one point)
/// (Reborn's `vrClosestPointOnLine`).
pub fn closest_on_line(a: Vec3, b: Vec3, point: Vec3) -> Vec3 {
    let d = b - a;
    let l = d.length_squared();
    if l <= 1e-12 {
        return a;
    }
    a + d * ((point - a).dot(d) / l)
}

/// A node turned about the line through `pivot` along `axis` (its parent's frame) by
/// `radians`, right-handed, then grown away from the pivot by `factor` (Reborn's
/// `vrPlaceAboutAxis`): a point x of the node goes to pivot + factor * Q * (R * s * x + t - pivot).
pub fn place_about_axis(node: Transform, pivot: Vec3, axis: Vec3, radians: f32, factor: f32) -> Transform {
    let turn = axis.try_normalize().map_or(Quat::IDENTITY, |a| Quat::from_axis_angle(a, radians));
    Transform { rotation: turn * node.rotation, translation: pivot + turn * (node.translation - pivot) * factor, scale: node.scale * factor }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_turns_about_the_forearm_and_grows_away_from_the_pivot() {
        // A forearm along +X; a node 1 above it at x 2: a quarter turn takes it to +Z (right
        // hand about +X), grown twice from the pivot (2, 0, 0).
        let pivot = closest_on_line(Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0), Vec3::new(2.0, 1.0, 0.0));
        assert_eq!(pivot, Vec3::new(2.0, 0.0, 0.0));
        let node = Transform::from_xyz(2.0, 1.0, 0.0);
        let t = place_about_axis(node, pivot, Vec3::X * 3.0, std::f32::consts::FRAC_PI_2, 2.0);
        assert!((t.translation - Vec3::new(2.0, 0.0, 2.0)).length() < 1e-5, "{}", t.translation);
        assert!((t.scale - Vec3::splat(2.0)).length() < 1e-6);
        assert!((t.rotation * Vec3::Y - Vec3::Z).length() < 1e-5);
        // No turn and no growth: as it was.
        assert_eq!(place_about_axis(node, pivot, Vec3::X, 0.0, 1.0), node);
    }

    #[test]
    fn the_pip_boy_grows_while_open_over_a_quarter_second_and_shrinks_back() {
        let mut g = Growth::default();
        assert!((g.update(true, 2.0, 0.125) - 1.5).abs() < 1e-6);
        assert_eq!(g.update(true, 2.0, 0.2), 2.0);
        assert!((g.update(false, 2.0, 0.125) - 1.5).abs() < 1e-6);
        assert_eq!(g.update(false, 2.0, 1.0), 1.0);
        // A size under the game's is the game's.
        assert_eq!(g.update(true, 0.5, 1.0), 1.0);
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
        // Opened by the button and never looked at: it stays up.
        let mut g = Gaze::default();
        assert!((0..30).all(|_| g.update(Some(&head), None, PipState::Open, true, true, 0.1) == Request::None));
        // Open and looked at once: looking away 0.6 s closes it.
        let mut g = Gaze::default();
        g.update(Some(&head), screen, PipState::Open, true, true, 0.1);
        let closes: Vec<_> = (0..7).map(|_| g.update(Some(&head), None, PipState::Open, true, true, 0.1)).collect();
        assert_eq!(closes.last(), Some(&Request::Close));
        assert!(closes[..5].iter().all(|r| *r == Request::None));
    }
}
