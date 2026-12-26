//! The HUD split over the hand, as FNVVR Reborn shows it [observed: the fork owner's FNVVR fork,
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
//!   front of the head, cut above the parts the hand shows; its upper half (the messages and
//!   objectives in the top left corner) moved a sixth of the panel's width towards the
//!   middle, so a corner is not too far to the side to read, down to under the objectives
//!   when they reach past the middle (Reborn's vr_head_hud.h, [`head_layout`]).
//! - The radiation meter moves towards the middle from the other side, as far as the messages
//!   leave room, and the experience meter stands under it instead of in the bottom right
//!   corner; the sneak word and the breath meter stand just below the crosshair's square
//!   instead of at the top (Reborn's vr_hud_meters.h). [design: Reborn moves the HUD's tiles;
//!   here the panel shows their parts of the image elsewhere, the same for the hand-built HUD
//!   and one drawn from a mod's HUD file.]
//!
//! - The prompt goes to the hand whose ray named what it shows (nvf_play
//!   `activate::TargetHand`: of two that reach something, the one pointing where the player
//!   looks); without the hands' rays to the one nearest it, moving to the other hand only
//!   once that one is 5 cm nearer (Reborn's `VrPromptHand`, `SwitchMargin`). At the left hand the
//!   left hand's X activates and the prompt names it (`VrPromptIcon`, `VrActionFilter`;
//!   nvf_play `activate::prompt_at_left`, vr/input.rs `feed_gamepad`).
//! - The weapon wheel (the right stick held down, vr/hands.rs) stands where the right hand was
//!   when it opened, facing the head, 30 cm across (Reborn's vr_quick_wheel.h, "a ring of
//!   eight cells where the right hand is, facing the head"; `VrQuickWheelImageLayout::Width`),
//!   and is cut out of the head panel. [design: the wheel drawn is NVForever's own wheel from
//!   the game's pictures (nvf_play `weapon_wheel::draw`), not Reborn's painted ring.]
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
pub const WRIST_FACE_UP: f32 = std::f32::consts::FRAC_PI_6;
/// Metres per interface unit (960 to the view's height) on the wrist.
pub const WRIST_METRES_PER_UNIT: f32 = 0.000_35;
/// The fingertip in the controller's frame, and the prompt's height above it (metres).
pub const FINGERTIP: Vec3 = Vec3::new(0.0, 0.0, -0.08);
pub const PROMPT_LIFT: f32 = 0.07;
/// Metres per interface unit for the prompt.
pub const PROMPT_METRES_PER_UNIT: f32 = 0.000_6;
/// The wheel's width at the hand, metres (Reborn's `VrQuickWheelImageLayout::Width`).
pub const WHEEL_WIDTH: f32 = 0.30;

/// The wrist's gaze (Reborn's `VrWristGaze`).
pub const WRIST_MAX_ANGLE: f32 = std::f32::consts::FRAC_PI_6;
pub const WRIST_MAX_DISTANCE: f32 = 0.8;
pub const WRIST_MAX_FACING: f32 = std::f32::consts::FRAC_PI_3;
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

pub(super) fn posef(t: &Transform) -> xr::Posef {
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
    wheel_said: bool,
    /// The prompt is at the left hand (Reborn's `VrPromptHand`), while it shows.
    pub prompt_left: bool,
    prompt_hand: usize,
    /// How the head panel shows the picture, for what is hung on things in view
    /// (`nvf_play::panel_sight::Panel::moved`, `shown`).
    pub moved: (f32, f32),
    pub shown: f32,
}

/// How much nearer the other hand must be before the prompt moves to it, metres (Reborn's
/// `VrPromptHand::SwitchMargin`).
pub const PROMPT_SWITCH_MARGIN: f32 = 0.05;

/// Reborn's `VrPromptHand::update`: the hand the prompt shows at, from the one it was at.
pub fn prompt_hand(hands: [Option<&Transform>; 2], target: Option<Vec3>, was: usize) -> Option<usize> {
    let tip = |t: &Transform| t.translation + t.rotation * FINGERTIP;
    let other = 1 - was;
    match (hands[was], hands[other]) {
        (None, None) => None,
        (None, Some(_)) => Some(other),
        (Some(_), None) => Some(was),
        (Some(a), Some(b)) => Some(match target {
            Some(t) if (tip(b) - t).length() + PROMPT_SWITCH_MARGIN < (tip(a) - t).length() => other,
            _ => was,
        }),
    }
}

/// How far the head panel's upper half (the messages and objectives in the top left corner)
/// moves towards the middle, as a share of the panel's width [observed: the fork owner's FNVVR
/// fork, vr_head_hud.h `vrComputeHeadHudLayout`; vr_stereo_renderer.h `hudMessagesOffset`
/// 0.25 m over `hudWidth` 1.5 m].
pub const MESSAGES_SHIFT: f32 = 0.25 / 1.5;
/// Between the messages or objectives and what stands beside or below them, interface units
/// (Reborn's `HudCornerGap`).
const CORNER_GAP: f32 = 10.0;
/// The experience meter's top on the head panel, interface units: the messages' row (40) and
/// the radiation meter's height (Reborn's `VrRadiationMeterHeight`, 120).
const XP_TOP: f32 = 160.0;
/// Half the side of the square in the panel's middle that is the crosshair's, interface
/// units (of 960 high): it is cut out of the head panel and hung where the gun points
/// [the fork owner 2026-12-21: "move the reticle so that it follows where my gun points"].
const CROSSHAIR_CLEAR: f32 = 96.0;
/// How far out the reticle hangs when the gun's line meets nothing, metres.
pub const RETICLE_FAR: f32 = 30.0;

/// The middle of the panel's image that is the crosshair's, pixels [x, y, width, height]:
/// a square, stopping above the prompt under it.
pub fn crosshair_square(image: UVec2, prompt: Option<Rect>) -> [i32; 4] {
    let (w, h) = (image.x as i32, image.y as i32);
    let half = (CROSSHAIR_CLEAR * image.y.max(1) as f32 / 960.0) as i32;
    let (cx, cy) = (w / 2, h / 2);
    let below = prompt.map_or(cy + half, |p| (p.min.y as i32).clamp(cy, cy + half));
    [cx - half, cy - half, half * 2, below - (cy - half)]
}

/// The parts of `crop` outside `hole`: above, left, right and below it.
pub fn around(crop: [i32; 4], hole: [i32; 4]) -> Vec<[i32; 4]> {
    let [x, y, w, h] = crop;
    let (left, top) = (hole[0].max(x), hole[1].max(y));
    let (right, bottom) = ((hole[0] + hole[2]).min(x + w), (hole[1] + hole[3]).min(y + h));
    if right <= left || bottom <= top {
        return vec![crop];
    }
    [[x, y, w, top - y], [x, top, left - x, bottom - top], [right, top, x + w - right, bottom - top], [x, bottom, w, y + h - bottom]]
        .into_iter()
        .filter(|p| p[2] > 0 && p[3] > 0)
        .collect()
}

/// The parts of `crop` outside all of `holes`, in as few pieces as rows of them allow (each
/// is a layer of its own to the headset, which takes a limited number).
pub fn without(crop: [i32; 4], holes: &[[i32; 4]]) -> Vec<[i32; 4]> {
    let [x, y, w, h] = crop;
    let mut edges: Vec<i32> = holes.iter().flat_map(|o| [o[1], o[1] + o[3]]).filter(|e| (y + 1..y + h).contains(e)).chain([y, y + h]).collect();
    edges.sort_unstable();
    edges.dedup();
    // Each band of rows between two edges: its free stretches, from the left.
    let mut bands: Vec<(i32, i32, Vec<(i32, i32)>)> = Vec::new();
    for e in edges.windows(2) {
        let mut cut: Vec<(i32, i32)> = holes.iter().filter(|o| o[1] < e[1] && o[1] + o[3] > e[0]).map(|o| (o[0].max(x), (o[0] + o[2]).min(x + w))).filter(|c| c.1 > c.0).collect();
        cut.sort_unstable();
        let mut free = Vec::new();
        let mut from = x;
        for (a, b) in cut {
            if a > from {
                free.push((from, a));
            }
            from = from.max(b);
        }
        if from < x + w {
            free.push((from, x + w));
        }
        match bands.last_mut() {
            Some(last) if last.2 == free => last.1 = e[1],
            _ => bands.push((e[0], e[1], free)),
        }
    }
    bands.into_iter().flat_map(|(top, bottom, free)| free.into_iter().map(move |(a, b)| [a, top, b - a, bottom - top])).collect()
}

/// Which parts of the image the head panel shows, and where on it (both pixels: x, y, width,
/// height): Reborn's `vrComputeHeadHudLayout`, `VrHudMeters`. `cut`: the row the wrist's pieces
/// begin at; `holes`: what is shown elsewhere or not at all. And the messages' move: the row
/// above which they are, and how far right they go.
fn head_layout(places: &nvf_play::hud::HudPlaces, image: UVec2, cut: i32, mut holes: Vec<[i32; 4]>) -> (Vec<([i32; 4], [i32; 4])>, (i32, i32)) {
    let (w, h) = (image.x as i32, image.y as i32);
    let unit = image.y.max(1) as f32 / 960.0;
    let px = |units: f32| (units * unit).round() as i32;
    let crop = |r: Option<Rect>| r.and_then(|r| crop_of(r, MARGIN * unit, image));
    let (radiation, xp, sneak) = (crop(places.radiation), crop(places.xp), crop(places.sneak));
    // Room between the messages and the meters, shared by both moves: the meters give theirs
    // up first, then the messages.
    let shift = ((MESSAGES_SHIFT * w as f32).round() as i32).clamp(0, w / 2);
    let corner_right = places.corner.map_or(0, |c| c.max.x as i32 + px(CORNER_GAP));
    let room = [radiation, xp].iter().flatten().map(|c| c[0]).min().map_or(shift, |left| (left - corner_right).max(0));
    let corner_shift = shift.min(room);
    let meters_shift = shift.min(room - corner_shift);
    // The row above which the messages move: above the crosshair's square [design: Reborn's
    // middle], or under the objectives when they reach further, never into the subtitles.
    let middle = (h / 2 - px(CROSSHAIR_CLEAR)).clamp(0, cut);
    let split = places.corner.map_or(middle, |c| middle.max(c.max.y as i32 + px(CORNER_GAP)));
    let split = places.subtitles.map_or(split, |s| split.min(s.min.y as i32)).clamp(middle, cut);
    holes.extend([radiation, xp, sneak].into_iter().flatten());
    let mut out: Vec<_> = without([0, 0, w, split], &holes).into_iter().map(|c| (c, [c[0] + corner_shift, c[1], c[2], c[3]])).collect();
    out.extend(without([0, split, w, cut - split], &holes).into_iter().map(|c| (c, c)));
    out.extend(radiation.map(|c| (c, [c[0] - meters_shift, c[1], c[2], c[3]])));
    out.extend(xp.map(|c| (c, [c[0] - meters_shift, px(XP_TOP), c[2], c[3]])));
    out.extend(sneak.map(|c| (c, [c[0], h / 2 + px(CROSSHAIR_CLEAR), c[2], c[3]])));
    (out, (split, corner_shift))
}

/// The whole panel but the crosshair's square (the HUD not split over the hand).
pub fn without_crosshair(head_panel: (&Transform, Vec2), image: UVec2, hole: [i32; 4]) -> Vec<PanelQuad> {
    around([0, 0, image.x as i32, image.y as i32], hole)
        .into_iter()
        .map(|crop| {
            let (pose, size) = panel_part(head_panel.0, head_panel.1, image, crop);
            PanelQuad { pose: posef(&pose), size, crop: Some(crop), laser: false }
        })
        .collect()
}

/// The crosshair's square hung at `at` (stage space), facing the head, as large to the eye as
/// on the panel `distance` metres ahead.
pub fn reticle(at: Vec3, head: &Transform, (panel_size, distance): (Vec2, f32), image: UVec2, square: [i32; 4]) -> PanelQuad {
    let to_head = head.translation - at;
    let far = to_head.length();
    let rot = if far > 1e-3 { Transform::default().looking_to(-to_head, Vec3::Y).rotation } else { Quat::IDENTITY };
    let size = Vec2::new(square[2] as f32 / image.x.max(1) as f32 * panel_size.x, square[3] as f32 / image.y.max(1) as f32 * panel_size.y) * (far / distance.max(0.1));
    // The square's middle is the crosshair's; cut short under it, the quad sits that much higher.
    let cut = (square[2] - square[3]) as f32 / square[3].max(1) as f32 * 0.5;
    let t = Transform::from_translation(at + rot * Vec3::Y * (size.y * cut)).with_rotation(rot);
    PanelQuad { pose: posef(&t), size, crop: Some(square), laser: false }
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
    hands: [Option<&Transform>; 2],
    head: &Transform,
    (wheel_at, target, picked): (Option<Vec3>, Option<Vec3>, Option<usize>),
    dt: f32,
) -> Vec<PanelQuad> {
    let right = hands[1];
    let unit = image.y.max(1) as f32 / 960.0;
    let margin = MARGIN * unit;
    let mut out = Vec::new();
    let health = places.health.and_then(|r| crop_of(r, margin, image));
    let action = places.action.and_then(|r| crop_of(r, margin, image));
    let prompt = places.prompt.and_then(|r| crop_of(r, margin, image));
    let wheel = places.wheel.filter(|_| wheel_at.is_some()).and_then(|r| crop_of(r, 0.0, image));
    // The head panel: above the wrist's pieces (the bottom corners'), without the wheel's rows
    // and without the prompt's and the ammunition label's own places: what stands under those,
    // the subtitles, stays.
    let label = places.label.and_then(|r| crop_of(r, 0.0, image));
    let cut = [health, action].iter().flatten().map(|c| c[1]).min().unwrap_or(image.y as i32).clamp(0, image.y as i32);
    // The hand the prompt goes to: with neither tracked it stays on the head panel.
    let prompt_at = prompt.and_then(|_| picked.filter(|&i| hands[i].is_some()).or_else(|| prompt_hand(hands, target, hud.prompt_hand)));
    let square = crosshair_square(image, places.prompt);
    let mut holes: Vec<[i32; 4]> = match prompt.filter(|_| prompt_at.is_some()) {
        // The prompt stands right under the crosshair's square: one hole, fewer parts.
        Some(p) if p[1] <= square[1] + square[3] + (CROSSHAIR_CLEAR * unit) as i32 && p[0] < square[0] + square[2] && p[0] + p[2] > square[0] => {
            let (left, right) = (p[0].min(square[0]), (p[0] + p[2]).max(square[0] + square[2]));
            vec![[left, square[1], right - left, p[1] + p[3] - square[1]]]
        }
        p => [Some(square), p].into_iter().flatten().collect(),
    };
    holes.extend(label.filter(|_| hands[0].is_some()));
    // The wheel's rows are not shown on the head panel.
    holes.extend(wheel.map(|c| [0, c[1], image.x as i32, c[3]]));
    let (parts, (split, shift)) = head_layout(places, image, cut, holes);
    let whole = image.max(UVec2::ONE).as_vec2();
    (hud.moved, hud.shown) = ((split as f32 / whole.y, shift as f32 / whole.x), cut as f32 / whole.y);
    for (crop, at) in parts {
        let (pose, size) = panel_part(head_panel.0, head_panel.1, image, at);
        out.push(PanelQuad { pose: posef(&pose), size, crop: Some(crop), laser: false });
    }
    // The wheel where the hand opened it, facing the head.
    if let (Some(c), Some(at)) = (wheel, wheel_at) {
        let to_head = head.translation - at;
        let rot = if to_head.length_squared() > 1e-6 { Transform::default().looking_to(-to_head, Vec3::Y).rotation } else { Quat::IDENTITY };
        let side = WHEEL_WIDTH / c[2].max(1) as f32;
        let t = Transform::from_translation(at).with_rotation(rot);
        out.push(PanelQuad { pose: posef(&t), size: Vec2::new(c[2] as f32, c[3] as f32) * side, crop: Some(c), laser: false });
        if !hud.wheel_said {
            hud.wheel_said = true;
            info!("VR: the weapon wheel stands at the right hand");
        }
    }
    let metres = |c: [i32; 4], per_unit: f32| Vec2::new(c[2] as f32, c[3] as f32) / unit * per_unit;
    // The prompt above the fingertip of the hand nearest what it names, upright, facing the
    // head.
    hud.prompt_left = false;
    if let Some(c) = prompt {
        if let Some(i) = prompt_at {
            hud.prompt_hand = i;
            hud.prompt_left = i == 0;
            let hand = hands[i].expect("a tracked hand");
            let tip = hand.translation + hand.rotation * FINGERTIP + Vec3::Y * PROMPT_LIFT;
            let to_head = head.translation - tip;
            let flat = Vec3::new(to_head.x, 0.0, to_head.z);
            let rot = if flat.length_squared() > 1e-6 { Quat::from_rotation_arc(Vec3::Z, flat.normalize()) } else { Quat::IDENTITY };
            let t = Transform::from_translation(tip).with_rotation(rot);
            out.push(PanelQuad { pose: posef(&t), size: metres(c, PROMPT_METRES_PER_UNIT), crop: Some(c), laser: false });
        }
    }
    let Some(hand) = right else {
        hud.wrist.update(Some(head), None, dt);
        return out;
    };
    // The wrist: the health piece at the offset, the action piece under it.
    let rot = hand.rotation * wrist_rotation();
    let at = hand.translation + hand.rotation * WRIST_OFFSET;
    let wrist = Transform::from_translation(at).with_rotation(rot);
    if hud.wrist.update(Some(head), Some(&wrist), dt) {
        let mut below = at;
        if let Some(c) = health {
            let size = metres(c, WRIST_METRES_PER_UNIT);
            out.push(PanelQuad { pose: posef(&wrist), size, crop: Some(c), laser: false });
            below -= rot * Vec3::Y * (size.y * 0.5 + WRIST_GAP);
        }
        if let Some(c) = action {
            let size = metres(c, WRIST_METRES_PER_UNIT);
            let t = Transform::from_translation(below - rot * Vec3::Y * (size.y * 0.5)).with_rotation(rot);
            out.push(PanelQuad { pose: posef(&t), size, crop: Some(c), laser: false });
        }
        if !hud.said {
            hud.said = true;
            info!("VR: the HUD shows on the back of the right hand");
        }
    }
    // The ammunition's label over the left hand (ammo_label.rs).
    if let (Some(crop), Some(left)) = (label, hands[0]) {
        let (pose, size) = super::ammo_label::over_hand(left, head, Vec2::new(crop[2] as f32, crop[3] as f32));
        out.push(PanelQuad { pose: posef(&pose), size, crop: Some(crop), laser: false });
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
    fn the_crosshair_is_cut_from_the_panel_and_hung_where_the_gun_points() {
        let image = UVec2::new(1600, 960);
        let square = crosshair_square(image, None);
        assert_eq!(square, [704, 384, 192, 192]);
        // It stops above the prompt under it.
        assert_eq!(crosshair_square(image, Some(Rect::new(700.0, 500.0, 900.0, 560.0))), [704, 384, 192, 116]);
        // The rest of the panel, without overlap or gap.
        let parts = around([0, 0, 1600, 960], square);
        assert_eq!(parts.iter().map(|p| p[2] * p[3]).sum::<i32>(), 1600 * 960 - 192 * 192);
        assert!(parts.iter().all(|p| around(*p, square) == [*p]));
        assert_eq!(around([0, 0, 100, 100], square), [[0, 0, 100, 100]]);
        // As large to the eye far off as on the panel, and facing the head.
        let head = Transform::from_translation(Vec3::new(0.0, 1.6, 0.0));
        let q = reticle(Vec3::new(0.0, 1.6, -16.0), &head, (Vec2::new(1.6, 0.96), 1.6), image, square);
        assert!((q.size - Vec2::splat(1.92)).length() < 1e-4, "{}", q.size);
        assert!((q.pose.position.z + 16.0).abs() < 1e-4 && (q.pose.position.y - 1.6).abs() < 1e-4);
    }

    #[test]
    fn playing_cuts_the_head_panel_above_the_hand_parts() {
        let places = nvf_play::hud::HudPlaces {
            health: Some(Rect::new(40.0, 800.0, 400.0, 880.0)),
            action: Some(Rect::new(1200.0, 790.0, 1560.0, 880.0)),
            prompt: Some(Rect::new(700.0, 500.0, 900.0, 560.0)),
            ..default()
        };
        let head = Transform::from_translation(Vec3::new(0.0, 1.6, 0.0)).looking_to(Vec3::new(0.0, -1.0, -1.0), Vec3::Y);
        let pose = Transform::from_translation(Vec3::new(0.0, 1.6, -1.6));
        let right = Transform::from_translation(Vec3::new(0.2, 1.1, -0.3));
        let mut hud = HandHud::default();
        let q = quads(&mut hud, &places, (&pose, Vec2::new(1.6, 0.9)), UVec2::new(1600, 900), [None, Some(&right)], &head, (None, None, None), 0.016);
        let top = q[0].crop.unwrap();
        assert_eq!(top[1], 0);
        assert!(top[3] < 500, "cut above the prompt: {top:?}");
        // The prompt follows the hand.
        assert!(q.iter().any(|p| p.crop.is_some_and(|c| c[1] >= 490 && c[1] < 500)));
        // The subtitles' rows (y 605 to 720 of 960, 800 wide in the middle) stay on the head
        // panel under it, whole, and nothing of the wrist's does.
        let subtitles = |q: &[PanelQuad]| q.iter().filter_map(|p| p.crop).any(|c| c[1] <= 567 && c[1] + c[3] >= 675 && c[0] <= 400 && c[0] + c[2] >= 1200);
        assert!(subtitles(&q), "{:?}", q.iter().map(|p| p.crop).collect::<Vec<_>>());
        assert!(q.iter().filter_map(|p| p.crop).filter(|c| c[2] == 1600).all(|c| c[1] + c[3] <= 790));
        // The headset takes 16 layers at least: these, the world's and a few more.
        assert!(q.len() <= 10, "{} quads", q.len());
        // The label over the left hand is another hole.
        let places = nvf_play::hud::HudPlaces { label: Some(Rect::new(650.0, 700.0, 950.0, 740.0)), ..places };
        let left = Transform::from_translation(Vec3::new(-0.2, 1.1, -0.3));
        let q = quads(&mut hud, &places, (&pose, Vec2::new(1.6, 0.9)), UVec2::new(1600, 900), [Some(&left), Some(&right)], &head, (None, None, None), 0.016);
        assert!(subtitles(&q) && q.len() <= 13, "{} quads", q.len());
    }

    #[test]
    fn the_head_panel_brings_the_meters_and_the_messages_towards_the_middle() {
        let image = UVec2::new(1600, 960);
        let at = |parts: &[([i32; 4], [i32; 4])], y: i32, x: i32| parts.iter().find(|(c, _)| c[0] <= x && c[0] + c[2] > x && c[1] <= y && c[1] + c[3] > y).map(|(c, t)| [t[0] - c[0], t[1] - c[1]]);
        let places = nvf_play::hud::HudPlaces { corner: Some(Rect::new(40.0, 40.0, 450.0, 200.0)), radiation: Some(Rect::new(1100.0, 30.0, 1590.0, 100.0)), ..default() };
        let shift = (MESSAGES_SHIFT * 1600.0).round() as i32;
        // Room enough for both: the messages go right, the meter left.
        let parts = head_layout(&places, image, 960, vec![]).0;
        assert_eq!(at(&parts, 100, 100), Some([shift, 0]));
        assert_eq!(at(&parts, 60, 1300), Some([-shift, 0]));
        assert_eq!(at(&parts, 700, 100), Some([0, 0]), "the lower half stays");
        // A long quest name: the meter stays, the messages go as far as they may.
        let long = nvf_play::hud::HudPlaces { corner: Some(Rect::new(40.0, 40.0, 900.0, 200.0)), ..places };
        let parts = head_layout(&long, image, 960, vec![]).0;
        let margin = MARGIN as i32;
        assert_eq!(at(&parts, 60, 1300), Some([0, 0]));
        assert_eq!(at(&parts, 100, 100), Some([1100 - margin - 910, 0]));
        // Objectives past the middle are not torn, but the subtitles stay.
        let tall = nvf_play::hud::HudPlaces { corner: Some(Rect::new(40.0, 40.0, 450.0, 560.0)), ..default() };
        assert_eq!(at(&head_layout(&tall, image, 960, vec![]).0, 550, 100), Some([shift, 0]));
        let tall = nvf_play::hud::HudPlaces { subtitles: Some(Rect::new(400.0, 500.0, 1200.0, 600.0)), ..tall };
        assert_eq!(at(&head_layout(&tall, image, 960, vec![]).0, 550, 800), Some([0, 0]));
        // The experience meter goes up under the radiation meter, the sneak word down under
        // the crosshair's square.
        let more = nvf_play::hud::HudPlaces { xp: Some(Rect::new(1180.0, 640.0, 1548.0, 778.0)), sneak: Some(Rect::new(720.0, 20.0, 880.0, 60.0)), ..default() };
        let parts = head_layout(&more, image, 960, vec![]).0;
        assert_eq!(at(&parts, 700, 1300), Some([-shift, 160 - (640 - margin)]));
        assert_eq!(at(&parts, 40, 800), Some([0, 576 - (20 - margin)]));
    }

    #[test]
    fn holes_leave_the_rest_whole_without_overlap() {
        let holes = [[704, 384, 192, 116], [690, 496, 220, 70], [100, 700, 50, 50]];
        let parts = without([0, 384, 1600, 416], &holes);
        let hole_area = 192 * 112 + 220 * 70 + 50 * 50;
        assert_eq!(parts.iter().map(|p| p[2] * p[3]).sum::<i32>(), 1600 * 416 - hole_area);
        for (i, p) in parts.iter().enumerate() {
            assert!(holes.iter().all(|o| around(*p, *o) == [*p]), "{p:?}");
            assert!(parts[i + 1..].iter().all(|o| around(*p, *o) == [*p]), "{p:?}");
        }
        assert_eq!(parts.len(), 8);
        assert_eq!(without([0, 0, 100, 100], &[]), [[0, 0, 100, 100]]);
        assert_eq!(without([0, 0, 100, 100], &[[-5, -5, 200, 200]]), Vec::<[i32; 4]>::new());
    }

    #[test]
    fn the_prompt_goes_to_the_hand_that_points_at_its_target() {
        let places = nvf_play::hud::HudPlaces { prompt: Some(Rect::new(700.0, 500.0, 900.0, 560.0)), ..default() };
        let head = Transform::from_translation(Vec3::new(0.0, 1.6, 0.0));
        let pose = Transform::from_translation(Vec3::new(0.0, 1.6, -1.6));
        let (l, r) = (Transform::from_xyz(-0.2, 1.1, -0.3), Transform::from_xyz(0.2, 1.1, -0.3));
        let mut hud = HandHud::default();
        // Nearer the right hand, named by the left one's ray.
        let mut left = |picked| {
            quads(&mut hud, &places, (&pose, Vec2::new(1.6, 0.9)), UVec2::new(1600, 900), [Some(&l), Some(&r)], &head, (None, Some(Vec3::new(0.3, 1.1, -0.5)), picked), 0.016);
            hud.prompt_left
        };
        assert!(left(Some(0)));
        assert!(!left(Some(1)));
        assert!(!left(None));
    }

    #[test]
    fn the_prompt_goes_to_the_nearer_hand_only_once_it_is_clearly_nearer() {
        let at = |x: f32| Transform::from_translation(Vec3::new(x, 1.0, 0.0));
        let (l, r) = (at(-0.2), at(0.2));
        let target = |x: f32| Some(Vec3::new(x, 1.0, -0.08));
        assert_eq!(prompt_hand([Some(&l), Some(&r)], target(-0.01), 1), Some(1), "about as near: it stays");
        assert_eq!(prompt_hand([Some(&l), Some(&r)], target(-0.1), 1), Some(0));
        assert_eq!(prompt_hand([Some(&l), None], target(0.5), 1), Some(0), "the only tracked hand");
        assert_eq!(prompt_hand([None, None], target(0.0), 1), None);
    }

    #[test]
    fn the_wheel_stands_at_the_hand_facing_the_head_and_leaves_the_head_panel() {
        let places = nvf_play::hud::HudPlaces {
            label: None, wheel: Some(Rect::new(400.0, 50.0, 1200.0, 850.0)), ..default() };
        let head = Transform::from_translation(Vec3::new(0.0, 1.6, 0.0));
        let pose = Transform::from_translation(Vec3::new(0.0, 1.6, -1.6));
        let at = Vec3::new(0.2, 1.2, -0.4);
        let mut hud = HandHud::default();
        let q = quads(&mut hud, &places, (&pose, Vec2::new(1.6, 0.9)), UVec2::new(1600, 900), [None, None], &head, (Some(at), None, None), 0.016);
        let w = q.iter().find(|p| p.crop == Some([400, 50, 800, 800])).expect("the wheel's quad");
        assert!((w.size.x - WHEEL_WIDTH).abs() < 1e-5);
        let p = w.pose.position;
        assert!((Vec3::new(p.x, p.y, p.z) - at).length() < 1e-5);
        let o = w.pose.orientation;
        let facing = Quat::from_xyzw(o.x, o.y, o.z, o.w) * Vec3::Z;
        assert!(facing.dot((head.translation - at).normalize()) > 0.999, "it faces the head");
        // The head panel shows the rows above and below it only.
        for c in q.iter().filter_map(|p| p.crop).filter(|c| *c != [400, 50, 800, 800]) {
            assert!(c[1] + c[3] <= 50 || c[1] >= 850, "{c:?}");
        }
        // Without the hand's wheel it stays on the head panel.
        let q = quads(&mut hud, &places, (&pose, Vec2::new(1.6, 0.9)), UVec2::new(1600, 900), [None, None], &head, (None, None, None), 0.016);
        assert!(q.iter().all(|p| p.crop != Some([400, 50, 800, 800])));
    }
}
