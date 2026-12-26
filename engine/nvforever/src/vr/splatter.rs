//! The blood on the screen, before the eyes: the game draws it over the picture, and the
//! interface's picture is a panel a room's width away [the fork owner 2026-12-22]. Here each splat
//! is a small square fixed to the head, on a screen half a metre ahead [design], drawn by
//! the eye cameras ([`super::stereo::HUD_LAYER`]).

use bevy::camera::visibility::RenderLayers;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use nvf_play::screen_splatter::SplatterInWorld;

use super::{VrState, UNITS_PER_METER};

/// How far ahead of the head the splats' screen is, and its side (metres): 50° each way.
const AHEAD: f32 = 0.5;
const SIDE: f32 = 1.2;

#[derive(Component)]
pub struct VrSplat;

#[derive(Default)]
pub struct Pool {
    squares: Vec<(Entity, Handle<StandardMaterial>)>,
    mesh: Handle<Mesh>,
    said: bool,
}

pub fn place_splats(
    state: Res<VrState>,
    splats: Option<Res<SplatterInWorld>>,
    mut commands: Commands,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    mut squares: Query<(&mut Transform, &mut Visibility), With<VrSplat>>,
    mut pool: Local<Pool>,
) {
    let sprites = splats.as_ref().map_or(&[][..], |s| &s.sprites[..]);
    let shown = if state.tracking { sprites.len() } else { 0 };
    if shown > pool.squares.len() {
        if pool.squares.is_empty() {
            pool.mesh = meshes.add(Rectangle::new(1.0, 1.0));
        }
        for i in pool.squares.len()..shown {
            // Later splats over earlier ones.
            let material = materials.add(StandardMaterial { unlit: true, fog_enabled: false, alpha_mode: AlphaMode::Blend, depth_bias: i as f32, cull_mode: None, ..default() });
            let e = commands
                .spawn((Name::new("VR blood splat"), VrSplat, Mesh3d(pool.mesh.clone()), MeshMaterial3d(material.clone()), Transform::default(), Visibility::Hidden, RenderLayers::layer(super::stereo::HUD_LAYER), NotShadowCaster))
                .id();
            pool.squares.push((e, material));
        }
    }
    if shown > 0 && !pool.said {
        pool.said = true;
        info!("VR: blood on the screen is drawn before the eyes");
    }
    let head = state.to_world(&state.head);
    for (i, (e, material)) in pool.squares.iter().enumerate() {
        let Ok((mut t, mut v)) = squares.get_mut(*e) else { continue };
        let Some(s) = sprites.get(i).filter(|_| i < shown) else {
            v.set_if_neq(Visibility::Hidden);
            continue;
        };
        // A hair apart, so that they sort the same way every frame.
        let at = Vec3::new((s.center.x - 0.5) * SIDE, (0.5 - s.center.y) * SIDE, -AHEAD + i as f32 * 1e-6) * UNITS_PER_METER;
        *t = Transform { translation: head.translation + head.rotation * at, rotation: head.rotation, scale: Vec3::splat(s.size * SIDE * UNITS_PER_METER) };
        v.set_if_neq(Visibility::Visible);
        let colour = Color::srgba(1.0, 1.0, 1.0, s.alpha);
        if materials.get(material).is_some_and(|m| m.base_color != colour || m.base_color_texture.as_ref() != Some(&s.image)) {
            if let Some(mut m) = materials.get_mut(material) {
                m.base_color = colour;
                m.base_color_texture = Some(s.image.clone());
            }
        }
    }
}

#[derive(Component)]
pub struct VrFade;

/// How far ahead the fade is, metres: past the near plane, inside arm's reach.
const FADE_AHEAD: f32 = 0.1;

/// The game's fades to black over the whole view, as Reborn fills each eye with its faders
/// [observed: the fork owner's FNVVR fork, src/d3d9/vr/vr_fader_overlay.h]: on the interface's
/// panel alone the world stayed visible around it.
pub fn place_fade(
    (state, table): (Res<VrState>, Res<super::caravan_table::RoomTable>),
    fades: Query<(&BackgroundColor, &InheritedVisibility), With<nvf_play::fade::ViewFade>>,
    mut commands: Commands,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    mut squares: Query<(&mut Transform, &mut Visibility), With<VrFade>>,
    mut quad: Local<Option<(Entity, Handle<StandardMaterial>)>>,
) {
    let alpha = fades.iter().filter(|(_, v)| v.get()).map(|(c, _)| c.0.alpha()).fold(table.fade, f32::max);
    let alpha = if state.tracking { alpha } else { 0.0 };
    let Some((e, material)) = quad.as_ref() else {
        if alpha > 0.0 {
            let material = materials.add(StandardMaterial { base_color: Color::BLACK.with_alpha(alpha), unlit: true, fog_enabled: false, alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() });
            let mesh = meshes.add(Rectangle::new(1.0, 1.0));
            let e = commands
                .spawn((Name::new("VR fade"), VrFade, Mesh3d(mesh), MeshMaterial3d(material.clone()), Transform::default(), Visibility::Hidden, RenderLayers::layer(super::stereo::HUD_LAYER), NotShadowCaster))
                .id();
            *quad = Some((e, material));
        }
        return;
    };
    let Ok((mut t, mut v)) = squares.get_mut(*e) else { return };
    if alpha <= 0.0 {
        v.set_if_neq(Visibility::Hidden);
        return;
    }
    let head = state.to_world(&state.head);
    let at = Vec3::new(0.0, 0.0, -FADE_AHEAD) * UNITS_PER_METER;
    // 1.2 m square at 10 cm: past every headset's view.
    *t = Transform { translation: head.translation + head.rotation * at, rotation: head.rotation, scale: Vec3::splat(1.2 * UNITS_PER_METER) };
    v.set_if_neq(Visibility::Visible);
    let colour = Color::BLACK.with_alpha(alpha);
    if materials.get(material).is_some_and(|m| m.base_color != colour) {
        if let Some(mut m) = materials.get_mut(material) {
            m.base_color = colour;
        }
    }
}
