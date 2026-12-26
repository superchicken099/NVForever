//! VR mode (`--vr`): the game in an OpenXR headset, the port of FNVVR Reborn's features
//! as NVForever's own (docs/design/vr.md).
//!
//! FNVVR Reborn is by df4l (<https://github.com/df4l/FNVVR>) and is ported here with their
//! approval. This code is an altered version, rewritten in Rust; it is not FNVVR Reborn.
//! Reborn's zlib licence notice is kept in `LICENSE-FNVVR-Reborn.txt` beside this file, and
//! LEGAL.md has the details.
//!
//! Stage 1, built here:
//! - OpenXR on the renderer's own Vulkan device ([`xr`]), the frame paced by the runtime, both
//!   eyes drawn by cameras that copy the world camera's settings every frame ([`stereo`]) into
//!   the runtime's swapchains ([`render`]).
//! - Head tracking: the world camera follows the headset (rotation and position, from a centre
//!   taken when the session starts); the player's heading and pitch follow the head, so the
//!   crosshair, activation and aiming go where the player looks.
//! - Controllers: a virtual gamepad the game's controller support reads ([`input`]); the right
//!   stick turns in steps or smoothly ([`comfort`]).
//! - The interface (HUD and menus) on a panel in front of the player, the runtime's quad layer
//!   ([`stereo`], [`render`]).
//! - The settings page's VR tab ([`comfort`]), after FNVVR Reborn's VR options page.
//!
//! Stage 2, Reborn's hands and body (docs/design/vr.md "Stage 2"): recentring, a real crouch
//! and room-scale walking ([`body`]); the Pip-Boy on the left wrist ([`pipboy`]); lasers on
//! the interface and the Pip-Boy ([`laser`]); the HUD on the hand ([`hand_hud`]); the
//! two-handed grip ([`input`]) and scopes as lenses ([`scopes`]); holsters, the quick wheel,
//! manual reload, melee, throwing and aid items by hand ([`hands`]); mini-games in the room
//! ([`stereo`] `SceneView`).
//!
//! The world scale: one metre is 1 / 0.0142875 game units [hypothesis: the community's
//! figure for the game's unit, 1/70 m to within 0.02 %].

// Bevy systems: what they ask of the world is their signature.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod aid;
mod ammo_label;
mod camera_screen;
pub mod binoculars;
pub mod body;
pub mod caravan_table;
pub mod charge_ring;
pub mod comfort;
pub mod console_keyboard;
pub mod console_keys;
pub mod console_terminal;
pub mod consume;
pub mod hand_hud;
pub mod hands;
pub mod haptics;
pub mod input;
pub mod input_lock;
pub mod finger_poses;
pub mod fingers;
pub mod fovea;
pub mod free_hands;
pub mod highlights;
mod laser;
pub mod limb_hold;
pub mod lock_hands;
pub mod manhandle;
pub mod magazine;
pub mod minigame_seat;
pub mod pipboy;
pub mod preview;
pub mod reflectron_room;
pub mod reload;
pub mod pipboy_touch;
pub mod render;
pub mod room_menu;
pub mod room_scene;
pub mod slot_lever;
pub mod splatter;
pub mod stereo;
pub mod table_signals;
pub mod terminal_room;
mod test_head;
mod test_parts;
pub mod throw_arm;
pub mod throw_parts;
pub mod use_anim;
pub mod vigor_room;
pub mod weapon_drawn;
pub mod xr;

use std::sync::OnceLock;

use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::{Render, RenderApp, RenderSystems};
use fnv_extender::traits::*;
use openxr as oxr;

pub use render::XrFrameInfo;
pub use xr::{XrBoot, XrSession, XrShared};

/// Game units per metre.
pub const UNITS_PER_METER: f32 = 1.0 / 0.0142875;

/// The eye images' format, once the session chose it.
pub static EYE_FORMAT: OnceLock<bevy::render::render_resource::TextureFormat> = OnceLock::new();

impl ExtractResource<RenderApp> for XrShared {
    type Source = XrShared;
    fn extract_resource(source: &Self::Source) -> Self {
        source.clone()
    }
}

/// Before `DefaultPlugins`: the runtime and headset, and the Vulkan extensions they need.
/// Returns false (and logs why) when VR cannot start; the game then runs on the monitor.
pub fn init_before_renderer(app: &mut App) -> bool {
    match xr::boot(app) {
        Ok(boot) => {
            app.insert_resource(boot);
            // Leaf cards face each eye's position, not the head's roll (tree.rs).
            crate::tree::LEAVES_FACE_EYE.store(true, std::sync::atomic::Ordering::Relaxed);
            // DLSS's Default model is the cheap one in a headset (dlss/sizing.rs).
            crate::dlss::sizing::HEADSET.store(true, std::sync::atomic::Ordering::Relaxed);
            // The weapon is drawn and holstered at once (vr/weapon_drawn.rs).
            crate::player_body::INSTANT_EQUIP.store(true, std::sync::atomic::Ordering::Relaxed);
            // The world hides the hands behind it (nvf_assets first_person_depth_vr.wesl).
            nvf_assets::nif_material::TRUE_FIRST_PERSON_DEPTH.store(true, std::sync::atomic::Ordering::Relaxed);
            // The mouse and the keyboard are the desktop's from here on (vr/input_lock.rs).
            input_lock::lock();
            // The headset paces the frames (`wait_frame`). Bevy's own setting for a game holds
            // it to 60 updates a second while another window has the focus, under every
            // headset's rate [observed: bevy_winit `WinitSettings::game`].
            app.insert_resource(bevy::winit::WinitSettings::continuous());
            true
        }
        Err(why) => {
            error!("VR: not started: {why}");
            eprintln!("VR: not started: {why}");
            false
        }
    }
}

/// The head and eyes as the frame's views put them (stage space, metres), and how the stage
/// lies in the game.
#[derive(Resource, Default)]
pub struct VrState {
    /// The session runs and the views were located this frame.
    pub tracking: bool,
    pub head: Transform,
    pub eyes: [Transform; 2],
    pub fovs: [oxr::Fovf; 2],
    /// Bevy yaw (radians) of the stage in the world.
    pub yaw_base: f32,
    /// Head position (stage, metres) that stands at the game's eye.
    pub center: Option<Vec3>,
    /// The game's eye (Bevy space) this frame, before the head offset.
    pub game_eye: Vec3,
    /// What this module last wrote into the world camera's translation and the player's heading.
    pub written_translation: Option<Vec3>,
    pub written_heading: Option<f32>,
    pub frames: u64,
    pub told_not_render: bool,
    /// Sum of waits, frames, sum of the rest, last wait's end.
    pub timing: (f64, u32, f64, Option<std::time::Instant>),
    pub sched_ms: f64,
    /// The tilt an animation that drives the view (the opening's wake-up in bed) gives the
    /// head, eased in and out (stereo.rs `take_game_eye`); the identity otherwise.
    pub tilt: Quat,
    /// The character creator's portrait camera (the game's, Bevy space) while it shows the
    /// face, and the head (stage) when it began (stereo.rs `take_game_eye`).
    pub portrait: Option<(Transform, Transform)>,
    /// Where the head stands instead of over the player's feet (Bevy x and z): the seat at the
    /// Caravan table (vr/caravan_table.rs).
    pub seat: Option<Vec2>,
    /// Where the view stands instead of in the head: behind the player while they eat a corpse
    /// (`keep_first_person`; Bevy).
    pub behind: Option<Vec3>,
    /// The height the head is at on that seat (Bevy y), where the seat gives one: the slot
    /// machine's stool (vr/minigame_seat.rs).
    pub seat_eye: Option<f32>,
    /// How far the view is raised over the game's eye this frame, game units (vr/body.rs:
    /// the game's sneak drop undone under a real crouch).
    pub raise: f32,
}

impl VrState {
    /// The point the head's offset is taken from: the game's eye, raised (vr/body.rs).
    pub fn eye_base(&self) -> Vec3 {
        self.game_eye + nvf_play::space::to_bevy([0.0, 0.0, self.raise])
    }

    /// A point in the world (Bevy space, game units) in the stage (metres): [`Self::to_world`]
    /// undone.
    pub fn to_stage(&self, world: Vec3) -> Vec3 {
        let yaw = Quat::from_rotation_y(self.yaw_base);
        self.center.unwrap_or(Vec3::ZERO) + yaw.inverse() * ((world - self.eye_base()) / UNITS_PER_METER)
    }

    /// A pose in the stage (metres) in the world (Bevy space, game units).
    pub fn to_world(&self, local: &Transform) -> Transform {
        let yaw = Quat::from_rotation_y(self.yaw_base);
        let c = self.center.unwrap_or(Vec3::ZERO);
        Transform { translation: self.eye_base() + yaw * ((local.translation - c) * UNITS_PER_METER), rotation: yaw * local.rotation, scale: Vec3::ONE }
    }
}

#[derive(Default)]
pub struct VrPlugin;

/// The Pip-Boy comes up and goes down at once in VR (nvf_play `pipboy::PipBoy::instant`):
/// FNVVR Reborn skips the arm's raise and lower animations, the forearm already following
/// the left controller [observed: the fork owner's FNVVR fork, vr_pipboy_animation.h
/// `VrPipBoyAnimation`, "those animations are mostly invisible and only delay the Pip-Boy"].
fn skip_pipboy_clips(pip: Option<ResMut<nvf_play::pipboy::PipBoy>>, mut said: Local<bool>) {
    let Some(mut pip) = pip else { return };
    if !pip.instant {
        pip.instant = true;
        if !*said {
            *said = true;
            info!("VR: the Pip-Boy's arm raise and lower clips are skipped");
        }
    }
}

/// Scopes in VR, as FNVVR Reborn's [observed: README "Real scopes (a magnified lens on the
/// weapon, with its own reticle)"]: the zoomed world in the weapon's own lens (the 3D scope,
/// nvf_play `aim_zoom::Scope3d`, its camera down the barrel: scope_view.rs `lens_camera`),
/// never the full-screen picture, which would cover both eyes; a scope with no known lens
/// shows nothing more than the gun [design]. The eyes keep the headset's field of view, so
/// the aim's zoom does not reach them (stereo.rs `eye_frustum`). The VR tab's Scope lens off
/// draws no lens, for a slower GPU: the scope keeps the model's own glass [observed: Reborn's
/// CHANGELOG, "Settings > VR > Scope lens turns the lens off, for a slower GPU: the scope then
/// keeps the model's own glass"; vr_options.h `scopeLens` true].
fn scopes(mut lens: ResMut<nvf_play::aim_zoom::Scope3d>, mut scope: ResMut<nvf_play::aim_zoom::Scope>, comfort: Res<comfort::VrComfort>, mut said: Local<bool>) {
    if lens.on != comfort.scope_lens {
        lens.on = comfort.scope_lens;
    }
    if scope.on && !(comfort.scope_lens && scope.lens_3d && lens.lens) {
        *scope = default();
        if !*said {
            *said = true;
            info!("VR: this scope has no lens on the weapon: no full-screen picture");
        }
    }
}

/// Where the view stands behind an eating player: this far back and this much over their
/// eyes, this far before a wall, game units [design].
const EATING_BACK: f32 = 130.0;
const EATING_UP: f32 = 15.0;
const EATING_WALL: f32 = 12.0;

/// The view stays in first person: a save made in third person, or a script's or a key's
/// switch, is put back (FNVVR Reborn's `VrComfortSettings::keepFirstPerson` [observed: the
/// user's FNVVR fork, vr_comfort_settings.h]); the game's own seats and kill cameras do
/// what they do (stereo.rs keeps the view in the head meanwhile).
///
/// Eating a corpse (Cannibal) alone is seen from behind the player, from one place while it
/// lasts: from the body's own head it is too rough [observed: the same, vr_body_view.cpp
/// `m_holdsMove`, the game's camera behind the player].
fn keep_first_person(
    control: Option<ResMut<nvf_play::control::PlayerControl>>,
    mut state: ResMut<VrState>,
    script: Option<Res<nvf_play::script::ScriptState>>,
    (player, phys): (Option<Res<nvf_play::player::Player>>, Option<ResMut<nvf_play::phys::PhysState>>),
    mut told: Local<bool>,
) {
    let Some(mut c) = control else { return };
    if state.tracking && body::eating(script.as_deref()) {
        if let (None, Some(p), Some(mut phys)) = (state.behind, player, phys) {
            let eye = p.eye();
            let (_, spot) = nvf_play::control::third_person_spot(eye, p.heading, 0.0, [0.0, EATING_UP], EATING_BACK);
            let d = [spot[0] - eye[0], spot[1] - eye[1], spot[2] - eye[2]];
            let far = Vec3::from(d).length();
            // Before a wall, as the game's own camera.
            let filter = fnv_phys::Filter { exclude_layers: fnv_phys::layers::object_ignores().union(fnv_phys::layers::actor_volumes()), ..Default::default() };
            let reach = phys.ray(eye, d, far + EATING_WALL, filter).map_or(far, |h| (h.distance - EATING_WALL).clamp(0.0, far));
            state.behind = Some(nvf_play::space::to_bevy(std::array::from_fn(|i| eye[i] + d[i] / far * reach)));
            info!("VR: the player eats a corpse: seen from {reach:.0} units behind them");
        }
        c.pov = nvf_play::control::Pov::Third;
        return;
    }
    if state.behind.take().is_some() {
        c.pov = nvf_play::control::Pov::First;
        info!("VR: the meal is over: the view is back in the head");
    }
    if state.tracking && c.pov == nvf_play::control::Pov::Third {
        c.pov = nvf_play::control::Pov::First;
        if !*told {
            *told = true;
            info!("VR: the view was third person: back to first person");
        }
    }
}

/// The casino's tables and slot machines, Caravan and the vigor tester keep the world going
/// around the player in VR, as Reborn's real-time casino, Caravan and vigor tester do
/// [observed: Reborn's README, "The casino, Caravan and the vigor tester keep the world
/// running around you"; vr_system.cpp, all three on]: while one is open and the VR tab's
/// row is on, the player's menu does not stop the world (nvf_play `coop_hold::CoopHold`
/// `menu_live`, the way another co-op player in play keeps it going): the clock, the
/// scripts, the actors and the physics step.
fn live_minigames(
    comfort: Res<comfort::VrComfort>,
    (blackjack, roulette, slots, caravan, vigor): (
        Option<Res<nvf_play::blackjack::BlackjackScreen>>,
        Option<Res<nvf_play::roulette::RouletteScreen>>,
        Option<Res<nvf_play::slots::SlotsScreen>>,
        Option<Res<nvf_play::caravan::CaravanScreen>>,
        Option<Res<nvf_play::chargen::vigor::VigorMenu>>,
    ),
    hold: Option<ResMut<nvf_play::coop_hold::CoopHold>>,
    (message, console): (Option<Res<nvf_play::message_menu::MessagePanel>>, Option<Res<nvf_play::console::Console>>),
    (mut script, mut held_still): (Option<ResMut<nvf_play::script::ScriptState>>, Local<Option<(fnv_sim::FormId, bool)>>),
) {
    let Some(mut hold) = hold else { return };
    let casino = blackjack.is_some_and(|s| s.0.is_some()) || roulette.is_some_and(|s| s.0.is_some()) || slots.is_some_and(|s| s.0.is_some());
    // Caravan in real time: the opponent stays at the table while the game goes on (Reborn
    // restrains the challenger for the menu, vr_caravan.cpp; here the actor's restrained
    // flag, SetRestrained's), and is let go as it was after.
    let opponent = caravan.as_ref().and_then(|s| s.0.as_ref()).map(|s| s.opponent).filter(|_| comfort.live_caravan);
    let caravan = caravan.is_some_and(|s| s.0.is_some());
    if let Some(game) = script.as_deref_mut().and_then(|s| s.rt.as_mut()).map(|rt| &mut rt.game) {
        if let Some((who, was)) = *held_still {
            if opponent != Some(who) {
                game.extra.entry(who).or_default().restrained = was;
                *held_still = None;
                info!("VR: the Caravan opponent {who} is let go from the table");
            }
        }
        if let (Some(who), None) = (opponent, *held_still) {
            let e = game.extra.entry(who).or_default();
            *held_still = Some((who, e.restrained));
            e.restrained = true;
            info!("VR: the Caravan opponent {who} stays at the table while the game goes on");
        }
    }
    let vigor = vigor.is_some_and(|v| v.is_open());
    // The world waits as without VR while somebody hunts the player, and once the player is
    // dead (Reborn's `readState`, vr_live_casino.cpp; its changelog, "It stops in combat, the
    // pause menu, a message or the console").
    let fought = script.as_ref().and_then(|s| s.rt.as_ref()).is_some_and(|rt| rt.game.player_in_combat());
    let over_it = message.is_some_and(|m| m.view.is_some()) || console.is_some_and(|c| c.open);
    let live = !fought && !over_it && ((casino && comfort.live_casino) || (caravan && comfort.live_caravan) || (vigor && comfort.live_vigor));
    if hold.menu_live != live {
        hold.menu_live = live;
        info!("VR: {}", if live { "the mini-game is played in real time: the world goes on" } else { "the world stands still in menus again" });
    }
}

impl Plugin for VrPlugin {
    fn build(&self, app: &mut App) {
        if !app.world().contains_resource::<XrBoot>() {
            return;
        }
        // The help messages teach the VR controls (nvf_play::headset_texts): before the
        // script thread builds the game data.
        nvf_play::headset_texts::set_run();
        // The terminals' pictures are on their own glass (vr/terminal_room.rs), from the first
        // frame of the first one.
        nvf_play::terminal::set_in_room(true);
        reflectron_room::set_stands(true);
        app.add_plugins(binoculars::GlassesPlugin);
        VrPlugin::add_systems(app);
    }
}

impl VrPlugin {
    /// Everything of the headset's in the app's schedules (apart from the runtime itself, so
    /// that a test can build them without one).
    fn add_systems(app: &mut App) {
        app.init_resource::<VrState>()
            .init_resource::<XrFrameInfo>()
            .init_resource::<input::VrInput>()
            .init_resource::<comfort::VrComfort>()
            .init_resource::<body::VrBody>()
            .init_resource::<pipboy::VrPipBoy>()
            .init_resource::<laser::VrLaser>()
            .init_resource::<hand_hud::HandHud>()
            .init_resource::<nvf_play::panel_sight::PanelSight>()
            .init_resource::<hands::VrHands>()
            .init_resource::<nvf_play::weapon_wheel::HandWheel>()
            .init_resource::<nvf_play::vanity::IdleVanityOff>()
            .init_resource::<nvf_play::player::HeadsetView>()
            .init_resource::<nvf_play::hud::HudPlaces>()
            .init_resource::<nvf_play::reticle::CrosshairOverride>()
            .init_resource::<nvf_play::HandPointer>()
            .init_resource::<nvf_play::head_follow::HeadFollow>()
            .add_plugins((ExtractResourcePlugin::<XrFrameInfo>::default(), ExtractResourcePlugin::<XrShared>::default()))
            .add_systems(Update, create_session.run_if(not(resource_exists::<XrSession>).and_then(not(resource_exists::<Lost>))))
            .add_systems(First, recover.before(poll_events).run_if(resource_exists::<Lost>))
            .add_systems(Update, close_saved.run_if(resource_exists::<Closing>))
            .add_systems(Update, scopes.after(nvf_play::PlaySet::Sync))
            .add_systems(PreUpdate, skip_pipboy_clips)
            .add_systems(PreUpdate, live_minigames)
            .add_systems(Update, pipboy::hotkey_hand.before(nvf_play::pipboy::hotkey_panel::controller))
            .add_systems(Last, laser::over_nothing)
            .add_systems(Update, keep_first_person.after(nvf_play::PlaySet::Input).before(nvf_play::PlaySet::Physics))
            .init_resource::<weapon_drawn::WeaponDrawn>()
            .init_resource::<throw_arm::ThrowArm>()
            .add_systems(Update, weapon_drawn::keep_drawn.after(nvf_play::PlaySet::Input).before(nvf_play::PlaySet::Physics))
            .init_resource::<console_terminal::ConsoleTerminal>()
            .add_systems(Update, (console_terminal::console_terminal, console_keys::console_keys).chain().after(nvf_play::PlaySet::Ui))
            .add_systems(PostUpdate, console_terminal::place_terminal.after(stereo::HeadPlaced).before(bevy::transform::TransformSystems::Propagate))
            .init_resource::<room_menu::RoomMenu>()
            .add_systems(PostUpdate, (room_scene::place_scenes, room_menu::place_things).chain().after(stereo::HeadPlaced).before(bevy::transform::TransformSystems::Propagate))
            .add_systems(Update, terminal_room::terminal_room.before(nvf_play::PlaySet::Ui))
            .init_resource::<reflectron_room::Reflectron>()
            .add_systems(PostUpdate, reflectron_room::reflectron.before(stereo::HeadPlaced).before(bevy::transform::TransformSystems::Propagate))
            .init_resource::<minigame_seat::MinigameSeat>()
            .add_systems(Update, minigame_seat::minigame_seat.after(nvf_play::PlaySet::Ui).before(nvf_play::PlaySet::Sync).after(crate::roulette_view::TablesDrawn))
            .add_systems(Update, table_signals::table_signals.after(nvf_play::PlaySet::Input).before(nvf_play::PlaySet::Ui))
            .add_systems(Update, (minigame_seat::find_vigor_tester, vigor_room::vigor_room).chain().before(nvf_play::PlaySet::Scripts))
            .add_systems(Update, vigor_room::give_way.after(nvf_play::PlaySet::Scripts))
            .add_systems(Update, lock_hands::lock_hands.after(nvf_play::PlaySet::Input).before(nvf_play::PlaySet::Ui))
            .init_resource::<caravan_table::RoomTable>()
            .add_systems(PreUpdate, caravan_table::point_at_table.after(laser::point))
            .add_systems(Update, caravan_table::table_in_room.after(nvf_play::PlaySet::Ui).before(nvf_play::PlaySet::Sync))
            .add_systems(PostUpdate, caravan_table::pose_table.after(stereo::HeadPlaced).before(bevy::transform::TransformSystems::Propagate))
            .add_systems(Update, charge_ring::charge_ring)
            .add_systems(Update, haptics::grab_and_blows.after(nvf_play::PlaySet::Input))
            .init_resource::<slot_lever::LeverHands>()
            .add_systems(Update, slot_lever::slot_lever.after(nvf_play::PlaySet::Input).before(nvf_play::PlaySet::Ui))
            .add_systems(PostUpdate, free_hands::arms_away.before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate))
            .init_resource::<camera_screen::TubeScreen>()
            .add_plugins(ExtractResourcePlugin::<camera_screen::TubeScreen>::default())
            .add_systems(Update, camera_screen::camera_screen)
            .init_resource::<aid::AidProp>()
            .init_resource::<consume::ConsumeByHand>()
            .add_systems(Update, aid::aid_prop.after(nvf_play::PlaySet::Input))
            .add_systems(PostUpdate, ammo_label::ammo_label.before(bevy::ui::UiSystems::Layout))
            .init_resource::<fingers::HandCurls>()
            .init_resource::<free_hands::FreeHands>()
            .add_systems(PostUpdate, free_hands::gather_arms.after(crate::nif_mirror::MirrorSystems).before(bevy::transform::TransformSystems::Propagate))
            .add_systems(PostUpdate, (fingers::finger_curls, fingers::block_fingers).chain().after(input::FreeHandsPlaced).after(crate::nif_mirror::MirrorSystems).before(bevy::transform::TransformSystems::Propagate))
            .add_systems(Update, (limb_hold::limb_hold, manhandle::manhandle).chain().after(nvf_play::PlaySet::Input).after(nvf_play::codemod_p4a::hold_stunned).before(nvf_play::PlaySet::Physics))
            .init_resource::<limb_hold::Hold>()
            .init_resource::<manhandle::Manhandle>()
            .add_systems(PostUpdate, binoculars::binoculars.after(stereo::HeadPlaced).before(bevy::transform::TransformSystems::Propagate))
            .insert_resource(nvf_play::screen_splatter::SplatterInWorld { on: true, ..default() })
            .add_systems(PostUpdate, (splatter::place_splats, splatter::place_fade).after(stereo::HeadPlaced).before(bevy::transform::TransformSystems::Propagate))
            .add_systems(First, (poll_events, wait_frame).chain().run_if(resource_exists::<XrSession>))
            .add_systems(Last, schedule_end.run_if(resource_exists::<XrSession>))
            .add_plugins((input::VrInputPlugin, input_lock::InputLockPlugin, stereo::StereoPlugin))
            // The desktop window's preview of the left eye (preview.rs).
            .add_plugins((
                bevy::render::extract_component::ExtractComponentPlugin::<preview::VrPreview>::default(),
                bevy::render::extract_component::ExtractComponentPlugin::<fovea::JoinView>::default(),
                // The eye a save's thumbnail is taken from (stereo.rs `spawn_eyes`).
                bevy::render::extract_component::ExtractComponentPlugin::<nvf_play::save::SaveShotView>::default(),
            ));
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(bevy::core_pipeline::Core2d, preview::preview_blit.after(bevy::core_pipeline::upscaling::upscaling));
            render_app.add_systems(
                Render,
                (
                    render::begin_frame.in_set(RenderSystems::PrepareViews).before(bevy::render::view::prepare_view_attachments),
                    render::end_frame.in_set(RenderSystems::Cleanup),
                    camera_screen::tube_pass.in_set(RenderSystems::PrepareBindGroups),
                ),
            );
            // A foveated eye's two pictures into its swapchain image, once the later is drawn.
            render_app.add_systems(bevy::core_pipeline::Core3d, fovea::join.after(bevy::core_pipeline::upscaling::upscaling));
            // A late-upscaled eye's output into its swapchain image (upscaler/prep.rs `LateUpscale`).
            render_app.add_systems(
                bevy::core_pipeline::Core3d,
                render::late_blit
                    .after(crate::fsr::fsr_pass_late)
                    .after(crate::dlss::dlss_pass_late)
                    .before(bevy::core_pipeline::upscaling::upscaling),
            );
        }
    }
}

/// The session, once there is a render device; a runtime that refuses it (SteamVR while a
/// game just closed still lets go of it [observed: rig 2026-12-23]) is asked again every
/// [`RECOVERY_EVERY`] seconds.
fn create_session(
    mut commands: Commands,
    mut boot: ResMut<XrBoot>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
    shared: Option<Res<XrShared>>,
    mut tried: Local<Option<std::time::Instant>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
) {
    let Some(device) = device else { return };
    if shared.is_some() || tried.is_some_and(|t| t.elapsed().as_secs_f32() < RECOVERY_EVERY) {
        return;
    }
    let first = tried.replace(std::time::Instant::now()).is_none();
    // Test aid `NVF_VR_TEST_REFUSE=1`: the first try counts as refused.
    let made = if first && std::env::var("NVF_VR_TEST_REFUSE").is_ok_and(|v| v == "1") {
        Err("refused for the test".into())
    } else {
        xr::create_session(&boot, &device, stereo::panel_size(window.iter().next()))
    };
    match made {
        Ok((session, parts)) => {
            let shared = XrShared(std::sync::Arc::new(std::sync::Mutex::new(Some(parts))));
            stereo::spawn_eyes(&mut commands, &shared, boot.eye_size);
            commands.insert_resource(shared);
            start_session(&mut commands, &boot, session);
        }
        Err(why) => {
            if first {
                error!("VR: no session yet: {why}; trying again every {RECOVERY_EVERY} s");
            } else {
                debug!("VR: no session yet: {why}");
            }
            // SteamVR forgets the application when the one of its name that ran before is gone,
            // and refuses an instance made until then for good ("No app info for starting key"
            // [observed: rig 2026-12-23, vrserver.txt]): the next try has a new one.
            match xr::open() {
                Ok(b) => *boot = XrBoot { eye_size: boot.eye_size, ..b },
                Err(why) => debug!("VR: no new instance yet: {why}"),
            }
        }
    }
}

/// The session's actions and hidden area, and the session itself.
fn start_session(commands: &mut Commands, boot: &XrBoot, session: XrSession) {
    match input::VrActions::create(&boot.instance, &session.session) {
        Ok(a) => {
            commands.insert_resource(a);
        }
        Err(e) => warn!("VR: controller actions not made: {e}"),
    }
    commands.insert_resource(hidden_area(boot, &session.session));
    commands.insert_resource(session);
}

/// The runtime ended the session (SteamVR closed, from its own menu or by failing): the game
/// closes too, autosaved first, since the player had no say in when ([`close_saved`])
/// [design; Reborn's game plays on without VR].
#[derive(Resource, Default)]
struct Closing {
    /// Seconds since, and whether the autosave was asked for.
    waited: f32,
    asked: bool,
}

/// The longest the closing game waits for its autosave, seconds: SteamVR itself waits about
/// ten for a game to go [design].
const CLOSE_WAIT: f32 = 8.0;

/// What the closing game does this frame (pure): waits, asks for its autosave, or goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Close {
    Wait,
    Save,
    Go,
}

/// `keep`: there is a game to save (not the main menu's, a dead player's, nor one a script
/// keeps from being saved); `answered`: the autosave is written, or failed.
fn closing_step(keep: bool, asked: bool, answered: bool, waited: f32) -> Close {
    match (keep, asked) {
        _ if waited >= CLOSE_WAIT => Close::Go,
        (_, true) if answered => Close::Go,
        (_, true) => Close::Wait,
        (true, false) => Close::Save,
        (false, false) => Close::Go,
    }
}

/// Autosaves the game the runtime closes, then closes it. A menu or a conversation left open
/// does not hold the save up, as with a co-op guest that leaves ([`nvf_play::save::LeaveSave`]).
fn close_saved(
    mut commands: Commands,
    mut closing: ResMut<Closing>,
    time: Res<Time<Real>>,
    (menu, loading, script): (Option<Res<nvf_play::main_menu::MainMenu>>, Option<Res<nvf_play::loading::Loading>>, Option<Res<nvf_play::script::ScriptState>>),
    saving: Option<Res<nvf_play::save::SaveConfig>>,
    (mut saves, mut done): (MessageWriter<nvf_play::save::SaveRequest>, MessageReader<nvf_play::save::SaveDone>),
    mut exit: MessageWriter<AppExit>,
) {
    let auto = saving.and_then(|s| s.path_of(fnv_save::AUTO_NAME).ok());
    let answer = done.read().filter(|d| auto.as_ref() == Some(&d.path)).last().map(|d| d.result.clone());
    closing.waited += time.delta_secs().min(0.5);
    let started = script.as_ref().and_then(|s| s.rt.as_ref()).is_some_and(|rt| !rt.game.saves_disabled() && !rt.game.is_dead(fnv_sim::FormId::PLAYER_REF));
    let keep = started && auto.is_some() && !menu.is_some_and(|m| m.open);
    if keep && !closing.asked && closing.waited < CLOSE_WAIT && loading.is_some_and(|l| l.active()) {
        return;
    }
    match closing_step(keep, closing.asked, answer.is_some(), closing.waited) {
        Close::Wait => {}
        Close::Save => {
            closing.asked = true;
            commands.insert_resource(nvf_play::save::LeaveSave);
            saves.write(nvf_play::save::SaveRequest { name: fnv_save::AUTO_NAME.into(), kind: fnv_save::SaveKind::Auto });
        }
        Close::Go => {
            match answer {
                Some(Ok(())) => info!("VR: autosaved before closing"),
                Some(Err(why)) => warn!("VR: closing without an autosave: {why}"),
                None if closing.asked => warn!("VR: closing without an autosave: none within {CLOSE_WAIT} s"),
                None => {}
            }
            commands.remove_resource::<nvf_play::save::LeaveSave>();
            commands.remove_resource::<Closing>();
            exit.write(AppExit::Success);
        }
    }
}

/// The session, or with it the runtime's instance, is lost: the headset or its connection
/// went away, or the runtime stopped. The game goes on without VR until [`recover`] has made
/// it again [observed: FNVVR Reborn, vr_openxr_backend.cpp `loseSession`, `recover`].
#[derive(Resource)]
pub struct Lost {
    instance: bool,
    /// Frames since: the old images are given back once no frame draws into them.
    frames: u32,
    next: std::time::Instant,
}

/// Seconds between two tries to make a lost session again (Reborn's `RecoverySeconds`).
const RECOVERY_EVERY: f32 = 2.0;
/// Frames the stand-in images need to reach the render world's frames.
const RECOVERY_FRAMES: u32 = 4;

/// Notes the loss; the session draws no more.
fn lose(commands: &mut Commands, session: &mut XrSession, lost: Option<&Lost>, instance: bool, why: &str) {
    session.running = false;
    if lost.is_some_and(|l| l.instance || !instance) {
        return;
    }
    warn!("VR: {why}: VR stops until the headset is back");
    commands.insert_resource(Lost { instance, frames: 0, next: std::time::Instant::now() });
}

/// A lost session: its images, spaces and actions are given back, then every
/// [`RECOVERY_EVERY`] seconds it is made anew, after the runtime's instance if that is gone
/// too.
#[allow(clippy::too_many_arguments)]
fn recover(
    mut commands: Commands,
    mut lost: ResMut<Lost>,
    mut boot: ResMut<XrBoot>,
    session: Option<Res<XrSession>>,
    shared: Option<Res<XrShared>>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
    mut manual: ResMut<bevy::render::texture::ManualTextureViews>,
    (panel, mut info, mut state, mut vr_input): (Option<Res<stereo::InterfacePanel>>, ResMut<XrFrameInfo>, ResMut<VrState>, ResMut<input::VrInput>),
) {
    let (Some(device), Some(shared)) = (device, shared) else { return };
    let panel = panel.map_or(UVec2::new(1920, 1080), |p| p.size);
    info.active = false;
    state.tracking = false;
    lost.frames += 1;
    if lost.frames == 1 {
        *vr_input = input::VrInput::default();
        stereo::stand_in_views(&mut manual, &device, boot.eye_size, panel);
    }
    if lost.frames < RECOVERY_FRAMES {
        return;
    }
    if session.is_some() {
        // Nothing draws into the old images any more once the GPU is done.
        if let Err(e) = device.wgpu_device().poll(wgpu::PollType::wait_indefinitely()) {
            warn!("VR: waiting for the GPU: {e}");
        }
        *shared.0.lock().unwrap() = None;
        commands.remove_resource::<input::VrActions>();
        commands.remove_resource::<XrSession>();
        info!("VR: the lost session is destroyed");
        return;
    }
    if std::time::Instant::now() < lost.next {
        return;
    }
    lost.next = std::time::Instant::now() + std::time::Duration::from_secs_f32(RECOVERY_EVERY);
    if lost.instance {
        match xr::open() {
            Ok(b) => {
                // The eyes keep the size the game set up its views with.
                *boot = XrBoot { eye_size: boot.eye_size, ..b };
                lost.instance = false;
            }
            Err(why) => {
                debug!("VR: the runtime is not back: {why}");
                return;
            }
        }
    }
    match xr::create_session(&boot, &device, panel) {
        Ok((session, parts)) => {
            *shared.0.lock().unwrap() = Some(parts);
            start_session(&mut commands, &boot, session);
            commands.remove_resource::<Lost>();
            info!("VR: the session is made again after its loss");
        }
        Err(why) => {
            debug!("VR: the session cannot be made again yet: {why}");
            // A runtime that restarted refuses the old instance's calls.
            lost.instance = true;
        }
    }
}

fn poll_events(
    mut commands: Commands,
    boot: Res<XrBoot>,
    mut session: ResMut<XrSession>,
    mut state: ResMut<VrState>,
    mut body: ResMut<body::VrBody>,
    lost: Option<Res<Lost>>,
) {
    let lost = lost.as_deref();
    let mut buffer = oxr::EventDataBuffer::new();
    let mut hidden_changed = false;
    loop {
        let event = match boot.instance.poll_event(&mut buffer) {
            Ok(Some(event)) => event,
            Ok(None) => break,
            Err(oxr::sys::Result::ERROR_INSTANCE_LOST) => {
                lose(&mut commands, &mut session, lost, true, "the runtime went away");
                break;
            }
            Err(_) => break,
        };
        use oxr::Event;
        match event {
            Event::VisibilityMaskChangedKHR(_) => {
                info!("VR: the hidden area changed");
                hidden_changed = true;
            }
            Event::SessionStateChanged(e) => {
                let state = e.state();
                info!("VR: session state {:?}", state);
                session.state = state;
                match state {
                    oxr::SessionState::READY => match session.session.begin(xr::VIEW_TYPE) {
                        Ok(_) => session.running = true,
                        Err(e) => error!("VR: xrBeginSession: {e}"),
                    },
                    oxr::SessionState::STOPPING => {
                        session.running = false;
                        if let Err(e) = session.session.end() {
                            warn!("VR: xrEndSession: {e}");
                        }
                    }
                    oxr::SessionState::LOSS_PENDING => lose(&mut commands, &mut session, lost, false, "the runtime is losing the session"),
                    oxr::SessionState::EXITING => {
                        session.running = false;
                        info!("VR: the runtime ended the session; the game closes");
                        commands.init_resource::<Closing>();
                    }
                    _ => {}
                }
            }
            Event::InteractionProfileChanged(_) => {
                // Which controllers the runtime bound the actions to (vr/input.rs), for a
                // player's log when the controllers do nothing.
                let mut hands = Vec::new();
                for hand in ["/user/hand/left", "/user/hand/right"] {
                    let profile = boot
                        .instance
                        .string_to_path(hand)
                        .and_then(|p| session.session.current_interaction_profile(p))
                        .and_then(|p| if p == oxr::Path::NULL { Ok("none".to_string()) } else { boot.instance.path_to_string(p) });
                    hands.push(format!("{hand}: {}", profile.unwrap_or_else(|e| format!("({e})"))));
                }
                info!("VR: controller profile {}", hands.join(", "));
            }
            Event::ReferenceSpaceChangePending(e) if e.reference_space_type() == oxr::ReferenceSpaceType::STAGE || e.reference_space_type() == oxr::ReferenceSpaceType::LOCAL => {
                body::recentre(&mut state, &mut body);
            }
            Event::InstanceLossPending(_) => lose(&mut commands, &mut session, lost, true, "the runtime is going away"),
            _ => {}
        }
    }
    if hidden_changed {
        commands.insert_resource(hidden_area(&boot, &session.session));
    }
}

#[allow(clippy::too_many_arguments)]
fn wait_frame(
    mut commands: Commands,
    lost: Option<Res<Lost>>,
    mut session: ResMut<XrSession>,
    mut info: ResMut<XrFrameInfo>,
    mut state: ResMut<VrState>,
    actions: Option<Res<input::VrActions>>,
    mut vr_input: ResMut<input::VrInput>,
    handles: Option<Res<stereo::EyeHandles>>,
) {
    info.active = false;
    state.tracking = false;
    if !session.running {
        return;
    }
    let t0 = std::time::Instant::now();
    let waited = session.waiter.wait();
    let wait_ms = t0.elapsed().as_secs_f64() * 1000.0;
    {
        let st = &mut *state;
        st.timing.0 += wait_ms;
        st.timing.1 += 1;
        if let Some(last) = st.timing.3 {
            st.timing.2 += last.elapsed().as_secs_f64() * 1000.0 - wait_ms;
        }
        st.timing.3 = Some(std::time::Instant::now());
        if st.timing.1 >= 600 {
            let n = st.timing.1 as f64;
            info!(
                "VR: main thread: xrWaitFrame {:.2} ms, schedule after it {:.2} ms, handoff to the render thread {:.2} ms (mean of {})",
                st.timing.0 / n,
                st.sched_ms / n,
                st.timing.2 / (n - 1.0).max(1.0) - st.sched_ms / n,
                st.timing.1
            );
            st.timing = (0.0, 0, 0.0, st.timing.3);
            st.sched_ms = 0.0;
        }
    }
    let frame = match waited {
        Ok(f) => f,
        Err(e @ (oxr::sys::Result::ERROR_SESSION_LOST | oxr::sys::Result::ERROR_INSTANCE_LOST)) => {
            lose(&mut commands, &mut session, lost.as_deref(), e == oxr::sys::Result::ERROR_INSTANCE_LOST, "the session is lost");
            return;
        }
        Err(e) => {
            warn!("VR: xrWaitFrame: {e}");
            return;
        }
    };
    let time = frame.predicted_display_time;
    let located = session.session.locate_views(xr::VIEW_TYPE, time, &session.stage);
    let head = session.view_space.locate(&session.stage, time);
    info.active = true;
    // SteamVR keeps a session SYNCHRONIZED (should_render false) until it has been given
    // frames with content [observed 2026-12-15: rig, only the first frame drawn, the session
    // never went VISIBLE]: draw every frame while the session runs.
    info.should_render = true;
    if !frame.should_render && !state.told_not_render {
        state.told_not_render = true;
        info!("VR: the runtime says the frame need not be drawn (state {:?}); drawn anyway", session.state);
    }
    info.display_time = time.as_nanos();
    info.serial += 1;
    if let Some(h) = &handles {
        info.handles = h.0;
    }
    if let (Ok((flags, views)), Ok(head)) = (located, head) {
        // Views the runtime cannot place are not looked at: the last ones stay.
        if views.len() >= 2 && flags.contains(oxr::ViewStateFlags::ORIENTATION_VALID | oxr::ViewStateFlags::POSITION_VALID) {
            for i in 0..2 {
                info.views[i] = xr::EyeView { pose: views[i].pose, fov: views[i].fov };
                state.eyes[i] = xr::pose_to_transform(&views[i].pose, 1.0);
                state.fovs[i] = views[i].fov;
            }
            let flags = head.location_flags;
            if flags.contains(oxr::SpaceLocationFlags::ORIENTATION_VALID) && flags.contains(oxr::SpaceLocationFlags::POSITION_VALID) {
                state.head = xr::pose_to_transform(&head.pose, 1.0);
                state.tracking = true;
                info.looked = test_head::moved(&state.head).map(|moved| {
                    let own = state.head;
                    let turn = moved.to_matrix() * own.to_matrix().inverse();
                    for eye in &mut state.eyes {
                        *eye = Transform::from_matrix(turn * eye.to_matrix());
                    }
                    state.head = moved;
                    test_head::drawn(&own, &moved)
                });
            }
        }
    }
    let XrSession { session: s, stage, .. } = &mut *session;
    if let Some(a) = actions {
        vr_input.read(&a, s, stage, time);
    }
    state.frames += 1;
}

/// The main schedule's time after `xrWaitFrame`, up to `Last`.
fn schedule_end(mut state: ResMut<VrState>) {
    if let Some(since) = state.timing.3 {
        state.sched_ms += since.elapsed().as_secs_f64() * 1000.0;
    }
}

/// Both eyes' hidden areas (xr.rs `hidden_area`); `NVF_VR_NO_MASK=1` leaves them out.
fn hidden_area(boot: &XrBoot, session: &oxr::Session<oxr::Vulkan>) -> stereo::HiddenArea {
    if std::env::var_os("NVF_VR_NO_MASK").is_some_and(|v| v == "1") {
        info!("VR: hidden-area occluders off (NVF_VR_NO_MASK)");
        return stereo::HiddenArea::default();
    }
    // Test aid `NVF_VR_TEST_MASK=<r>`: everything outside a circle of tangent radius `r`, for a
    // runtime without a mask (SteamVR's null headset), to see and time the occluders.
    if let Some(r) = std::env::var("NVF_VR_TEST_MASK").ok().and_then(|v| v.parse::<f32>().ok()) {
        let ring = test_ring(r);
        info!("VR: test hidden area: outside tangent radius {r}");
        return stereo::HiddenArea([Some(ring.clone()), Some(ring)]);
    }
    let area = [xr::hidden_area(&boot.instance, session, 0), xr::hidden_area(&boot.instance, session, 1)];
    for (i, a) in area.iter().enumerate() {
        if let Some((p, idx)) = a {
            info!("VR: eye {i}: hidden area {} points, {} triangles", p.len(), idx.len() / 3);
        }
    }
    stereo::HiddenArea(area)
}

/// The ring between a circle of tangent radius `r` and a square well past any field of view.
fn test_ring(r: f32) -> (Vec<Vec2>, Vec<u32>) {
    const N: u32 = 48;
    let outer = 8.0;
    let mut points = Vec::new();
    let mut indices = Vec::new();
    for k in 0..N {
        let a = k as f32 / N as f32 * std::f32::consts::TAU;
        let dir = Vec2::new(a.cos(), a.sin());
        points.push(dir * r);
        // The square's edge in that direction.
        points.push(dir * (outer / dir.x.abs().max(dir.y.abs())));
    }
    for k in 0..N {
        let (i0, o0, i1, o1) = (2 * k, 2 * k + 1, 2 * ((k + 1) % N), 2 * ((k + 1) % N) + 1);
        indices.extend_from_slice(&[i0, o0, i1, i1, o0, o1]);
    }
    (points, indices)
}

#[cfg(test)]
mod schedule_tests {
    use super::*;

    /// A system that asks for the same thing twice, or an order that goes in a circle, stops the
    /// game as it starts; no compiler says so.
    #[test]
    fn the_headset_s_systems_can_all_be_started() {
        let mut app = App::new();
        VrPlugin::add_systems(&mut app);
        app.world_mut().resource_scope(|world, mut schedules: Mut<bevy::ecs::schedule::Schedules>| {
            for (label, schedule) in schedules.iter_mut() {
                schedule.initialize(world).unwrap_or_else(|e| panic!("{label:?}: {e}"));
            }
        });
    }
}

#[cfg(test)]
mod closing_tests {
    use super::*;

    #[test]
    fn a_game_the_runtime_closes_is_autosaved_first() {
        assert_eq!(closing_step(true, false, false, 0.0), Close::Save);
        assert_eq!(closing_step(true, false, true, 0.0), Close::Save, "another save's answer is not its own");
        assert_eq!(closing_step(true, true, false, 0.5), Close::Wait);
        assert_eq!(closing_step(true, true, true, 0.5), Close::Go);
        assert_eq!(closing_step(true, true, false, CLOSE_WAIT), Close::Go, "never held up for long");
        assert_eq!(closing_step(true, false, false, CLOSE_WAIT), Close::Go, "a loading screen that stays up");
        assert_eq!(closing_step(false, false, false, 0.0), Close::Go, "the main menu has nothing to save");
    }
}
