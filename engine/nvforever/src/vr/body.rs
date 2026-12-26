//! The player's body in the room (vr/mod.rs): sneaking by a real crouch, room-scale walking
//! and the runtime's recentre, as FNVVR Reborn does them [observed: the fork owner's FNVVR fork,
//! src/d3d9/vr/vr_sneak_rules.h and .cpp, vr_sneak.cpp, vr_roomscale.cpp; the rules of the
//! capsule's walk are nvf_play's `head_follow`].
//!
//! - Real crouch (the VR tab's Sneak row): the head's height against the height it was last
//!   held at upright; 35 cm below it the player sneaks, back within 25 cm it stands. The
//!   standing height starts at the first height and follows the head up at 10 cm a second
//!   (a jump or tiptoe barely moves it), never down. The game's sneak control is pressed for
//!   0.1 s and left for 0.4 s until the game sneaks as wanted (the game may refuse a toggle).
//!   While the game sneaks its camera drops, and the head is already down: the view is
//!   raised by what the game took off (learned while standing, at most 45 units).
//! - Room-scale walking (the Room-scale walking row): the capsule follows the head, and the
//!   view stops at what stops the capsule (nvf_play `head_follow`).
//! - Recentre: when the runtime moves its tracking space (SteamVR's recentre), the head is
//!   taken again as standing at the player's eye, looking where the player looks.

use bevy::prelude::*;

use super::{UNITS_PER_METER, VrState};

/// How far the head goes below its standing height to crouch, metres.
pub const CROUCH_DEPTH: f32 = 0.35;
/// How much higher the head comes back up to stand, metres.
pub const CROUCH_HYSTERESIS: f32 = 0.10;

/// Tells from the head's height whether the player crouches (Reborn's `VrPhysicalCrouch`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PhysicalCrouch {
    standing: Option<f32>,
    pub crouched: bool,
}

impl PhysicalCrouch {
    /// How fast the standing height follows the head up, metres a second.
    pub const RISE: f32 = 0.1;

    /// The head's height this frame (metres, from any fixed level); whether it crouches.
    pub fn update(&mut self, head: f32, dt: f32) -> bool {
        let standing = match self.standing {
            None => head,
            Some(s) if head > s => head.min(s + Self::RISE * dt),
            Some(s) => s,
        };
        self.standing = Some(standing);
        let drop = standing - head;
        self.crouched = if self.crouched { drop > CROUCH_DEPTH - CROUCH_HYSTERESIS } else { drop >= CROUCH_DEPTH };
        self.crouched
    }

    pub fn standing(&self) -> Option<f32> {
        self.standing
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Presses the game's sneak control until the game sneaks as wanted (Reborn's
/// `VrSneakToggle`): the control toggles, so it is held 0.1 s, then left 0.4 s before the
/// game's state is compared again.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SneakToggle {
    press: f32,
    wait: f32,
}

impl SneakToggle {
    pub const PRESS: f32 = 0.1;
    pub const SETTLE: f32 = 0.4;

    /// Whether the control is held this frame.
    pub fn update(&mut self, wanted: bool, sneaking: bool, allowed: bool, dt: f32) -> bool {
        if !allowed {
            self.press = 0.0;
        }
        if self.press > 0.0 {
            self.press -= dt;
            if self.press <= 0.0 {
                self.wait = Self::SETTLE;
            }
            return true;
        }
        if self.wait > 0.0 {
            self.wait -= dt;
            return false;
        }
        if !allowed || wanted == sneaking {
            return false;
        }
        self.press = Self::PRESS - dt;
        if self.press <= 0.0 {
            self.wait = Self::SETTLE;
        }
        true
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Keeps the view at the head's height while the game sneaks (Reborn's `VrSneakCamera`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SneakCamera {
    standing: Option<f32>,
    pub raise: f32,
    rising: bool,
    rise_time: f32,
}

impl SneakCamera {
    /// The standing height's smoothing, seconds.
    pub const SMOOTHING: f32 = 1.0;
    /// The largest raise, game units (about 0.65 m).
    pub const MAX_RAISE: f32 = 45.0;
    /// A raise under which the camera counts as back up, game units.
    pub const BACK_UP: f32 = 0.5;
    /// The longest wait for the camera to come back up, seconds.
    pub const MAX_RISE_TIME: f32 = 1.5;

    /// The game's camera height above the player's feet (game units; `None` while it does
    /// not follow the player, the raise then kept); the raise this frame.
    pub fn update(&mut self, height: Option<f32>, sneaking: bool, dt: f32) -> f32 {
        let Some(h) = height else { return self.raise };
        let drop = self.standing.map_or(0.0, |s| s - h);
        // The camera comes back up over a few frames once the game stops sneaking.
        if sneaking {
            self.rising = true;
            self.rise_time = 0.0;
        } else if self.rising {
            self.rise_time += dt;
            self.rising = drop >= Self::BACK_UP && self.rise_time < Self::MAX_RISE_TIME;
        }
        if self.rising {
            self.raise = drop.clamp(0.0, Self::MAX_RAISE);
            return self.raise;
        }
        self.standing = Some(match self.standing {
            None => h,
            Some(s) => s + (h - s) * (dt / Self::SMOOTHING).min(1.0),
        });
        self.raise = 0.0;
        0.0
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The body's state between frames.
#[derive(Resource, Default)]
pub struct VrBody {
    pub crouch: PhysicalCrouch,
    toggle: SneakToggle,
    pub camera: SneakCamera,
    /// The game's sneak control is to be held this frame (vr/input.rs `feed_gamepad`).
    pub press_sneak: bool,
    said_crouch: Option<bool>,
    said_raise: bool,
    said_room: bool,
}

/// Before the pad is fed: whether the real crouch holds the sneak control this frame.
pub fn crouch(
    mut body: ResMut<VrBody>,
    state: Res<VrState>,
    comfort: Res<super::comfort::VrComfort>,
    control: Option<Res<nvf_play::control::PlayerControl>>,
    play: Option<Res<State<nvf_play::PlayState>>>,
    paused: Option<Res<nvf_play::pause::Paused>>,
    time: Res<Time<Real>>,
) {
    let body = &mut *body;
    if !comfort.real_crouch {
        body.press_sneak = false;
        body.toggle.reset();
        body.crouch.reset();
        body.said_crouch = None;
        return;
    }
    let dt = time.delta_secs();
    let crouched = if state.tracking { body.crouch.update(state.head.translation.y, dt) } else { body.crouch.crouched };
    if state.tracking && body.said_crouch != Some(crouched) {
        if let Some(s) = body.crouch.standing() {
            info!(
                "VR: the head is {:.2} m below its standing height of {:.2} m: the player {}",
                s - state.head.translation.y,
                s,
                if crouched { "crouches" } else { "stands" }
            );
        }
        body.said_crouch = Some(crouched);
    }
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0);
    let sneaking = control.as_ref().is_some_and(|c| c.sneak);
    body.press_sneak = body.toggle.update(crouched, sneaking, playing && state.tracking && control.is_some(), dt);
}

/// The view's adjustments of the frame, before the head is placed (stereo.rs `place_head`):
/// the runtime's recentre, the raise while the game sneaks under a real crouch, and the
/// room-scale walk (the capsule's move for the head is taken out of the head's offset, the
/// view stopped at a wall, the next move asked).
#[allow(clippy::too_many_arguments)]
pub fn room(
    mut body: ResMut<VrBody>,
    mut state: ResMut<VrState>,
    comfort: Res<super::comfort::VrComfort>,
    player: Option<Res<nvf_play::player::Player>>,
    control: Option<Res<nvf_play::control::PlayerControl>>,
    play: Option<Res<State<nvf_play::PlayState>>>,
    follow: Option<ResMut<nvf_play::head_follow::HeadFollow>>,
    time: Res<Time<Real>>,
    script: Option<Res<nvf_play::script::ScriptState>>,
) {
    let body = &mut *body;
    let dt = time.delta_secs();
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing);
    // The raise: the game eye's height above the feet, from the world camera (the game's
    // eye as `place_head` takes it).
    if comfort.real_crouch {
        let height = player.as_ref().filter(|_| playing).map(|p| nvf_play::space::to_game(state.game_eye)[2] - p.feet[2]);
        let raise = body.camera.update(height, control.as_ref().is_some_and(|c| c.sneak), dt);
        if raise > 0.0 && !body.said_raise {
            body.said_raise = true;
            info!("VR: the game lowers its camera to sneak; the view is kept at the head's height");
        }
    } else {
        body.camera.reset();
    }
    let Some(mut follow) = follow else { return };
    let yaw = Quat::from_rotation_y(state.yaw_base);
    // What the capsule moved for the head: the game's eye moved with it, so the head's
    // offset gives it back (the view stays where it was).
    let made = follow.take_achieved();
    if made != [0.0; 2] {
        if let Some(c) = state.center.as_mut() {
            let world = nvf_play::space::to_bevy([made[0], made[1], 0.0]) / UNITS_PER_METER;
            *c += yaw.inverse() * world;
        }
    }
    if !comfort.roomscale || !playing || !state.tracking || eating(script.as_deref()) {
        follow.stand();
        return;
    }
    let (Some(player), Some(center)) = (player, state.center) else {
        follow.stand();
        return;
    };
    // The head in the world, from the capsule (game x, y).
    let head = state.game_eye + yaw * ((state.head.translation - center) * UNITS_PER_METER);
    let g = nvf_play::space::to_game(head);
    let mut offset = [g[0] - player.feet[0], g[1] - player.feet[1]];
    if follow.view_stops() {
        let back = nvf_play::head_follow::pushback(offset, nvf_play::head_follow::HEAD_ROOM_M * UNITS_PER_METER);
        if back != [0.0; 2] {
            let world = nvf_play::space::to_bevy([back[0], back[1], 0.0]) / UNITS_PER_METER;
            if let Some(c) = state.center.as_mut() {
                *c += yaw.inverse() * world;
            }
            offset = [offset[0] - back[0], offset[1] - back[1]];
        }
    }
    follow.wanted = nvf_play::head_follow::wanted_move(offset, nvf_play::head_follow::DEAD_ZONE_M * UNITS_PER_METER);
    if !body.said_room {
        body.said_room = true;
        info!("VR: room-scale walking: the player's capsule follows the head");
    }
}

/// The runtime moved its tracking space (SteamVR's recentre): the next frame takes the head
/// again as standing at the player's eye and turns the stage so it looks where the player
/// looks (vr/input.rs `follow_head`).
pub fn recentre(state: &mut VrState, body: &mut VrBody) {
    state.center = None;
    state.written_heading = None;
    body.crouch.reset();
    body.camera.reset();
    info!("VR: the runtime moved its tracking space: recentred on the head");
}

/// Whether the player eats a corpse: neither the stick nor the room moves them meanwhile
/// (Reborn's `VrBodyView::holdsMove`).
pub fn eating(script: Option<&nvf_play::script::ScriptState>) -> bool {
    script.and_then(|s| s.rt.as_ref()).is_some_and(|rt| rt.game.in_perk_act(fnv_sim::FormId::PLAYER_REF, fnv_game::activate_choices::Act::Cannibal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crouch_is_35_cm_below_the_standing_height_and_10_less_to_stand() {
        let mut c = PhysicalCrouch::default();
        assert!(!c.update(1.70, 0.01));
        assert!(!c.update(1.40, 0.01), "30 cm down: still standing");
        assert!(c.update(1.35, 0.01), "35 cm down: crouched");
        assert!(c.update(1.44, 0.01), "26 cm down: still crouched");
        assert!(!c.update(1.46, 0.01), "24 cm down: up");
        // The standing height follows the head up slowly: a jump barely moves it.
        c.update(2.20, 0.1);
        assert!((c.standing().unwrap() - 1.71).abs() < 1e-4);
        // Stood up from a seat: risen within a few seconds.
        let mut seated = PhysicalCrouch::default();
        seated.update(1.20, 0.01);
        for _ in 0..600 {
            seated.update(1.70, 0.01);
        }
        assert!((seated.standing().unwrap() - 1.70).abs() < 1e-4);
        assert!(seated.update(1.30, 0.01));
    }

    #[test]
    fn the_toggle_presses_until_the_game_sneaks_and_waits_between_presses() {
        let mut t = SneakToggle::default();
        let dt = 0.05;
        assert!(!t.update(false, false, true, dt), "as wanted: no press");
        assert!(t.update(true, false, true, dt), "pressed");
        assert!(t.update(true, false, true, dt), "held 0.1 s");
        assert!(!t.update(true, false, true, dt), "then left");
        // Left for 0.4 s, then, the game having refused, pressed again.
        let waited = (1..20).find(|_| t.update(true, false, true, dt)).unwrap();
        assert!((7..=9).contains(&waited), "pressed again after {waited} frames");
        let mut t = SneakToggle::default();
        assert!(!t.update(true, false, false, dt), "not allowed (a menu): no press");
        assert!(t.update(true, false, true, dt));
        assert!(!t.update(true, false, false, dt), "a menu opened: the press is cut short");
    }

    #[test]
    fn the_view_is_raised_by_what_the_game_drops_to_sneak() {
        let mut c = SneakCamera::default();
        for _ in 0..100 {
            assert_eq!(c.update(Some(64.0), false, 0.05), 0.0);
        }
        assert_eq!(c.update(Some(50.0), true, 0.05), 14.0);
        assert_eq!(c.update(None, true, 0.05), 14.0, "not following: kept");
        // Stopped sneaking: raised until the camera is back up.
        assert_eq!(c.update(Some(55.0), false, 0.05), 9.0);
        assert_eq!(c.update(Some(64.0), false, 0.05), 0.0);
        assert_eq!(c.update(Some(10.0), true, 0.05), SneakCamera::MAX_RAISE);
    }
}
