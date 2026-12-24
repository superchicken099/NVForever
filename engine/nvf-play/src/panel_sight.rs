//! Where a point of the world is on the interface's picture, and the line into the world under
//! a point of it: for what the interface hangs on things in view (V.A.T.S.'s chances and marks,
//! the grenade indicator).
//!
//! Flat, the interface lies over the camera's own picture, and the camera says both. In a
//! headset it is a panel before the eyes ([`PanelSight`], nvforever `vr/stereo.rs`), narrower
//! than the view and, in a menu, standing still while the head turns: there it is the line from
//! the eye through the panel [design; before, the chances were set by the flat view's camera
//! and slid off their target as the head turned, observed: rig 2026-12-24].

use bevy::ecs::system::SystemParam;
use bevy::shape::Ray3d;
use bevy::prelude::*;

use crate::PlayerCamera;

/// The interface's panel before a headset's eyes, as last shown; none without one.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct PanelSight(pub Option<Panel>);

/// A panel in the world (Bevy space, game units), its face along `facing`'s +Z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// Between the eyes.
    pub eye: Vec3,
    pub middle: Vec3,
    pub facing: Quat,
    pub size: Vec2,
    /// The picture's rows above this part of its height are shown this part of its width
    /// further right (the messages while playing, nvforever `vr/hand_hud.rs`).
    pub moved: Option<(f32, f32)>,
    /// How far down the picture is shown there, of its height.
    pub shown: f32,
}

impl Panel {
    /// Where a point of the world is seen on it, as parts of the picture from the top left
    /// (outside 0 to 1 beside it); none behind the eyes.
    pub fn point(&self, world: Vec3) -> Option<Vec2> {
        let normal = self.facing * Vec3::Z;
        let along = world - self.eye;
        let toward = along.dot(normal);
        let t = (self.middle - self.eye).dot(normal) / toward;
        if !t.is_finite() || t <= 0.0 {
            return None;
        }
        let on = self.facing.inverse() * (self.eye + along * t - self.middle);
        let at = Vec2::new(on.x / self.size.x + 0.5, 0.5 - on.y / self.size.y);
        Some(match self.moved {
            Some((above, right)) if at.y < above => at - Vec2::X * right,
            _ => at,
        })
    }

    /// The line from the eye through a point of the picture (parts of it from the top left).
    pub fn ray(&self, at: Vec2) -> Option<Ray3d> {
        let on = Vec3::new((at.x - 0.5) * self.size.x, (0.5 - at.y) * self.size.y, 0.0);
        let direction = Dir3::new(self.middle + self.facing * on - self.eye).ok()?;
        Some(Ray3d { origin: self.eye, direction })
    }
}

/// The view the interface's things are hung on: the player's camera, or the headset's panel.
#[derive(SystemParam)]
pub struct Sight<'w, 's> {
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<PlayerCamera>>,
    panel: Option<Res<'w, PanelSight>>,
}

impl Sight<'_, '_> {
    fn panel(&self) -> Option<&Panel> {
        self.panel.as_ref().and_then(|p| p.0.as_ref())
    }

    /// The camera's place.
    pub fn view(&self) -> Option<&GlobalTransform> {
        self.cameras.single().ok().map(|(_, t)| t)
    }

    /// The size of the picture that is shown, logical pixels.
    pub fn size(&self) -> Option<Vec2> {
        let size = self.cameras.single().ok()?.0.logical_viewport_size()?;
        Some(Vec2::new(size.x, size.y * self.panel().map_or(1.0, |p| p.shown)))
    }

    /// Where a point of the world (Bevy space) is on the picture, logical pixels; none behind.
    pub fn at(&self, world: Vec3) -> Option<Vec2> {
        let (cam, t) = self.cameras.single().ok()?;
        match self.panel() {
            Some(p) => Some(p.point(world)? * cam.logical_viewport_size()?),
            None => cam.world_to_viewport(t, world).ok(),
        }
    }

    /// The line into the world (Bevy space) under a point of the picture, logical pixels.
    pub fn ray(&self, at: Vec2) -> Option<Ray3d> {
        let (cam, t) = self.cameras.single().ok()?;
        match self.panel() {
            Some(p) => p.ray(at / cam.logical_viewport_size()?),
            None => cam.viewport_to_world(t, at).ok(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Panel {
        // 1.6 m ahead of eyes that look along -X, 1.6 by 1.0 m, 70 units to a metre.
        let facing = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        Panel { eye: Vec3::new(100.0, 120.0, 50.0), middle: Vec3::new(100.0 - 112.0, 120.0, 50.0), facing, size: Vec2::new(112.0, 70.0), moved: None, shown: 1.0 }
    }

    #[test]
    fn a_thing_is_marked_where_the_eye_sees_it_through_the_panel() {
        let p = panel();
        // Straight ahead, near or far: the middle.
        for far in [30.0, 112.0, 900.0] {
            assert!((p.point(p.eye - Vec3::X * far).unwrap() - Vec2::splat(0.5)).length() < 1e-5);
        }
        // Ten metres off, five to the right (-Z here) and two up: beside the panel's edge.
        let at = p.point(p.eye + Vec3::new(-700.0, 140.0, -350.0)).unwrap();
        assert!((at - Vec2::new(0.5 + 0.5 * 112.0 / 112.0, 0.5 - 0.2 * 112.0 / 70.0)).length() < 1e-5, "{at}");
        assert_eq!(p.point(p.eye + Vec3::X * 50.0), None, "behind");
        // Turned away from it, the panel still standing, the place on it is the same: only the
        // eye's place counts. Leaning moves it.
        let leant = Panel { eye: p.eye + Vec3::Z * 20.0, ..p };
        assert!(leant.point(p.eye - Vec3::X * 900.0).unwrap().x < 0.5 + 0.25 && leant.point(p.eye - Vec3::X * 900.0) != Some(Vec2::splat(0.5)));
    }

    #[test]
    fn the_line_under_a_place_leads_back_to_it() {
        let p = panel();
        for at in [Vec2::new(0.1, 0.2), Vec2::new(0.5, 0.5), Vec2::new(0.9, 0.7)] {
            let ray = p.ray(at).unwrap();
            assert!((p.point(ray.origin + *ray.direction * 333.0).unwrap() - at).length() < 1e-4);
        }
    }

    #[test]
    fn a_mark_among_the_moved_messages_shows_over_its_thing() {
        let p = Panel { moved: Some((0.4, 0.16)), ..panel() };
        let up = p.point(p.eye + Vec3::new(-112.0, 20.0, 0.0)).unwrap();
        assert!((up.x - 0.34).abs() < 1e-5 && up.y < 0.4, "{up}");
        assert!((p.point(p.eye - Vec3::X * 112.0).unwrap() - Vec2::splat(0.5)).length() < 1e-5);
    }
}
