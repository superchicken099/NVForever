//! The power attack's charge ring beside the right hand, as FNVVR Reborn draws it [observed:
//! the user's FNVVR fork, src/d3d9/vr/vr_power_attack.h `VrChargeRingLayout`,
//! vr_power_attack.cpp `vrPaintChargeRing`, `vrComputeChargeRingPose`]: while the trigger is
//! held with a melee weapon or fists (vr/hands.rs, the charge), a ring 6 cm across floats
//! 3 cm above and 8 cm to the right of the right controller, facing the head. Its track is
//! the Pip-Boy's amber at 30 %; it fills clockwise from the top at 80 % as the charge builds
//! and turns solid once the swing will be a power attack.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::input::VrInput;
use super::VrState;

/// The ring beside the hand: along the controller's forward, up and right axes, metres.
pub const HAND_OFFSET: Vec3 = Vec3::new(0.0, 0.03, 0.08);
/// The ring's panel width, metres, and the ring's radii as shares of it.
pub const WIDTH: f32 = 0.06;
pub const OUTER: f32 = 0.46;
pub const INNER: f32 = 0.33;
/// Opacities of the track, of the filled part, and of the charged ring.
pub const TRACK_ALPHA: f32 = 0.30;
pub const FILL_ALPHA: f32 = 0.80;
pub const CHARGED_ALPHA: f32 = 1.00;
/// Segments of a full ring.
const SEGMENTS: usize = 48;

/// The ring's entities and the fill its mesh was last built for.
#[derive(Default)]
pub struct Ring {
    track: Option<Entity>,
    fill: Option<(Entity, Handle<Mesh>, Handle<StandardMaterial>)>,
    built: Option<(u32, bool)>,
    was_charged: bool,
}

/// A flat ring sector in the XY plane (facing +Z), from the top (+Y) clockwise as seen from
/// the front through `share` of a turn: `inner` and `outer` radii.
pub fn sector(inner: f32, outer: f32, share: f32) -> Mesh {
    let share = share.clamp(0.0, 1.0);
    let n = ((SEGMENTS as f32 * share).ceil() as usize).max(1);
    let mut positions = Vec::with_capacity(2 * (n + 1));
    for i in 0..=n {
        let a = std::f32::consts::TAU * share * i as f32 / n as f32;
        let d = Vec2::new(a.sin(), a.cos());
        positions.push([d.x * inner, d.y * inner, 0.0]);
        positions.push([d.x * outer, d.y * outer, 0.0]);
    }
    let mut indices = Vec::with_capacity(6 * n);
    for i in 0..n as u32 {
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        indices.extend_from_slice(&[a, c, b, b, c, d]);
    }
    let normals = vec![[0.0, 0.0, 1.0]; positions.len()];
    let uvs = vec![[0.0, 0.0]; positions.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_indices(Indices::U32(indices))
}

/// The ring's place (stage, metres) beside the right controller `hand`, facing `head`: its
/// front (+Z) towards the head, its up as near the world's up as that allows.
pub fn ring_pose(hand: &Transform, head: Vec3) -> Transform {
    let (right, up, forward) = (hand.rotation * Vec3::X, hand.rotation * Vec3::Y, hand.rotation * Vec3::NEG_Z);
    let at = hand.translation + forward * HAND_OFFSET.x + up * HAND_OFFSET.y + right * HAND_OFFSET.z;
    // `looking_at` turns -Z to the target: aim it away from the head so +Z faces it.
    let away = at + (at - head);
    let t = Transform::from_translation(at);
    if (away - at).length_squared() < 1e-8 {
        return t;
    }
    t.looking_at(away, Vec3::Y)
}

/// Draws the ring while a power attack charges (`VrHands::charge_fill`).
#[allow(clippy::too_many_arguments)]
pub fn charge_ring(
    hands: Res<super::hands::VrHands>,
    vr: Res<VrInput>,
    state: Res<VrState>,
    mut ring: Local<Ring>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut placed: Query<(&mut Transform, &mut Visibility)>,
) {
    let upm = super::UNITS_PER_METER;
    let amber = |alpha: f32| Color::srgba(1.0, 0.714, 0.259, alpha);
    let material = |alpha: f32| StandardMaterial { base_color: amber(alpha), unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: None, ..default() };
    let layer = bevy::camera::visibility::RenderLayers::layer(super::stereo::HUD_LAYER);
    let track = *ring.track.get_or_insert_with(|| {
        let mesh = meshes.add(sector(INNER * WIDTH * upm, OUTER * WIDTH * upm, 1.0));
        let mat = materials.add(material(TRACK_ALPHA));
        commands.spawn((Name::new("VR charge ring"), Mesh3d(mesh), MeshMaterial3d(mat), Transform::default(), Visibility::Hidden, layer.clone(), bevy::light::NotShadowCaster)).id()
    });
    if ring.fill.is_none() {
        let mesh = meshes.add(sector(INNER * WIDTH * upm, OUTER * WIDTH * upm, 0.0));
        let mat = materials.add(material(FILL_ALPHA));
        // Over the track, a hair towards the head.
        let e = commands
            .spawn((Name::new("VR charge ring fill"), Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::from_xyz(0.0, 0.0, 0.0005 * upm), Visibility::Inherited, layer, bevy::light::NotShadowCaster))
            .id();
        commands.entity(track).add_child(e);
        ring.fill = Some((e, mesh, mat));
    }
    let shown = hands.charge_fill.zip(vr.frame(1).filter(|_| state.tracking));
    // Reborn's pulse as the swing is charged.
    let full = shown.is_some_and(|((_, charged), _)| charged);
    if full && !ring.was_charged {
        super::haptics::pulse(super::haptics::RIGHT, 0.3, 15);
    }
    ring.was_charged = full;
    let Ok((mut t, mut v)) = placed.get_mut(track) else { return };
    let Some(((fill, charged), hand)) = shown else {
        *v = Visibility::Hidden;
        ring.built = None;
        return;
    };
    *t = state.to_world(&ring_pose(&hand, state.head.translation));
    *v = Visibility::Visible;
    // The fill's mesh, rebuilt when it grew by a segment or turned charged.
    let key = ((fill.clamp(0.0, 1.0) * SEGMENTS as f32).round() as u32, charged);
    if ring.built != Some(key) {
        ring.built = Some(key);
        if let Some((_, mesh, mat)) = &ring.fill {
            if let Some(mut m) = meshes.get_mut(mesh) {
                *m = sector(INNER * WIDTH * upm, OUTER * WIDTH * upm, if charged { 1.0 } else { key.0 as f32 / SEGMENTS as f32 });
            }
            if let Some(mut m) = materials.get_mut(mat) {
                // Over the 30 % track the fill adds up to its own opacity.
                let lit = if charged { CHARGED_ALPHA } else { FILL_ALPHA };
                m.base_color = amber((lit - TRACK_ALPHA) / (1.0 - TRACK_ALPHA));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_fills_clockwise_from_the_top() {
        let m = sector(1.0, 2.0, 0.25);
        let p = match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) => p.clone(),
            _ => panic!("positions"),
        };
        // Starts at the top, ends a quarter turn clockwise: the right.
        assert!((p[0][0]).abs() < 1e-5 && (p[0][1] - 1.0).abs() < 1e-5);
        let last = p[p.len() - 1];
        assert!((last[0] - 2.0).abs() < 1e-4 && last[1].abs() < 1e-4, "{last:?}");
    }

    #[test]
    fn the_ring_sits_beside_the_hand_and_faces_the_head() {
        let hand = Transform::from_xyz(0.2, 1.2, -0.4);
        let head = Vec3::new(0.0, 1.7, 0.0);
        let r = ring_pose(&hand, head);
        assert!((r.translation - Vec3::new(0.28, 1.23, -0.4)).length() < 1e-5);
        let front = r.rotation * Vec3::Z;
        assert!(front.dot((head - r.translation).normalize()) > 0.999, "faces the head: {front}");
    }
}
