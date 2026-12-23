//! The blood on the screen, before the eyes: the game draws it over the picture, and the
//! interface's picture is a panel a room's width away [owner 2026-12-22]. Here each splat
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
