//! The controllers (vr/mod.rs): OpenXR actions read each frame and handed to the game as a
//! gamepad of their own, so the game's controller support (nvf_play `pad`, its bindings and
//! menus) works unchanged. The right stick turns the player while playing, in steps or
//! smoothly (vr/comfort.rs, the settings' VR tab).
//!
//! Gamepad layout: FNVVR Reborn's controls where the game has the action [observed: Reborn's
//! bindings_oculus_touch.json, bindings_frame_controller.json, docs/FRAME_CONTROLS.md], sent
//! as the game's own controller buttons for it (its default pad layout, `nvf_play::bindings`).
//! While playing: left stick moves, its click sneaks; right stick turns (vr/comfort.rs), its
//! click is V.A.T.S. (RB); right trigger attacks (RT), left trigger aims or blocks (LT); A
//! activates; B jumps (Y); X readies and reloads (X; held, holsters); Y tapped waits (Back),
//! held opens the pause menu (Start); right grip grabs (RS); left grip is Reborn's two-handed
//! hold ([`TwoHands`]) and presses no pad button (the pad's LB is Toggle POV, which turned the
//! view into third person [observed: rig 2026-12-16]); the menu (Touch) or View (Steam Frame)
//! button opens the Pip-Boy (B; the Steam Frame's Menu button is Start), as does a look at the left forearm (vr/pipboy.rs); the Steam
//! Frame's D-pad is the hotkeys' (held, the weapon wheel). The hands' gestures (vr/hands.rs,
//! vr/pipboy.rs, vr/laser.rs) press or hold back some of these buttons ([`feed_gamepad`]).
//! In menus: the pad's own buttons (A select, B back, X, Y, grips the tabs, sticks, the D-pad
//! and the left stick as the D-pad), the menu button is Start and View is B.

use bevy::input::gamepad::{Gamepad, GamepadAxis, GamepadButton, GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent};
use bevy::input::InputSystems;
use bevy::prelude::*;
use openxr as xr;

use super::VrState;

pub struct VrInputPlugin;

impl Plugin for VrInputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<nvf_play::HandAim>()
            .init_resource::<nvf_play::HandReload>()
            .init_resource::<super::magazine::VrReload>()
            .init_resource::<RightHandHolds>()
            .init_resource::<VrAimPoint>()
            .add_systems(PreUpdate, (super::body::crouch, super::pipboy::wrist, super::throw_arm::arm_throw, super::hands::hands, super::magazine::reload_hands, feed_gamepad, hide_real_pads).chain().before(InputSystems))
            .add_systems(
                PreUpdate,
                super::laser::point
                    .after(InputSystems)
                    .after(nvf_play::pad::device::automatic)
                    .before(nvf_play::pad::pointer::follow)
                    .before(bevy::ui::UiSystems::Focus)
                    .before(bevy::picking::PickingSystems::ProcessInput),
            )
            .add_systems(Update, follow_head.after(nvf_play::PlaySet::Input).before(nvf_play::PlaySet::Physics))
            .add_systems(Update, from_the_hand.after(nvf_play::player::BodySet).before(nvf_play::PlaySet::Activation))
            .add_systems(
                PostUpdate,
                (place_hands, hold_weapon, aim_point, super::free_hands::free_hands.in_set(FreeHandsPlaced), super::magazine::weapon_parts, super::throw_parts::throw_parts, super::consume::consume_by_hand, super::pipboy::place_device)
                    .chain()
                    .after(super::stereo::HeadPlaced)
                    .after(crate::nif_mirror::MirrorSystems)
                    .before(bevy::transform::TransformSystems::Propagate),
            )
            .add_systems(PostUpdate, super::highlights::highlights.after(hold_weapon).before(bevy::transform::TransformSystems::Propagate));
    }
}

/// The game's hands placed at the controllers (vr/free_hands.rs), for the finger curls.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct FreeHandsPlaced;

/// The actions and their spaces.
#[derive(Resource)]
pub struct VrActions {
    set: xr::ActionSet,
    move_stick: xr::Action<xr::Vector2f>,
    turn_stick: xr::Action<xr::Vector2f>,
    trigger_r: xr::Action<f32>,
    trigger_l: xr::Action<f32>,
    grip_r: xr::Action<f32>,
    grip_l: xr::Action<f32>,
    a: xr::Action<bool>,
    b: xr::Action<bool>,
    x: xr::Action<bool>,
    y: xr::Action<bool>,
    haptic: [xr::Action<xr::Haptic>; 2],
    click_l: xr::Action<bool>,
    click_r: xr::Action<bool>,
    menu: xr::Action<bool>,
    /// The Steam Frame's View (left) button; Menu is its own, on the right (`start`).
    view: xr::Action<bool>,
    start: xr::Action<bool>,
    /// What the fingers rest on: a thumb on a button, pad or stick, an index on a trigger.
    thumb_touch: [xr::Action<bool>; 2],
    /// The thumb on the left stick itself.
    stick_touch: xr::Action<bool>,
    index_touch: [xr::Action<bool>; 2],
    /// The hands' joints (left, right), where the runtime tracks them.
    trackers: Option<[xr::HandTracker; 2]>,
    /// The Steam Frame's left D-pad: up, down, left, right.
    dpad: [xr::Action<bool>; 4],
    aim_r: xr::Action<xr::Posef>,
    aim_l: xr::Action<xr::Posef>,
    space_r: xr::Space,
    space_l: xr::Space,
    /// The grips' poses (where the hand holds the controller), for the hands' bodies.
    palm_r: xr::Action<xr::Posef>,
    palm_l: xr::Action<xr::Posef>,
    palm_space_r: xr::Space,
    palm_space_l: xr::Space,
}

// SAFETY: OpenXR handles, used from the main world's systems one at a time.
unsafe impl Send for VrActions {}
unsafe impl Sync for VrActions {}

impl VrActions {
    pub fn create(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) -> Result<Self, String> {
        let e = |e: xr::sys::Result| format!("{e}");
        let set = instance.create_action_set("gameplay", "Gameplay", 0).map_err(e)?;
        let move_stick = set.create_action::<xr::Vector2f>("move", "Move", &[]).map_err(e)?;
        let turn_stick = set.create_action::<xr::Vector2f>("turn", "Turn", &[]).map_err(e)?;
        let trigger_r = set.create_action::<f32>("attack", "Attack", &[]).map_err(e)?;
        let trigger_l = set.create_action::<f32>("aim", "Aim or block", &[]).map_err(e)?;
        let grip_r = set.create_action::<f32>("grip_right", "Right grip", &[]).map_err(e)?;
        let grip_l = set.create_action::<f32>("grip_left", "Left grip", &[]).map_err(e)?;
        let a = set.create_action::<bool>("button_a", "A", &[]).map_err(e)?;
        let b = set.create_action::<bool>("button_b", "B", &[]).map_err(e)?;
        let x = set.create_action::<bool>("button_x", "X", &[]).map_err(e)?;
        let y = set.create_action::<bool>("button_y", "Y", &[]).map_err(e)?;
        let haptic = [
            set.create_action::<xr::Haptic>("haptic_left", "Left vibration", &[]).map_err(e)?,
            set.create_action::<xr::Haptic>("haptic_right", "Right vibration", &[]).map_err(e)?,
        ];
        let click_l = set.create_action::<bool>("click_left", "Left stick click", &[]).map_err(e)?;
        let click_r = set.create_action::<bool>("click_right", "Right stick click", &[]).map_err(e)?;
        let menu = set.create_action::<bool>("menu", "Menu", &[]).map_err(e)?;
        let view = set.create_action::<bool>("view", "View", &[]).map_err(e)?;
        let start = set.create_action::<bool>("start", "Start", &[]).map_err(e)?;
        let thumb_touch = [
            set.create_action::<bool>("thumb_left", "Left thumb resting", &[]).map_err(e)?,
            set.create_action::<bool>("thumb_right", "Right thumb resting", &[]).map_err(e)?,
        ];
        let stick_touch = set.create_action::<bool>("stick_touch_left", "Left thumb on the stick", &[]).map_err(e)?;
        let index_touch = [
            set.create_action::<bool>("index_left", "Left index resting", &[]).map_err(e)?,
            set.create_action::<bool>("index_right", "Right index resting", &[]).map_err(e)?,
        ];
        let dpad = [
            set.create_action::<bool>("dpad_up", "D-pad up", &[]).map_err(e)?,
            set.create_action::<bool>("dpad_down", "D-pad down", &[]).map_err(e)?,
            set.create_action::<bool>("dpad_left", "D-pad left", &[]).map_err(e)?,
            set.create_action::<bool>("dpad_right", "D-pad right", &[]).map_err(e)?,
        ];
        let aim_r = set.create_action::<xr::Posef>("hand_right", "Right hand", &[]).map_err(e)?;
        let aim_l = set.create_action::<xr::Posef>("hand_left", "Left hand", &[]).map_err(e)?;
        let palm_r = set.create_action::<xr::Posef>("grip_pose_right", "Right hand grip", &[]).map_err(e)?;
        let palm_l = set.create_action::<xr::Posef>("grip_pose_left", "Left hand grip", &[]).map_err(e)?;
        let p = |s: &str| instance.string_to_path(s).map_err(|e| format!("{s}: {e}"));
        // Touch-style controllers (Quest, Steam Frame through SteamVR's remapping).
        let mut touch = vec![
            xr::Binding::new(&move_stick, p("/user/hand/left/input/thumbstick")?),
            xr::Binding::new(&turn_stick, p("/user/hand/right/input/thumbstick")?),
            xr::Binding::new(&trigger_r, p("/user/hand/right/input/trigger/value")?),
            xr::Binding::new(&trigger_l, p("/user/hand/left/input/trigger/value")?),
            xr::Binding::new(&grip_r, p("/user/hand/right/input/squeeze/value")?),
            xr::Binding::new(&grip_l, p("/user/hand/left/input/squeeze/value")?),
            xr::Binding::new(&a, p("/user/hand/right/input/a/click")?),
            xr::Binding::new(&b, p("/user/hand/right/input/b/click")?),
            xr::Binding::new(&x, p("/user/hand/left/input/x/click")?),
            xr::Binding::new(&y, p("/user/hand/left/input/y/click")?),
            xr::Binding::new(&click_l, p("/user/hand/left/input/thumbstick/click")?),
            xr::Binding::new(&click_r, p("/user/hand/right/input/thumbstick/click")?),
            xr::Binding::new(&menu, p("/user/hand/left/input/menu/click")?),
            xr::Binding::new(&aim_r, p("/user/hand/right/input/aim/pose")?),
            xr::Binding::new(&aim_l, p("/user/hand/left/input/aim/pose")?),
            xr::Binding::new(&palm_r, p("/user/hand/right/input/grip/pose")?),
            xr::Binding::new(&palm_l, p("/user/hand/left/input/grip/pose")?),
            xr::Binding::new(&haptic[0], p("/user/hand/left/output/haptic")?),
            xr::Binding::new(&haptic[1], p("/user/hand/right/output/haptic")?),
        ];
        touch.push(xr::Binding::new(&stick_touch, p("/user/hand/left/input/thumbstick/touch")?));
        for (hand, side, faces) in [(0, "left", ["x", "y"]), (1, "right", ["a", "b"])] {
            for part in ["thumbstick", "thumbrest", faces[0], faces[1]] {
                touch.push(xr::Binding::new(&thumb_touch[hand], p(&format!("/user/hand/{side}/input/{part}/touch"))?));
            }
            touch.push(xr::Binding::new(&index_touch[hand], p(&format!("/user/hand/{side}/input/trigger/touch"))?));
        }
        if let Err(err) = instance.suggest_interaction_profile_bindings(p("/interaction_profiles/oculus/touch_controller")?, &touch) {
            warn!("VR: Touch bindings: {err}");
        }
        let index = vec![
            xr::Binding::new(&move_stick, p("/user/hand/left/input/thumbstick")?),
            xr::Binding::new(&turn_stick, p("/user/hand/right/input/thumbstick")?),
            xr::Binding::new(&trigger_r, p("/user/hand/right/input/trigger/value")?),
            xr::Binding::new(&trigger_l, p("/user/hand/left/input/trigger/value")?),
            xr::Binding::new(&grip_r, p("/user/hand/right/input/squeeze/value")?),
            xr::Binding::new(&grip_l, p("/user/hand/left/input/squeeze/value")?),
            xr::Binding::new(&a, p("/user/hand/right/input/a/click")?),
            xr::Binding::new(&b, p("/user/hand/right/input/b/click")?),
            xr::Binding::new(&x, p("/user/hand/left/input/a/click")?),
            xr::Binding::new(&y, p("/user/hand/left/input/b/click")?),
            xr::Binding::new(&click_l, p("/user/hand/left/input/thumbstick/click")?),
            xr::Binding::new(&click_r, p("/user/hand/right/input/thumbstick/click")?),
            xr::Binding::new(&menu, p("/user/hand/left/input/system/click")?),
            xr::Binding::new(&aim_r, p("/user/hand/right/input/aim/pose")?),
            xr::Binding::new(&aim_l, p("/user/hand/left/input/aim/pose")?),
            xr::Binding::new(&palm_r, p("/user/hand/right/input/grip/pose")?),
            xr::Binding::new(&palm_l, p("/user/hand/left/input/grip/pose")?),
            xr::Binding::new(&haptic[0], p("/user/hand/left/output/haptic")?),
            xr::Binding::new(&haptic[1], p("/user/hand/right/output/haptic")?),
        ];
        if let Err(err) = instance.suggest_interaction_profile_bindings(p("/interaction_profiles/valve/index_controller")?, &index) {
            warn!("VR: Index bindings: {err}");
        }
        // Steam Frame controllers by SteamVR's own profile for them: A, B, X and Y on the right
        // controller, View and a D-pad on the left, as Reborn binds them. Without these SteamVR
        // remaps the Touch bindings, which look for X and Y on the left controller: the
        // Frame's X and Y pressed nothing [observed: rig 2026-12-16; SteamVR's
        // frame_controller_profile.json and frame_controller_remapping.json]. Each binding is
        // offered alone first, so a path the runtime refuses leaves the others.
        // One row a binding: the paths to try, in order (the Frame's grips are named either way).
        macro_rules! row {
            ($act:expr, $($path:literal),+) => {
                ([$($path),+][0], vec![$(xr::Binding::new(&$act, p($path)?)),+])
            };
        }
        let frame_rows: Vec<(&str, Vec<xr::Binding>)> = vec![
            row!(move_stick, "/user/hand/left/input/thumbstick"),
            row!(turn_stick, "/user/hand/right/input/thumbstick"),
            row!(trigger_r, "/user/hand/right/input/trigger/value"),
            row!(trigger_l, "/user/hand/left/input/trigger/value"),
            row!(grip_r, "/user/hand/right/input/squeeze/value", "/user/hand/right/input/grip/value"),
            row!(grip_l, "/user/hand/left/input/squeeze/value", "/user/hand/left/input/grip/value"),
            row!(a, "/user/hand/right/input/a/click"),
            row!(b, "/user/hand/right/input/b/click"),
            row!(x, "/user/hand/right/input/x/click"),
            row!(y, "/user/hand/right/input/y/click"),
            row!(click_l, "/user/hand/left/input/thumbstick/click"),
            row!(click_r, "/user/hand/right/input/thumbstick/click"),
            row!(view, "/user/hand/left/input/view/click"),
            row!(start, "/user/hand/right/input/menu/click"),
            row!(index_touch[0], "/user/hand/left/input/trigger/touch"),
            row!(index_touch[1], "/user/hand/right/input/trigger/touch"),
            row!(thumb_touch[0], "/user/hand/left/input/thumbstick/touch"),
            row!(stick_touch, "/user/hand/left/input/thumbstick/touch"),
            row!(thumb_touch[0], "/user/hand/left/input/dpad_up/touch"),
            row!(thumb_touch[0], "/user/hand/left/input/dpad_down/touch"),
            row!(thumb_touch[0], "/user/hand/left/input/dpad_left/touch"),
            row!(thumb_touch[0], "/user/hand/left/input/dpad_right/touch"),
            row!(thumb_touch[0], "/user/hand/left/input/view/touch"),
            row!(thumb_touch[0], "/user/hand/left/input/thumbrest/touch"),
            row!(thumb_touch[1], "/user/hand/right/input/thumbstick/touch"),
            row!(thumb_touch[1], "/user/hand/right/input/a/touch"),
            row!(thumb_touch[1], "/user/hand/right/input/b/touch"),
            row!(thumb_touch[1], "/user/hand/right/input/x/touch"),
            row!(thumb_touch[1], "/user/hand/right/input/y/touch"),
            row!(thumb_touch[1], "/user/hand/right/input/menu/touch"),
            row!(thumb_touch[1], "/user/hand/right/input/thumbrest/touch"),
            row!(dpad[0], "/user/hand/left/input/dpad_up/click"),
            row!(dpad[1], "/user/hand/left/input/dpad_down/click"),
            row!(dpad[2], "/user/hand/left/input/dpad_left/click"),
            row!(dpad[3], "/user/hand/left/input/dpad_right/click"),
            row!(aim_r, "/user/hand/right/input/aim/pose"),
            row!(aim_l, "/user/hand/left/input/aim/pose"),
            row!(palm_r, "/user/hand/right/input/grip/pose"),
            row!(palm_l, "/user/hand/left/input/grip/pose"),
            row!(haptic[0], "/user/hand/left/output/haptic"),
            row!(haptic[1], "/user/hand/right/output/haptic"),
        ];
        // The extension's profile (`XR_VALVE_frame_controller_interaction`, xr.rs), then the
        // name SteamVR also lists.
        let mut frame_done = false;
        for profile in ["/interaction_profiles/valve/frame_controller", "/interaction_profiles/valve/frame_controller_valve"] {
            let frame = p(profile)?;
            let mut kept = Vec::new();
            let mut refused = Vec::new();
            for (name, tries) in &frame_rows {
                match tries.iter().copied().find(|b| instance.suggest_interaction_profile_bindings(frame, &[*b]).is_ok()) {
                    Some(b) => kept.push(b),
                    None => refused.push(*name),
                }
            }
            if kept.is_empty() {
                continue;
            }
            frame_done = true;
            match instance.suggest_interaction_profile_bindings(frame, &kept) {
                Err(err) => warn!("VR: Steam Frame bindings ({profile}): {err}"),
                Ok(()) => info!("VR: Steam Frame bindings suggested ({profile}): {} of {}{}", kept.len(), frame_rows.len(), if refused.is_empty() { String::new() } else { format!("; refused {}", refused.join(", ")) }),
            }
            break;
        }
        if !frame_done {
            info!("VR: Steam Frame bindings: the runtime took no Steam Frame profile (Touch bindings serve it)");
        }
        let simple = vec![
            xr::Binding::new(&trigger_r, p("/user/hand/right/input/select/click")?),
            xr::Binding::new(&menu, p("/user/hand/left/input/menu/click")?),
            xr::Binding::new(&aim_r, p("/user/hand/right/input/aim/pose")?),
            xr::Binding::new(&aim_l, p("/user/hand/left/input/aim/pose")?),
            xr::Binding::new(&palm_r, p("/user/hand/right/input/grip/pose")?),
            xr::Binding::new(&palm_l, p("/user/hand/left/input/grip/pose")?),
            xr::Binding::new(&haptic[0], p("/user/hand/left/output/haptic")?),
            xr::Binding::new(&haptic[1], p("/user/hand/right/output/haptic")?),
        ];
        if let Err(err) = instance.suggest_interaction_profile_bindings(p("/interaction_profiles/khr/simple_controller")?, &simple) {
            warn!("VR: simple controller bindings: {err}");
        }
        session.attach_action_sets(&[&set]).map_err(e)?;
        let space_r = aim_r.create_space(session, xr::Path::NULL, xr::Posef::IDENTITY).map_err(e)?;
        let space_l = aim_l.create_space(session, xr::Path::NULL, xr::Posef::IDENTITY).map_err(e)?;
        let palm_space_r = palm_r.create_space(session, xr::Path::NULL, xr::Posef::IDENTITY).map_err(e)?;
        let palm_space_l = palm_l.create_space(session, xr::Path::NULL, xr::Posef::IDENTITY).map_err(e)?;
        let trackers = instance.exts().ext_hand_tracking.is_some().then(|| {
            let make = |hand| match instance.exts().ext_hand_tracking_data_source {
                // A controller's sensed hand is as welcome as a bare one.
                Some(_) => session.create_hand_tracker_with_data_sources(hand, &[xr::HandTrackingDataSourceEXT::UNOBSTRUCTED, xr::HandTrackingDataSourceEXT::CONTROLLER]),
                None => session.create_hand_tracker(hand),
            };
            match (make(xr::Hand::LEFT), make(xr::Hand::RIGHT)) {
                (Ok(l), Ok(r)) => Some([l, r]),
                (l, r) => {
                    warn!("VR: hand tracking: {:?} {:?}", l.err(), r.err());
                    None
                }
            }
        }).flatten();
        info!("VR: hand tracking {}", if trackers.is_some() { "asked for (each finger by itself)" } else { "not offered (the fingers follow what they rest on)" });
        info!("VR: controller actions ready (Touch, Index and simple controller bindings suggested)");
        Ok(Self { set, haptic, move_stick, turn_stick, trigger_r, trigger_l, grip_r, grip_l, a, b, x, y, click_l, click_r, menu, view, start, thumb_touch, stick_touch, index_touch, trackers, dpad, aim_r, aim_l, space_r, space_l, palm_r, palm_l, palm_space_r, palm_space_l })
    }
}

/// The controllers this frame.
#[derive(Resource, Default, Clone, Debug)]
pub struct VrInput {
    pub move_stick: Vec2,
    pub turn_stick: Vec2,
    pub trigger_r: f32,
    pub trigger_l: f32,
    pub grip_r: f32,
    pub grip_l: f32,
    pub a: bool,
    pub b: bool,
    pub x: bool,
    pub y: bool,
    pub click_l: bool,
    pub click_r: bool,
    pub menu: bool,
    pub view: bool,
    pub start: bool,
    /// The grips' squeeze as read (`grip_r` and `grip_l` are 1 while held, else 0).
    pub squeeze_r: f32,
    pub squeeze_l: f32,
    pub thumb_touch: [bool; 2],
    /// The thumb is on the left stick itself.
    pub stick_touch: bool,
    pub index_touch: [bool; 2],
    /// Each finger's curl (0 open, 1 closed; thumb to little) from the tracked hand.
    pub tracked: [Option<[f32; 5]>; 2],
    tracked_said: bool,
    /// The Steam Frame's D-pad: up, down, left, right.
    pub dpad: [bool; 4],
    /// Aim poses (stage space, metres), when tracked.
    pub hand_r: Option<Transform>,
    pub hand_l: Option<Transform>,
    /// Grip poses (stage space, metres), when tracked.
    pub palm_r: Option<Transform>,
    pub palm_l: Option<Transform>,
    /// What the log last said the controllers held, and how many times it said so.
    said: (String, u32),
}

/// How many changes of the controllers' buttons the log shows (`VrInput::read`): enough to
/// see in a player's log that presses arrive, without a line for every press of a session.
const INPUT_LINES: u32 = 40;

impl VrInput {
    pub fn read(&mut self, a: &VrActions, session: &xr::Session<xr::Vulkan>, stage: &xr::Space, time: xr::Time) {
        if let Err(e) = session.sync_actions(&[xr::ActiveActionSet::new(&a.set)]) {
            warn!("VR: xrSyncActions: {e}");
            return;
        }
        for p in super::haptics::take() {
            let shake = xr::HapticVibration::new().amplitude(p.1).duration(xr::Duration::from_nanos(i64::from(p.2) * 1_000_000)).frequency(xr::FREQUENCY_UNSPECIFIED);
            if let Err(e) = a.haptic[p.0].apply_feedback(session, xr::Path::NULL, &shake) {
                debug!("VR: xrApplyHapticFeedback: {e}");
            }
        }
        let v2 = |act: &xr::Action<xr::Vector2f>| act.state(session, xr::Path::NULL).map(|s| Vec2::new(s.current_state.x, s.current_state.y)).unwrap_or_default();
        let f = |act: &xr::Action<f32>| act.state(session, xr::Path::NULL).map(|s| s.current_state).unwrap_or_default();
        let b = |act: &xr::Action<bool>| act.state(session, xr::Path::NULL).map(|s| s.current_state).unwrap_or_default();
        self.move_stick = v2(&a.move_stick);
        self.turn_stick = v2(&a.turn_stick);
        self.trigger_r = f(&a.trigger_r);
        self.trigger_l = f(&a.trigger_l);
        self.squeeze_r = f(&a.grip_r);
        self.squeeze_l = f(&a.grip_l);
        self.grip_r = latch_grip(self.grip_r, self.squeeze_r);
        self.grip_l = latch_grip(self.grip_l, self.squeeze_l);
        self.a = b(&a.a);
        self.b = b(&a.b);
        self.x = b(&a.x);
        self.y = b(&a.y);
        self.click_l = b(&a.click_l);
        self.click_r = b(&a.click_r);
        self.menu = b(&a.menu);
        self.view = b(&a.view);
        self.start = b(&a.start);
        self.thumb_touch = [b(&a.thumb_touch[0]), b(&a.thumb_touch[1])];
        self.stick_touch = b(&a.stick_touch);
        self.index_touch = [b(&a.index_touch[0]), b(&a.index_touch[1])];
        if let Some(t) = &a.trackers {
            for (hand, tracker) in t.iter().enumerate() {
                self.tracked[hand] = stage.locate_hand_joints(tracker, time).ok().flatten().and_then(|joints| {
                    let at = |j: xr::HandJointEXT| {
                        let l = &joints[j.into_raw() as usize];
                        l.location_flags.contains(xr::SpaceLocationFlags::POSITION_VALID).then(|| Vec3::new(l.pose.position.x, l.pose.position.y, l.pose.position.z))
                    };
                    super::fingers::joint_curls(&|i| at(xr::HandJointEXT::from_raw(i as i32)))
                });
            }
            if !self.tracked_said && self.tracked.iter().any(Option::is_some) {
                self.tracked_said = true;
                info!("VR: the hands are tracked: each finger follows its own");
            }
        }
        self.dpad = [b(&a.dpad[0]), b(&a.dpad[1]), b(&a.dpad[2]), b(&a.dpad[3])];
        if self.said.1 < INPUT_LINES {
            let now = self.held();
            if now != self.said.0 {
                self.said.1 += 1;
                info!("VR: controllers: {}", if now.is_empty() { "nothing held" } else { &now });
                self.said.0 = now;
            }
        }
        let pose = |space: &xr::Space| {
            space.locate(stage, time).ok().filter(|l| l.location_flags.contains(xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID)).map(|l| super::xr::pose_to_transform(&l.pose, 1.0))
        };
        self.hand_r = pose(&a.space_r);
        self.hand_l = pose(&a.space_l);
        self.palm_r = pose(&a.palm_space_r);
        self.palm_l = pose(&a.palm_space_l);
        let _ = (&a.aim_r, &a.aim_l, &a.palm_r, &a.palm_l);
    }
}

impl VrInput {
    /// A controller's frame as FNVVR Reborn draws the hands with it (stage space, metres): the
    /// grip's position with the aim's orientation [observed: vr_pipboy_gaze.h,
    /// `vrComputeControllerPoint`]; the aim pose alone where no grip is tracked. `hand` 0 is
    /// the left, 1 the right.
    pub fn frame(&self, hand: usize) -> Option<Transform> {
        let (aim, palm) = if hand == 0 { (self.hand_l, self.palm_l) } else { (self.hand_r, self.palm_r) };
        let aim = aim?;
        Some(Transform { translation: palm.map_or(aim.translation, |p| p.translation), ..aim })
    }

    /// The left thumb presses the D-pad or View.
    pub fn x_left(&self) -> bool {
        self.view || self.dpad.iter().any(|d| *d)
    }

    /// The sticks pushed (past the dead zone) and the buttons held, as the log says them.
    fn held(&self) -> String {
        let mut out = Vec::new();
        let dir = |v: Vec2| match (v.x.abs() > 0.5, v.y.abs() > 0.5) {
            (_, true) if v.y.abs() >= v.x.abs() => Some(if v.y > 0.0 { "up" } else { "down" }),
            (true, _) => Some(if v.x > 0.0 { "right" } else { "left" }),
            _ => None,
        };
        if let Some(d) = dir(self.move_stick) {
            out.push(format!("left stick {d}"));
        }
        if let Some(d) = dir(self.turn_stick) {
            out.push(format!("right stick {d}"));
        }
        for (on, name) in [
            (self.trigger_r > 0.5, "right trigger"),
            (self.trigger_l > 0.5, "left trigger"),
            (self.grip_r > 0.6, "right grip"),
            (self.grip_l > 0.6, "left grip"),
            (self.a, "A"),
            (self.b, "B"),
            (self.x, "X"),
            (self.y, "Y"),
            (self.click_l, "left stick click"),
            (self.click_r, "right stick click"),
            (self.menu, "menu"),
            (self.view, "view"),
            (self.start, "start"),
            (self.dpad[0], "D-pad up"),
            (self.dpad[1], "D-pad down"),
            (self.dpad[2], "D-pad left"),
            (self.dpad[3], "D-pad right"),
        ] {
            if on {
                out.push(name.to_string());
            }
        }
        out.join(", ")
    }
}

/// A grip is held from 40 % of its squeeze until it is under 15 % (Reborn's binding
/// thresholds [observed: bindings_frame_controller.json]): 1 while held, else 0.
pub fn latch_grip(was: f32, squeeze: f32) -> f32 {
    let held = if was > 0.5 { squeeze > 0.15 } else { squeeze >= 0.4 };
    if held { 1.0 } else { 0.0 }
}

/// The virtual gamepad's entity and what it last told Bevy.
#[derive(Default)]
struct PadState {
    entity: Option<Entity>,
    buttons: Vec<(GamepadButton, f32)>,
    axes: Vec<(GamepadAxis, f32)>,
}

/// A push of the left stick with the thumb off it under this is not a walking aid's: the
/// stick springing back, or an aid's rest [design, after the user's StrideWalkReborn 1.1,
/// whose `fStrideFloor` is 0.3].
const JOG_FLOOR: f32 = 0.3;
/// The furthest a thumb's own push goes while the walking aid row is on: it still runs
/// (`pad::STICK_WALK_BELOW`), and a script that looks for a full push does not take it for
/// jogging [observed: FNVVR Reborn gives the game 0.86 to 0.92 for a run by hand and 1.0 for
/// StrideS with that proxy; the user's "StrideS Sprint" script sprints from 0.97].
const THUMB_MOST: f32 = 0.92;

/// The left stick under the Jog in place row (`VrComfort::jog_in_place`): with the thumb
/// `on` it at most [`THUMB_MOST`] of the way, with the thumb off it a push over
/// [`JOG_FLOOR`] all the way.
fn walking_aid(stick: Vec2, on: bool) -> Vec2 {
    if on {
        stick.clamp_length_max(THUMB_MOST)
    } else if stick.length() > JOG_FLOOR {
        stick.normalize()
    } else {
        stick
    }
}

fn feed_gamepad(
    mut commands: Commands,
    vr: Res<VrInput>,
    actions: Option<Res<VrActions>>,
    state: Option<Res<State<nvf_play::PlayState>>>,
    paused: Option<Res<nvf_play::pause::Paused>>,
    vats: Option<Res<nvf_play::vats_mode::VatsMode>>,
    mut raw: MessageWriter<RawGamepadEvent>,
    mut connections: MessageWriter<GamepadConnectionEvent>,
    time: Res<Time<Real>>,
    (comfort, body, wrist, laser, hands, consume): (Res<super::comfort::VrComfort>, Res<super::body::VrBody>, Res<super::pipboy::VrPipBoy>, Res<super::laser::VrLaser>, Res<super::hands::VrHands>, Res<super::consume::ConsumeByHand>),
    (reload, hand_hud, mut x_activates, right_holds, table): (Res<super::magazine::VrReload>, Res<super::hand_hud::HandHud>, Local<Option<bool>>, Res<RightHandHolds>, Res<super::caravan_table::RoomTable>),
    mut pad: Local<PadState>,
    (mut y_press, script): (Local<YPress>, Option<Res<nvf_play::script::ScriptState>>),
) {
    if actions.is_none() {
        return;
    }
    let entity = match pad.entity {
        Some(e) => e,
        None => {
            let e = connect_pad(&mut commands, &mut raw, &mut connections);
            info!("VR: the controllers are a gamepad to the game");
            pad.entity = Some(e);
            return;
        }
    };
    let playing = state.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing);
    let dead = |v: f32| if v.abs() < 0.12 { 0.0 } else { v };
    // Quick Loot's list: the stick of the hand it is shown at moves through it up and down,
    // and the left one does not walk ahead or back meanwhile (Reborn's
    // `vrApplyLootListScroll`).
    let list_left = (playing && nvf_play::quick_loot::holds_input()).then(nvf_play::activate::prompt_at_left);
    let still = playing && super::body::eating(script.as_deref());
    let walk = if playing && comfort.jog_in_place { walking_aid(vr.move_stick, vr.stick_touch) } else { vr.move_stick };
    let axes = [
        (GamepadAxis::LeftStickX, if still { 0.0 } else { dead(walk.x) }),
        (GamepadAxis::LeftStickY, if still || list_left == Some(true) { 0.0 } else { dead(walk.y) }),
        // Turning is this module's while playing (steps); menus scroll with it.
        (GamepadAxis::RightStickX, if playing { 0.0 } else { dead(vr.turn_stick.x) }),
        (GamepadAxis::RightStickY, if playing { 0.0 } else { dead(vr.turn_stick.y) }),
    ];
    // The main menu and the pause menu hold the game paused while it stays Playing (nvf_play
    // `pad::menu_keys` counts them as menus the same way). V.A.T.S.' target choice is a menu
    // too: B leaves it, as the pad's B [observed: rig 2026-12-16, B as Jump left it open].
    let choosing = vats.is_some_and(|v| v.phase == nvf_play::vats_mode::Phase::Marking);
    let menus = !(playing && !paused.is_some_and(|p| p.0)) || choosing;
    // The prompts name these controls, not the pad's buttons (nvf_play `pad::headset_name`).
    if nvf_play::pad::headset_names() != Some(menus) {
        nvf_play::pad::set_headset_names(Some(menus));
    }
    let y = y_press.step(vr.y, time.elapsed_secs(), menus);
    let mut buttons = pad_buttons(&vr, menus, y);
    if let Some(left) = list_left.filter(|_| !menus) {
        let [up, down, ..] = menu_dpad(false, if left { vr.move_stick } else { vr.turn_stick });
        for (b, on) in [(GamepadButton::DPadUp, up), (GamepadButton::DPadDown, down)] {
            if let Some(b) = buttons.iter_mut().find(|(x, _)| *x == b).filter(|_| on) {
                b.1 = 1.0;
            }
        }
    }
    // Choosing V.A.T.S. targets, the right stick's click is not the pad's Grab (RS): the
    // click that opened V.A.T.S. is still held as the buttons turn to the menus' layout,
    // and read as a new Grab it ended Mark and Fire at once ("vats mode: off (... Grab
    // pressed)") [observed: rig 2026-12-21].
    if choosing {
        if let Some(b) = buttons.iter_mut().find(|(b, _)| *b == GamepadButton::RightThumb) {
            b.1 = 0.0;
        }
    }
    // The laser's trigger is the mouse's button (vr/laser.rs), not the pad's.
    for (clicks, b) in [(laser.x_clicks, GamepadButton::West), (laser.a_clicks, GamepadButton::South)] {
        if let Some(b) = buttons.iter_mut().find(|(x, _)| *x == b).filter(|_| clicks) {
            b.1 = 0.0;
        }
    }
    if (laser.on_panel && !laser.keeps_triggers) || laser.on_pipboy {
        let taken = if laser.on_panel && laser.hand == Some(0) { GamepadButton::LeftTrigger2 } else { GamepadButton::RightTrigger2 };
        // Pulled over nothing to click, it stays the pad's.
        let pads = laser.on_panel && laser.pads[laser.hand.unwrap_or(1)];
        if let Some(b) = buttons.iter_mut().find(|(b, _)| *b == taken).filter(|_| !pads) {
            b.1 = 0.0;
        }
    }
    for (kept, b) in laser.at_lever.into_iter().zip([GamepadButton::LeftTrigger2, GamepadButton::RightTrigger2]) {
        if let Some(b) = buttons.iter_mut().find(|(x, _)| *x == b).filter(|_| kept) {
            b.1 = 0.0;
        }
    }
    // The Caravan table's lasers and buttons (vr/caravan_table.rs).
    for (b, value) in buttons.iter_mut() {
        let taken = match b {
            GamepadButton::LeftTrigger2 | GamepadButton::RightTrigger2 => table.takes_triggers,
            GamepadButton::East | GamepadButton::North => table.takes_buttons,
            _ => false,
        };
        if taken {
            *value = 0.0;
        }
    }
    // A real crouch (the VR tab's Sneak, vr/body.rs) holds the sneak control; the stick's
    // click then sneaks no more, which the crouch would only undo [design].
    if comfort.real_crouch && !menus {
        if let Some(b) = buttons.iter_mut().find(|(b, _)| *b == GamepadButton::LeftThumb) {
            b.1 = if body.press_sneak { 1.0 } else { 0.0 };
        }
    }
    // The left wrist (vr/pipboy.rs): looking at it taps the Pip-Boy button (the pad's B, in a
    // menu its back); the right grip there is the light's, not Grab's (nor while it may take a
    // cap, vr/consume.rs).
    for b in buttons.iter_mut() {
        if b.0 == GamepadButton::East && wrist.press {
            b.1 = 1.0;
        }
        if b.0 == GamepadButton::RightThumb && (wrist.right_at_wrist || hands.holster.at || consume.drives.is_some()) && !menus {
            b.1 = 0.0;
        }
        // The left hand holds ammunition: X changes its type, not the game's Reload; A that
        // works the weapon (vr/magazine.rs) is not the game's Activate.
        if b.0 == GamepadButton::West && reload.take_x && !menus {
            b.1 = 0.0;
        }
        if b.0 == GamepadButton::South && reload.take_a && !menus {
            b.1 = 0.0;
        }
        // Melee weapons and fists swing with the hand, not the trigger; the guard blocks.
        if b.0 == GamepadButton::RightTrigger2 && !menus && hands.trigger_held_back {
            b.1 = if hands.press_attack { 1.0 } else { 0.0 };
        }
        if b.0 == GamepadButton::LeftTrigger2 && !menus && (hands.hold_block || right_holds.1.braced) {
            b.1 = 1.0;
        }
    }
    // The prompt at the left hand: its X activates (Reborn's `VrActionFilter`), decided when
    // the press starts and kept until it is let go.
    let x_down = buttons.iter().any(|(b, v)| *b == GamepadButton::West && *v > 0.5);
    *x_activates = match (x_down, *x_activates) {
        (false, _) => None,
        (true, None) => Some(hand_hud.prompt_left && !menus),
        (true, kept) => kept,
    };
    if *x_activates == Some(true) {
        for b in buttons.iter_mut() {
            match b.0 {
                GamepadButton::West => b.1 = 0.0,
                GamepadButton::South => b.1 = 1.0,
                _ => {}
            }
        }
    }
    for (axis, value) in axes {
        let last = pad.axes.iter_mut().find(|(a, _)| *a == axis);
        let changed = match last {
            Some((_, v)) if (*v - value).abs() < 1e-3 => false,
            Some((_, v)) => {
                *v = value;
                true
            }
            None => {
                pad.axes.push((axis, value));
                true
            }
        };
        if changed {
            raw.write(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(entity, axis, value)));
        }
    }
    for (button, value) in buttons {
        let last = pad.buttons.iter_mut().find(|(b, _)| *b == button);
        let changed = match last {
            Some((_, v)) if (*v - value).abs() < 1e-3 => false,
            Some((_, v)) => {
                *v = value;
                true
            }
            None => {
                pad.buttons.push((button, value));
                true
            }
        };
        if changed {
            raw.write(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(entity, button, value)));
        }
    }
}

/// Y's two uses while playing, as Reborn's (tapped: Wait; held: the pause menu), and the
/// pad's Y in menus. A press that began on the other side of a menu opening or closing presses
/// nothing until it is let go, so the press that opened a menu does not act in it too.
#[derive(Default)]
struct YPress {
    /// When it went down, and whether in a menu.
    down: Option<(f32, bool)>,
    /// The hold already acted, or the press crossed into or out of a menu.
    spent: bool,
}

/// What Y presses this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct YOut {
    /// Tapped while playing: the pad's Back (the game's Wait) for this frame.
    wait: bool,
    /// Held while playing: Start (the pause menu).
    pause: bool,
    /// In a menu: the pad's Y.
    menu_y: bool,
}

/// How long Y is held before it opens the pause menu rather than waiting [design: Reborn holds
/// for its pause too; half a second keeps a tap well short of it].
const Y_HOLD: f32 = 0.5;

impl YPress {
    fn step(&mut self, held: bool, now: f32, menus: bool) -> YOut {
        if !held {
            let tapped = matches!(self.down, Some((_, false))) && !self.spent && !menus;
            *self = YPress::default();
            return YOut { wait: tapped, ..default() };
        }
        let (at, in_menu) = *self.down.get_or_insert((now, menus));
        if in_menu != menus {
            self.spent = true;
        }
        if self.spent {
            return YOut::default();
        }
        if in_menu {
            return YOut { menu_y: true, ..default() };
        }
        // A press that opens the pause menu stops there: the menu's own Y is a new press.
        YOut { pause: now - at >= Y_HOLD, ..default() }
    }
}

/// The game's gamepad buttons the controllers press (module notes): in play Reborn's controls
/// as the game's buttons for them, in menus the pad's own.
fn pad_buttons(vr: &VrInput, menus: bool, y: YOut) -> [(GamepadButton, f32); 16] {
    let bf = |on: bool| if on { 1.0 } else { 0.0 };
    let stick = menu_dpad(!menus, vr.move_stick);
    let dpad: [bool; 4] = std::array::from_fn(|i| vr.dpad[i] || stick[i]);
    let grip_r = vr.grip_r > 0.6;
    let grip_l = vr.grip_l > 0.6;
    let (rb, lb, east, north, right_thumb, start, select) = if menus {
        // View leaves a menu as B does; Menu (and a Touch controller's menu button) is Start.
        (grip_r, grip_l, vr.b || vr.view, y.menu_y, vr.click_r, vr.menu || vr.start, false)
    } else {
        // RB is V.A.T.S., Y Jump, B the Pip-Boy, Back Wait, Start the pause menu; LB (Toggle
        // POV) is left alone. The grips hold in the hands themselves (nvf_play `hand_grab`),
        // not by the game's Grab (RS) [observed: Reborn's vr_physics_grab.h, "a press of a
        // free hand's grip holds the object the hand touches"].
        (vr.click_r, false, vr.menu || vr.view, vr.b, false, y.pause || vr.start, y.wait)
    };
    [
        (GamepadButton::DPadUp, bf(dpad[0])),
        (GamepadButton::DPadDown, bf(dpad[1])),
        (GamepadButton::DPadLeft, bf(dpad[2])),
        (GamepadButton::DPadRight, bf(dpad[3])),
        (GamepadButton::RightTrigger2, vr.trigger_r),
        // In play the left trigger is the hands' alone (the magazine, vr/magazine.rs):
        // sent on, it was the game's Block and aim, whose arm animation twisted the right
        // hand on the weapon [owner 2026-12-21]. A melee block is the hand before the face.
        (GamepadButton::LeftTrigger2, if menus { vr.trigger_l } else { 0.0 }),
        (GamepadButton::RightTrigger, bf(rb)),
        (GamepadButton::LeftTrigger, bf(lb)),
        (GamepadButton::South, bf(vr.a)),
        (GamepadButton::East, bf(east)),
        (GamepadButton::West, bf(vr.x)),
        (GamepadButton::North, bf(north)),
        (GamepadButton::LeftThumb, bf(vr.click_l)),
        (GamepadButton::RightThumb, bf(right_thumb)),
        (GamepadButton::Start, bf(start)),
        (GamepadButton::Select, bf(select)),
    ]
}

/// The D-pad (up, down, left, right) the left stick stands for in a menu: the controllers have
/// none, and the game's menus that go by the D-pad alone (the main menu's column, a list the
/// stick does not move, nvf_play `pad::menu_stick`) moved with nothing [observed: rig
/// 2026-12-15, the stick read, the main menu's highlight still]. Pushed past 0.6 one way, the
/// way it is pushed most; none while playing, where the stick moves the player [design].
fn menu_dpad(playing: bool, stick: Vec2) -> [bool; 4] {
    if playing || stick.length() < 0.6 {
        return [false; 4];
    }
    if stick.y.abs() >= stick.x.abs() {
        [stick.y > 0.0, stick.y < 0.0, false, false]
    } else {
        [false, false, stick.x < 0.0, stick.x > 0.0]
    }
}

/// A free hand pushes after this long free (Reborn's `VrHandBodyGate::SettleTime`), seconds.
const HAND_SETTLE: f32 = 0.3;

/// Whether `hand` (stage, metres) is at the chest of `head` (stage): 15 to 50 cm below the
/// head, 10 cm behind it to 35 cm ahead along its heading, within 22 cm to either side
/// [observed: Reborn's vr_grab.h `VrGrabChestZone`].
pub fn at_chest(head: &Transform, hand: Vec3) -> bool {
    let fwd = head.rotation * Vec3::NEG_Z;
    let flat = Vec3::new(fwd.x, 0.0, fwd.z).try_normalize().unwrap_or(Vec3::NEG_Z);
    let side = Vec3::new(-flat.z, 0.0, flat.x);
    let o = hand - head.translation;
    let (below, ahead, across) = (-o.y, o.dot(flat), o.dot(side));
    (0.15..=0.50).contains(&below) && (-0.10..=0.35).contains(&ahead) && across.abs() <= 0.22
}

/// The controllers' own gamepad (not hidden by [`hide_real_pads`]).
#[derive(Component)]
struct VrPad;

/// A real gamepad taken away from the game, as it was connected.
struct HiddenPad {
    entity: Entity,
    name: String,
    vendor_id: Option<u16>,
    product_id: Option<u16>,
}

/// Real gamepads are hidden from the game while the VR tab's Hide gamepads is on (Reborn's
/// `d3d9.vrHideGamepad`, on by default [observed: README; vr_gamepad_hook.h "Report no
/// gamepad even if one is connected"]): each gets a disconnection, which keeps its entity but
/// takes its `Gamepad` away, so Bevy drops its input [observed: bevy_input 0.20.1
/// gamepad.rs, `gamepad_connection_system` removes `Gamepad`, `gamepad_event_processing_system`
/// skips an entity without it]. A pad plugged in later is hidden the frame after; turning the
/// row off connects them again as they were.
fn hide_real_pads(
    comfort: Res<super::comfort::VrComfort>,
    pads: Query<(Entity, &Gamepad, Option<&Name>), Without<VrPad>>,
    mut hidden: Local<Vec<HiddenPad>>,
    mut raw: MessageWriter<RawGamepadEvent>,
    mut connections: MessageWriter<GamepadConnectionEvent>,
) {
    let mut send = |e: GamepadConnectionEvent| {
        raw.write(RawGamepadEvent::Connection(e.clone()));
        connections.write(e);
    };
    if !comfort.hide_gamepad {
        for pad in hidden.drain(..) {
            info!("VR: the gamepad \"{}\" is the game's again", pad.name);
            send(GamepadConnectionEvent::new(pad.entity, GamepadConnection::Connected { name: pad.name, vendor_id: pad.vendor_id, product_id: pad.product_id }));
        }
        return;
    }
    for (entity, pad, name) in &pads {
        let name = name.map_or_else(|| "gamepad".to_string(), |n| n.as_str().to_string());
        info!("VR: the gamepad \"{name}\" is hidden from the game while the headset is used");
        hidden.retain(|h| h.entity != entity);
        hidden.push(HiddenPad { entity, name, vendor_id: pad.vendor_id(), product_id: pad.product_id() });
        send(GamepadConnectionEvent::new(entity, GamepadConnection::Disconnected));
    }
}

/// The controllers' gamepad, announced as bevy_gilrs announces a real pad: with both messages.
/// Bevy makes the gamepad (its `Gamepad` component) only from `GamepadConnectionEvent`; the
/// raw one alone left every press of the controllers without a gamepad to land on, and the
/// menus never moved [observed: rig 2026-12-15, the presses read, no gamepad].
fn connect_pad(commands: &mut Commands, raw: &mut MessageWriter<RawGamepadEvent>, connections: &mut MessageWriter<GamepadConnectionEvent>) -> Entity {
    let e = commands.spawn((Name::new("VR controllers"), VrPad)).id();
    let connected = GamepadConnectionEvent::new(e, GamepadConnection::Connected { name: "VR controllers".into(), vendor_id: None, product_id: None });
    raw.write(RawGamepadEvent::Connection(connected.clone()));
    connections.write(connected);
    e
}

/// While playing, the player's heading and pitch follow the head (the stage's yaw plus the
/// headset's), so everything the game aims along the view goes where the player looks. A
/// heading the game set itself (a load, a door, a script, the mouse) turns the stage instead.
fn follow_head(
    vr: Res<VrInput>,
    mut state: ResMut<VrState>,
    player: Option<ResMut<nvf_play::player::Player>>,
    play: Option<Res<State<nvf_play::PlayState>>>,
    comfort: Res<super::comfort::VrComfort>,
    time: Res<Time<Real>>,
    (mut turning, wheel, script): (Local<super::comfort::Turning>, Option<Res<nvf_play::weapon_wheel::HandWheel>>, Option<Res<nvf_play::script::ScriptState>>),
    vats: Option<Res<nvf_play::vats_mode::VatsMode>>,
) {
    let Some(mut player) = player else { return };
    if !state.tracking {
        return;
    }
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing);
    // The game moved the heading since this module wrote it: turn the stage by as much.
    if let Some(w) = state.written_heading {
        let d = player.heading - w;
        if d.abs() > 1e-4 {
            state.yaw_base -= d;
        }
    } else {
        // First tracked frame: the stage turned so the head looks where the player did.
        let (hmd_yaw, _, _) = state.head.rotation.to_euler(EulerRot::YXZ);
        state.yaw_base = -player.heading - hmd_yaw;
    }
    // V.A.T.S. has the heading: its target was brought in front of the head above, and the head
    // looks about from there without turning the player. Written back, the head's heading had
    // the game turn onto the target again each frame, and the room stood still before the eyes
    // however the head turned [observed: rig 2026-12-24; Reborn: vr_head_look.cpp
    // `adjustVatsCamera`].
    if vats.is_some_and(|v| v.holds_view() || v.playing_back()) {
        turning.reset();
        state.written_heading = Some(player.heading);
        return;
    }
    // The right stick held down holds the quick wheel open (vr/hands.rs): no turn.
    // In a conversation the stick turns too, pushed more sideways than up or down (Reborn's
    // `vrDialogueTurnStick`).
    let talking = script.as_ref().and_then(|s| s.rt.as_ref()).is_some_and(|rt| rt.game.dialogue.is_some()) && vr.turn_stick.x.abs() > vr.turn_stick.y.abs();
    if (playing && !wheel.is_some_and(|w| w.held)) || talking {
        // Snap or smooth, as the VR tab says (vr/comfort.rs).
        state.yaw_base -= turning.update(&comfort, vr.turn_stick.x, time.delta_secs());
    } else {
        // The stick served a menu or the wheel: it turns nothing until it was let go.
        turning.reset();
    }
    let world = Quat::from_rotation_y(state.yaw_base) * state.head.rotation;
    let (yaw, pitch, _) = world.to_euler(EulerRot::YXZ);
    player.heading = -yaw;
    if playing {
        player.pitch = pitch.clamp(-1.5, 1.5);
    }
    state.written_heading = Some(player.heading);
}

/// The hands' marks.
#[derive(Component)]
pub struct HandMark(pub usize);

/// The tracked hands in the world (Bevy space), each frame; the right hand's aim line becomes
/// the weapon's (`nvf_play::HandAim`) while a weapon is out and the player plays.
#[allow(clippy::type_complexity)]
fn place_hands(
    mut commands: Commands,
    state: Res<VrState>,
    vr: Res<VrInput>,
    control: Option<Res<nvf_play::control::PlayerControl>>,
    play: Option<Res<State<nvf_play::PlayState>>>,
    mut aim: ResMut<nvf_play::HandAim>,
    mut held: ResMut<RightHandHolds>,
    free: Res<super::free_hands::FreeHands>,
    mut marks: Query<(&HandMark, &mut Transform, &mut Visibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut made: Local<bool>,
    (time, mut free_for, hands_state): (Res<Time<Real>>, Local<[f32; 2]>, Res<super::hands::VrHands>),
) {
    let upm = super::UNITS_PER_METER;
    if !*made {
        *made = true;
        let layer = bevy::camera::visibility::RenderLayers::layer(super::stereo::HUD_LAYER);
        // The palm; its fingers are vr/fingers.rs's, curled by the triggers and grips.
        let hand_mesh = meshes.add(Cuboid::new(0.03 * upm, 0.07 * upm, 0.08 * upm));
        let hand_mat = materials.add(StandardMaterial { base_color: Color::srgb(0.35, 0.38, 0.42), unlit: true, ..default() });
        for i in 0..2 {
            commands.spawn((Name::new("VR hand"), HandMark(i), Mesh3d(hand_mesh.clone()), MeshMaterial3d(hand_mat.clone()), Transform::default(), Visibility::Hidden, layer.clone(), bevy::light::NotShadowCaster));
        }
        return;
    }
    let world_of = |local: &Transform| -> Transform {
        let yaw = Quat::from_rotation_y(state.yaw_base);
        let c = state.center.unwrap_or(Vec3::ZERO);
        Transform { translation: state.eye_base() + yaw * ((local.translation - c) * upm), rotation: yaw * local.rotation, scale: Vec3::ONE }
    };
    // Test aid `NVF_VR_TEST_HAND=1` or `=<right m>,<up m>,<ahead m>,<yaw left deg>`: without
    // a tracked right controller (SteamVR's null headset), one held there from the head
    // (1: 18 cm right, 25 cm down, 35 cm ahead, pointing 10 degrees left).
    static TEST_HAND: std::sync::OnceLock<Option<[f32; 4]>> = std::sync::OnceLock::new();
    let test_r = TEST_HAND
        .get_or_init(|| {
            let v = std::env::var("NVF_VR_TEST_HAND").ok()?;
            if v == "1" {
                return Some([0.18, -0.25, 0.35, 10.0]);
            }
            let n: Vec<f32> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
            (n.len() == 4).then(|| [n[0], n[1], n[2], n[3]])
        })
        .map(|[x, y, z, deg]| {
            let yaw = Quat::from_rotation_y(state.head.rotation.to_euler(EulerRot::YXZ).0);
            Transform { translation: state.head.translation + yaw * Vec3::new(x, y, -z), rotation: yaw * Quat::from_rotation_y(deg.to_radians()), scale: Vec3::ONE }
        });
    let hand_r = vr.hand_r.or(test_r);
    let hands = [vr.hand_l, hand_r];
    let holding = control.as_ref().is_some_and(|c| c.weapon_out) && play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing);
    for (m, mut t, mut v) in &mut marks {
        // The marks stand in only where the game draws no hands of its own: none while its
        // first-person body is drawn (vr/free_hands.rs, last frame's), whether its hands are
        // at the controllers, on the weapon or at the Pip-Boy; the right one gives way to the
        // weapon held in it (`hold_weapon`). Nor where no hands are wanted (a menu, the meal).
        match hands[m.0].filter(|_| state.tracking && !(m.0 == 1 && holding) && !free.body_drawn && !free.none_wanted) {
            Some(h) => {
                *t = world_of(&h);
                *v = Visibility::Visible;
            }
            None => *v = Visibility::Hidden,
        }
    }
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing);
    let weapon_out = control.as_ref().is_some_and(|c| c.weapon_out);
    // The weapon at the grip's position, turned as the hand aims (Reborn's `handInGame`):
    // at the aim pose's own position it sat a few centimetres ahead of the hand.
    let right = vr.frame(1).or(hand_r).filter(|_| state.tracking && playing).map(|h| world_of(&h));
    held.0 = right.filter(|_| weapon_out);
    // The grip's position with the aim's turn, as Reborn measures the other hand.
    held.1.left = vr.frame(0).filter(|_| state.tracking && playing).map(|h| world_of(&h));
    // A left hand that holds something keeps it off the weapon (Reborn's `leftGripOnWeapon`).
    held.1.grip = vr.grip_l > 0.5 && !hands_state.holds(0);
    if held.0.is_none() || !held.1.grip || held.1.left.is_none() {
        held.1.holding = false;
        held.1.braced = false;
    }
    // Which hands may take things (vr/hands.rs `may_take`); the left one not once it is on
    // the weapon this frame.
    let frees = [hands_state.takes(0) && !held.1.holding && !held.1.braced, hands_state.takes(1)];
    // A free hand pushes loose objects (nvf_play `grab::hand_pushers`): tracked, its grip
    // open and nothing in it, after 0.3 s so (Reborn's `VrHandBodyGate::SettleTime`: not
    // while the grip closes on something, nor right after it let go).
    let dt = time.delta_secs();
    let free = [
        held.1.left.is_some() && vr.grip_l < 0.3 && frees[0] && !hands_state.holds(0),
        right.is_some() && vr.grip_r < 0.3 && frees[1] && !hands_state.holds(1),
    ];
    let palms = [vr.palm_l.or(vr.hand_l), vr.palm_r.or(vr.hand_r)];
    for i in 0..2 {
        free_for[i] = if free[i] { free_for[i] + dt } else { 0.0 };
        aim.pushers[i] = palms[i].filter(|_| free_for[i] >= HAND_SETTLE && state.tracking && playing).map(|p| nvf_play::space::to_game(world_of(&p).translation));
    }
    // The right hand at the chest: an item let go of there is picked up (nvf_play `grab`).
    aim.at_chest = playing && state.tracking && vr.palm_r.or(vr.hand_r).is_some_and(|p| at_chest(&state.head, p.translation));
    // The grab picks and holds along the right hand (nvf_play `grab`, `HandAim::reach`).
    aim.reach = right.map(|t| (nvf_play::space::to_game(t.translation), nvf_play::space::to_game(t.rotation * Vec3::NEG_Z)));
    // The hands hold what they touch (nvf_play `hand_grab`, Reborn's physics grab): each at its
    // palm, while it is free for it.
    let grips = [vr.grip_l > 0.6, vr.grip_r > 0.6];
    for i in 0..2 {
        let palm = if i == 0 { vr.palm_l.or(vr.hand_l) } else { vr.palm_r.or(vr.hand_r) };
        aim.hands[i] = palm.filter(|_| state.tracking && playing).map(|p| {
            let w = world_of(&p);
            let c = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            let g = c * w.rotation * c.inverse();
            nvf_play::hand_grab::HandInput { at: nvf_play::space::to_game(w.translation), rot: [g.x, g.y, g.z, g.w], grip: grips[i], free: frees[i], chest: at_chest(&state.head, p.translation) }
        });
    }
    // The activation pick goes along both hands (nvf_play `activate::choose_hand`).
    aim.reach_left = held.1.left.map(|t| (nvf_play::space::to_game(t.translation), nvf_play::space::to_game(t.rotation * Vec3::NEG_Z)));
    aim.line = right.filter(|_| weapon_out).map(|t| {
        let dir = t.rotation * Vec3::NEG_Z;
        let origin = nvf_play::space::to_game(t.translation);
        let d = nvf_play::space::to_game(dir);
        (origin, d)
    });
}

/// What the gun's line meets, for the reticle: after [`hold_weapon`], which turns the line
/// to run between the two hands on a long gun.
fn aim_point(
    aim: Res<nvf_play::HandAim>,
    play: Option<Res<State<nvf_play::PlayState>>>,
    mut point: ResMut<VrAimPoint>,
    mut phys: Option<ResMut<nvf_play::phys::PhysState>>,
    combat: Option<Res<nvf_play::combat::Combat>>,
) {
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing);
    let gun = combat.is_some_and(|c| c.crosshair_cone.is_some());
    point.0 = aim.line.filter(|_| gun && playing).map(|(origin, dir)| {
        let far = super::hand_hud::RETICLE_FAR * super::UNITS_PER_METER;
        let hit = phys.as_deref_mut().and_then(|p| {
            let mut filter = p.player.as_ref().map_or_else(fnv_phys::Filter::default, |c| fnv_phys::Filter::excluding(c.key()));
            filter.exclude_layers.insert(fnv_phys::layers::TRIGGER);
            filter.exclude.extend(p.world.held_key());
            p.world.queries_for_ray(origin, dir, far, &filter).ray(origin, dir, far, &filter).map(|h| h.distance)
        });
        let d = hit.unwrap_or(far);
        [origin[0] + dir[0] * d, origin[1] + dir[1] * d, origin[2] + dir[2] * d]
    });
}

/// Where the gun in the hand points this frame (game space): what it would hit, or far out;
/// the headset's reticle hangs there (vr/hand_hud.rs). None without a gun.
#[derive(Resource, Default)]
pub struct VrAimPoint(pub Option<[f32; 3]>);

/// The right controller's aim pose in the world (Bevy space) while a weapon is out and the
/// player plays, for [`hold_weapon`].
#[derive(Resource, Default)]
pub struct RightHandHolds(pub Option<Transform>, pub TwoHands);

/// The left hand for the two-handed grip (Reborn's [observed: vr_weapon_hand.cpp
/// `updateGrip`, `TwoHandedGripDistance` 0.15 m, `BracedGripDistance` 0.2 m;
/// vr_weapon_aim.cpp `vrComputeTwoHandedPose`]):
/// the left grip pressed within 15 cm of where the game holds a long gun with the left hand,
/// or anywhere along its fore-end [design: the fork owner 2026-12-22, the single point was
/// missed by a few centimetres], on a rifle,
/// a heavy weapon or a launcher takes the weapon in both hands until it is let go; the line
/// between the hands then aims it. The right hand is turned by the smallest rotation that
/// brings the left hand's place on the weapon onto the line to the left controller, so its
/// roll is kept. On a pistol the left grip within 20 cm of the right hand braces it: the
/// game aims, holding it in both hands, until the grip is let go. On a two-handed melee
/// weapon the left hand takes its place on the handle the same way and rides there; the
/// right hand alone swings it (Reborn's `GripKind::TwoHandedMelee`).
#[derive(Default, Clone, Copy, Debug)]
pub struct TwoHands {
    /// The left controller's aim pose in the world (Bevy space) while playing.
    pub left: Option<Transform>,
    pub grip: bool,
    pub holding: bool,
    /// A pistol braced by the left hand: the game aims while it is (Reborn's `m_braced`).
    pub braced: bool,
    /// Where the weapon takes its magazine (Bevy space), for the manual reload
    /// (vr/hands.rs): a gun in the hand this frame.
    pub well: Option<Vec3>,
    /// The left hand's place on a long gun (Bevy space), for its highlight
    /// (vr/highlights.rs).
    pub support: Option<Vec3>,
    /// The weapon's animation prefix while it is in the hand.
    pub prefix: &'static str,
    /// The melee weapon's blade in the hand's frame (metres: from the hand to the far side
    /// of the model), once measured (vr/hands.rs sweeps it).
    pub blade: Option<(Vec3, Vec3)>,
    /// Why the grip held took no weapon has been said, until the grip is let go.
    pub told: bool,
}

/// Reach from the left hand's place on the weapon for the grip to take it, metres.
pub const TWO_HANDED_REACH: f32 = 0.15;

/// From a pistol's right hand, the reach for the left to brace it, metres.
pub const BRACED_REACH: f32 = 0.2;
/// How far past the left hand's place a long gun's fore-end is taken, metres.
const FORE_END: f32 = 0.12;

/// How far the left hand is from the stretch of a long gun it can take: from halfway
/// between the right hand and `support` (the left hand's place) to [`FORE_END`] past it
/// (game units, any space).
pub fn fore_end_distance(right: Vec3, support: Vec3, left: Vec3) -> f32 {
    let from = right.lerp(support, 0.5);
    let to = support + (support - right).normalize_or_zero() * FORE_END * super::UNITS_PER_METER;
    let along = to - from;
    let t = if along.length_squared() > 0.0 { ((left - from).dot(along) / along.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    left.distance(from + along * t)
}

/// The weapons held with both hands: rifles, heavy weapons and launchers.
pub fn two_handed(prefix: &str) -> bool {
    matches!(prefix, "2hr" | "2ha" | "2hh" | "2hl")
}

/// The turn of the right hand that points the weapon along the line between the hands:
/// `support` from the right hand to the left hand's place on the weapon, `target` from the
/// right hand to the left controller (any space, the same for both).
pub fn two_handed_turn(support: Vec3, target: Vec3) -> Quat {
    let (Some(from), Some(to)) = (support.try_normalize(), target.try_normalize()) else { return Quat::IDENTITY };
    if from.cross(to).length() < 1e-4 {
        return Quat::IDENTITY;
    }
    Quat::from_rotation_arc(from, to)
}

/// A melee weapon as it rests in the hand (`hold_weapon`): the model, its turn from the view
/// with no attack or block playing, and its blade in the hand's frame (metres).
#[derive(Default)]
struct MeleeRest {
    model: Option<Entity>,
    turn: Option<Quat>,
    /// The sphere around the model's meshes from the hand, in the weapon's own frame (game
    /// units), and whether two frames in a row measured the same: a model just brought in is
    /// still being placed.
    sphere: Option<(Vec3, f32)>,
    measured: bool,
    tries: u32,
    /// The blade's tip as last logged, and how often.
    said: (Vec3, u32),
    /// A thrown weapon's hold as its throw lets go of it: looked for, and used when the game's
    /// idle holds it far from that.
    thrown: Option<Option<crate::player_body::ThrownGrip>>,
}

/// How far the throw's end turns a thrown weapon in the hand from its idle for the hand to
/// hold it that way: a spear's idle holds it as a cane (Reborn's `ThrownRegripTurn`, 75°).
const REGRIP_TURN: f32 = 1.309;

/// Seconds after a swing or a guard for the game's clip to be over: the weapon rests again.
const REST_AFTER: f32 = 1.5;
/// Frames the model's bounds, or a thrown weapon's throw, are looked for.
const BLADE_TRIES: u32 = 600;

/// The rotation of an affine, without its scale.
fn rotation_only(a: &bevy::math::Affine3A) -> Quat {
    a.to_scale_rotation_translation().1
}

/// The sphere around the meshes under `model`, in `node`'s frame (its units).
fn sphere_under(model: Entity, node: Entity, children: &Query<&Children>, shapes: &Query<&bevy::camera::primitives::Aabb, With<Mesh3d>>, globals: &Query<&GlobalTransform>) -> Option<(Vec3, f32)> {
    let to_node = globals.get(node).ok()?.affine().inverse();
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    let mut queue = vec![model];
    let mut seen = 0;
    while let Some(e) = queue.pop() {
        seen += 1;
        if seen > 4096 {
            break;
        }
        if let (Ok(b), Ok(g)) = (shapes.get(e), globals.get(e)) {
            let m = to_node * g.affine();
            for k in 0..8 {
                let corner = Vec3::from(b.center) + Vec3::from(b.half_extents) * Vec3::new(if k & 1 == 0 { -1.0 } else { 1.0 }, if k & 2 == 0 { -1.0 } else { 1.0 }, if k & 4 == 0 { -1.0 } else { 1.0 });
                let p = m.transform_point3(corner);
                low = low.min(p);
                high = high.max(p);
            }
        }
        queue.extend(children.get(e).into_iter().flatten().copied());
    }
    (low.x <= high.x).then(|| ((low + high) * 0.5, (high - low).length() * 0.5))
}

/// The blade of a melee weapon whose model lies in the sphere at `centre` from the hand (the
/// hand's axes, game units): from the hand towards the centre to the sphere's far side, in
/// metres (Reborn's `vrMeasureBlade`); none for a sphere too small or large for a weapon.
fn blade_of(centre: Vec3, radius: f32, units_per_metre: f32) -> Option<(Vec3, Vec3)> {
    if !(2.0..=150.0).contains(&radius) {
        return None;
    }
    let distance = centre.length();
    let along = if distance > 1e-3 { centre / distance } else { Vec3::NEG_Z };
    Some((Vec3::ZERO, along * ((distance + radius) / units_per_metre)))
}

/// A beam that follows the weapon's muzzle follows it in the hand, not where the clips pose the
/// first-person rig (`particles::HandHeld`). `told`: what was put there last, which stays while
/// the rig is not posed again (a menu holds the game).
fn from_the_hand(held: Option<Res<crate::particles::HandHeld>>, anim: Option<ResMut<nvf_play::combat::WeaponAnim>>, body: Option<Res<crate::player_body::PlayerBody>>, mut told: Local<Option<[f32; 3]>>) {
    let (Some(h), Some(mut anim)) = (held.and_then(|h| h.0), anim) else { return };
    let Some(muzzle) = anim.muzzle.filter(|m| *told != Some(*m)) else { return };
    let Some(posed) = body.and_then(|b| b.posed_root(true)).map(|t| t.compute_affine()) else { return };
    let at = (h.root_now(posed) * posed.inverse()).transform_point3(Vec3::from(muzzle)).to_array();
    anim.muzzle = Some(at);
    *told = Some(at);
}

/// The first-person arms and weapon in the right hand (Reborn's design: the rig is turned by
/// the turn from the view to the controller, and moved so the weapon node lands on the
/// controller; the game's animation of the arms and the weapon plays on as before). The
/// lens nodes that draw the rig bigger for the monitor's field of view stand still in VR, so
/// the weapon is drawn at its true size.
fn hold_weapon(
    mut held: ResMut<RightHandHolds>,
    mut aim: ResMut<nvf_play::HandAim>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    player: Option<Res<nvf_play::player::Player>>,
    mut transforms: Query<&mut Transform>,
    mut said: Local<bool>,
    mut missed: Local<u32>,
    pip: Option<Res<nvf_play::pipboy::PipBoy>>,
    (hands, anim, mut rest, throw): (Res<super::hands::VrHands>, Option<Res<nvf_play::combat::WeaponAnim>>, Local<MeleeRest>, Res<super::throw_arm::ThrowArm>),
    (children, shapes, globals): (Query<&Children>, Query<&bevy::camera::primitives::Aabb, With<Mesh3d>>, Query<&GlobalTransform>),
    mut in_hand: Option<ResMut<crate::particles::HandHeld>>,
) {
    if let Some(h) = in_hand.as_mut() {
        h.0 = None;
    }
    held.1.well = None;
    held.1.support = None;
    // While the Pip-Boy is up the arms hold it, not the gun: both are free hands at their
    // controllers (vr/free_hands.rs), the Pip-Boy on the left wrist [observed: rig 2026-12-16,
    // the rig moved to the right hand by the gun's hold carried the Pip-Boy off to the side].
    let pip_up = pip.is_some_and(|p| p.phase != nvf_play::pipboy::Phase::Down);
    aim.steady = false;
    aim.muzzle = None;
    let Some(hand) = held.0.filter(|_| !pip_up) else { return };
    let why = match (&body, &player) {
        (None, _) => Some("no player body"),
        (_, None) => Some("no player"),
        (Some(b), _) if !b.first_person_drawn() => Some("the first-person rig is not drawn"),
        (Some(b), _) if b.first_person_held().is_none() => Some("the first-person rig has no weapon node"),
        _ => None,
    };
    if let Some(why) = why {
        if *missed < 3 {
            *missed += 1;
            info!("VR: the weapon is not held in the hand: {why}");
        }
        return;
    }
    let (Some(body), Some(player)) = (body, player) else { return };
    let Some(rig) = body.first_person_held() else { return };
    // Game space (Z up) from Bevy space: the world root's turn undone.
    let to_game = crate::world::game_to_bevy().rotation.inverse();
    let mut hand_rot = to_game * hand.rotation;
    let hand_pos = to_game * hand.translation;
    let view_rot = to_game * nvf_play::space::look_rotation(player.heading, player.pitch);
    let mut weapon = Vec3::from(rig.weapon.translation);
    // A melee weapon stays in the hand as it rests in it: the swing the game plays with the
    // hand's, and its block, turn the arms, not the weapon [observed: Reborn holds the
    // game's attack back while the hand swings, `VrMeleeSwing::swingsWithHand`]. An automatic
    // one's attack is the game's to play.
    let mut animated = rotation_only(&rig.weapon);
    let model = body.first_person_placed().and_then(|p| p.3);
    if rest.model != model {
        *rest = MeleeRest { model, ..default() };
    }
    let ready = anim.is_some_and(|a| a.ready);
    // A thrown weapon the idle holds otherwise than its throw is held as the throw lets go of
    // it (Reborn's `regripThrown`).
    if rig.prefix == "1gt" && throw.blade && model.is_some() {
        if rest.thrown.is_none() && ready {
            rest.tries += 1;
            // Not in the first frames: the weapon is ready before combat has named its attack,
            // so there is no clip yet, or the last weapon's [observed: rig 2026-12-23].
            let grip = (rest.tries >= super::throw_arm::SETTLED).then(|| body.thrown_grip()).flatten();
            if let Some(g) = &grip {
                info!(
                    "VR: the thrown weapon's attack clip lets go of it at {:.2} s, turned {:.0} degrees in the hand from its idle: held {}",
                    g.at,
                    g.turn.to_degrees(),
                    if g.turn > REGRIP_TURN { "as the throw lets go of it" } else { "as in its idle" }
                );
            }
            if grip.is_some() || rest.tries >= BLADE_TRIES {
                rest.thrown = Some(grip.filter(|g| g.turn > REGRIP_TURN));
            }
        }
        if let Some(Some(grip)) = &rest.thrown {
            if let Some((node, local, placed)) = body.regripped(grip) {
                for (e, t) in std::iter::once((node, local)).chain(grip.parts.iter().copied()) {
                    if let Ok(mut at) = transforms.get_mut(e) {
                        *at = t;
                    }
                }
                weapon = Vec3::from(placed.translation);
                animated = rotation_only(&placed);
            }
        }
    }
    let mut still = Quat::IDENTITY;
    let mut blade = None;
    if matches!(rig.prefix, "1hm" | "2hm" | "h2h") && !aim.melee_auto && model.is_some() {
        if ready && (rest.turn.is_none() || hands.since_melee > REST_AFTER) {
            rest.turn = Some(view_rot.inverse() * animated);
        }
        if let Some(turn) = rest.turn {
            still = view_rot * turn * animated.inverse();
        }
        if let (false, Some(model), Some((node, frame))) = (rest.measured, model, body.first_person_weapon_node()) {
            if let Some((centre, radius)) = sphere_under(model, node, &children, &shapes, &globals) {
                // From the node's frame to the model's.
                let scale = rig.weapon.matrix3.x_axis.length();
                let now = (frame.compute_affine().inverse().transform_point3(centre) * scale, radius * scale);
                rest.tries += 1;
                rest.measured = rest.sphere.is_some_and(|(c, r)| c.distance(now.0) + (r - now.1).abs() < 0.05) || rest.tries >= BLADE_TRIES;
                rest.sphere = Some(now);
            }
        }
        // As it rests in the hand now. Measured once, in the frame it was equipped, the blade
        // kept the turn the drawing clip had there: a sledge hit where nothing was drawn, half
        // a metre from its head [observed: rig 2026-12-24].
        if let (true, Some(turn), Some((centre, radius))) = (rest.measured, rest.turn, rest.sphere) {
            blade = blade_of(turn * centre, radius, super::UNITS_PER_METER);
            if let Some((_, tip)) = blade.filter(|(_, tip)| rest.said.1 < 8 && (rest.said.1 == 0 || tip.distance(rest.said.0) > 0.15)) {
                rest.said = (tip, rest.said.1 + 1);
                info!("VR: the melee weapon's blade is {:.2} m long, its tip {:.2} m right, {:.2} m up, {:.2} m ahead of the hand", tip.length(), tip.x, tip.y, -tip.z);
            }
        }
    }
    held.1.blade = blade;
    let place = |hand_rot: Quat| {
        let turn = hand_rot * view_rot.inverse() * still;
        Transform { translation: hand_pos - turn * weapon, rotation: turn, scale: Vec3::ONE }
    };
    let mut moved = place(hand_rot);
    // Both hands on a long gun: the line between them aims it (`TwoHands`).
    let two = &mut held.1;
    if !two.grip {
        two.told = false;
    }
    if rig.prefix != "1hp" {
        two.braced = false;
    }
    let tell = |two: &mut TwoHands, why: String| {
        if two.grip && !two.holding && !two.braced && !two.told {
            two.told = true;
            info!("VR: the left grip takes no weapon: {why}");
        }
    };
    match (two.left, rig.support.filter(|_| two_handed(rig.prefix))) {
        (Some(left), Some(support)) => {
            let support = moved.transform_point(support);
            let left = to_game * left.translation;
            let reach = fore_end_distance(hand_pos, support, left) / super::UNITS_PER_METER;
            if two.grip && !two.holding && reach <= TWO_HANDED_REACH {
                two.holding = true;
                info!("VR: the weapon is held with both hands");
            }
            tell(two, format!("the left hand is {:.0} cm from its place on the weapon", reach * 100.0));
            if two.holding {
                let r = two_handed_turn(support - hand_pos, left - hand_pos);
                hand_rot = r * hand_rot;
                moved = place(hand_rot);
                if let Some((o, d)) = aim.line {
                    aim.line = Some((o, (r * Vec3::from(d)).to_array()));
                }
            }
        }
        (Some(left), _) if rig.prefix == "2hm" && rig.support.is_some() => {
            // The left hand takes its place on the handle and rides there.
            let support = moved.transform_point(rig.support.unwrap_or_default());
            let reach = support.distance(to_game * left.translation) / super::UNITS_PER_METER;
            if two.grip && !two.holding && reach <= TWO_HANDED_REACH {
                two.holding = true;
                info!("VR: the melee weapon is held with both hands, the right hand swings it");
            }
            tell(two, format!("the left hand is {:.0} cm from its place on the handle", reach * 100.0));
        }
        (Some(left), _) if rig.prefix == "1hp" => {
            two.holding = false;
            let reach = (to_game * left.translation).distance(hand_pos) / super::UNITS_PER_METER;
            if two.grip && !two.braced && reach <= BRACED_REACH {
                two.braced = true;
                info!("VR: the left hand braces the pistol");
            }
            tell(two, format!("the left hand is {:.0} cm from the right one", reach * 100.0));
        }
        (left, support) => {
            two.holding = false;
            let why = if left.is_none() {
                "no left controller".to_string()
            } else if !two_handed(rig.prefix) {
                format!("a one-handed weapon ({})", rig.prefix)
            } else if support.is_none() {
                "the weapon's rig has no left hand".to_string()
            } else {
                String::new()
            };
            tell(two, why);
        }
    }
    aim.steady = two.holding || two.braced;
    let root = moved * rig.posed_root;
    if let Some([outer, inner]) = rig.lens {
        for e in [outer, inner] {
            if let Ok(mut t) = transforms.get_mut(e) {
                *t = Transform::IDENTITY;
            }
        }
    }
    if let Ok(mut t) = transforms.get_mut(rig.root) {
        *t = root;
    }
    if let Some(h) = in_hand.as_mut() {
        h.0 = Some(crate::particles::HeldRoot { root: rig.root, posed: rig.posed_root.compute_affine(), drawn: root.compute_affine() });
    }
    aim.muzzle = rig.muzzle.map(|m| moved.transform_point(m).to_array());
    // The magazine well [design: no part of the model says where it is]: on a long gun 40 %
    // of the way from the right hand to the left hand's place, 5 cm below; on a pistol in
    // its grip, 3 cm under the hand.
    let upm = super::UNITS_PER_METER;
    let down = Vec3::new(0.0, 0.0, -1.0);
    let well = match rig.support.filter(|_| two_handed(rig.prefix)) {
        Some(s) => Some(hand_pos + (moved.transform_point(s) - hand_pos) * 0.4 + down * 0.05 * upm),
        None if rig.prefix == "1hp" => Some(hand_pos + down * 0.03 * upm),
        None => None,
    };
    held.1.well = well.map(|w| to_game.inverse() * w);
    held.1.support = rig.support.map(|s| to_game.inverse() * moved.transform_point(s));
    held.1.prefix = rig.prefix;
    if !*said {
        *said = true;
        info!("VR: the first-person weapon is held in the right hand ({:.0} units from where the game drew it)", (hand_pos - weapon).length());
    }
}

#[cfg(test)]
mod tests {
    /// In V.A.T.S. the target comes in front of the head once, and the head looks about from
    /// there: the game keeps the heading, the view turns with the head.
    #[test]
    fn the_head_looks_about_in_vats() {
        use bevy::prelude::*;
        use nvf_play::{player::Player, vats_mode::{Phase, VatsMode}};
        let mut app = App::new();
        app.init_resource::<super::VrInput>().init_resource::<super::VrState>().init_resource::<crate::vr::comfort::VrComfort>().init_resource::<Time<Real>>().init_resource::<VatsMode>();
        app.insert_resource(Player { heading: 0.4, pitch: 0.0, eye_height: 112.0, feet: [0.0; 3], body_eye: None, body_view: None, placed: None });
        app.world_mut().resource_mut::<super::VrState>().tracking = true;
        app.add_systems(Update, super::follow_head);
        let turn = |app: &mut App, yaw: f32| app.world_mut().resource_mut::<super::VrState>().head.rotation = Quat::from_rotation_y(yaw);
        // Where the view looks, as a heading.
        let looks = |app: &App| {
            let s = app.world().resource::<super::VrState>();
            -(Quat::from_rotation_y(s.yaw_base) * s.head.rotation).to_euler(EulerRot::YXZ).0
        };
        let heading = |app: &App| app.world().resource::<Player>().heading;
        turn(&mut app, 0.1);
        app.update();
        assert!((heading(&app) - 0.4).abs() < 1e-5 && (looks(&app) - 0.4).abs() < 1e-5);
        // The game faces the target.
        app.world_mut().resource_mut::<VatsMode>().phase = Phase::Firing;
        app.world_mut().resource_mut::<Player>().heading = 1.0;
        app.update();
        assert!((looks(&app) - 1.0).abs() < 1e-5, "{}", looks(&app));
        // The head turns 0.3 to the left: the view with it, the player not.
        turn(&mut app, 0.4);
        for _ in 0..3 {
            app.update();
            assert!((looks(&app) - 0.7).abs() < 1e-5 && (heading(&app) - 1.0).abs() < 1e-5);
        }
        // Over, the player faces where the head looks; the room does not turn.
        app.world_mut().resource_mut::<VatsMode>().phase = Phase::Off;
        app.update();
        assert!((looks(&app) - 0.7).abs() < 1e-5 && (heading(&app) - 0.7).abs() < 1e-5);
    }

    #[test]
    fn a_blade_runs_from_the_hand_to_the_far_side_of_the_model() {
        use bevy::prelude::*;
        // A blade 70 units long from the hand, up and ahead.
        let along = Vec3::new(0.0, 0.6, -0.8);
        let (base, tip) = super::blade_of(along * 35.0, 35.0, 70.0).unwrap();
        assert_eq!(base, Vec3::ZERO);
        assert!((tip - along).length() < 1e-5, "{tip}");
        // Centred on the hand: along its pointing.
        assert_eq!(super::blade_of(Vec3::ZERO, 14.0, 70.0).unwrap().1, Vec3::new(0.0, 0.0, -0.2));
        assert!(super::blade_of(along, 1.0, 70.0).is_none() && super::blade_of(along, 200.0, 70.0).is_none());
    }

    #[test]
    fn the_chest_is_below_and_a_little_ahead_of_the_head_whichever_way_it_faces() {
        use bevy::prelude::*;
        let head = Transform::from_xyz(0.0, 1.7, 0.0);
        assert!(super::at_chest(&head, Vec3::new(0.0, 1.4, -0.15)));
        assert!(!super::at_chest(&head, Vec3::new(0.0, 1.65, -0.15)), "at the chin");
        assert!(!super::at_chest(&head, Vec3::new(0.35, 1.4, -0.15)), "beside the body: the hip holster's side");
        assert!(!super::at_chest(&head, Vec3::new(0.0, 1.4, -0.5)), "arm's length ahead");
        // Turned right: the chest turns with the heading.
        let turned = Transform::from_xyz(0.0, 1.7, 0.0).with_rotation(Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2));
        assert!(super::at_chest(&turned, Vec3::new(0.15, 1.4, 0.0)));
        assert!(!super::at_chest(&turned, Vec3::new(0.0, 1.4, -0.3)));
    }

    use super::*;

    #[test]
    fn a_walking_aid_pushes_the_stick_all_the_way_and_a_thumb_a_little_less() {
        let at = |x: f32, y: f32, on| super::walking_aid(Vec2::new(x, y), on);
        assert!((at(0.0, 1.0, true).length() - super::THUMB_MOST).abs() < 1e-6);
        assert_eq!(at(0.0, 0.5, true), Vec2::new(0.0, 0.5), "a light push is as it is");
        assert!((at(0.3, 0.4, false).length() - 1.0).abs() < 1e-6, "jogging, whatever its pace");
        assert_eq!(at(0.0, 0.2, false), Vec2::new(0.0, 0.2), "the stick at rest");
        assert!(super::THUMB_MOST > nvf_play::pad::STICK_WALK_BELOW, "the thumb still runs");
    }

    #[test]
    fn two_hands_aim_along_the_line_between_them_keeping_the_roll() {
        // The left hand's place 40 cm ahead of the right on the barrel; the left controller
        // 40 cm ahead and 10 cm up: the weapon pitches up by atan(0.1/0.4).
        let r = two_handed_turn(Vec3::new(0.0, 0.0, -0.4), Vec3::new(0.0, 0.1, -0.4));
        let fwd = r * Vec3::NEG_Z;
        assert!((fwd.y.atan2(-fwd.z) - (0.1f32).atan2(0.4)).abs() < 1e-4);
        assert!((r * Vec3::X - Vec3::X).length() < 1e-4, "no roll: the right axis stays");
        assert_eq!(two_handed_turn(Vec3::ZERO, Vec3::Z), Quat::IDENTITY);
        assert_eq!(two_handed_turn(Vec3::Z, Vec3::Z * 2.0), Quat::IDENTITY);
        assert!(two_handed("2hr") && two_handed("2hl") && !two_handed("1hp") && !two_handed("2hm") && !two_handed("h2h"));
    }

    #[test]
    fn the_left_stick_is_the_d_pad_in_menus_only() {
        assert_eq!(menu_dpad(false, Vec2::new(0.1, -0.9)), [false, true, false, false]);
        assert_eq!(menu_dpad(false, Vec2::new(0.1, 0.9)), [true, false, false, false]);
        assert_eq!(menu_dpad(false, Vec2::new(-0.8, 0.3)), [false, false, true, false]);
        assert_eq!(menu_dpad(false, Vec2::new(0.7, 0.0)), [false, false, false, true]);
        assert_eq!(menu_dpad(false, Vec2::new(0.3, 0.3)), [false; 4]);
        assert_eq!(menu_dpad(true, Vec2::new(0.0, -1.0)), [false; 4]);
    }

    fn pressed(buttons: &[(GamepadButton, f32)]) -> Vec<GamepadButton> {
        buttons.iter().filter(|(_, v)| *v > 0.5).map(|(b, _)| *b).collect()
    }

    /// Reborn's controls as the game's pad buttons while playing; the pad's own in menus.
    #[test]
    fn the_controllers_press_reborns_controls_in_play_and_the_pads_own_in_menus() {
        use GamepadButton::*;
        let play = |f: &dyn Fn(&mut VrInput)| {
            let mut vr = VrInput::default();
            f(&mut vr);
            pressed(&pad_buttons(&vr, false, YOut::default()))
        };
        assert_eq!(play(&|v| v.a = true), [South], "A activates");
        assert_eq!(play(&|v| v.b = true), [North], "B jumps (the pad's Y)");
        assert_eq!(play(&|v| v.x = true), [West], "X readies and reloads");
        assert_eq!(play(&|v| v.click_r = true), [RightTrigger], "the right stick's click is V.A.T.S. (RB)");
        assert_eq!(play(&|v| v.grip_r = 1.0), [], "the right grip holds in the hand, not the game's Grab (RS)");
        assert_eq!(play(&|v| v.grip_l = 1.0), [], "the left grip is not Toggle POV (LB)");
        assert_eq!(play(&|v| v.menu = true), [East], "the menu button opens the Pip-Boy (B)");
        assert_eq!(play(&|v| v.dpad = [false, true, false, false]), [DPadDown], "the Frame's D-pad is the hotkeys'");
        assert_eq!(play(&|v| v.move_stick = Vec2::new(0.0, -1.0)), [], "the left stick moves, no D-pad");
        let menu = |f: &dyn Fn(&mut VrInput)| {
            let mut vr = VrInput::default();
            f(&mut vr);
            pressed(&pad_buttons(&vr, true, YOut { menu_y: vr.y, ..default() }))
        };
        assert_eq!(menu(&|v| v.b = true), [East], "B goes back");
        assert_eq!(menu(&|v| v.y = true), [North]);
        assert_eq!(menu(&|v| v.grip_l = 1.0), [LeftTrigger], "the grips are the tabs");
        assert_eq!(menu(&|v| v.grip_r = 1.0), [RightTrigger]);
        assert_eq!(menu(&|v| v.menu = true), [Start]);
        assert_eq!(menu(&|v| v.move_stick = Vec2::new(0.0, -1.0)), [DPadDown]);
    }

    /// Y tapped waits, held opens the pause menu, and a press that crosses into a menu acts
    /// no more until it is let go.
    #[test]
    fn y_tapped_waits_held_pauses_and_a_press_that_opens_a_menu_stays_out_of_it() {
        let mut y = YPress::default();
        assert_eq!(y.step(true, 0.0, false), YOut::default());
        assert_eq!(y.step(true, 0.2, false), YOut::default());
        assert_eq!(y.step(false, 0.3, false), YOut { wait: true, ..default() }, "a tap waits on release");
        assert_eq!(y.step(false, 0.4, false), YOut::default(), "for one frame");
        assert_eq!(y.step(true, 1.0, false), YOut::default());
        assert_eq!(y.step(true, 1.6, false), YOut { pause: true, ..default() }, "held, the pause menu");
        assert_eq!(y.step(true, 1.7, true), YOut::default(), "the menu opened: the press is spent");
        assert_eq!(y.step(false, 1.8, true), YOut::default(), "and its release waits for nothing");
        assert_eq!(y.step(true, 2.0, true), YOut { menu_y: true, ..default() }, "a new press in the menu is the pad's Y");
        assert_eq!(y.step(true, 2.1, false), YOut::default(), "the menu closed under it: spent");
        assert_eq!(y.step(false, 2.2, false), YOut::default(), "no wait on its release");
    }

    #[test]
    fn the_controllers_become_a_gamepad_whose_buttons_the_game_sees() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin));
        app.add_systems(PreUpdate, (|mut commands: Commands, mut raw: MessageWriter<RawGamepadEvent>, mut connections: MessageWriter<GamepadConnectionEvent>, mut done: Local<bool>| {
            if !*done {
                *done = true;
                connect_pad(&mut commands, &mut raw, &mut connections);
            }
        })
        .before(InputSystems));
        app.update();
        app.update();
        let pad = app.world_mut().query_filtered::<Entity, With<Gamepad>>().single(app.world()).expect("one gamepad");
        app.world_mut().write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(pad, GamepadButton::South, 1.0)));
        app.update();
        assert!(app.world().get::<Gamepad>(pad).unwrap().pressed(GamepadButton::South));
    }
}
