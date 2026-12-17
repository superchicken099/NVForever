//! The HUD split over the hand, as FNVVR Reborn shows it [observed: the user's FNVVR fork,
//! README "health, compass, action points and ammunition on the back of your right hand,
//! the interaction prompt above your fingertip, messages on a head panel"; vr_hand_hud.h,
//! .cpp]:
//!
//! - The health bar and compass on the back of the right hand, like a watch's dial: the
//!   panel's up along the hand towards the fingers, facing out from the back of the hand and
//!   turned 30° towards the hand's up, so a slight turn of the wrist shows it; about 13 cm
//!   wide. The action points, weapon condition and ammunition under them, towards the
//!   forearm. Both show while the player looks at them: within 30° of the view's middle,
//!   0.8 m of the head, turned within 60° towards the eyes, after 0.1 s, gone 0.4 s after
//!   the player looked away (so an aimed weapon does not show them).
//! - The prompt (what the crosshair would use) 7 cm above the right index fingertip,
//!   upright and facing the head.
//! - The rest of the HUD (messages, the crosshair, the sneak state) stays on the panel in
//!   front of the head, cut above the parts the hand shows.
//!
//! All are parts of the one interface image (stereo.rs), each the runtime's quad layer with
//! its own part of the image (render.rs `PanelQuad`), cut where the HUD drew its groups
//! last frame (nvf_play `hud::HudPlaces`). In menus the panel shows the whole image.

use bevy::prelude::*;
use openxr as xr;

use super::render::PanelQuad;

/// The health bar's centre in the right controller's frame (x right, y up, z back; metres).
pub const WRIST_OFFSET: Vec3 = Vec3::new(0.05, 0.02, 0.02);
/// The wrist panel turned from the hand's right axis towards its up axis (30°).
pub const WRIST_FACE_UP: f32 = 0.523_598_8;
/// Metres per interface unit (960 to the view's height) on the wrist.
pub const WRIST_METRES_PER_UNIT: f32 = 0.000_35;
/// The fingertip in the controller's frame, and the prompt's height above it (metres).
pub const FINGERTIP: Vec3 = Vec3::new(0.0, 0.0, -0.08);
pub const PROMPT_LIFT: f32 = 0.07;
/// Metres per interface unit for the prompt.
pub const PROMPT_METRES_PER_UNIT: f32 = 0.000_6;

/// The wrist's gaze (Reborn's `VrWristGaze`).
pub const WRIST_MAX_ANGLE: f32 = 0.523_598_8;
pub const WRIST_MAX_DISTANCE: f32 = 0.8;
pub const WRIST_MAX_FACING: f32 = 1.047_197_6;
pub const WRIST_SHOW: f32 = 0.1;
pub const WRIST_HIDE: f32 = 0.4;

/// Margin around each cut, interface units (the glyphs' shadows and edges).
const MARGIN: f32 = 6.0;
/// Gap between the health piece and the action piece on the wrist, metres.
const WRIST_GAP: f32 = 0.004;

/// Shows the wrist while it is looked at.
#[derive(Debug, Clone, Copy, Default)]
pub struct WristGaze {
    pub visible: bool,
    look: f32,
    away: f32,
}

impl WristGaze {
    pub fn update(&mut self, head: Option<&Transform>, panel: Option<&Transform>, dt: f32) -> bool {
        let looked = match (head, panel) {
            (Some(h), Some(p)) => {
                super::pipboy::looking_at(h, p.translation, WRIST_MAX_ANGLE, WRIST_MAX_DISTANCE)
                    && super::pipboy::facing(h, p.translation, p.rotation * Vec3::Z, WRIST_MAX_FACING)
            }
            _ => false,
        };
        if looked {
            self.look += dt;
            self.away = 0.0;
            if self.look >= WRIST_SHOW {
                self.visible = true;
            }
        } else {
            self.look = 0.0;
            self.away += dt;
            if self.away >= WRIST_HIDE || panel.is_none() {
                self.visible = false;
            }
        }
        self.visible
    }
}

/// The wrist panel's rotation in the controller's frame: up along the hand to the fingers
/// (-Z), facing out of the back of the hand (+X) turned 30° up.
pub fn wrist_rotation() -> Quat {
    let (s, c) = WRIST_FACE_UP.sin_cos();
    let normal = Vec3::new(c, s, 0.0);
    let up = Vec3::NEG_Z;
    Quat::from_mat3(&Mat3::from_cols(up.cross(normal), up, normal))
}

/// A rectangle of the image (pixels) grown by `margin` and kept within `size`, as a crop.
pub fn crop_of(r: Rect, margin: f32, size: UVec2) -> Option<[i32; 4]> {
    let r = r.inflate(margin).intersect(Rect::new(0.0, 0.0, size.x as f32, size.y as f32));
    (r.width() >= 1.0 && r.height() >= 1.0).then(|| [r.min.x.floor() as i32, r.min.y.floor() as i32, r.width().ceil() as i32, r.height().ceil() as i32])
}

fn posef(t: &Transform) -> xr::Posef {
    xr::Posef {
        orientation: xr::Quaternionf { x: t.rotation.x, y: t.rotation.y, z: t.rotation.z, w: t.rotation.w },
        position: xr::Vector3f { x: t.translation.x, y: t.translation.y, z: t.translation.z },
    }
}

/// The part of a panel (pose, metres) a crop of its image shows: the same place as within the
/// whole panel.
pub fn panel_part(pose: &Transform, size: Vec2, image: UVec2, crop: [i32; 4]) -> (Transform, Vec2) {
    let (w, h) = (image.x.max(1) as f32, image.y.max(1) as f32);
    let cx = (crop[0] as f32 + crop[2] as f32 * 0.5) / w - 0.5;
    let cy = 0.5 - (crop[1] as f32 + crop[3] as f32 * 0.5) / h;
    let at = pose.translation + pose.rotation * Vec3::new(cx * size.x, cy * size.y, 0.0);
    (Transform::from_translation(at).with_rotation(pose.rotation), Vec2::new(crop[2] as f32 / w * size.x, crop[3] as f32 / h * size.y))
}

/// What the hand shows this frame.
#[derive(Resource, Default)]
pub struct HandHud {
    pub wrist: WristGaze,
    said: bool,
}

/// The quads of a frame while playing with the HUD on the hand. `head_panel`: the panel in
/// front of the head (pose, metres); `image`: its image's size (pixels); `right`: the right
/// controller's frame and `head` the head (stage space).
#[allow(clippy::too_many_arguments)]
pub fn quads(
    hud: &mut HandHud,
    places: &nvf_play::hud::HudPlaces,
    head_panel: (&Transform, Vec2),
    image: UVec2,
    right: Option<&Transform>,
    head: &Transform,
    dt: f32,
) -> Vec<PanelQuad> {
    let unit = image.y.max(1) as f32 / 960.0;
    let margin = MARGIN * unit;
    let mut out = Vec::new();
    let health = places.health.and_then(|r| crop_of(r, margin, image));
    let action = places.action.and_then(|r| crop_of(r, margin, image));
    let prompt = places.prompt.and_then(|r| crop_of(r, margin, image));
    // The head panel: above everything the hand shows.
    let cut = [health, action, prompt].iter().flatten().map(|c| c[1]).min().unwrap_or(image.y as i32).clamp(0, image.y as i32);
    if cut > 0 {
        let crop = [0, 0, image.x as i32, cut];
        let (pose, size) = panel_part(head_panel.0, head_panel.1, image, crop);
        out.push(PanelQuad { pose: posef(&pose), size, crop: Some(crop) });
    }
    let Some(hand) = right else {
        hud.wrist.update(Some(head), None, dt);
        return out;
    };
    let metres = |c: [i32; 4], per_unit: f32| Vec2::new(c[2] as f32, c[3] as f32) / unit * per_unit;
    // The wrist: the health piece at the offset, the action piece under it.
    let rot = hand.rotation * wrist_rotation();
    let at = hand.translation + hand.rotation * WRIST_OFFSET;
    let wrist = Transform::from_translation(at).with_rotation(rot);
    if hud.wrist.update(Some(head), Some(&wrist), dt) {
        let mut below = at;
        if let Some(c) = health {
            let size = metres(c, WRIST_METRES_PER_UNIT);
            out.push(PanelQuad { pose: posef(&wrist), size, crop: Some(c) });
            below -= rot * Vec3::Y * (size.y * 0.5 + WRIST_GAP);
        }
        if let Some(c) = action {
            let size = metres(c, WRIST_METRES_PER_UNIT);
            let t = Transform::from_translation(below - rot * Vec3::Y * (size.y * 0.5)).with_rotation(rot);
            out.push(PanelQuad { pose: posef(&t), size, crop: Some(c) });
        }
        if !hud.said {
            hud.said = true;
            info!("VR: the HUD shows on the back of the right hand");
        }
    }
    // The prompt above the fingertip, upright, facing the head.
    if let Some(c) = prompt {
        let tip = hand.translation + hand.rotation * FINGERTIP + Vec3::Y * PROMPT_LIFT;
        let to_head = head.translation - tip;
        let flat = Vec3::new(to_head.x, 0.0, to_head.z);
        let rot = if flat.length_squared() > 1e-6 { Quat::from_rotation_arc(Vec3::Z, flat.normalize()) } else { Quat::IDENTITY };
        let t = Transform::from_translation(tip).with_rotation(rot);
        out.push(PanelQuad { pose: posef(&t), size: metres(c, PROMPT_METRES_PER_UNIT), crop: Some(c) });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wrist_faces_out_of_the_back_of_the_hand_up_along_the_fingers() {
        let r = wrist_rotation();
        let n = r * Vec3::Z;
        assert!(n.x > 0.8 && n.y > 0.4, "{n}");
        assert!((r * Vec3::Y - Vec3::NEG_Z).length() < 1e-5);
        assert!((r.length() - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_crop_shows_its_part_where_it_was_on_the_panel() {
        let pose = Transform::from_translation(Vec3::new(0.0, 1.6, -1.6));
        let size = Vec2::new(1.6, 0.9);
        let image = UVec2::new(1600, 900);
        // The top half.
        let (t, s) = panel_part(&pose, size, image, [0, 0, 1600, 450]);
        assert!((t.translation - Vec3::new(0.0, 1.825, -1.6)).length() < 1e-5, "{}", t.translation);
        assert!((s - Vec2::new(1.6, 0.45)).length() < 1e-5);
        // A corner.
        let (t, _) = panel_part(&pose, size, image, [0, 800, 100, 100]);
        // Its centre 50 px in and 50 px up from the bottom left: 0.75 m left, 0.4 m down.
        assert!((t.translation - Vec3::new(-0.75, 1.2, -1.6)).length() < 1e-4, "{}", t.translation);
        assert_eq!(crop_of(Rect::new(-5.0, 10.0, 20.0, 30.0), 2.0, image), Some([0, 8, 22, 24]));
        assert_eq!(crop_of(Rect::new(1700.0, 10.0, 1800.0, 30.0), 2.0, image), None);
    }

    #[test]
    fn the_wrist_shows_while_looked_at() {
        let head = Transform::from_translation(Vec3::new(0.0, 1.6, 0.0)).looking_to(Vec3::new(0.0, -1.0, -1.0), Vec3::Y);
        let panel = Transform::from_translation(Vec3::new(0.0, 1.3, -0.3)).looking_to(Vec3::new(0.0, -1.0, -1.0), Vec3::Y);
        // looking_to points -Z at the target; the panel faces +Z, back to the head.
        let mut g = WristGaze::default();
        assert!(!g.update(Some(&head), Some(&panel), 0.05));
        assert!(g.update(Some(&head), Some(&panel), 0.06));
        let away = Transform::from_translation(Vec3::new(0.0, 1.3, -0.3)).looking_to(Vec3::new(0.0, 1.0, 1.0), Vec3::Y);
        assert!(g.update(Some(&head), Some(&away), 0.3));
        assert!(!g.update(Some(&head), Some(&away), 0.11));
    }

    #[test]
    fn playing_cuts_the_head_panel_above_the_hand_parts() {
        let places = nvf_play::hud::HudPlaces {
            health: Some(Rect::new(40.0, 800.0, 400.0, 880.0)),
            action: Some(Rect::new(1200.0, 790.0, 1560.0, 880.0)),
            prompt: Some(Rect::new(700.0, 500.0, 900.0, 560.0)),
        };
        let head = Transform::from_translation(Vec3::new(0.0, 1.6, 0.0)).looking_to(Vec3::new(0.0, -1.0, -1.0), Vec3::Y);
        let pose = Transform::from_translation(Vec3::new(0.0, 1.6, -1.6));
        let right = Transform::from_translation(Vec3::new(0.2, 1.1, -0.3));
        let mut hud = HandHud::default();
        let q = quads(&mut hud, &places, (&pose, Vec2::new(1.6, 0.9)), UVec2::new(1600, 900), Some(&right), &head, 0.016);
        let top = q[0].crop.unwrap();
        assert_eq!(top[1], 0);
        assert!(top[3] < 500, "cut above the prompt: {top:?}");
        // The prompt follows the hand.
        assert!(q.iter().any(|p| p.crop.is_some_and(|c| c[1] >= 490 && c[1] < 500)));
    }
}
