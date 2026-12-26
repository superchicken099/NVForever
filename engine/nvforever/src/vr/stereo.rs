//! The two eye cameras (vr/mod.rs). The world camera (`fly::FlyCam`, the player's view) stays
//! the one the game's systems place, read and change; it is placed at the head and stops
//! drawing, and each eye camera takes a copy of its components every frame (fog, grading,
//! layers, prepasses, everything the graphics settings put on it), with its own pose and the
//! runtime's asymmetric field of view.
//!
//! The interface: cameras that would draw the interface onto the monitor draw it into the
//! runtime's panel image instead, which the runtime shows as a quad in front of the head
//! (render.rs `end_frame`). The eyes' own layer [`HUD_LAYER`] keeps the hands and the laser.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, ManualTextureViewHandle, RenderTarget, SubCameraView};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::render::texture::{ManualTextureView, ManualTextureViews};
use bevy::transform::TransformSystems;
use bevy::ui::IsDefaultUiCamera;
use bevy::window::WindowRef;
use openxr as xr;

use super::{UNITS_PER_METER, VrState, XrShared};
use crate::fly::FlyCam;

/// The layer only the eye cameras draw: the hands and the laser (vr/input.rs). (29 is the rooms' culled layer,
/// rooms.rs `CULL_LAYER`; the place slots use up to 33, place_layers.rs.)
pub const HUD_LAYER: usize = 40;
/// Each eye's own layer (left, right): its hidden-area occluder.
pub const EYE_LAYERS: [usize; 2] = [41, 42];

/// The lenses' hidden area of each eye (xr.rs `hidden_area`): points on the plane one metre
/// ahead and triangle indices. Replaced when the runtime says it changed.
#[derive(Resource, Clone, Default)]
pub struct HiddenArea(pub [Option<(Vec<Vec2>, Vec<u32>)>; 2]);

/// An eye's hidden-area occluder (a child of the eye camera).
#[derive(Component)]
struct HiddenAreaMesh;

pub struct StereoPlugin;

impl Plugin for StereoPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(First, restore_main.run_if(resource_exists::<EyeHandles>));
        app.add_systems(
            PostUpdate,
            (take_game_eye, super::body::room, place_head, super::fovea::foveate, sync_eyes, late_targets, place_panel, retarget_interface, share_default_ui, place_hidden_area)
                .chain()
                .in_set(HeadPlaced)
                .run_if(resource_exists::<EyeHandles>)
                .before(TransformSystems::Propagate)
                .before(bevy::camera::CameraUpdateSystems),
        );
        // The foveated eyes' sharp middles (fovea.rs).
        use bevy::camera::visibility::VisibilitySystems;
        app.add_systems(PostUpdate, super::fovea::inset_frusta.after(VisibilitySystems::UpdateFrusta).before(VisibilitySystems::CheckVisibility));
        if super::fovea::shots::folder().is_some() {
            app.add_systems(Update, super::fovea::shots::take);
        }
    }
}

/// The camera of a whole eye: 0 left, 1 right.
#[derive(Component)]
pub struct VrEye(pub usize);

/// What the eyes copied from the world camera when its components last changed: what it has
/// lost since is taken off them too ([`drop_lost`]).
#[derive(Resource, Default)]
struct Copied {
    archetype: Option<bevy::ecs::archetype::ArchetypeId>,
    components: Vec<bevy::ecs::component::ComponentId>,
}

/// A graphics choice switched off takes its component off the world camera, and a copy never
/// removes one: without this the eyes went on with the last choice's until the next start
/// (an anti-aliasing or upscaler changed in the headset) [observed: bevy_ecs 0.20.1
/// `clone_with_opt_out` only writes].
fn drop_lost(world: &mut World, main: Entity, eyes: &[Entity]) {
    let id = world.entity(main).archetype().id();
    world.init_resource::<Copied>();
    if world.resource::<Copied>().archetype == Some(id) {
        return;
    }
    let now = world.entity(main).archetype().components().to_vec();
    let before = std::mem::replace(&mut *world.resource_mut::<Copied>(), Copied { archetype: Some(id), components: now.clone() });
    // The eyes' own, never copied (`sync_eyes`).
    let own = [
        world.component_id::<Camera>(),
        world.component_id::<Transform>(),
        world.component_id::<GlobalTransform>(),
        world.component_id::<Projection>(),
        world.component_id::<RenderTarget>(),
        world.component_id::<Name>(),
        world.component_id::<ChildOf>(),
        world.component_id::<Children>(),
        world.component_id::<bevy::camera::primitives::Frustum>(),
        world.component_id::<bevy::camera::visibility::VisibleEntities>(),
        world.component_id::<crate::menu_view::DrawsUnderMenu>(),
    ];
    let lost: Vec<_> = before.components.into_iter().filter(|c| !now.contains(c) && !own.contains(&Some(*c))).collect();
    if !lost.is_empty() {
        for &eye in eyes {
            world.entity_mut(eye).remove_by_ids(&lost);
        }
    }
}

/// What an upscaler puts on the world camera (graphics.rs `apply`).
type UpscalerParts = (
    crate::upscaler::DlssUpscaling,
    crate::fsr::FsrUpscaling,
    crate::upscaler::sgsr2::Sgsr2Upscaling,
    crate::upscaler::scale::BilinearUpscaling,
    crate::upscaler::scale::RenderScale,
    bevy::core_pipeline::prepass::MotionVectorPrepass,
);

fn upscales(world: &World, camera: Entity) -> bool {
    let c = world.entity(camera);
    c.contains::<crate::upscaler::DlssUpscaling>()
        || c.contains::<crate::fsr::FsrUpscaling>()
        || c.contains::<crate::upscaler::sgsr2::Sgsr2Upscaling>()
        || c.contains::<crate::upscaler::scale::BilinearUpscaling>()
        || c.contains::<crate::upscaler::scale::RenderScale>()
}

/// Whether the camera's upscaler can run last (`late_targets`): FSR (not through MetalFX) or
/// DLSS.
fn upscales_last(world: &World, camera: Entity) -> bool {
    late_upscale_on() && guessed_render_size(world.get::<crate::fsr::FsrUpscaling>(camera), world.get::<crate::upscaler::DlssUpscaling>(camera), UVec2::splat(1024)).is_some()
}

/// The mode the player chose when it can ([`upscales_last`]): the world camera's, whose
/// components the eyes copy.
pub(super) fn upscaled_last(world: &mut World) -> Option<crate::upscaler::UpscaleQuality> {
    let main = world.query_filtered::<Entity, (With<FlyCam>, With<Camera3d>, Without<VrEye>)>().iter(world).next()?;
    if !upscales_last(world, main) {
        return None;
    }
    world.get::<crate::upscaler::DlssUpscaling>(main).map(|d| d.quality).or_else(|| world.get::<crate::fsr::FsrUpscaling>(main).map(|f| f.quality))
}

/// The mode a part of a foveated eye is upscaled in, in the place of the player's (fovea.rs
/// `split`).
fn part_mode(world: &mut World, eye: Entity, middle: bool) {
    if let Some(mut d) = world.get_mut::<crate::upscaler::DlssUpscaling>(eye) {
        d.quality = super::fovea::mode(d.quality, middle);
    }
    if let Some(mut f) = world.get_mut::<crate::fsr::FsrUpscaling>(eye) {
        f.quality = super::fovea::mode(f.quality, middle);
    }
}

/// An upscaler that cannot run last is not used for a foveated eye (fovea.rs): in the place of
/// the player's it is smoothed by the temporal filter, which needs no multisampling either
/// (`plain`); and back.
fn stand_in_filter(world: &mut World, main: Entity, eye: Entity, plain: bool) {
    use bevy::render::camera::{MipBias, TemporalJitter};
    if plain {
        if upscales(world, eye) {
            world.entity_mut(eye).remove::<UpscalerParts>();
        }
        if !world.entity(eye).contains::<crate::taa::TemporalAa>() {
            world.entity_mut(eye).insert(crate::taa::components());
        }
    } else if world.entity(eye).contains::<crate::taa::TemporalAa>() && !world.entity(main).contains::<crate::taa::TemporalAa>() {
        world.entity_mut(eye).remove::<crate::taa::TemporalAa>();
        if !world.entity(main).contains::<TemporalJitter>() {
            world.entity_mut(eye).remove::<(TemporalJitter, MipBias)>();
        }
    }
}

/// The head, eyes and interface panel are placed for the frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct HeadPlaced;

/// The manual texture view handles of the two eyes.
#[derive(Resource, Clone, Copy)]
pub struct EyeHandles(pub [u32; 2]);

/// The interface panel: its image's size (pixels), the window's, so the interface lays out as
/// on the monitor.
#[derive(Resource)]
pub struct InterfacePanel {
    pub size: UVec2,
}

/// The manual texture view handle of the interface panel's image (render.rs `begin_frame`
/// puts the runtime's image of the frame behind it).
pub const PANEL_HANDLE: u32 = HANDLE_BASE + 2;

/// The interface panel image's size: the window's (at least 640x360), else 1920x1080.
pub fn panel_size(window: Option<&Window>) -> UVec2 {
    window.map(|w| UVec2::new(w.physical_width(), w.physical_height())).filter(|s| s.x >= 640 && s.y >= 360).unwrap_or(UVec2::new(1920, 1080))
}

/// The interface's own camera, the default for the interface while no menu brings its own.
#[derive(Component)]
pub struct VrHudCamera;

const HANDLE_BASE: u32 = 0x5652_0000;

/// Images of the game's own behind the eyes' and the panel's views, while the runtime's are
/// gone with a lost session (vr/mod.rs `recover`): the cameras go on drawing, into nothing
/// anyone sees.
pub fn stand_in_views(manual: &mut ManualTextureViews, device: &bevy::render::renderer::RenderDevice, eye: UVec2, panel: UVec2) {
    let format = super::EYE_FORMAT.get().copied().unwrap_or(TextureFormat::Rgba8UnormSrgb);
    for (handle, size) in [(HANDLE_BASE, eye), (HANDLE_BASE + 1, eye), (PANEL_HANDLE, panel)] {
        let texture = device.wgpu_device().create_texture(&wgpu::TextureDescriptor {
            label: Some("VR stand-in"),
            size: wgpu::Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = bevy::render::render_resource::TextureView::from(texture.create_view(&wgpu::TextureViewDescriptor::default()));
        manual.insert(ManualTextureViewHandle(handle), ManualTextureView { texture_view: view, size, view_format: format });
    }
}

pub fn spawn_eyes(commands: &mut Commands, shared: &XrShared, size: UVec2) {
    let handles = [HANDLE_BASE, HANDLE_BASE + 1];
    let (views, panel_view, isize) = {
        let guard = shared.0.lock().unwrap();
        let Some(parts) = guard.as_ref() else { return };
        (parts.eyes.iter().map(|e| e.views[0].clone()).collect::<Vec<_>>(), parts.panel.views[0].clone(), parts.panel.size)
    };
    let format = super::EYE_FORMAT.get().copied().unwrap_or(TextureFormat::Rgba8UnormSrgb);
    commands.queue(move |world: &mut World| {
        let mut manual = world.get_resource_or_init::<ManualTextureViews>();
        for (i, v) in views.into_iter().enumerate() {
            manual.insert(ManualTextureViewHandle(handles[i]), ManualTextureView { texture_view: v, size, view_format: format });
        }
        manual.insert(ManualTextureViewHandle(PANEL_HANDLE), ManualTextureView { texture_view: panel_view, size: isize, view_format: format });
        for (i, h) in handles.iter().enumerate() {
            world.spawn((
                Name::new(if i == 0 { "VR left eye" } else { "VR right eye" }),
                VrEye(i),
                Camera3d::default(),
                Camera { order: -10 + i as isize, ..default() },
                RenderTarget::TextureView(ManualTextureViewHandle(*h)),
                Projection::Perspective(PerspectiveProjection { near: 5.0, ..default() }),
                Transform::default(),
            ));
        }
        // The sun's shadow maps drawn once, for the left eye, and used by both (shadow_rate.rs).
        let eyes: Vec<(Entity, usize)> = world.query::<(Entity, &VrEye)>().iter(world).map(|(e, v)| (e, v.0)).collect();
        for (e, i) in eyes {
            // The exposure measured once, by the left eye, and applied to both (the eyes see one
            // scene and must adapt as one).
            use bevy::post_process::auto_exposure::AutoExposureSharing;
            if i == 0 {
                // Its picture is a save's thumbnail too: no 3D camera draws to the window.
                world.entity_mut(e).insert((crate::shadow_rate::ShadowDonorView, AutoExposureSharing::Donor, nvf_play::save::SaveShotView));
            } else {
                world.entity_mut(e).insert((crate::shadow_rate::ShadowShareView, crate::upscaler::prep::DlssViewport(i as u32), AutoExposureSharing::Receiver));
            }
            // The main menu switches every other 3D camera off (menu_view.rs); the eyes go on, to
            // show its panel (`sync_eyes`).
            world.entity_mut(e).insert(crate::menu_view::DrawsUnderMenu);
        }
        world.insert_resource(EyeHandles(handles));
        world.insert_resource(EyeSize(size));
        // The interface: the runtime's panel image, the size of the window.
        world.spawn((
            Name::new("VR interface camera"),
            VrHudCamera,
            Camera2d,
            // First of the cameras that draw into the image: it clears it, the game's own interface cameras draw over it.
            Camera { order: -100, clear_color: ClearColorConfig::Custom(Color::NONE), ..default() },
            RenderTarget::TextureView(ManualTextureViewHandle(PANEL_HANDLE)),
            IsDefaultUiCamera,
        ));
        world.insert_resource(InterfacePanel { size: isize });
        info!("VR: eye cameras and the interface panel made");
        // The desktop window shows the left eye (preview.rs).
        super::preview::spawn(world);
        // The interface lays out and reads its pointer by the window's size; the panel keeps
        // the window's first size, so the window keeps it too, whatever the OS does to it
        // [observed: rig 2026-12-16, the window made full screen at 3440x1440 and then
        // minimised: the laser's clicks fell outside the 1280x800 panel's layout and the
        // weapon wheel's middle on its left edge].
        bevy::winit::hardware_input::set_keep_size(true);
        // The menus' buttons take the window's pointer (the laser's) on the panel.
        if let Some(t) = RenderTarget::TextureView(ManualTextureViewHandle(PANEL_HANDLE)).normalize(None) {
            world.insert_resource(nvf_play::ui_pointer::PointerOnImage(t));
        }
    });
}

/// The eye images' size (pixels).
#[derive(Resource, Clone, Copy)]
pub struct EyeSize(pub UVec2);

/// The runtime's asymmetric field of view as a symmetric perspective with a sub-view: the full
/// frustum has the eye image's aspect (as Bevy's camera system sets it from the viewport, and as
/// frustum culling then uses it) and covers the eye's whole view; the sub-view is the eye's part
/// of it. A perspective projection keeps everything that reads one working (the upscalers' view
/// preparation, the fog and level-of-detail code).
pub fn eye_frustum(f: &xr::Fovf, main: &PerspectiveProjection, image: UVec2) -> (PerspectiveProjection, SubCameraView) {
    let (l, r, u, d) = (f.angle_left.tan(), f.angle_right.tan(), f.angle_up.tan(), f.angle_down.tan());
    let aspect = image.x.max(1) as f32 / image.y.max(1) as f32;
    let half_h = u.max(-d).max(r.max(-l) / aspect);
    let half_w = half_h * aspect;
    // Pixels per unit of tangent: only the ratios count; large for exact sizes.
    let k = 20_000.0;
    let full = UVec2::new((2.0 * half_w * k).round() as u32, (2.0 * half_h * k).round() as u32);
    let sub = SubCameraView {
        full_size: full,
        offset: Vec2::new((l + half_w) * k, (half_h - u) * k),
        size: UVec2::new(((r - l) * k).round() as u32, ((u - d) * k).round() as u32),
    };
    let projection = PerspectiveProjection { fov: 2.0 * half_h.atan(), aspect_ratio: aspect, ..main.clone() };
    (projection, sub)
}

/// The game's eye: the player's own (`Player::eye`: the body's head, crouching, sitting and
/// lying with its animations), wherever the game puts its camera besides: behind the player
/// in third person, a scripted or mod's camera, the conversation's close-up. The view stays
/// in the player's head [observed: the fork owner's FNVVR fork, vr_body_view.h, vr_comfort_settings.h
/// (the idle, kill and third-person cameras turned off); the player's report 2026-12-16
/// "cutscenes move my perspective"]. Without a player, what the game placed this frame, or
/// the last one it placed when nothing moved the camera since this module did.
///
/// While an animation drives the first-person view (the opening's wake-up), its tilt is kept
/// under the head's own turn, so lying on the back looks at the ceiling, eased in and out
/// over a quarter of a second (Reborn's `VrBodyView`: "Its tilt is kept then").
///
/// The character creator's portrait (the face's close-up) is on the Reflectron's glass, in the
/// room before the player (vr/reflectron_room.rs); without its model the eyes stand at the
/// game's portrait camera, level, the head there as it was when the portrait came (`scene_eye`).
#[allow(clippy::type_complexity)]
fn take_game_eye(
    mut state: ResMut<VrState>,
    cams: Query<&Transform, (With<FlyCam>, With<Camera3d>, Without<VrEye>)>,
    player: Option<Res<nvf_play::player::Player>>,
    (control, driven, time, on_seat): (Option<Res<nvf_play::control::PlayerControl>>, Option<Res<nvf_play::player::ViewDriven>>, Res<Time<Real>>, Option<Res<nvf_play::furniture::PlayerSeat>>),
    (mut told, mut ease): (Local<(bool, bool)>, Local<EyeEase>),
) {
    let Ok(t) = cams.single() else { return };
    let game_moved = state.written_translation != Some(t.translation);
    let portrait = control.as_ref().is_some_and(|c| c.portrait.is_some()) && !super::reflectron_room::stands();
    if portrait {
        if game_moved {
            let head = state.portrait.map_or(state.head, |(_, h)| h);
            state.portrait = Some((*t, head));
            if !told.1 {
                told.1 = true;
                info!("VR: the character creator's portrait is seen from its camera, level");
            }
        }
    } else {
        state.portrait = None;
    }
    match player.as_deref() {
        Some(p) if !portrait => {
            state.game_eye = nvf_play::space::to_bevy(p.eye());
            if let Some(seat) = state.seat {
                (state.game_eye.x, state.game_eye.z) = (seat.x, seat.y);
                if let Some(y) = state.seat_eye {
                    state.game_eye.y = y;
                }
            }
            if let Some(behind) = state.behind {
                state.game_eye = behind;
            }
            if game_moved && !told.0 && state.seat.is_none() && (t.translation - state.game_eye).length() > 30.0 {
                told.0 = true;
                info!("VR: the game's camera left the player's head ({:.0} units away): the view stays in the head", (t.translation - state.game_eye).length());
            }
            let on_body = on_seat.is_some_and(|s| s.hold.is_some());
            state.game_eye = ease.update(state.game_eye, on_body, time.delta_secs());
        }
        _ => {
            if game_moved {
                state.game_eye = t.translation;
            }
        }
    }
    let want = player
        .as_deref()
        .filter(|_| driven.is_some_and(|d| d.0))
        .and_then(|p| p.body_view)
        .map(|q| {
            let r = nvf_play::space::view_rotation(q);
            let (yaw, _, _) = r.to_euler(EulerRot::YXZ);
            Quat::from_rotation_y(-yaw) * r
        })
        .unwrap_or(Quat::IDENTITY);
    let k = 1.0 - (-time.delta_secs() / 0.25).exp();
    state.tilt = state.tilt.slerp(want, k).normalize();
}

/// The eye's way between the standing player and the body on furniture: it goes on from where
/// it was and is at the new place within a fraction of a second; far apart (a load), it is
/// simply there [observed: the fork owner's FNVVR fork, vr_game_space.cpp `VrCameraBlend`, its
/// constants].
#[derive(Default)]
struct EyeEase {
    on_body: bool,
    last: Option<Vec3>,
    left: Vec3,
}

impl EyeEase {
    const SOFTNESS: f32 = 0.15;
    /// Game units, about three metres.
    const FAR: f32 = 200.0;

    fn update(&mut self, eye: Vec3, on_body: bool, dt: f32) -> Vec3 {
        if let (true, Some(last)) = (self.on_body != on_body, self.last) {
            self.left = last - eye;
            if self.left.length() > Self::FAR {
                self.left = Vec3::ZERO;
            }
        }
        self.on_body = on_body;
        self.left *= (-dt / Self::SOFTNESS).exp();
        if self.left.length() < 1e-2 {
            self.left = Vec3::ZERO;
        }
        let eye = eye + self.left;
        self.last = Some(eye);
        eye
    }
}

/// The world camera at the head: the game's eye (raised, vr/body.rs) plus the headset's offset
/// from the centre, the headset's rotation on the stage's yaw.
fn place_head(mut state: ResMut<VrState>, body: Res<super::body::VrBody>, mut cams: Query<&mut Transform, (With<FlyCam>, With<Camera3d>, Without<VrEye>)>) {
    let Ok(mut t) = cams.single_mut() else { return };
    // The game's sneak drop is undone, but not over a seat's own height.
    state.raise = if state.seat_eye.is_some() { 0.0 } else { body.camera.raise };
    if !state.tracking {
        return;
    }
    let head_at = state.head.translation;
    let center = *state.center.get_or_insert(head_at);
    let yaw = Quat::from_rotation_y(state.yaw_base);
    let offset = yaw * state.tilt * ((state.head.translation - center) * UNITS_PER_METER);
    t.translation = state.eye_base() + offset;
    t.rotation = yaw * state.tilt * state.head.rotation;
    state.written_translation = Some(t.translation);
}

/// A mini-game's scene the eyes stand in (FNVVR Reborn's mini-games in the room [observed:
/// the fork owner's FNVVR fork, README "Mini-games in the room"; vr_minigame_space.h
/// `vrSceneSpaceAroundHead`]): the lock, the slot machine, the vigor tester
/// and the other scenes drawn by a 3D camera of their own on their own render layers. The
/// head as it was when the scene opened is put on the scene's camera, level, at the world's
/// scale; the eyes then draw the scene's layers alone (the scene's own lights, its clear
/// colour) and the scene's camera draws nothing, so the panel keeps only the menu's text
/// over the scene. Caravan's table stands in the world itself (vr/caravan_table.rs). The casino
/// tables at a table of the world are seen by the game's own
/// camera, which the head already stands at.
#[derive(Resource, Default)]
pub struct SceneView {
    /// The scene's camera, and the head (stage) when it opened.
    pub on: Option<(Entity, Transform)>,
}

/// The scene camera among `cams`: a 3D camera moved onto the panel whose layers leave out
/// the world's.
fn scene_camera(world: &mut World) -> Option<(Entity, GlobalTransform, RenderLayers, PerspectiveProjection, ClearColorConfig)> {
    let mut q = world.query_filtered::<(Entity, &Camera, &RenderTarget, &GlobalTransform, Option<&RenderLayers>, &Projection), (With<Camera3d>, Without<VrEye>, Without<FlyCam>, Without<VrHudCamera>)>();
    let held = world.get_resource::<SceneView>().and_then(|s| s.on).map(|(e, _)| e);
    q.iter(world)
        .filter(|(e, c, t, _, l, _)| (c.is_active || held == Some(*e)) && matches!(t, RenderTarget::TextureView(ManualTextureViewHandle(PANEL_HANDLE))) && l.is_some_and(|l| !l.intersects(&RenderLayers::layer(0))))
        .find_map(|(e, c, _, g, l, p)| match p {
            Projection::Perspective(p) => Some((e, *g, l.cloned().unwrap_or_default(), p.clone(), c.clear_color)),
            _ => None,
        })
}

/// Each eye: the world camera's components (except its own pose, projection, target and
/// markers), then its pose on the stage and the runtime's field of view.
fn sync_eyes(world: &mut World) {
    let Some(main) = world.query_filtered::<Entity, (With<FlyCam>, With<Camera3d>, Without<VrEye>)>().iter(world).next() else { return };
    // The two whole eyes, and while they are foveated their sharp middles (fovea.rs): the same
    // camera again, seeing a part of what the eye sees.
    let mut eyes: Vec<(Entity, usize, bool)> = world.query::<(Entity, &VrEye)>().iter(world).map(|(e, v)| (e, v.0, false)).collect();
    eyes.extend(world.query::<(Entity, &super::fovea::VrInset)>().iter(world).map(|(e, v)| (e, v.0, true)));
    drop_lost(world, main, &eyes.iter().map(|e| e.0).collect::<Vec<_>>());
    let plans = world.get_resource::<super::fovea::Fovea>().and_then(|f| f.0);
    // (While foveated an upscaler other than FSR and DLSS is set aside.)
    let plain = plans.is_some() && upscales(world, main) && !upscales_last(world, main);
    let (tracking, yaw_base, center, game_eye, eye_poses, fovs, tilt, portrait) = {
        let s = world.resource::<VrState>();
        (s.tracking, s.yaw_base, s.center, s.eye_base(), s.eyes, s.fovs, s.tilt, s.portrait)
    };
    // The world camera's wish to draw, as the game's systems left it this frame (`restore_main`
    // gave it back to them at the frame's start); it never draws itself.
    let wanted = world.get::<Camera>(main).is_some_and(|c| c.is_active);
    world.insert_resource(MainWanted(wanted));
    let main_perspective = match world.get::<Projection>(main) {
        Some(Projection::Perspective(p)) => p.clone(),
        _ => PerspectiveProjection { near: 5.0, ..default() },
    };
    let eye_size = world.get_resource::<EyeSize>().map_or(UVec2::splat(2048), |s| s.0);
    let main_camera = world.get::<Camera>(main).cloned();
    // While the main menu is open the window shows the menu alone, the world camera held
    // (menu_view.rs, #4918). The eyes then draw black (and the hands), the menu over them on
    // the runtime's panel layer: no world, no sky, no metering of an empty view (the next
    // frame's copy from the world camera puts its layers, clear colour and exposure back once
    // the menu has closed). They keep drawing so the runtime has a fresh image under the
    // panel each frame [design].
    let menu = crate::menu_view::holds_view(world.get_resource::<nvf_play::main_menu::MainMenu>());
    // A mini-game's scene (`SceneView`).
    let scene = if tracking { scene_camera(world) } else { None };
    let before = world.get_resource::<SceneView>().and_then(|s| s.on);
    match (&scene, before) {
        (Some((e, ..)), Some((b, _))) if *e == b => {}
        (Some((e, g, ..)), _) => {
            if let Some((b, _)) = before {
                if let Some(mut c) = world.get_mut::<Camera>(b) {
                    c.is_active = true;
                }
            }
            let head = world.resource::<VrState>().head;
            world.insert_resource(SceneView { on: Some((*e, head)) });
            info!("VR: a mini-game's scene stands in the room around the head (its camera at {:.0},{:.0},{:.0})", g.translation().x, g.translation().y, g.translation().z);
        }
        (None, Some((b, _))) => {
            if let Some(mut c) = world.get_mut::<Camera>(b) {
                c.is_active = true;
            }
            world.insert_resource(SceneView::default());
            info!("VR: the mini-game's scene closed: the eyes see the world again");
        }
        (None, None) => {}
    }
    let scene = scene.zip(world.get_resource::<SceneView>().and_then(|s| s.on).map(|(_, h)| h));
    if let Some(((e, ..), _)) = &scene {
        if let Some(mut c) = world.get_mut::<Camera>(*e) {
            c.is_active = false;
        }
    }
    let main_perspective = match &scene {
        Some(((_, _, _, p, _), _)) => PerspectiveProjection { near: p.near.min(main_perspective.near), ..main_perspective },
        None => main_perspective,
    };
    for (eye, i, middle) in eyes {
        world.entity_mut(main).clone_with_opt_out(eye, move |b| {
            if plain {
                b.deny::<UpscalerParts>();
                b.deny::<(bevy::render::camera::TemporalJitter, bevy::render::camera::MipBias)>();
            }
            b.deny::<(Camera, Transform, GlobalTransform, Projection, RenderTarget, FlyCam, nvf_play::PlayerCamera, Name, ChildOf, Children)>();
            b.deny::<(bevy::camera::primitives::Frustum, bevy::camera::visibility::VisibleEntities)>();
        });
        stand_in_filter(world, main, eye, plain);
        if plans.is_some() {
            part_mode(world, eye, middle);
        }
        let layers = if let Some(((_, _, l, _, _), _)) = &scene {
            l.clone().with(HUD_LAYER).with(EYE_LAYERS[i])
        } else if menu {
            RenderLayers::from_layers(&[HUD_LAYER, EYE_LAYERS[i]])
        } else {
            let own = world.get::<RenderLayers>(eye).cloned().unwrap_or_default().with(HUD_LAYER).with(EYE_LAYERS[i]);
            // The body the Reflectron shows stands where the eyes are.
            if world.get_resource::<super::reflectron_room::Reflectron>().is_some_and(|r| r.up()) { own.without(crate::sky::BODY_LAYER) } else { own }
        };
        world.entity_mut(eye).insert(layers);
        if menu || scene.is_some() {
            world.entity_mut(eye).remove::<bevy::post_process::auto_exposure::AutoExposure>();
        }
        if let Some(mut cam) = world.get_mut::<Camera>(eye) {
            if let Some(m) = &main_camera {
                cam.hdr_output_hint(m);
            }
            if menu {
                cam.clear_color = ClearColorConfig::Custom(Color::BLACK);
            }
            if let Some(((_, _, _, _, clear), _)) = &scene {
                cam.clear_color = match clear {
                    ClearColorConfig::Custom(c) if c.alpha() > 0.0 => ClearColorConfig::Custom(*c),
                    _ => ClearColorConfig::Custom(Color::BLACK),
                };
            }
            cam.is_active = (wanted || menu || scene.is_some()) && tracking;
            cam.order = if middle { super::fovea::inset_order(i) } else { -10 + i as isize };
        }
        if tracking {
            let yaw = Quat::from_rotation_y(yaw_base);
            let c = center.unwrap_or(Vec3::ZERO);
            let local = eye_poses[i];
            let _ = &fovs;
            let t = match (&scene, &portrait) {
                (Some(((_, g, ..), head0)), _) => scene_eye(g, head0, &local),
                (None, Some((cam, head0))) => scene_eye(&GlobalTransform::from(*cam), head0, &local),
                (None, None) => Transform {
                    translation: game_eye + yaw * tilt * ((local.translation - c) * UNITS_PER_METER),
                    rotation: yaw * tilt * local.rotation,
                    scale: Vec3::ONE,
                },
            };
            if let Some(mut tr) = world.get_mut::<Transform>(eye) {
                *tr = t;
            }
            let (projection, mut sub) = eye_frustum(&fovs[i], &main_perspective, eye_size);
            if let (true, Some(p)) = (middle, &plans) {
                sub = super::fovea::inset_view(&sub, &p[i]);
            }
            if let Some(mut p) = world.get_mut::<Projection>(eye) {
                *p = Projection::Perspective(projection);
            }
            if let Some(mut cam) = world.get_mut::<Camera>(eye) {
                if cam.sub_camera_view != Some(sub) {
                    cam.sub_camera_view = Some(sub);
                }
            }
        }
    }
    if let Some(mut cam) = world.get_mut::<Camera>(main) {
        if cam.is_active {
            cam.is_active = false;
        }
    }
    let frames = world.resource::<VrState>().frames;
    if frames == 30 || frames.is_multiple_of(900) {
        let eyes: Vec<String> = world
            .query::<(&VrEye, &Camera, &Transform)>()
            .iter(world)
            .map(|(e, c, t)| format!("eye {} active {} at {:.0},{:.0},{:.0}", e.0, c.is_active, t.translation.x, t.translation.y, t.translation.z))
            .collect();
        info!("VR: frame {frames}: tracking {tracking}, world camera wants to draw {wanted}; {}", eyes.join("; "));
    }

}

/// An eye's pose in a mini-game's scene: the head as it was when the scene opened (`head0`,
/// stage) on the scene's camera `cam`, level (the camera's heading, the head's own pitch and
/// roll), at the world's scale (`SceneView`).
pub fn scene_eye(cam: &GlobalTransform, head0: &Transform, eye: &Transform) -> Transform {
    let (cam_yaw, _, _) = cam.compute_transform().rotation.to_euler(EulerRot::YXZ);
    let (head_yaw, _, _) = head0.rotation.to_euler(EulerRot::YXZ);
    let turn = Quat::from_rotation_y(cam_yaw - head_yaw);
    Transform { translation: cam.translation() + turn * ((eye.translation - head0.translation) * UNITS_PER_METER), rotation: turn * eye.rotation, scale: Vec3::ONE }
}

/// Whether the eyes upscale last (`NVF_VR_LATE_UPSCALE=0`: as the monitor does, before bloom):
/// each eye then draws its whole picture, every post pass included, at the upscaler's render
/// size, and FSR or DLSS reconstructs the finished picture at the eye's size
/// (upscaler/prep.rs `LateUpscale`, render.rs `late_blit`). [design: at 3024 pixels an eye the
/// post passes at the display size cost more GPU time than the scene drawn at the render size
/// (observed 2026-12-15, docs/design/vr.md "Upscalers").]
fn late_upscale_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("NVF_VR_LATE_UPSCALE").map_or(true, |v| v != "0"))
}

/// The images the eyes draw into while they do not draw into the runtime's: at the render size
/// while they upscale last, else the two parts of a foveated eye. The whole eyes', then their
/// middles' (`LateUpscale::slot`).
#[derive(Resource, Default)]
struct EyeImages([Option<(Handle<Image>, UVec2)>; 4]);

impl EyeImages {
    /// The image of `slot` at `size`, made when it has none of that size.
    fn at(world: &mut World, slot: usize, size: UVec2) -> Handle<Image> {
        if let Some((image, _)) = world.resource::<EyeImages>().0[slot].as_ref().filter(|(_, s)| *s == size) {
            return image.clone();
        }
        let image = super::fovea::picture(world, size);
        world.resource_mut::<EyeImages>().0[slot] = Some((image.clone(), size));
        image
    }
}

/// The render size an upscaler draws an eye of `output` at, before the render world has said
/// its policy's (`prep::late_render_size`): FSR's ratio, or DLSS's usual one for the mode.
fn guessed_render_size(fsr: Option<&crate::fsr::FsrUpscaling>, dlss: Option<&crate::upscaler::DlssUpscaling>, output: UVec2) -> Option<UVec2> {
    use crate::upscaler::UpscaleQuality::*;
    if let Some(f) = fsr {
        return (!f.metalfx).then(|| f.quality.render_size(output));
    }
    let ratio = match dlss?.quality {
        NativeAa => 1.0,
        Quality => 2.0 / 3.0,
        Balanced => 0.58,
        Performance => 0.5,
        UltraPerformance => 1.0 / 3.0,
    };
    Some((output.as_vec2() * ratio).round().as_uvec2().max(UVec2::ONE))
}

/// The eyes' targets: a render-size image and [`crate::upscaler::prep::LateUpscale`] while the
/// eye upscales last with FSR or DLSS, else the eye's swapchain image as usual. A foveated
/// eye's two parts each their own image in either case, which fovea.rs `join` lays together.
fn late_targets(world: &mut World) {
    let Some(handles) = world.get_resource::<EyeHandles>().map(|h| h.0) else { return };
    let eye_size = world.get_resource::<EyeSize>().map_or(UVec2::splat(2048), |s| s.0);
    world.init_resource::<EyeImages>();
    world.init_resource::<SceneView>();
    let plans = world.get_resource::<super::fovea::Fovea>().and_then(|f| f.0);
    // Each camera: its eye, its number and the size of the picture it puts out.
    let mut eyes: Vec<(Entity, usize, usize, UVec2)> = world.query::<(Entity, &VrEye)>().iter(world).map(|(e, v)| (e, v.0, v.0, plans.map_or(eye_size, |p| p[v.0].whole))).collect();
    if let Some(p) = &plans {
        eyes.extend(world.query::<(Entity, &super::fovea::VrInset)>().iter(world).map(|(e, v)| (e, v.0, 2 + v.0, p[v.0].inset)));
    } else {
        let images = &mut world.resource_mut::<EyeImages>().0;
        (images[2], images[3]) = (None, None);
    }
    let mut last = false;
    for &(eye, i, slot, output) in &eyes {
        let wanted = late_upscale_on()
            .then(|| guessed_render_size(world.get::<crate::fsr::FsrUpscaling>(eye), world.get::<crate::upscaler::DlssUpscaling>(eye), output))
            .flatten()
            .map(|guess| crate::upscaler::prep::late_render_size(slot).unwrap_or(guess));
        last = wanted.is_some();
        let target = match wanted {
            Some(size) => {
                let had = world.resource::<EyeImages>().0[slot].as_ref().map(|(_, s)| *s);
                let image = EyeImages::at(world, slot, size);
                let late = crate::upscaler::prep::LateUpscale { output, swapchain: plans.is_none().then_some(handles[i]), slot };
                let new = world.get::<crate::upscaler::prep::LateUpscale>(eye) != Some(&late);
                if new || had != Some(size) {
                    let part = match slot / 2 {
                        0 if plans.is_none() => "",
                        0 => "'s whole picture",
                        _ => "'s middle",
                    };
                    info!("VR: eye {i}{part} draws at {}x{} and is upscaled last to {}x{}", size.x, size.y, output.x, output.y);
                }
                if new {
                    world.entity_mut(eye).insert(late);
                }
                RenderTarget::Image(ImageRenderTarget::from(image))
            }
            None => {
                if world.get::<crate::upscaler::prep::LateUpscale>(eye).is_some() {
                    world.entity_mut(eye).remove::<crate::upscaler::prep::LateUpscale>();
                }
                if plans.is_some() {
                    // Joined with the eye's other part afterwards.
                    RenderTarget::Image(ImageRenderTarget::from(EyeImages::at(world, slot, output)))
                } else {
                    world.resource_mut::<EyeImages>().0[slot] = None;
                    RenderTarget::TextureView(ManualTextureViewHandle(handles[i]))
                }
            }
        };
        let same = match (world.get::<RenderTarget>(eye), &target) {
            (Some(RenderTarget::Image(a)), RenderTarget::Image(b)) => a.handle == b.handle,
            (Some(RenderTarget::TextureView(a)), RenderTarget::TextureView(b)) => a == b,
            _ => false,
        };
        if !same {
            world.entity_mut(eye).insert(target);
        }
    }
    // What the join of each foveated eye reads (fovea.rs), on its middle's camera.
    let Some(plans) = plans else { return };
    for &(eye, i, slot, _) in &eyes {
        if slot < 2 {
            continue;
        }
        let kept = world.get::<super::fovea::JoinView>(eye).cloned();
        let images = &world.resource::<EyeImages>().0;
        let (Some((whole, _)), Some((inset, _))) = (images[i].clone(), images[slot].clone()) else { continue };
        let join = super::fovea::JoinView {
            plan: plans[i],
            parts: [whole, inset],
            late: last.then_some([i, slot]),
            swapchain: handles[i],
            copies: super::fovea::shots::copies(world, &plans[i], kept.as_ref()),
        };
        if kept.as_ref() != Some(&join) {
            world.entity_mut(eye).insert(join);
        }
    }
}

/// Whether the game wanted the world camera drawing at the end of the last frame.
#[derive(Resource)]
pub struct MainWanted(pub bool);

/// At the frame's start the world camera is as the game left it, so its systems read and
/// change their own value.
fn restore_main(wanted: Option<Res<MainWanted>>, mut cams: Query<&mut Camera, (With<FlyCam>, With<Camera3d>, Without<VrEye>)>) {
    let Some(wanted) = wanted else { return };
    if let Ok(mut c) = cams.single_mut() {
        if c.is_active != wanted.0 {
            c.is_active = wanted.0;
        }
    }
}

trait HdrHint {
    fn hdr_output_hint(&mut self, from: &Camera);
}

impl HdrHint for Camera {
    fn hdr_output_hint(&mut self, from: &Camera) {
        self.clear_color = from.clear_color;
        self.msaa_writeback = from.msaa_writeback;
    }
}

/// The interface panel: as wide and as far in front of the head as the VR tab says (1.3 m at
/// 1.6 m at first, vr/comfort.rs), following its yaw and pitch (not its roll), handed to the
/// runtime with the frame (render.rs `end_frame`); and the quads that show its image: all of
/// it in a menu or while the console is open (its keyboard is above it, console_keys.rs);
/// while playing with the HUD on the hand, its parts on the hand and the rest in front
/// (hand_hud.rs).
#[allow(clippy::too_many_arguments)]
fn place_panel(
    state: Res<VrState>,
    panel: Option<Res<InterfacePanel>>,
    comfort: Res<super::comfort::VrComfort>,
    mut info: ResMut<super::XrFrameInfo>,
    (vr, places, mut hud, hands, aim_point, forced, mut sight): (Res<super::input::VrInput>, Option<Res<nvf_play::hud::HudPlaces>>, ResMut<super::hand_hud::HandHud>, Res<super::hands::VrHands>, Res<super::input::VrAimPoint>, Option<ResMut<nvf_play::reticle::CrosshairOverride>>, ResMut<nvf_play::panel_sight::PanelSight>),
    (play, paused, vats, pip, console): (
        Option<Res<State<nvf_play::PlayState>>>,
        Option<Res<nvf_play::pause::Paused>>,
        Option<Res<nvf_play::vats_mode::VatsMode>>,
        Option<Res<nvf_play::pipboy::PipBoy>>,
        Option<Res<nvf_play::console::Console>>,
    ),
    time: Res<Time<Real>>,
    film: Option<Res<nvf_play::intro::Intro>>,
    (script, face, mut placed, target_point, picked, laser, terminal, table): (Option<Res<nvf_play::script::ScriptState>>, Option<Res<nvf_play::dialogue_look::SpeakerFace>>, Local<PlacedPanel>, Option<Res<nvf_play::activate::TargetPoint>>, Option<Res<nvf_play::activate::TargetHand>>, Res<super::laser::VrLaser>, Res<super::console_terminal::ConsoleTerminal>, (Res<super::caravan_table::RoomTable>, Res<super::minigame_seat::MinigameSeat>)),
    (reflectron, anchors, message): (Res<super::reflectron_room::Reflectron>, Query<(&super::room_scene::RoomScene, &super::room_scene::RoomAnchor)>, Option<Res<nvf_play::message_menu::MessagePanel>>),
) {
    // Behind a loading screen the frame holds the panel alone (render.rs `XrFrameInfo::world_hidden`).
    // A film too: flat it covers everything (nvf_play intro.rs), and nothing of the game goes
    // on behind it; here the world stood glaring white around the panel [observed: rig
    // 2026-12-24, the opening film].
    let loading = play.as_ref().is_some_and(|s| *s.get() == nvf_play::PlayState::Loading) || film.is_some_and(|f| f.holds_game());
    if info.world_hidden != loading {
        info.world_hidden = loading;
        info!("VR: {}", if loading { "loading or a film: the panel alone, on black" } else { "loaded: the world is shown again" });
    }
    let Some(panel) = panel else { return };
    info.quads.clear();
    if !state.tracking {
        info.panel = None;
        return;
    }
    // The console on its terminal in the room (console_terminal.rs): no panel, its lasers alone.
    if terminal.shows() && !loading {
        info.panel = None;
        placed.at = None;
        if terminal.beams != [None; 2] {
            let drawn = super::laser::draw(terminal.beams, [terminal.plate; 2], state.head.translation, laser_color());
            info.quads.extend(drawn.0);
            info.lasers = drawn.1;
        }
        return;
    }
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing)
        && !paused.is_some_and(|p| p.0)
        && !vats.is_some_and(|v| v.phase == nvf_play::vats_mode::Phase::Marking)
        && !pip.as_ref().is_some_and(|p| p.phase != nvf_play::pipboy::Phase::Down)
        && !console.is_some_and(|c| c.open);
    // While playing, the HUD's panel follows the head (Reborn's head-anchored HUD panel). A
    // menu, a conversation, the main menu or a loading screen is placed in the room once,
    // level, ahead of the head when it appears, and stays there while the head looks around
    // [observed: the fork owner's FNVVR fork, vr_stereo_renderer.cpp `submitMenu`, `placePanel`,
    // vr_math.cpp `vrComputePanelPose`; the player's report 2026-12-16 "UI interfaces follow
    // my gaze"]. A conversation's panel goes on the line from the head to the speaker's face
    // (tilted 45° at most) and moves when the speaker changes or the stick turns the player
    // (`placeMenuPanel`).
    let speaker = script.as_ref().and_then(|s| s.rt.as_ref()).and_then(|rt| rt.game.dialogue.as_ref()).map(|c| c.through.unwrap_or(c.actor).0);
    let face = face.and_then(|f| f.0).filter(|(id, _)| speaker == Some(*id)).map(|(_, at)| state.to_stage(nvf_play::space::to_bevy(at)));
    let width = comfort.panel_width;
    let pose_size = if playing {
        placed.at = None;
        panel_pose(&state.head, panel.size, comfort.panel_distance, width)
    } else {
        let turned = (state.yaw_base - placed.yaw).abs() > 1e-3;
        let moved = speaker != placed.speaker || (speaker.is_some() && (turned || (placed.towards.is_none() && face.is_some())));
        // A panel left out of view comes to the head: the headset was lying on a desk, or
        // the player sat elsewhere, when the menu appeared [the fork owner 2026-12-21: "i cannot see
        // the main menu in VR"]. Not a conversation's, which belongs to its speaker.
        let at_table = table.0.stands() || table.1.at_table();
        let lost = speaker.is_none() && !at_table && placed.at.is_some_and(|(p, _)| out_of_view(&state.head, Vec3::new(p.position.x, p.position.y, p.position.z), placed.head));
        placed.lost_for = if lost { placed.lost_for + time.delta_secs() } else { 0.0 };
        let fetch = placed.lost_for >= LOST_SECONDS;
        if fetch {
            info!("VR: the menu's panel was out of view: it comes to where you look now");
        }
        if placed.at.is_none() || placed.size != panel.size || placed.width != width || moved || fetch || placed.table != at_table {
            (placed.head, placed.lost_for) = (state.head.translation, 0.0);
            placed.table = at_table;
            let level = level_head(&state.head);
            let pose = match face {
                _ if at_table => over_table(&state.head, panel.size, comfort.panel_distance, width),
                Some(f) => panel_pose_towards(&level, f, comfort.panel_distance, MAX_SPEAKER_PITCH),
                None => level,
            };
            placed.at = Some(panel_pose(&pose, panel.size, comfort.panel_distance, width));
            placed.towards = face.map(|_| ());
            if !placed.told {
                placed.told = true;
                info!("VR: menus stand in the room where they appear (not following the head)");
            }
        }
        placed.speaker = speaker;
        placed.yaw = state.yaw_base;
        placed.size = panel.size;
        placed.width = width;
        placed.at.unwrap_or_else(|| panel_pose(&state.head, panel.size, comfort.panel_distance, width))
    };
    // The character creator's list on the Reflectron's glass; a message box has the panel.
    let plate = reflectron.plate(&anchors, panel.size).filter(|_| !playing && !message.is_some_and(|m| m.view.is_some()));
    let posef = |t: &Transform| xr::Posef {
        orientation: xr::Quaternionf { x: t.rotation.x, y: t.rotation.y, z: t.rotation.z, w: t.rotation.w },
        position: xr::Vector3f { x: t.translation.x, y: t.translation.y, z: t.translation.z },
    };
    let pose_size = plate.map_or(pose_size, |((at, size), _)| (posef(&at), size));
    info.panel = Some(pose_size);
    let (pose, size) = pose_size;
    if let Some(mut f) = forced {
        let want = (comfort.reticle == super::comfort::Reticle::Dot).then_some(nvf_play::reticle::CrosshairStyle::Dot);
        if f.0 != want {
            f.0 = want;
        }
    }
    let split = places.as_ref().filter(|_| playing && comfort.hand_hud);
    match split {
        Some(places) => {
            let head_panel = Transform::from_translation(Vec3::new(pose.position.x, pose.position.y, pose.position.z))
                .with_rotation(Quat::from_xyzw(pose.orientation.x, pose.orientation.y, pose.orientation.z, pose.orientation.w));
            let (left, right) = (vr.frame(0), vr.frame(1));
            let target = target_point.as_ref().and_then(|t| t.0).map(|p| state.to_stage(nvf_play::space::to_bevy(p)));
            info.quads = super::hand_hud::quads(&mut hud, places, (&head_panel, size), panel.size, [left.as_ref(), right.as_ref()], &state.head, (hands.wheel_at.map(|w| w.0), target, picked.as_ref().and_then(|p| p.0)), time.delta_secs());
        }
        None => {
            hud.prompt_left = false;
            if playing {
                let head_panel = Transform::from_translation(Vec3::new(pose.position.x, pose.position.y, pose.position.z))
                    .with_rotation(Quat::from_xyzw(pose.orientation.x, pose.orientation.y, pose.orientation.z, pose.orientation.w));
                let square = super::hand_hud::crosshair_square(panel.size, places.as_ref().and_then(|p| p.prompt));
                info.quads = super::hand_hud::without_crosshair((&head_panel, size), panel.size, square);
            } else if let Some((_, (at, size, crop))) = plate {
                info.quads.push(super::render::PanelQuad { pose: posef(&at), size, crop: Some(crop), laser: false });
            } else {
                info.quads.push(super::render::PanelQuad { pose, size, crop: None, laser: false });
            }
        }
    }
    // What the interface hangs on things in view (V.A.T.S.'s chances, a grenade's mark) goes
    // where the eyes see them through the panel.
    let there = state.to_world(&Transform { translation: Vec3::new(pose.position.x, pose.position.y, pose.position.z), rotation: Quat::from_xyzw(pose.orientation.x, pose.orientation.y, pose.orientation.z, pose.orientation.w), scale: Vec3::ONE });
    let on_hand = split.is_some();
    sight.0 = Some(nvf_play::panel_sight::Panel {
        eye: state.to_world(&state.head).translation,
        middle: there.translation,
        facing: there.rotation,
        size: size * super::UNITS_PER_METER,
        moved: on_hand.then_some(hud.moved),
        shown: if on_hand { hud.shown } else { 1.0 },
    });
    // The menus' laser, over the panel as a layer of its own: a mesh in the eyes' picture lay
    // behind the panel's layer [the fork owner 2026-12-22]. None on the Pip-Boy [the fork owner 2026-12-22].
    if laser.beams != [None; 2] {
        let (at, _) = pose_size;
        let panel = Quat::from_xyzw(at.orientation.x, at.orientation.y, at.orientation.z, at.orientation.w);
        let drawn = super::laser::draw(laser.beams, laser.lying.map(|l| l.unwrap_or(panel)), state.head.translation, laser_color());
        info.quads.extend(drawn.0);
        info.lasers = drawn.1;
    }
    // The crosshair, hung where the gun points (vr/hand_hud.rs).
    if let Some(at) = aim_point.0.filter(|_| playing && comfort.reticle != super::comfort::Reticle::Off) {
        let square = super::hand_hud::crosshair_square(panel.size, places.as_ref().and_then(|p| p.prompt));
        let at = state.to_stage(nvf_play::space::to_bevy(at));
        info.quads.push(super::hand_hud::reticle(at, &state.head, (size, comfort.panel_distance), panel.size, square));
    }
    if nvf_play::activate::prompt_at_left() != hud.prompt_left {
        nvf_play::activate::set_prompt_at_left(hud.prompt_left);
    }
}

/// How opaque the menus' laser is.
const LASER_ALPHA: f32 = 0.85;

/// The lasers' colour: the interface's, as the game's settings have it now.
fn laser_color() -> [u8; 4] {
    let c = nvf_play::interface::amber(255.0).to_srgba();
    let byte = |v: f32| (v * LASER_ALPHA * 255.0).round().clamp(0.0, 255.0) as u8;
    [byte(c.red), byte(c.green), byte(c.blue), byte(1.0)]
}

/// Steepest tilt of a conversation's panel towards the speaker's face (Reborn's
/// `MaxSpeakerPanelPitch`, 45°).
const MAX_SPEAKER_PITCH: f32 = std::f32::consts::FRAC_PI_4;

/// How far from the middle of the view a menu's panel may be, and how far the head may go
/// from where it was placed, before it counts as lost; and for how long.
const LOST_ANGLE: f32 = 70.0;
const LOST_DISTANCE: f32 = 0.5;
const LOST_SECONDS: f32 = 1.5;

/// Whether a panel at `at`, placed for a head at `placed`, is out of the player's sight or
/// left behind (stage space, metres).
fn out_of_view(head: &Transform, at: Vec3, placed: Vec3) -> bool {
    let to = (at - head.translation).normalize_or_zero();
    let ahead = head.rotation * Vec3::NEG_Z;
    ahead.angle_between(to) > LOST_ANGLE.to_radians() || head.translation.distance(placed) > LOST_DISTANCE
}

/// Where the menu panel stands in the room while a menu is open (`place_panel`).
#[derive(Default)]
pub struct PlacedPanel {
    at: Option<(xr::Posef, Vec2)>,
    /// Where the head was when it was placed, and how long it has been out of view.
    head: Vec3,
    lost_for: f32,
    /// Placed over the Caravan table in the room.
    table: bool,
    /// The conversation's speaker it was placed for, and whether towards their face.
    speaker: Option<u32>,
    towards: Option<()>,
    /// The stage's yaw then: a turn of the stick moves a conversation's panel.
    yaw: f32,
    size: UVec2,
    width: f32,
    told: bool,
}

/// The head turned to its heading alone, level (Reborn's `vrComputePanelPose`).
fn level_head(head: &Transform) -> Transform {
    let (yaw, _, _) = head.rotation.to_euler(EulerRot::YXZ);
    Transform { translation: head.translation, rotation: Quat::from_rotation_y(yaw), scale: Vec3::ONE }
}

/// The head turned towards `target` (stage), its tilt at most `max_pitch` (Reborn's
/// `vrComputePanelPoseTowards`); straight above or below, level.
fn panel_pose_towards(head: &Transform, target: Vec3, _distance: f32, max_pitch: f32) -> Transform {
    let d = target - head.translation;
    let horizontal = d.x.hypot(d.z);
    if horizontal < 1e-3 {
        return level_head(head);
    }
    let yaw = (-d.x).atan2(-d.z);
    let pitch = d.y.atan2(horizontal).clamp(-max_pitch, max_pitch);
    Transform { translation: head.translation, rotation: Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0), scale: Vec3::ONE }
}

/// The panel's lower edge over a table in the room is this far under the eyes (metres), and
/// it is turned up to them by this much at most.
const OVER_TABLE: f32 = 0.08;
const MAX_TABLE_PITCH: f32 = 0.9;

/// The head turned up to a panel `distance` ahead whose lower edge stands [`OVER_TABLE`] under
/// the eyes: the words over the table, the cards under them.
fn over_table(head: &Transform, size: UVec2, distance: f32, width: f32) -> Transform {
    let half = 0.5 * width * size.y as f32 / size.x.max(1) as f32;
    // distance * sin(p) - half * cos(p) = -OVER_TABLE
    let (d, h) = (distance, half);
    let pitch = ((-OVER_TABLE / d.hypot(h)).clamp(-1.0, 1.0).asin() + h.atan2(d)).clamp(0.0, MAX_TABLE_PITCH);
    let level = level_head(head);
    Transform { rotation: level.rotation * Quat::from_rotation_x(pitch), ..level }
}

#[cfg(test)]
#[test]
fn the_words_stand_over_the_caravan_table() {
    let head = Transform::from_xyz(0.0, 1.6, 0.0).with_rotation(Quat::from_rotation_x(-0.6));
    let size = UVec2::new(1600, 900);
    let (pose, metres) = panel_pose(&over_table(&head, size, 2.0, 2.4), size, 2.0, 2.4);
    let rot = Quat::from_xyzw(pose.orientation.x, pose.orientation.y, pose.orientation.z, pose.orientation.w);
    let low = Vec3::new(pose.position.x, pose.position.y, pose.position.z) - rot * Vec3::Y * 0.5 * metres.y;
    assert!((low.y - (1.6 - OVER_TABLE)).abs() < 0.01, "its lower edge just under the eyes, wherever they look: {low}");
}

/// The panel's pose (stage space, metres) and size (metres) for a head pose (stage space,
/// metres), `distance` ahead of it and `width` wide.
fn panel_pose(head: &Transform, size: UVec2, distance: f32, width: f32) -> (xr::Posef, Vec2) {
    let (yaw, pitch, _) = head.rotation.to_euler(EulerRot::YXZ);
    let rot = Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0);
    let at = head.translation + rot * Vec3::new(0.0, 0.0, -distance);
    let pose = xr::Posef {
        orientation: xr::Quaternionf { x: rot.x, y: rot.y, z: rot.z, w: rot.w },
        position: xr::Vector3f { x: at.x, y: at.y, z: at.z },
    };
    (pose, Vec2::new(width, width * size.y as f32 / size.x.max(1) as f32))
}

/// Cameras that would draw onto the monitor without being the world's (the interface, menus)
/// draw into the interface image instead.
fn retarget_interface(panel: Option<Res<InterfacePanel>>, mut cams: Query<(&mut RenderTarget, &mut Camera), (Without<VrEye>, Without<FlyCam>, Without<VrHudCamera>, Without<super::preview::VrPreview>)>) {
    if panel.is_none() {
        return;
    }
    for (mut target, mut cam) in &mut cams {
        if matches!(*target, RenderTarget::Window(WindowRef::Primary)) {
            *target = RenderTarget::TextureView(ManualTextureViewHandle(PANEL_HANDLE));
            // The panel's own camera cleared the image; the interface draws over it.
            cam.clear_color = ClearColorConfig::None;
            cam.order = panel_order(cam.order);
        }
    }
}

/// Where a camera moved onto the interface panel draws in the frame: after the panel's own
/// camera clears the image (-100), its order among the others kept, and before the eyes
/// (-10, -9). When the eyes drew the panel as a textured quad, a camera left at its own order
/// (the main menu's 1000, a mini-game's -3) drew after them, onto a panel cleared again before
/// the next frame's eyes looked: the headset showed no main menu [observed: player run
/// 2026-12-16, log 001452]. The panel is the runtime's quad layer now; the order still keeps
/// the clear first.
fn panel_order(order: isize) -> isize {
    (order - 50).clamp(-99, -12)
}

#[allow(dead_code)]
fn fov_of(f: &xr::Fovf) -> [f32; 4] {
    [f.angle_left, f.angle_right, f.angle_up, f.angle_down]
}

/// A menu that brings its own default interface camera (menu_view.rs, dialogue_split.rs) has
/// it alone; the panel's camera takes the mark back when it is gone.
fn share_default_ui(mut commands: Commands, others: Query<Entity, (With<IsDefaultUiCamera>, Without<VrHudCamera>)>, ours: Query<(Entity, Has<IsDefaultUiCamera>), With<VrHudCamera>>) {
    let Ok((hud, marked)) = ours.single() else { return };
    let other = !others.is_empty();
    if other && marked {
        commands.entity(hud).remove::<IsDefaultUiCamera>();
    } else if !other && !marked {
        commands.entity(hud).insert(IsDefaultUiCamera);
    }
}

/// The hidden area as an occluder in front of each eye: opaque triangles just past the near
/// plane on the eye's own layer, so the depth prepass marks those pixels nearest and the world
/// behind them fails the depth test (and the occlusion culling's depth pyramid drops what only
/// they would show). Unlit mid grey: the region is never seen, and grey keeps any screen-wide
/// metering near where it was. Made again when the mask changes.
fn place_hidden_area(
    mut commands: Commands,
    area: Option<Res<HiddenArea>>,
    eyes: Query<(Entity, &VrEye, &Projection)>,
    old: Query<Entity, With<HiddenAreaMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut done: Local<bool>,
) {
    let Some(area) = area else { return };
    if area.is_changed() {
        *done = false;
    }
    if *done || eyes.is_empty() {
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    let material = materials.add(StandardMaterial { base_color: Color::srgb(0.18, 0.18, 0.18), unlit: true, ..default() });
    let mut made = 0;
    for (eye, which, projection) in &eyes {
        let Some((points, indices)) = area.0.get(which.0).and_then(|a| a.as_ref()) else { continue };
        let near = match projection {
            Projection::Perspective(p) => p.near,
            _ => 5.0,
        };
        // Past the near plane by half again, far enough not to be clipped; eye adaptation
        // leaves out what is nearer than a little beyond it.
        let d = near * 1.5;
        crate::eye_adapt::OCCLUDER_REACH.store((near * 1.6).to_bits(), std::sync::atomic::Ordering::Relaxed);
        let positions: Vec<[f32; 3]> = points.iter().map(|p| [p.x * d, p.y * d, -d]).collect();
        let normals = vec![[0.0, 0.0, 1.0]; positions.len()];
        let uvs = vec![[0.0, 0.0]; positions.len()];
        let mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
            .with_inserted_indices(bevy::mesh::Indices::U32(indices.clone()));
        commands.spawn((
            Name::new("VR hidden area"),
            HiddenAreaMesh,
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            Transform::IDENTITY,
            RenderLayers::layer(EYE_LAYERS[which.0]),
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
            bevy::camera::visibility::NoFrustumCulling,
            ChildOf(eye),
        ));
        made += 1;
    }
    info!("VR: hidden-area occluders: {made} eye(s)");
    *done = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eye_goes_on_from_where_it_was_onto_a_seat() {
        let mut e = EyeEase::default();
        let (up, down) = (Vec3::new(0.0, 112.0, 0.0), Vec3::new(30.0, 70.0, 0.0));
        assert_eq!(e.update(up, false, 0.011), up);
        let first = e.update(down, true, 0.011);
        assert!(first.distance(up) < 0.1 * up.distance(down), "{first}");
        let mut at = first;
        for _ in 0..200 {
            at = e.update(down, true, 0.011);
        }
        assert_eq!(at, down);
        // Standing still elsewhere after a load: there at once.
        assert_eq!(e.update(Vec3::splat(900.0), false, 0.011), Vec3::splat(900.0));
    }

    #[test]
    fn a_menu_left_behind_or_out_of_sight_is_lost() {
        let head = Transform::from_translation(Vec3::new(0.0, 1.6, 0.0));
        let panel = Vec3::new(0.0, 1.6, -1.6);
        assert!(!out_of_view(&head, panel, head.translation));
        // Glancing aside is not losing it; turning away is.
        assert!(!out_of_view(&head.with_rotation(Quat::from_rotation_y(0.8)), panel, head.translation));
        assert!(out_of_view(&head.with_rotation(Quat::from_rotation_y(2.0)), panel, head.translation));
        // Placed while the headset lay on the desk, then worn.
        assert!(out_of_view(&head, panel, Vec3::new(0.0, 0.8, 0.0)));
    }

    #[test]
    fn a_scene_stands_around_the_head_as_it_was_on_its_camera() {
        // The scene's camera at (100, 50, 0) looking down -X (yaw 90°) and 30° down.
        let cam = GlobalTransform::from(Transform::from_xyz(100.0, 50.0, 0.0).with_rotation(Quat::from_euler(EulerRot::YXZ, std::f32::consts::FRAC_PI_2, -0.5, 0.0)));
        let head0 = Transform::from_xyz(0.2, 1.7, 0.1);
        // The head itself: on the camera, level, looking along its heading.
        let t = scene_eye(&cam, &head0, &head0);
        assert!((t.translation - Vec3::new(100.0, 50.0, 0.0)).length() < 1e-3);
        let f = t.rotation * Vec3::NEG_Z;
        assert!((f - Vec3::NEG_X).length() < 1e-4, "level, along the camera's heading: {f}");
        // A step forward in the room is a step along the camera's heading, at the world's scale.
        let step = Transform::from_xyz(0.2, 1.7, -0.9);
        let t = scene_eye(&cam, &head0, &step);
        assert!((t.translation - Vec3::new(100.0 - UNITS_PER_METER, 50.0, 0.0)).length() < 1e-2, "{}", t.translation);
    }

    /// What the graphics settings take off the world camera goes off the eyes, and nothing of
    /// the eyes' own with it.
    #[test]
    fn a_choice_switched_off_goes_off_the_eyes_too() {
        use bevy::post_process::bloom::Bloom;
        let mut world = World::new();
        let main = world.spawn((Bloom::default(), Name::new("main"), Transform::default())).id();
        let child = world.spawn(ChildOf(main)).id();
        let eyes = [world.spawn((VrEye(0), Bloom::default(), Name::new("left"), Transform::default())).id(), world.spawn((VrEye(1), Bloom::default(), Transform::default())).id()];
        world.spawn(ChildOf(eyes[0]));
        drop_lost(&mut world, main, &eyes);
        assert!(world.entity(eyes[0]).contains::<Bloom>());
        world.entity_mut(main).remove::<(Bloom, Name, Transform)>();
        world.entity_mut(child).despawn();
        drop_lost(&mut world, main, &eyes);
        for e in eyes {
            assert!(!world.entity(e).contains::<Bloom>());
            assert!(world.entity(e).contains::<Transform>() && world.entity(e).contains::<VrEye>());
        }
        assert!(world.entity(eyes[0]).contains::<Name>() && world.entity(eyes[0]).contains::<Children>());
    }

    /// Foveated with an upscaler that can run last, the eye's two parts draw into images of
    /// their own render sizes, each under its own number, and are joined; whole again after.
    #[test]
    fn a_foveated_eyes_parts_are_upscaled_each_by_itself() {
        use super::super::fovea::{Fovea, JoinView, Plan, VrInset};
        use crate::upscaler::{prep::LateUpscale, DlssUpscaling, UpscaleQuality};
        let mut world = World::new();
        world.init_resource::<Assets<Image>>();
        world.insert_resource(EyeHandles([7, 8]));
        world.insert_resource(EyeSize(UVec2::splat(3000)));
        let plan = Plan { eye: UVec2::splat(3000), whole: UVec2::splat(1500), at: UVec2::splat(600), size: UVec2::splat(1800), inset: UVec2::splat(1800), shown: Vec4::ONE, fade: Vec2::ONE };
        world.insert_resource(Fovea(Some([plan; 2])));
        let dlss = |quality| (Camera::default(), DlssUpscaling { quality });
        let cams: Vec<Entity> = vec![
            world.spawn((VrEye(0), dlss(UpscaleQuality::Performance))).id(),
            world.spawn((VrEye(1), dlss(UpscaleQuality::Performance))).id(),
            world.spawn((VrInset(0), dlss(UpscaleQuality::Quality))).id(),
            world.spawn((VrInset(1), dlss(UpscaleQuality::Quality))).id(),
        ];
        late_targets(&mut world);
        let image = |world: &World, e: Entity| match world.get::<RenderTarget>(e) {
            Some(RenderTarget::Image(i)) => i.handle.clone(),
            other => panic!("{other:?}"),
        };
        for (slot, &e) in cams.iter().enumerate() {
            let late = *world.get::<LateUpscale>(e).unwrap();
            let output = UVec2::splat(if slot < 2 { 1500 } else { 1800 });
            assert_eq!(late, LateUpscale { output, swapchain: None, slot });
            let drawn = world.resource::<Assets<Image>>().get(&image(&world, e)).unwrap().size();
            assert_eq!(drawn, UVec2::splat(if slot < 2 { 750 } else { 1200 }));
        }
        for i in 0..2 {
            let join = world.get::<JoinView>(cams[2 + i]).unwrap();
            assert_eq!((join.late, join.swapchain), (Some([i, 2 + i]), 7 + i as u32));
            assert_eq!(join.parts, [image(&world, cams[i]), image(&world, cams[2 + i])]);
        }
        // Without an upscaler the parts are drawn at the sizes they are joined in.
        for &e in &cams {
            world.entity_mut(e).remove::<DlssUpscaling>();
        }
        late_targets(&mut world);
        assert!(cams.iter().all(|&e| world.get::<LateUpscale>(e).is_none()));
        assert_eq!(world.get::<JoinView>(cams[2]).unwrap().late, None);
        assert_eq!(world.resource::<Assets<Image>>().get(&image(&world, cams[2])).unwrap().size(), plan.inset);
        // Switched off: the runtime's images again, and none of ours kept.
        world.insert_resource(Fovea(None));
        world.despawn(cams[2]);
        world.despawn(cams[3]);
        late_targets(&mut world);
        assert!(matches!(world.get::<RenderTarget>(cams[1]), Some(RenderTarget::TextureView(ManualTextureViewHandle(8)))));
        assert!(world.resource::<EyeImages>().0.iter().all(Option::is_none));
    }

    /// Foveated, an eye trades an upscaler that cannot run last for the temporal filter, and
    /// gets it back.
    #[test]
    fn a_foveated_eye_sets_the_upscaler_aside() {
        use crate::{taa::TemporalAa, upscaler::{DlssUpscaling, UpscaleQuality}};
        use bevy::render::camera::{MipBias, TemporalJitter};
        let mut world = World::new();
        let dlss = || (DlssUpscaling { quality: UpscaleQuality::Performance }, TemporalJitter::default(), MipBias(-1.0));
        let main = world.spawn(dlss()).id();
        let eye = world.spawn((VrEye(0), dlss())).id();
        assert!(upscales(&world, main) && upscales_last(&world, main), "DLSS is not set aside");
        let bilinear = world.spawn(crate::upscaler::scale::BilinearUpscaling(UpscaleQuality::Quality)).id();
        assert!(upscales(&world, bilinear) && !upscales_last(&world, bilinear), "this one is");
        for _ in 0..2 {
            stand_in_filter(&mut world, main, eye, true);
            let e = world.entity(eye);
            assert!(!e.contains::<DlssUpscaling>() && e.contains::<TemporalAa>() && e.contains::<TemporalJitter>());
        }
        stand_in_filter(&mut world, main, eye, false);
        assert!(!world.entity(eye).contains::<TemporalAa>());
        assert!(world.entity(eye).contains::<TemporalJitter>(), "the upscaler's, copied again each frame");
        // Without an upscaler the player's own anti-aliasing is left alone.
        let (plain, eye) = (world.spawn_empty().id(), world.spawn(crate::taa::components()).id());
        stand_in_filter(&mut world, plain, eye, false);
        assert!(!world.entity(eye).contains::<TemporalAa>() && !world.entity(eye).contains::<TemporalJitter>());
    }

    #[test]
    fn interface_cameras_draw_between_the_panel_clear_and_the_eyes() {
        for order in [-1000, -45, -6, -3, 0, 1, 1000] {
            let o = panel_order(order);
            assert!(o > -100 && o < -10, "order {order} -> {o}");
        }
        // Their order among themselves is kept.
        assert!(panel_order(-6) < panel_order(-3));
        assert!(panel_order(-41) < panel_order(-40));
        assert!(panel_order(-3) < panel_order(1000));
    }

    #[test]
    fn the_panel_stands_ahead_of_the_head_level_with_its_gaze_and_without_its_roll() {
        let head = Transform {
            translation: Vec3::new(0.5, 1.7, -0.2),
            rotation: Quat::from_euler(EulerRot::YXZ, 0.6, -0.2, 0.4),
            scale: Vec3::ONE,
        };
        let (pose, size) = panel_pose(&head, UVec2::new(1920, 1080), 1.6, 1.3);
        let at = Vec3::new(pose.position.x, pose.position.y, pose.position.z);
        let rot = Quat::from_xyzw(pose.orientation.x, pose.orientation.y, pose.orientation.z, pose.orientation.w);
        assert!(((at - head.translation).length() - 1.6).abs() < 1e-4);
        // Straight ahead of the head's gaze (yaw and pitch), facing it.
        let gaze = Quat::from_euler(EulerRot::YXZ, 0.6, -0.2, 0.0) * Vec3::NEG_Z;
        assert!((at - head.translation).normalize().dot(gaze) > 0.9999);
        assert!((rot * Vec3::NEG_Z).dot(gaze) > 0.9999);
        // No roll: the panel's right edge is level.
        assert!((rot * Vec3::X).y.abs() < 1e-5);
        assert!((size.x - 1.3).abs() < 1e-6 && (size.y - 1.3 * 1080.0 / 1920.0).abs() < 1e-6);
    }
}
