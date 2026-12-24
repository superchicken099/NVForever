//! The console on a terminal in the room in VR (vr/mod.rs), as FNVVR Reborn has it [observed:
//! the user's FNVVR fork, README "the game's console on a terminal"; vr_console_terminal.cpp,
//! vr_console_screen.cpp, vr_terminal_keyboard_model.cpp, vr_terminal_keyboard_mount.cpp].
//!
//! - While the console is open the monitor the game shows its terminals on
//!   (`terminalinterface01.nif`) stands 70 cm ahead of the head at eye height, level, where the
//!   player was looking as it opened, and stays there. Its glass shows the console: twenty
//!   lines of output, wrapped, and the command line with a block cursor that blinks
//!   (nvf_play `terminal::console_page`).
//! - Under it the keyboard of the world's terminals (`terminal01.nif`, without its own monitor
//!   and base) folds out with the model's own `Open` sequence and its sounds, and folds away
//!   with `Close` before the terminal goes. Both are drawn over the world, as every
//!   menu's scene in the room is (`NifSurface::over_world`), so no wall hides them.
//! - Each controller's laser types: the key it points at is lit, its trigger presses it, with a
//!   tick in that hand (vr/console_keyboard.rs). The right stick pages through the output, B,
//!   EXIT and ESC close the console.
//! - A laser past the terminal selects what it points at in the world as its trigger is pulled,
//!   as a click beside the console does on the monitor (nvf_play `Console::pick_ray`).
//! - The interface panel is put away meanwhile (vr/stereo.rs `place_panel`). Without the models
//!   or the font the console stays on the panel with its flat keyboard (vr/console_keys.rs).
//!
//! The monitor's model is 10.29 of its units wide in the game's own view of it (38.5 units in
//! front, 0.15 rad high), which Reborn makes 62 cm.

use bevy::asset::RenderAssetUsages;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::input::keyboard::KeyboardInput;
use bevy::math::Affine3A;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::window::PrimaryWindow;
use nvf_assets::model::{ModelCtx, Rig};
use nvf_assets::anim_play::Clip;
use nvf_assets::NifMaterial;
use nvf_play::console::Console;
use nvf_play::sfx::{PlaySound, Sfx};
use nvf_play::terminal::console_page::{self, ConsoleCursor, ConsolePage, ConsolePageRoot};
use nvf_play::terminal::screen::{self, Faces, BLINK_SECONDS, TEXTURE_UNITS};
use nvf_play::terminal::TARGET;

use super::console_keyboard::{self as keyboard, Ink, Typed, View};
use super::input::VrInput;
use super::room_scene::{eyes_only, over_the_world};
use super::{VrState, UNITS_PER_METER};
use crate::lockpick_view::{model_space, node_index, sampled};
use crate::terminal_view::{GLARE_LINEAR_SCALE, MONITOR_MODEL};

/// The terminal of the world whose keyboard this is.
const KEYBOARD_MODEL: &str = "meshes\\terminals\\terminal01.nif";
/// Its nodes: the monitor the keyboard hangs on, the keyboard and its plate; and what is not
/// shown of it.
const SCREEN_NODE: &str = "T01Screen01";
const KEYBOARD_NODE: &str = "T01Keyboard01";
const PLATE_SHAPE: &str = "T01Keyboard01:0";
const HIDDEN: [&str; 6] = ["T01Screen01:0", "T01Screen01:1", "Terminal01base:0", "Text01", "Text02", "Text03"];

/// How far ahead of the head the monitor stands, metres, and its model's units to a metre (the
/// 10.29 units of the game's view across 62 cm).
const AHEAD: f32 = 0.7;
const MODEL_UNITS_PER_METER: f32 = 16.59;

/// The glass of the world's monitor in its node's frame and the console's in its model's: the
/// middle of each and their widths. The keyboard hangs on the console's monitor as on its own.
const WORLD_GLASS: (Vec3, f32) = (Vec3::new(24.45676, -1.68813, 12.68093), 30.77638);
const CONSOLE_GLASS: (Vec3, f32) = (Vec3::new(-0.00081, 0.15883, -0.10028), 6.19688);

/// How far over the key tops the names and the Shift light lie, model units of the keyboard: a
/// millimetre, and two.
const SHEET_LIFT: f32 = 0.08;
const LIGHT_LIFT: f32 = 0.16;

/// A key stays pressed so long, seconds.
const PRESS_SECONDS: f32 = 0.12;
/// The trigger presses past this and lets go under the second, as on the menus (vr/laser.rs).
const PRESS: f32 = 0.55;
const RELEASE: f32 = 0.4;
/// The right stick pages past this, again so often while it is held (Reborn's
/// `VrMenuPointer::WheelThreshold`, `WheelRepeatTime`).
const STICK: f32 = 0.5;
const STICK_REPEAT: f32 = 0.15;

/// The terminal's own light: a lamp up and to the left before it and a weaker one to its right,
/// where the game's view of a terminal has its key and fill light (terminal_view.rs), but close
/// by and short, so that the room stays as it is. Model units, brightness on the screen, reach
/// in game units [design: lights the case at night as in the game's terminal view].
const LAMPS: [(Vec3, f32); 2] = [(Vec3::new(-5.0, -8.0, 6.0), 0.75), (Vec3::new(6.5, -7.0, 1.0), 0.3)];
const LAMP_REACH: f32 = 90.0;

/// Where the terminal is in being shown.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Phase {
    #[default]
    Away,
    /// The keyboard unfolds: seconds into `Open`.
    Opening(f32),
    Open,
    /// It folds away: seconds into `Close`.
    Closing(f32),
}

/// A hand's laser on the terminal, stage space: its origin, direction and how far it goes.
pub type Beam = (Vec3, Vec3, Option<f32>);

#[derive(Resource, Default)]
pub struct ConsoleTerminal {
    phase: Phase,
    /// Where the monitor stands (stage, metres): its middle, facing the player.
    anchor: Transform,
    made: Option<Made>,
    failed: bool,
    view: View,
    pressed_for: f32,
    blink: f32,
    held: [bool; 2],
    stick_wait: f32,
    /// What the glass shows, and the keyboard's picture.
    page: Option<ConsolePage>,
    painted: Option<View>,
    /// The lasers this frame (left, right), for vr/stereo.rs to draw.
    pub beams: [Option<Beam>; 2],
    /// The keys' plane (stage), for the lasers' dots to lie on.
    pub plate: Quat,
}

impl ConsoleTerminal {
    /// The console is on the terminal: the interface panel is put away.
    pub fn shows(&self) -> bool {
        matches!(self.phase, Phase::Opening(_) | Phase::Open)
    }
}

/// The terminal's entities and what moves them.
struct Made {
    holder: Entity,
    camera: Entity,
    faces: Faces,
    ink: Ink,
    /// The monitor's extent in its model.
    bounds: (Vec3, Vec3),
    model: std::sync::Arc<nvf_assets::PreparedModel>,
    /// The keyboard's place under the monitor's model, its nodes' entities in the rig's order.
    keyboard: Affine3A,
    nodes: Vec<Entity>,
    /// The sheet's picture and the Shift light.
    sheet: Handle<Image>,
    light: Entity,
}

impl Made {
    fn rig(&self) -> &Rig {
        self.model.rig.as_ref().expect("made with a rig")
    }

    fn clip(&self, name: &str) -> Option<&Clip> {
        self.rig().group(name)
    }
}

/// Game space (Z up) in Bevy's (Y up).
fn upright() -> Affine3A {
    Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2)
}

/// Where the keyboard's model hangs in the monitor's: the glass of its own monitor on the
/// console's, as wide. `screen` is its `T01Screen01`'s place in it. The world's monitor faces
/// +X, the console's −Y.
fn keyboard_root(screen: Affine3A) -> Affine3A {
    let turn = Mat3::from_cols(Vec3::new(0.0, -1.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.0));
    let scale = CONSOLE_GLASS.1 / WORLD_GLASS.1;
    let mount = Affine3A::from_mat3_translation(turn * Mat3::from_diagonal(Vec3::splat(scale)), CONSOLE_GLASS.0 - turn * WORLD_GLASS.0 * scale);
    mount * screen.inverse()
}

/// The monitor ahead of a head (stage, metres), level, at eye height.
fn ahead_of(head: &Transform) -> Transform {
    let (yaw, _, _) = head.rotation.to_euler(EulerRot::YXZ);
    let rotation = Quat::from_rotation_y(yaw);
    Transform { translation: head.translation + rotation * Vec3::NEG_Z * AHEAD, rotation, scale: Vec3::ONE }
}

/// The monitor's model in the stage (metres).
fn model_in_stage(anchor: &Transform) -> Affine3A {
    Affine3A::from_scale_rotation_translation(Vec3::splat(1.0 / MODEL_UNITS_PER_METER), anchor.rotation, anchor.translation) * upright()
}

/// Where a ray enters a box, in lengths of `dir`.
fn box_hit(origin: Vec3, dir: Vec3, (min, max): (Vec3, Vec3)) -> Option<f32> {
    let (a, b) = ((min - origin) / dir, (max - origin) / dir);
    let (near, far) = (a.min(b).max_element(), a.max(b).min_element());
    (near <= far && far > 0.0).then_some(near.max(0.0))
}

/// The editor ID of the sound a sequence's text key names (`sound: <id>`).
fn sound_key(text: &str) -> Option<&str> {
    let (head, id) = text.trim().split_once(':')?;
    (head.trim().eq_ignore_ascii_case("sound") && !id.trim().is_empty()).then(|| id.trim())
}

/// The sounds of `clip` between two of its times (the first one's own not again).
fn sounds_between(clip: &Clip, from: f32, to: f32) -> impl Iterator<Item = &str> {
    clip.text_keys.iter().filter(move |(t, _)| *t > from && *t <= to).filter_map(|(_, s)| sound_key(s))
}

/// The pages a stick pushed up (more than 0) or down asks for this frame.
fn paged(stick: f32, wait: &mut f32, dt: f32) -> i32 {
    if stick.abs() < STICK {
        *wait = 0.0;
        return 0;
    }
    *wait -= dt;
    if *wait > 0.0 {
        return 0;
    }
    *wait = STICK_REPEAT;
    if stick > 0.0 { 1 } else { -1 }
}

/// An unlit picture in place of a shape's own look.
pub(super) fn picture_only(m: &mut NifMaterial, picture: Option<Handle<Image>>) {
    m.base.base_color = Color::WHITE;
    m.base.base_color_texture = picture;
    m.base.emissive = LinearRgba::BLACK;
    m.base.emissive_texture = None;
    m.base.normal_map_texture = None;
    m.base.unlit = true;
    nvf_assets::authored::clear_for_unlit_copy(m);
}

/// The terminal's picture, lit by itself, on the monitor's glass.
pub(super) fn terminal_picture(m: &mut NifMaterial, picture: &Handle<Image>) {
    picture_only(m, Some(picture.clone()));
    m.base.alpha_mode = AlphaMode::Opaque;
    m.base.uv_transform = bevy::math::Affine2::from_scale(TEXTURE_UNITS / TARGET.as_vec2());
}

/// The monitor's shapes with `picture` on its glass, and its lamps, under `upright` (the
/// model's own space below it).
fn monitor_shapes(commands: &mut Commands, models: &mut ModelCtx, monitor: &nvf_assets::PreparedModel, picture: &Handle<Image>, upright: Entity) {
    for s in &monitor.shapes {
        let name = s.name.as_deref().unwrap_or("");
        let material = over_the_world(&mut models.materials, &s.material, |m| {
            if crate::terminal_view::is_glass(name) {
                terminal_picture(m, picture);
            } else if name.eq_ignore_ascii_case("glare:0") {
                *m = crate::pipboy_arm::glare_material(m);
                m.base.base_color = Color::linear_rgb(GLARE_LINEAR_SCALE.x, GLARE_LINEAR_SCALE.y, GLARE_LINEAR_SCALE.z);
            }
        });
        let place = Transform::from_matrix(Mat4::from(monitor.root * s.transform));
        commands.spawn((Name::new(format!("Terminal monitor {name}")), Mesh3d(s.mesh.clone()), MeshMaterial3d(material), place, eyes_only(), ChildOf(upright)));
    }
    for (at, brightness) in LAMPS {
        super::room_scene::lamp(commands, upright, at, brightness, LAMP_REACH);
    }
}

/// The monitor with `picture` on its glass under a holder in Bevy's axes (a terminal without a
/// glass of its own, vr/terminal_room.rs).
pub(super) fn spawn_monitor(commands: &mut Commands, models: &mut ModelCtx, monitor: &nvf_assets::PreparedModel, picture: &Handle<Image>, holder: Entity) {
    let node = commands.spawn((Transform::from_matrix(Mat4::from(upright())), Visibility::Inherited, ChildOf(holder))).id();
    monitor_shapes(commands, models, monitor, picture, node);
}

/// The sheet over the keys (or the light on it): a quad between texels of the terminal's
/// texture, in the keyboard node's frame.
fn plate_quad([l, t, r, b]: keyboard::Texels, lift: f32) -> Mesh {
    let corners = [(l, t), (r, t), (r, b), (l, b)];
    let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, corners.map(|(u, v)| keyboard::plate_point(u, v, lift).to_array()).to_vec());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![keyboard::out_of_keys().to_array(); 4]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]);
    // Counter-clockwise from above.
    mesh.insert_indices(bevy::mesh::Indices::U32(vec![0, 2, 1, 0, 3, 2]));
    mesh
}

/// Read the models and the font and put the terminal together, hidden. What is missing.
fn make(commands: &mut Commands, models: &mut ModelCtx) -> Result<Made, &'static str> {
    let monitor = models.model_with_cpu(MONITOR_MODEL).ok_or("the monitor's model")?;
    let bounds = monitor.bounds.ok_or("the monitor's extent")?;
    let glass = |s: &nvf_assets::model::PreparedShape| s.name.as_deref().is_some_and(crate::terminal_view::is_glass);
    if !monitor.shapes.iter().any(glass) {
        return Err("the monitor's glass");
    }
    let model = models.model_with_cpu(KEYBOARD_MODEL).ok_or("the keyboard's model")?;
    let rig = model.rig.as_ref().ok_or("the keyboard's moving parts")?;
    let (screen_node, keyboard_node) = node_index(rig, SCREEN_NODE).zip(node_index(rig, KEYBOARD_NODE)).ok_or("the keyboard's nodes")?;
    let plate = node_index(rig, PLATE_SHAPE).and_then(|n| rig.shapes.iter().find(|s| s.node == n)).ok_or("the keyboard's plate")?;
    if rig.group("Open").is_none() || rig.group("Close").is_none() {
        return Err("the keyboard's Open and Close");
    }
    let (font, size, coverage) = screen::glyph_coverage(&models.data).ok_or("the terminal's font")?;
    let ink = Ink { font, size, coverage };
    let bc = models.formats.as_deref().is_some_and(|f| f.0.contains(bevy::image::CompressedImageFormats::BC));
    let faces = screen::load_faces(Some(&models.data), &mut models.images, bc);

    // The picture on the glass and its camera (nvf_play terminal.rs `setup_image`).
    let extent = Extent3d { width: TARGET.x, height: TARGET.y, ..default() };
    let [r, g, b, _] = screen::screen_color().to_srgba().to_u8_array();
    let mut picture = Image::new_fill(extent, TextureDimension::D2, &[b, g, r, 255], TextureFormat::Bgra8UnormSrgb, RenderAssetUsages::default());
    picture.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    let picture = models.images.add(picture);
    let camera = commands
        .spawn((
            Name::new("Console terminal screen camera"),
            Camera2d,
            Camera { order: -2, is_active: false, clear_color: ClearColorConfig::Custom(screen::screen_color()), ..default() },
            RenderTarget::Image(ImageRenderTarget::from(picture.clone())),
        ))
        .id();

    let holder = commands.spawn((Name::new("Console terminal"), Transform::default(), Visibility::Hidden)).id();
    let upright_node = commands.spawn((Transform::from_matrix(Mat4::from(upright())), Visibility::Inherited, ChildOf(holder))).id();
    monitor_shapes(commands, models, &monitor, &picture, upright_node);

    // The keyboard, hung on it.
    let root = keyboard_root(model_space(rig, None, 0.0)[screen_node]);
    let (rig_root, drawn, _, nodes) = rig.spawn_indexed(commands, upright_node, Transform::from_matrix(Mat4::from(root)), KEYBOARD_MODEL, 0.0, None);
    // The materials' own animation is the scrolling texts', which are not shown.
    commands.entity(rig_root).remove::<nvf_assets::material_anim::RigMaterials>();
    for (s, e) in rig.shapes.iter().zip(&drawn) {
        let material = over_the_world(&mut models.materials, &s.material, |_| {});
        commands.entity(*e).insert((MeshMaterial3d(material), eyes_only()));
    }
    for name in HIDDEN {
        if let Some(i) = node_index(rig, name) {
            commands.entity(nodes[i]).insert(Visibility::Hidden);
        }
    }
    let levels = keyboard::paint(&View::default(), &ink);
    let image = |models: &mut ModelCtx, side: UVec2, mips: u32, px: Vec<u8>| {
        let mut image = nvf_assets::texture::checked_image(side.x, side.y, mips, TextureFormat::Rgba8UnormSrgb, px).map_err(|e| warn!("VR: console keyboard: {e}")).ok()?;
        image.asset_usage = RenderAssetUsages::default();
        image.sampler = bevy::image::ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor { anisotropy_clamp: 4, ..bevy::image::ImageSamplerDescriptor::linear() });
        Some(models.images.add(image))
    };
    let sheet = image(models, keyboard::SHEET, keyboard::SHEET_MIPS, levels).ok_or("the keys' picture")?;
    let glow = image(models, UVec2::splat(keyboard::LIGHT_SIDE), 1, keyboard::paint_light()).ok_or("the Shift light's picture")?;
    let names = over_the_world(&mut models.materials, &plate.material, |m| {
        m.base.base_color_texture = Some(sheet.clone());
        m.base.normal_map_texture = None;
        m.base.emissive_texture = None;
        m.base.emissive = LinearRgba::BLACK;
        m.base.alpha_mode = AlphaMode::Blend;
        nvf_assets::authored::clear_for_unlit_copy(m);
    });
    let glow = over_the_world(&mut models.materials, &plate.material, |m| {
        picture_only(m, Some(glow));
        m.base.alpha_mode = AlphaMode::Blend;
    });
    let quad = models.meshes.add(plate_quad(keyboard::KEY_TOPS, SHEET_LIFT));
    commands.spawn((Name::new("Console key names"), Mesh3d(quad), MeshMaterial3d(names), Transform::default(), eyes_only(), ChildOf(nodes[keyboard_node])));
    let (c, reach) = (keyboard::LIGHT, keyboard::LIGHT_RADIUS * keyboard::GLOW);
    let quad = models.meshes.add(plate_quad([c.x - reach, c.y - reach, c.x + reach, c.y + reach], LIGHT_LIFT));
    let light = commands.spawn((Name::new("Console Shift light"), Mesh3d(quad), MeshMaterial3d(glow), Transform::default(), Visibility::Hidden, eyes_only(), ChildOf(nodes[keyboard_node]))).id();
    info!("VR: the console's terminal is made: a monitor of {} shapes, a keyboard of {}", monitor.shapes.len(), rig.shapes.len());
    let model = model.clone();
    Ok(Made { holder, camera, faces, ink, bounds, model, keyboard: root, nodes, sheet, light })
}

/// The terminal while the console is open: shown, typed on and drawn. After the console's own
/// systems, whose keys it writes for their next frame.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn console_terminal(
    mut commands: Commands,
    mut terminal: ResMut<ConsoleTerminal>,
    console: Option<ResMut<Console>>,
    (state, vr, time): (Res<VrState>, Res<VrInput>, Res<Time<Real>>),
    mut models: ModelCtx,
    window: Query<Entity, With<PrimaryWindow>>,
    (mut typed, mut sounds, sfx): (MessageWriter<KeyboardInput>, MessageWriter<PlaySound>, Option<Res<Sfx>>),
    mut cameras: Query<&mut Camera>,
    mut transforms: Query<&mut Transform>,
    mut shown: Query<&mut Visibility, Without<ConsoleCursor>>,
    mut cursors: Query<&mut Visibility, With<ConsoleCursor>>,
    pages: Query<Entity, With<ConsolePageRoot>>,
) {
    let Some(mut console) = console else { return };
    let t = &mut *terminal;
    let dt = time.delta_secs().min(0.1);
    let open = console.open && state.tracking && !t.failed;
    t.beams = [None; 2];

    if open && !t.shows() {
        if t.made.is_none() {
            match make(&mut commands, &mut models) {
                Ok(m) => t.made = Some(m),
                Err(what) => {
                    warn!("VR: {what} could not be read: the console stays on the panel with its flat keyboard");
                    t.failed = true;
                    return;
                }
            }
        }
        t.anchor = ahead_of(&state.head);
        t.phase = Phase::Opening(0.0);
        t.view = View::default();
        (t.blink, t.pressed_for, t.page, t.painted) = (0.0, 0.0, None, None);
        // A trigger still held from the menu types nothing.
        t.held = [true; 2];
        info!("VR: the console is on a terminal in front of you, its keyboard unfolds");
    } else if !open && t.shows() {
        t.phase = Phase::Closing(0.0);
        info!("VR: the console's keyboard folds away");
    }
    if console.on_terminal != t.shows() {
        console.on_terminal = t.shows();
    }
    let ConsoleTerminal { phase, made: Some(made), .. } = t else { return };

    // The keyboard's sequences.
    let (clip, at) = {
        let mut play = |name: &str, was: f32| {
            let clip = made.clip(name).expect("made with both");
            let now = was + dt;
            // The first frame plays the keys at the start.
            let from = if was == 0.0 { -1.0 } else { clip.start + was };
            for id in sounds_between(clip, from, clip.start + now) {
                match sfx.as_ref().and_then(|s| s.sound_by_edid(id)) {
                    Some(sound) => {
                        sounds.write(PlaySound { sound, at: None });
                    }
                    None => warn!("VR: the terminal keyboard's sound {id} is not in the game's data"),
                }
            }
            (now, clip.start + now >= clip.stop)
        };
        *phase = match *phase {
            Phase::Opening(was) => match play("Open", was) {
                (_, true) => Phase::Open,
                (now, false) => Phase::Opening(now),
            },
            Phase::Closing(was) => match play("Close", was) {
                (_, true) => Phase::Away,
                (now, false) => Phase::Closing(now),
            },
            p => p,
        };
        let (name, at) = match *phase {
            Phase::Opening(s) => ("Open", s),
            Phase::Open => ("Open", f32::INFINITY),
            Phase::Closing(s) => ("Close", s),
            Phase::Away => ("Close", f32::INFINITY),
        };
        let clip = made.clip(name).expect("made with both");
        (clip, (clip.start + at).min(clip.stop))
    };
    let away = *phase == Phase::Away;
    if let Ok(mut v) = shown.get_mut(made.holder) {
        v.set_if_neq(if away { Visibility::Hidden } else { Visibility::Inherited });
    }
    if let Ok(mut c) = cameras.get_mut(made.camera) {
        if c.is_active == away {
            c.is_active = !away;
        }
    }
    if away {
        for e in &pages {
            commands.entity(e).despawn();
        }
        t.page = None;
        return;
    }
    let rig = made.rig();
    for (i, e) in made.nodes.iter().enumerate().skip(1) {
        if let Ok(mut tr) = transforms.get_mut(*e) {
            tr.set_if_neq(sampled(rig, Some(clip), i, at));
        }
    }

    // The lasers, on the unfolded keyboard, on the monitor, or past them.
    let model = model_in_stage(&t.anchor);
    let keys = node_index(rig, KEYBOARD_NODE).map(|n| model * made.keyboard * model_space(rig, Some(clip), at)[n]);
    let ready = *phase == Phase::Open;
    if let Some(k) = keys {
        let (x, y) = (k.transform_vector3(keyboard::plate_point(1.0, 0.0, 0.0) - keyboard::plate_point(0.0, 0.0, 0.0)), k.transform_vector3(keyboard::plate_point(0.0, 0.0, 0.0) - keyboard::plate_point(0.0, 1.0, 0.0)));
        let (x, y) = (x.normalize_or(Vec3::X), y.normalize_or(Vec3::Y));
        t.plate = Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y))).normalize();
    }
    t.view.lit = [None; 2];
    let triggers = [vr.trigger_l, vr.trigger_r];
    for (i, hand) in [vr.hand_l, vr.hand_r].into_iter().enumerate() {
        let now = if t.held[i] { triggers[i] > RELEASE } else { triggers[i] > PRESS };
        let fresh = now && !t.held[i];
        t.held[i] = now;
        let Some(h) = hand.filter(|_| console.open) else { continue };
        let (origin, dir) = (h.translation, h.rotation * Vec3::NEG_Z);
        // The same lengths along the ray in either frame.
        let on_keys = keys.filter(|_| ready).and_then(|k| {
            let into = k.inverse();
            keyboard::plate_hit(into.transform_point3(origin), into.transform_vector3(dir))
        });
        let into = model.inverse();
        let on_monitor = box_hit(into.transform_point3(origin), into.transform_vector3(dir), made.bounds);
        t.beams[i] = Some((origin, dir, on_keys.map(|k| k.1).or(on_monitor)));
        if let Some((at, _)) = on_keys {
            let key = keyboard::key_at(at);
            t.view.lit[i] = key;
            if let (true, Some(key), Ok(window)) = (fresh, key, window.single()) {
                super::haptics::pulse(if i == 1 { super::haptics::RIGHT } else { super::haptics::LEFT }, 0.15, 15);
                if let Some(what) = t.view.press(key) {
                    debug!("VR: console key {what:?}");
                    typed.write_batch(keyboard::messages(what, window));
                }
                (t.pressed_for, t.blink) = (PRESS_SECONDS, 0.0);
            }
        } else if fresh && ready && on_monitor.is_none() {
            // Past the terminal: what the laser points at in the world is selected.
            let ray = state.to_world(&Transform { translation: origin, rotation: h.rotation, scale: Vec3::ONE });
            console.pick_ray = Some((ray.translation, ray.rotation * Vec3::NEG_Z));
        }
    }
    let pages_asked = if console.open { paged(vr.turn_stick.y, &mut t.stick_wait, dt) } else { 0 };
    if let (true, Ok(window)) = (pages_asked != 0, window.single()) {
        let page = if pages_asked > 0 { keyboard::Edit::PageUp } else { keyboard::Edit::PageDown };
        typed.write_batch(keyboard::messages(Typed::Edit(page), window));
    }
    t.pressed_for -= dt;
    if t.pressed_for <= 0.0 {
        t.view.pressed = None;
    }

    // The keyboard's picture and its light.
    if t.painted != Some(t.view) {
        if let Some(mut image) = models.images.get_mut(&made.sheet) {
            image.data = Some(keyboard::paint(&t.view, &made.ink));
        }
        if let Ok(mut v) = shown.get_mut(made.light) {
            v.set_if_neq(if t.view.shift || t.view.caps { Visibility::Inherited } else { Visibility::Hidden });
        }
        t.painted = Some(t.view);
    }

    // The glass. While the keyboard folds away it keeps what it showed.
    if console.open {
        let page = console.terminal_page();
        if t.page.as_ref() != Some(&page) {
            for e in &pages {
                commands.entity(e).despawn();
            }
            let _canvas = nvf_play::interface::original_units();
            console_page::spawn(&mut commands, made.camera, &made.faces, &page);
            t.page = Some(page);
            t.blink = 0.0;
        }
    }
    t.blink = (t.blink + dt) % (2.0 * BLINK_SECONDS);
    for mut v in &mut cursors {
        v.set_if_neq(if t.blink < BLINK_SECONDS { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// The terminal at its place in the world, once the head is placed for the frame.
pub fn place_terminal(terminal: Res<ConsoleTerminal>, state: Res<VrState>, mut transforms: Query<&mut Transform>) {
    let Some(made) = terminal.made.as_ref().filter(|_| terminal.phase != Phase::Away) else { return };
    if let Ok(mut t) = transforms.get_mut(made.holder) {
        let place = state.to_world(&terminal.anchor);
        t.set_if_neq(Transform { scale: Vec3::splat(UNITS_PER_METER / MODEL_UNITS_PER_METER), ..place });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboard_hangs_glass_on_glass_facing_the_player() {
        // The screen node anywhere in its model: its glass lands on the console's.
        let screen = Affine3A::from_rotation_translation(Quat::from_rotation_y(0.1745), Vec3::new(16.55, 1.72, -4.67));
        let root = keyboard_root(screen);
        let glass = (root * screen).transform_point3(WORLD_GLASS.0);
        assert!(glass.abs_diff_eq(CONSOLE_GLASS.0, 1e-3), "{glass}");
        // Its front, +X, is the console's, −Y; up stays up, and the glasses are as wide.
        let front = (root * screen).transform_vector3(Vec3::X * WORLD_GLASS.1);
        assert!(front.abs_diff_eq(Vec3::NEG_Y * CONSOLE_GLASS.1, 1e-3), "{front}");
        assert!((root * screen).transform_vector3(Vec3::Z).z > 0.0);
    }

    #[test]
    fn the_monitor_stands_level_ahead_of_the_head_facing_it() {
        let head = Transform::from_xyz(0.2, 1.6, 0.1).with_rotation(Quat::from_euler(EulerRot::YXZ, 0.7, -0.6, 0.2));
        let a = ahead_of(&head);
        assert!((a.translation.y - 1.6).abs() < 1e-5 && (a.translation.distance(head.translation) - AHEAD).abs() < 1e-5);
        // The model's front is −Y; its up +Z.
        let m = model_in_stage(&a);
        let front = m.transform_vector3(Vec3::NEG_Y).normalize();
        assert!(front.dot((head.translation - a.translation).normalize()) > 0.999);
        assert!(m.transform_vector3(Vec3::Z).normalize().abs_diff_eq(Vec3::Y, 1e-5));
        assert!((m.transform_vector3(Vec3::X * 10.29).length() - 0.62).abs() < 1e-3);
    }

    #[test]
    fn a_ray_meets_the_box_it_points_at() {
        let b = (Vec3::new(-1.0, 4.0, -1.0), Vec3::new(1.0, 5.0, 1.0));
        assert_eq!(box_hit(Vec3::ZERO, Vec3::Y, b), Some(4.0));
        assert_eq!(box_hit(Vec3::ZERO, Vec3::NEG_Y, b), None);
        assert_eq!(box_hit(Vec3::new(3.0, 0.0, 0.0), Vec3::Y, b), None);
    }

    #[test]
    fn the_sequences_sounds_are_read_from_their_keys() {
        assert_eq!(sound_key("sound: OBJComputerTerminalForward"), Some("OBJComputerTerminalForward"));
        assert_eq!(sound_key("start"), None);
        assert_eq!(sound_key("Sound:"), None);
    }

    #[test]
    fn a_held_stick_pages_again_and_again() {
        let mut wait = 0.0;
        assert_eq!(paged(0.9, &mut wait, 0.01), 1);
        assert_eq!(paged(0.9, &mut wait, 0.01), 0);
        assert_eq!(paged(0.9, &mut wait, 0.15), 1);
        assert_eq!(paged(0.1, &mut wait, 0.01), 0);
        assert_eq!(paged(-0.9, &mut wait, 0.01), -1, "at once after letting go");
    }
}
