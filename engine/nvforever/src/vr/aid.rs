//! Aid items used by gesture, as FNVVR Reborn has them [observed: the fork owner's FNVVR fork,
//! src/d3d9/vr/vr_consumable_gesture.h `VrConsumeZones`, `vrIsWhereConsumed`,
//! vr_consumable_animation.cpp `Gestures`]: an aid item chosen on the quick wheel comes into
//! the left hand and is used where its kind is used, held there for the use time (it may
//! leave and come back; the clock waits):
//!
//! - **Mouth** (food, drink, most chems): 8 cm below and 6 cm ahead of the eyes, within 6 cm
//!   of the item's bound.
//! - **Body** (Stimpak, Super Stimpak, Med-X, Psycho, Fixer, RadAway): against the body (15 to
//!   95 cm below the eyes, within 35 cm of the head's vertical) or the right forearm (within
//!   12 cm of the right controller).
//! - **Read** (skill magazines): 15 to 60 cm in front of the eyes, within 0.5 rad of the view.
//! - **Instant** (the Doctor's Bag): at once.
//!
//! Once there, the zones reach 5 cm further until the item leaves.
//!
//! With the player's own copy of the B42 Inject animations the item is their prop, its cap
//! taken off by the right hand and its parts and sounds going with the use (vr/consume.rs).
//! Without a clip there Reborn uses the item at once; here it is still brought where it is
//! used, as its own world model [design], for Reborn's shortest time, 0.3 s, or half a second
//! at the mouth.

use bevy::prelude::*;
use nvf_assets::SpawnCtx;

/// The item in the left hand as vr/hands.rs wants it shown: its form and its place (world),
/// and whether its own model is drawn there (else the plain shape stands in).
#[derive(Resource, Default)]
pub struct AidProp {
    pub wanted: Option<(u32, Transform)>,
    pub drawn: bool,
    /// The form the holder below was made for, and the holder (none: no model to draw).
    made: Option<(u32, Option<Entity>)>,
}

/// Draws the held item's model (Reborn shows the item itself).
pub fn aid_prop(mut prop: ResMut<AidProp>, play: Option<Res<nvf_play::PlayWorld>>, mut ctx: SpawnCtx, mut holders: Query<(&mut Transform, &mut Visibility)>) {
    let wanted = prop.wanted;
    if prop.made.map(|m| m.0) != wanted.map(|w| w.0) {
        if let Some((_, Some(old))) = prop.made.take() {
            ctx.commands.entity(old).despawn();
        }
        prop.drawn = false;
        if let (Some((item, at)), Some(play)) = (wanted, play.as_ref()) {
            let holder = nvf_play::dropped::model_path(play, fnv_sim::FormId(item), 0).and_then(|path| {
                let report = ctx.spawn_nif(&path, None).map_err(|e| warn!("VR: the aid item's model {path}: {e}")).ok()?;
                // The model's middle in the hand.
                let middle = report.bounds.map_or(Vec3::ZERO, |(a, b)| (a + b) * 0.5);
                let holder = ctx.commands.spawn((Name::new("VR aid item model"), at, Visibility::default())).id();
                let shift = ctx.commands.spawn((Transform::from_translation(-middle), Visibility::default(), ChildOf(holder))).id();
                if let Some(root) = report.root {
                    ctx.commands.entity(root).insert(ChildOf(shift));
                }
                Some(holder)
            });
            prop.drawn = holder.is_some();
            prop.made = Some((item, holder));
        }
    }
    if let (Some((_, at)), Some((_, Some(e)))) = (wanted, prop.made) {
        if let Ok((mut t, mut v)) = holders.get_mut(e) {
            *t = at;
            v.set_if_neq(Visibility::Inherited);
        }
    }
}

/// How an aid item is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AidGesture {
    #[default]
    Mouth,
    Body,
    Read,
    Instant,
}

/// The zones, metres (module notes).
pub const MOUTH_BELOW: f32 = 0.08;
pub const MOUTH_AHEAD: f32 = 0.06;
pub const MOUTH_REACH: f32 = 0.06;
pub const BODY_BELOW: (f32, f32) = (0.15, 0.95);
pub const BODY_AROUND: f32 = 0.35;
pub const ARM_REACH: f32 = 0.12;
pub const READ_NEAR: f32 = 0.15;
pub const READ_FAR: f32 = 0.60;
pub const READ_CONE: f32 = 0.5;
pub const LEAVE_MARGIN: f32 = 0.05;
/// The item's bound, metres.
pub const ITEM_RADIUS: f32 = 0.03;

/// The gesture for an item's editor ID (Reborn's table by animation; the items that use
/// each animation named by their editor IDs).
pub fn gesture_of(edid: Option<&str>) -> AidGesture {
    let Some(e) = edid.map(str::to_ascii_lowercase) else { return AidGesture::Mouth };
    if e.contains("doctorbag") {
        AidGesture::Instant
    } else if e.contains("magazine") {
        AidGesture::Read
    } else if ["stimpak", "medx", "med-x", "psycho", "fixer", "radaway"].iter().any(|k| e.contains(k)) {
        AidGesture::Body
    } else {
        AidGesture::Mouth
    }
}

/// Seconds an item is held where it is used.
pub fn use_time(g: AidGesture) -> f32 {
    match g {
        AidGesture::Mouth => 0.5,
        AidGesture::Instant => 0.0,
        _ => 0.3,
    }
}

/// Whether the item at `centre`, `r` in radius, is where it is used (stage, metres, Y up): `head` the head,
/// `other` the right controller, `margin` the leave margin once there.
pub fn where_used(g: AidGesture, head: &Transform, centre: Vec3, r: f32, other: Option<Vec3>, margin: f32) -> bool {
    match g {
        AidGesture::Mouth => {
            let mouth = head.translation + head.rotation * Vec3::new(0.0, -MOUTH_BELOW, -MOUTH_AHEAD);
            centre.distance(mouth) <= r + MOUTH_REACH + margin
        }
        AidGesture::Body => {
            if other.is_some_and(|o| centre.distance(o) <= r + ARM_REACH + margin) {
                return true;
            }
            let o = centre - head.translation;
            let below = -o.y;
            let around = Vec2::new(o.x, o.z).length();
            below >= BODY_BELOW.0 - margin && below <= BODY_BELOW.1 + margin && around <= r + BODY_AROUND + margin
        }
        AidGesture::Read => {
            let o = centre - head.translation;
            let d = o.length();
            if d < READ_NEAR - margin || d > READ_FAR + margin {
                return false;
            }
            o.dot(head.rotation * Vec3::NEG_Z) >= d * (READ_CONE + margin).cos()
        }
        AidGesture::Instant => true,
    }
}

/// The use clock: it runs while the item is where it is used and waits while it is away.
#[derive(Debug, Clone, Copy, Default)]
pub struct UseClock {
    pub at: bool,
    pub clock: f32,
}

impl UseClock {
    /// One frame; true when the item is used.
    pub fn step(&mut self, g: AidGesture, there: impl Fn(f32) -> bool, dt: f32) -> bool {
        self.at = there(if self.at { LEAVE_MARGIN } else { 0.0 });
        if self.at {
            self.clock += dt;
        }
        if self.clock >= use_time(g) {
            *self = Self::default();
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_are_used_as_their_kind_is() {
        assert_eq!(gesture_of(Some("Stimpak")), AidGesture::Body);
        assert_eq!(gesture_of(Some("NVSuperStimpak")), AidGesture::Body);
        assert_eq!(gesture_of(Some("RadAway")), AidGesture::Body);
        assert_eq!(gesture_of(Some("MagazineNVGuns")), AidGesture::Read);
        assert_eq!(gesture_of(Some("NVDoctorBag")), AidGesture::Instant);
        assert_eq!(gesture_of(Some("NukaCola")), AidGesture::Mouth);
        assert_eq!(gesture_of(None), AidGesture::Mouth);
    }

    #[test]
    fn the_zones_are_where_reborn_has_them() {
        let head = Transform::from_xyz(0.0, 1.7, 0.0);
        assert!(where_used(AidGesture::Mouth, &head, Vec3::new(0.0, 1.62, -0.10), ITEM_RADIUS, None, 0.0));
        assert!(!where_used(AidGesture::Mouth, &head, Vec3::new(0.0, 1.62, -0.25), ITEM_RADIUS, None, 0.0));
        // The thigh: 80 cm below, 20 cm out.
        assert!(where_used(AidGesture::Body, &head, Vec3::new(0.2, 0.9, 0.0), ITEM_RADIUS, None, 0.0));
        assert!(!where_used(AidGesture::Body, &head, Vec3::new(0.0, 1.62, -0.10), ITEM_RADIUS, None, 0.0), "the mouth is not the body");
        // The right forearm, wherever it is.
        assert!(where_used(AidGesture::Body, &head, Vec3::new(0.5, 1.6, -0.5), ITEM_RADIUS, Some(Vec3::new(0.55, 1.6, -0.5)), 0.0));
        assert!(where_used(AidGesture::Read, &head, Vec3::new(0.0, 1.6, -0.4), ITEM_RADIUS, None, 0.0));
        assert!(!where_used(AidGesture::Read, &head, Vec3::new(0.4, 1.7, 0.0), ITEM_RADIUS, None, 0.0), "beside the head");
    }

    #[test]
    fn the_clock_waits_while_the_item_is_away() {
        let mut c = UseClock::default();
        for _ in 0..20 {
            assert!(!c.step(AidGesture::Body, |_| true, 0.01));
        }
        for _ in 0..50 {
            assert!(!c.step(AidGesture::Body, |_| false, 0.01));
        }
        assert!((c.clock - 0.2).abs() < 1e-4);
        let used = (0..15).any(|_| c.step(AidGesture::Body, |_| true, 0.01));
        assert!(used);
    }
}
