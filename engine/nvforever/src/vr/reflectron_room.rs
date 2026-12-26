//! The Reflectron in the room, as in FNVVR Reborn [observed: the fork owner's FNVVR fork, its
//! changelog, "The Reflectron leaves the flat panel: the projector where you shape your face
//! stands in 3D in front of you, your face on its screen, and its buttons and lists are clicked
//! with the lasers. The barber's and the surgeon's work the same way"; vr_minigames.cpp
//! `placeRenderedMenu`, `ReflectronDistance`]:
//!
//! - While the character creator is open (nvf_play `creator`; the opening's, the barber's, the
//!   surgeon's) the game's own projector (`terminals\nv_reflectron_ui.nif`) stands 0.75 m
//!   before the player, who stays where they stand and sees the room round it.
//! - Its left glass shows the player's face: the creator's camera (`control::Portrait`) with a
//!   picture of its own, the face in its middle, in the creator's studio (creator_view.rs), so
//!   nobody of the room is hidden for it.
//! - The creator's list lies on its right glass: the part of the interface's panel it takes is
//!   shown there as the panel's layer (vr/stereo.rs `place_panel`), sharp, and the lasers click
//!   it there; the picture left of it is under the laser on the left glass, where a drag turns
//!   the face as the mouse does.
//! - The projector's four buttons open the creator's pages.
//!
//! [design] Reborn makes the game's view of it 0.8 m wide, which leaves the list 29 cm high.
//! NVForever's creator has more rows and smaller words than the game's, so it stands larger:
//! the list is 40 cm high.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ImageRenderTarget, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use nvf_assets::model::ModelCtx;
use nvf_play::control::{BodyView, PlayerControl};
use nvf_play::creator::CreatorMenu;
use nvf_play::creator::model::{SHIFT, Tab};
use nvf_play::space;

use super::room_menu::{RoomMenu, RoomThing, Stands, Thing};
use super::room_scene::{RoomAnchor, RoomScene, dress, eyes_only, lamp, over_the_world};
use crate::pipboy_arm::Posed;

const MODEL: &str = "meshes\\terminals\\nv_reflectron_ui.nif";
/// The glasses, one shape [observed: its vertices]: the left one's right edge and the right
/// one's left edge lie at 1.4 and 3.5 across.
const GLASS: &str = "Screen:0";
const BETWEEN: f32 = 2.45;
/// The right glass: its middle and size (the model's space, game units), a little before its
/// bulge [observed: its vertices, x 3.47 to 11.28, z -7.75 to 5.09 about (0.11, -2.05, 1.12)].
const LIST_AT: Vec3 = Vec3::new(7.49, -3.3, -0.21);
const LIST_SIZE: Vec2 = Vec2::new(7.8, 12.84);
/// How much of it the list takes.
const LIST_FILL: f32 = 0.97;
/// The left glass's size and how far its middle is from the shape's origin (across, up), in the
/// glass's own space.
const FACE_SIZE: Vec2 = Vec2::new(12.8, 16.24);
const FACE_AT: Vec2 = Vec2::new(-4.98, 0.0);
/// Ahead of the eyes (metres), and its units to a metre.
const AHEAD: f32 = 0.75;
const UNITS: f32 = 31.0;
/// What stands straight ahead: between the glasses.
const TARGET: Vec3 = Vec3::new(1.2, -3.0, 0.4);
/// The picture on the left glass, and the creator's camera's field of view up and down: the
/// flat view's [design].
const PX: (u32, u32) = (1010, 1280);
const FOV: f32 = 1.04;
/// Lamps over it (the model's space), so its case shows in a dark room.
const LAMPS: [(Vec3, f32); 2] = [(Vec3::new(-14.0, -26.0, 22.0), 0.8), (Vec3::new(20.0, -24.0, 10.0), 0.45)];
const LAMP_REACH: f32 = 160.0;
/// The buttons under the left glass, and the page each opens [design: the game's own pages are
/// sex, race, face and hair; its fourth button's shape is `BodyBtn`].
const BUTTONS: [(&str, Tab); 4] = [("SexBtn:0", Tab::Basics), ("RaceBtn:0", Tab::Skin), ("FaceBtn:0", Tab::Face), ("BodyBtn:0", Tab::Hair)];

static STANDS: AtomicBool = AtomicBool::new(false);

/// Whether the creator is shown on the projector in this run: in VR, unless its model could not
/// be read.
pub fn stands() -> bool {
    STANDS.load(Ordering::Relaxed)
}

pub fn set_stands(on: bool) {
    STANDS.store(on, Ordering::Relaxed);
    nvf_play::creator::set_in_room(on);
}

/// The projector while it stands.
#[derive(Resource, Default)]
pub struct Reflectron {
    holder: Option<Entity>,
    camera: Option<Entity>,
    image: Option<Handle<Image>>,
    /// The part of the interface's image the list takes (pixels of the window's layout).
    list: Option<Rect>,
}

impl Reflectron {
    /// The eyes see it: the player's own body is not drawn for them meanwhile.
    pub fn up(&self) -> bool {
        self.holder.is_some()
    }

    /// Where the list's part of the interface's panel lies (stage, metres): the whole panel's
    /// place and size for the lasers, and the part shown (its place, size and pixels).
    pub fn plate(&self, anchors: &Query<(&RoomScene, &RoomAnchor)>, image: UVec2) -> Option<((Transform, Vec2), (Transform, Vec2, [i32; 4]))> {
        let (scene, anchor) = anchors.get(self.holder?).ok()?;
        let list = self.list?;
        Some(plate(scene, &anchor.0, list, image))
    }
}

/// See [`Reflectron::plate`].
fn plate(scene: &RoomScene, anchor: &Transform, list: Rect, image: UVec2) -> ((Transform, Vec2), (Transform, Vec2, [i32; 4])) {
    let whole = image.as_vec2();
    let glass = LIST_SIZE * LIST_FILL / scene.units_per_meter;
    let k = (glass / list.size()).min_element();
    let middle = anchor.translation + anchor.rotation * ((space::to_bevy(LIST_AT.to_array()) - scene.target) / scene.units_per_meter);
    let place = |at: Vec2| {
        // Pixels right and down of the list's middle.
        let d = (at - list.center()) * k;
        Transform::from_translation(middle + anchor.rotation * Vec3::new(d.x, -d.y, 0.0)).with_rotation(anchor.rotation)
    };
    let crop = Rect { min: list.min.floor().max(Vec2::ZERO), max: list.max.ceil().min(whole) };
    let px = [crop.min.x as i32, crop.min.y as i32, crop.width() as i32, crop.height() as i32];
    ((place(whole / 2.0), whole * k), (place(crop.center()), crop.size() * k, px))
}

/// One of the two glasses cut from their shape, its picture over all of it.
fn glass(mesh: &Mesh, left: bool) -> Option<Mesh> {
    let Some(VertexAttributeValues::Float32x3(points)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { return None };
    let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { return None };
    let corners: Vec<usize> = mesh.indices()?.iter().collect();
    let on = |i: usize| (points[i][0] < BETWEEN) == left;
    let kept: Vec<u32> = corners.as_chunks::<3>().0.iter().filter(|t| t.iter().all(|&i| on(i))).flatten().map(|&i| i as u32).collect();
    if kept.is_empty() {
        return None;
    }
    let uvs: Vec<[f32; 2]> = points.iter().map(|p| [(p[0] - FACE_AT.x) / FACE_SIZE.x + 0.5, 0.5 - (p[2] - FACE_AT.y) / FACE_SIZE.y]).collect();
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, points.clone());
    out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals.clone());
    out.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    out.insert_indices(Indices::U32(kept));
    Some(out)
}

/// The projector put up as the creator opens and away as it closes, and the camera of its left
/// glass at the creator's place. Before the frame's cameras are read (vr/stereo.rs).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn reflectron(
    mut commands: Commands,
    mut made: ResMut<Reflectron>,
    mut menu: Option<ResMut<CreatorMenu>>,
    (control, player, body): (Option<Res<PlayerControl>>, Option<Res<nvf_play::player::Player>>, Option<Res<BodyView>>),
    mut models: ModelCtx,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut room: ResMut<RoomMenu>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut cameras: Query<&mut Transform, With<PortraitCamera>>,
) {
    let open = stands() && menu.as_ref().is_some_and(|m| m.is_open());
    if !open {
        if made.up() {
            for e in [made.holder.take(), made.camera.take()].into_iter().flatten() {
                commands.entity(e).despawn();
            }
            made.list = None;
            room.remove(|t| matches!(t, Thing::ReflectronButton(_)));
            info!("VR: the Reflectron is put away");
        }
        return;
    }
    let Some(menu) = menu.as_deref_mut() else { return };
    let portrait = control.as_deref().and_then(|c| c.portrait).zip(player.as_deref()).map(|(p, player)| {
        let eye = body.as_deref().and_then(BodyView::portrait_eye).unwrap_or_else(|| player.eye());
        // The face in the picture's middle: the flat view keeps it left of the panel.
        let p = nvf_play::control::Portrait { shift: p.shift - SHIFT * p.distance, ..p };
        let (at, heading, pitch) = p.spot(eye, player.heading);
        Transform::from_translation(space::to_bevy(at)).with_rotation(space::look_rotation(heading, pitch))
    });
    if !made.up() {
        let Some(model) = models.model_with_cpu(MODEL) else {
            warn!("VR: {MODEL} not loaded: the character creator is seen as without VR");
            set_stands(false);
            return;
        };
        let image = made
            .image
            .get_or_insert_with(|| {
                let mut image = Image::new_uninit(Extent3d { width: PX.0, height: PX.1, depth_or_array_layers: 1 }, TextureDimension::D2, TextureFormat::Rgba16Float, bevy::asset::RenderAssetUsages::default());
                image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
                models.images.add(image)
            })
            .clone();
        let scene = RoomScene { target: space::to_bevy(TARGET.to_array()), ahead: AHEAD, drop: 0.06, units_per_meter: UNITS };
        let holder = commands.spawn((Name::new("Reflectron in the room"), scene, Visibility::Hidden)).id();
        let upright = Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        let node = commands.spawn((Transform::from_matrix(Mat4::from(upright)), Visibility::Inherited, ChildOf(holder))).id();
        let mut shapes = 0;
        for s in &model.shapes {
            let name = s.name.as_deref().unwrap_or("");
            // The buttons' lights and the glare are the game's own menu's to show.
            if name.contains("Glow") || name.eq_ignore_ascii_case("Object03:1") {
                continue;
            }
            let at = model.root * s.transform;
            let place = Transform::from_matrix(Mat4::from(at));
            if name.eq_ignore_ascii_case(GLASS) {
                for (left, picture) in [(true, Some(image.clone())), (false, None)] {
                    let Some(mesh) = s.cpu.as_deref().and_then(|m| glass(m, left)) else { continue };
                    let material = over_the_world(&mut models.materials, &s.material, |m| {
                        super::console_terminal::picture_only(m, picture.clone());
                        m.base.alpha_mode = AlphaMode::Opaque;
                        if picture.is_none() {
                            m.base.base_color = Color::linear_rgb(0.004, 0.003, 0.002);
                        }
                    });
                    commands.spawn((Name::new(if left { "Reflectron's face" } else { "Reflectron's list" }), Mesh3d(models.meshes.add(mesh)), MeshMaterial3d(material), place, eyes_only(), ChildOf(node)));
                }
                continue;
            }
            shapes += 1;
            let e = commands.spawn((Name::new(format!("Reflectron {name}")), Mesh3d(s.mesh.clone()), place, Visibility::Inherited, ChildOf(node))).id();
            dress(&mut commands, &mut models.materials, e, &s.material);
            if let Some(i) = BUTTONS.iter().position(|(n, _)| n.eq_ignore_ascii_case(name)) {
                if let Some(shape) = s.cpu.as_deref().and_then(|m| Posed::new(m, None, Mat4::IDENTITY)) {
                    let lying = Quat::from_mat3(&Mat3::from_cols(Vec3::X, Vec3::Z, Vec3::NEG_Y));
                    room.things.push(RoomThing::new(Thing::ReflectronButton(i as u8), Arc::new(shape), Stands::On(holder, upright * at), lying));
                }
            }
        }
        for (at, brightness) in LAMPS {
            lamp(&mut commands, node, at, brightness, LAMP_REACH);
        }
        let camera = commands
            .spawn((
                Name::new("Reflectron's camera"),
                PortraitCamera,
                Camera3d::default(),
                Camera { order: -4, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
                RenderTarget::Image(ImageRenderTarget::from(image)),
                bevy::camera::Hdr,
                (Tonemapping::Linear, Msaa::Sample4),
                Projection::Perspective(PerspectiveProjection { fov: FOV, near: 2.0, far: 4000.0, aspect_ratio: PX.0 as f32 / PX.1 as f32, ..default() }),
                bevy::core_pipeline::prepass::DepthPrepass,
                RenderLayers::from_layers(&[crate::sky::BODY_LAYER, crate::creator_view::STUDIO_LAYER]),
                (crate::imagespace::ImageSpaceGrade::default(), crate::imagespace::LensGrade),
                portrait.unwrap_or_default(),
            ))
            .id();
        (made.holder, made.camera) = (Some(holder), Some(camera));
        info!("VR: the Reflectron stands in the room ({shapes} shapes), your face on its glass");
    } else if let (Ok(mut t), Some(p)) = (cameras.single_mut(), portrait) {
        t.set_if_neq(p);
    }
    made.list = windows.single().ok().and_then(|w| menu.panel_rect(Vec2::new(w.width(), w.height())).map(|r| Rect { min: r.min * w.scale_factor(), max: r.max * w.scale_factor() }));
    if let Some((Thing::ReflectronButton(i), _)) = room.at {
        if mouse.just_pressed(MouseButton::Left) {
            if let Some((_, tab)) = BUTTONS.get(i as usize) {
                menu.ask_tab(*tab);
            }
        }
    }
}

/// The camera of the projector's left glass.
#[derive(Component)]
pub struct PortraitCamera;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_lies_on_the_right_glass_and_the_panel_round_it() {
        let scene = RoomScene { target: space::to_bevy(TARGET.to_array()), ahead: AHEAD, drop: 0.0, units_per_meter: UNITS };
        let anchor = Transform::from_xyz(0.2, 1.5, -0.8).with_rotation(Quat::from_rotation_y(0.7));
        let image = UVec2::new(1920, 1200);
        // 480 by 896 of the interface's 960 high units, 32 from the right and the top.
        let list = Rect::new(1920.0 - 640.0, 40.0, 1880.0, 1160.0);
        let ((whole, size), (part, shown, px)) = plate(&scene, &anchor, list, image);
        let glass = LIST_SIZE / UNITS;
        assert!(shown.x <= glass.x && shown.y <= glass.y && shown.y > glass.y * 0.9, "{shown} in {glass}");
        assert_eq!(px, [1280, 40, 600, 1120]);
        // The list's middle on the whole panel is where its part is shown.
        let at = Vec2::new((list.center().x / 1920.0 - 0.5) * size.x, (0.5 - list.center().y / 1200.0) * size.y);
        assert!((whole * at.extend(0.0)).abs_diff_eq(part.translation, 1e-4));
        // On the glass: right of the middle, before it.
        let local = anchor.rotation.inverse() * (part.translation - anchor.translation);
        assert!(local.x > 0.15 && local.x < 0.25 && local.z.abs() < 0.03, "{local}");
    }

    #[test]
    fn the_glasses_are_cut_apart() {
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
        let p = vec![[-11.38, 0.0, 8.12], [1.42, 0.0, 8.12], [1.42, 0.0, -8.12], [4.0, 0.0, 5.0], [11.0, 0.0, 5.0], [11.0, 0.0, -7.0]];
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, -1.0, 0.0]; 6]);
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
        m.insert_indices(Indices::U16(vec![0, 1, 2, 3, 4, 5]));
        let left = glass(&m, true).unwrap();
        assert_eq!(left.indices().unwrap().iter().collect::<Vec<_>>(), [0, 1, 2]);
        let Some(VertexAttributeValues::Float32x2(uv)) = left.attribute(Mesh::ATTRIBUTE_UV_0) else { panic!() };
        assert!(uv[0][0].abs() < 1e-3 && uv[0][1].abs() < 1e-3 && (uv[2][0] - 1.0).abs() < 1e-3 && (uv[2][1] - 1.0).abs() < 1e-3, "{uv:?}");
        assert_eq!(glass(&m, false).unwrap().indices().unwrap().iter().collect::<Vec<_>>(), [3, 4, 5]);
    }
}
