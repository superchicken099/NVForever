//! The label of the ammunition in the left hand, as Reborn draws it [observed: the fork owner's
//! FNVVR fork, src/d3d9/vr/vr_ammo_label.h, .cpp]: its name and the rounds held of it on a
//! dark plate in the HUD's colour, under them the button that changes it while another type
//! is held; 12 cm wide, 9 cm above the left controller, facing the head. The plate is drawn
//! at the bottom middle of the interface's picture, which the hand HUD cuts out of the head
//! panel (hand_hud.rs); with the hand HUD off it stays there.

use bevy::prelude::*;
use nvf_play::interface::{amber, u};

/// The plate in interface units (of 960 high).
const WIDTH: f32 = 384.0;
const HEIGHT: f32 = 96.0;

#[derive(Component)]
pub struct AmmoPlate;

#[derive(Component)]
pub struct AmmoPlateText;

/// Reborn's text: the name, and the rounds held of it.
fn words((name, held, more): &(String, u32, bool)) -> String {
    let first = format!("{name} ({held})");
    if *more {
        format!("{first}\nX: next type")
    } else {
        first
    }
}

pub fn ammo_label(
    reload: Res<super::magazine::VrReload>,
    play: Option<Res<State<nvf_play::PlayState>>>,
    places: Option<ResMut<nvf_play::hud::HudPlaces>>,
    plates: Query<(Entity, &ComputedNode, &bevy::ui::UiGlobalTransform), With<AmmoPlate>>,
    mut texts: Query<&mut Text, With<AmmoPlateText>>,
    mut commands: Commands,
) {
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing);
    let wanted = reload.label.as_ref().filter(|_| playing).map(words);
    let mut rect = None;
    match (wanted, plates.iter().next()) {
        (None, Some((e, ..))) => commands.entity(e).despawn(),
        (None, None) => {}
        (Some(text), Some((_, node, at))) => {
            let size = node.size();
            rect = (size.x > 0.0 && size.y > 0.0).then(|| Rect::from_center_size(at.translation, size));
            for mut t in &mut texts {
                if t.0 != text {
                    t.0.clone_from(&text);
                }
            }
        }
        (Some(text), None) => {
            commands
                .spawn((
                    AmmoPlate,
                    Name::new("VR ammunition label"),
                    Node { position_type: PositionType::Absolute, left: Val::Percent(50.0), bottom: u(0.0), margin: UiRect::left(u(-WIDTH / 2.0)), width: u(WIDTH), height: u(HEIGHT), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border_radius: BorderRadius::all(u(0.2 * HEIGHT)), ..default() },
                    BackgroundColor(Color::BLACK.with_alpha(0.7)),
                    Pickable::IGNORE,
                ))
                .with_children(|p| {
                    p.spawn((AmmoPlateText, Text::new(text), TextFont { font_size: bevy::text::FontSize::Px(22.0), ..default() }, TextColor(amber(255.0)), TextLayout::justify(Justify::Center), Pickable::IGNORE));
                });
        }
    }
    if let Some(mut places) = places {
        if places.label != rect {
            places.label = rect;
        }
    }
}

/// The plate's place over the left hand (stage space): 9 cm above the controller, facing the
/// head, and its size for a picture of `size` pixels.
pub fn over_hand(hand: &Transform, head: &Transform, size: Vec2) -> (Transform, Vec2) {
    let at = hand.translation + Vec3::Y * 0.09;
    let to_head = head.translation - at;
    let rot = if to_head.length() > 1e-3 { Transform::default().looking_to(-to_head, Vec3::Y).rotation } else { Quat::IDENTITY };
    (Transform::from_translation(at).with_rotation(rot), Vec2::new(0.12, 0.12 * size.y / size.x.max(1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_names_the_ammunition_and_the_button_only_with_another_type() {
        assert_eq!(words(&("5.56mm Round".into(), 12, false)), "5.56mm Round (12)");
        assert_eq!(words(&("5.56mm Round".into(), 12, true)), "5.56mm Round (12)\nX: next type");
        let (at, size) = over_hand(&Transform::from_xyz(0.0, 1.0, -0.4), &Transform::from_xyz(0.0, 1.6, 0.0), Vec2::new(384.0, 96.0));
        assert!((at.translation.y - 1.09).abs() < 1e-5 && (size - Vec2::new(0.12, 0.03)).length() < 1e-5);
        assert!(at.rotation.mul_vec3(Vec3::Z).dot(Vec3::new(0.0, 1.6, 0.0) - at.translation) > 0.0, "facing the head");
    }
}
