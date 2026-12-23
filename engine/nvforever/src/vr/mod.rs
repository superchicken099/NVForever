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

pub mod aid;
mod ammo_label;
mod camera_screen;
pub mod binoculars;
pub mod body;
pub mod charge_ring;
pub mod comfort;
pub mod console_keys;
pub mod hand_hud;
pub mod hands;
pub mod haptics;
pub mod input;
pub mod finger_poses;
pub mod fingers;
pub mod free_hands;
pub mod highlights;
mod laser;
pub mod limb_hold;
pub mod manhandle;
pub mod magazine;
pub mod pipboy;
pub mod preview;
pub mod reload;
pub mod pipboy_touch;
pub mod render;
pub mod slot_lever;
pub mod splatter;
pub mod stereo;
pub mod throw_arm;
pub mod weapon_drawn;
pub mod xr;

use std::sync::OnceLock;

use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::{Render, RenderApp, RenderSystems};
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
            // The weapon is drawn and holstered at once (vr/weapon_drawn.rs).
            crate::player_body::INSTANT_EQUIP.store(true, std::sync::atomic::Ordering::Relaxed);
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
/// the left controller [observed: the user's FNVVR fork, vr_pipboy_animation.h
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

/// The view stays in first person: a save made in third person, or a script's or a key's
/// switch, is put back (FNVVR Reborn's `VrComfortSettings::keepFirstPerson` [observed: the
/// user's FNVVR fork, vr_comfort_settings.h]); the game's own seats and kill cameras do
/// what they do (stereo.rs keeps the view in the head meanwhile).
fn keep_first_person(control: Option<ResMut<nvf_play::control::PlayerControl>>, state: Res<VrState>, mut told: Local<bool>) {
    let Some(mut c) = control else { return };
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
    let live = (casino && comfort.live_casino) || (caravan && comfort.live_caravan) || (vigor && comfort.live_vigor);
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
        app.init_resource::<VrState>()
            .init_resource::<XrFrameInfo>()
            .init_resource::<input::VrInput>()
            .init_resource::<comfort::VrComfort>()
            .init_resource::<body::VrBody>()
            .init_resource::<pipboy::VrPipBoy>()
            .init_resource::<laser::VrLaser>()
            .init_resource::<hand_hud::HandHud>()
            .init_resource::<hands::VrHands>()
            .init_resource::<nvf_play::weapon_wheel::HandWheel>()
            .init_resource::<nvf_play::vanity::IdleVanityOff>()
            .init_resource::<nvf_play::player::HeadsetView>()
            .init_resource::<nvf_play::hud::HudPlaces>()
            .init_resource::<nvf_play::reticle::CrosshairOverride>()
            .init_resource::<nvf_play::hud::HeadHudMeters>()
            .init_resource::<nvf_play::HandPointer>()
            .init_resource::<nvf_play::head_follow::HeadFollow>()
            .add_plugins((ExtractResourcePlugin::<XrFrameInfo>::default(), ExtractResourcePlugin::<XrShared>::default()))
            .add_systems(Update, create_session.run_if(not(resource_exists::<XrSession>)))
            .add_systems(Update, scopes.after(nvf_play::PlaySet::Sync))
            .add_systems(PreUpdate, skip_pipboy_clips)
            .add_systems(PreUpdate, live_minigames)
            .add_systems(Update, keep_first_person.after(nvf_play::PlaySet::Input).before(nvf_play::PlaySet::Physics))
            .init_resource::<weapon_drawn::WeaponDrawn>()
            .init_resource::<throw_arm::ThrowArm>()
            .add_systems(Update, weapon_drawn::keep_drawn.after(nvf_play::PlaySet::Input).before(nvf_play::PlaySet::Physics))
            .add_systems(Update, console_keys::console_keys)
            .add_systems(Update, charge_ring::charge_ring)
            .add_systems(Update, haptics::grab_and_blows.after(nvf_play::PlaySet::Input))
            .add_systems(Update, slot_lever::slot_lever)
            .add_systems(Update, camera_screen::camera_screen)
            .init_resource::<aid::AidProp>()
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
            .add_plugins((input::VrInputPlugin, stereo::StereoPlugin))
            // The desktop window's preview of the left eye (preview.rs).
            .add_plugins(bevy::render::extract_component::ExtractComponentPlugin::<preview::VrPreview>::default());
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.add_systems(bevy::core_pipeline::Core2d, preview::preview_blit.after(bevy::core_pipeline::upscaling::upscaling));
            render_app.add_systems(
                Render,
                (
                    render::begin_frame.in_set(RenderSystems::PrepareViews).before(bevy::render::view::prepare_view_attachments),
                    render::end_frame.in_set(RenderSystems::Cleanup),
                ),
            );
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

fn create_session(
    mut commands: Commands,
    boot: Res<XrBoot>,
    device: Option<Res<bevy::render::renderer::RenderDevice>>,
    mut tried: Local<bool>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
) {
    let Some(device) = device else { return };
    if *tried {
        return;
    }
    *tried = true;
    match xr::create_session(&boot, &device, stereo::panel_size(window.iter().next())) {
        Ok((session, shared)) => {
            let actions = input::VrActions::create(&boot.instance, &session.session);
            match actions {
                Ok(a) => {
                    commands.insert_resource(a);
                }
                Err(e) => warn!("VR: controller actions not made: {e}"),
            }
            stereo::spawn_eyes(&mut commands, &shared, boot.eye_size);
            commands.insert_resource(hidden_area(&boot, &session.session));
            commands.insert_resource(shared);
            commands.insert_resource(session);
        }
        Err(why) => error!("VR: no session: {why}"),
    }
}

fn poll_events(
    mut commands: Commands,
    boot: Res<XrBoot>,
    mut session: ResMut<XrSession>,
    mut exit: MessageWriter<AppExit>,
    mut state: ResMut<VrState>,
    mut body: ResMut<body::VrBody>,
) {
    let mut buffer = oxr::EventDataBuffer::new();
    let mut hidden_changed = false;
    while let Ok(Some(event)) = boot.instance.poll_event(&mut buffer) {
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
                    oxr::SessionState::EXITING | oxr::SessionState::LOSS_PENDING => {
                        session.running = false;
                        info!("VR: the runtime ended the session; the game closes");
                        exit.write(AppExit::Success);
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
            Event::InstanceLossPending(_) => {
                session.running = false;
                exit.write(AppExit::Success);
            }
            _ => {}
        }
    }
    if hidden_changed {
        commands.insert_resource(hidden_area(&boot, &session.session));
    }
}

fn wait_frame(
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
    if let (Ok((_, views)), Ok(head)) = (located, head) {
        if views.len() >= 2 {
            for i in 0..2 {
                info.views[i] = xr::EyeView { pose: views[i].pose, fov: views[i].fov };
                state.eyes[i] = xr::pose_to_transform(&views[i].pose, 1.0);
                state.fovs[i] = views[i].fov;
            }
            let flags = head.location_flags;
            if flags.contains(oxr::SpaceLocationFlags::ORIENTATION_VALID) && flags.contains(oxr::SpaceLocationFlags::POSITION_VALID) {
                state.head = xr::pose_to_transform(&head.pose, 1.0);
                state.tracking = true;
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
