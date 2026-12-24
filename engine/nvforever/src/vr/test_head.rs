//! Test aid `NVF_VR_TEST_HEAD=<file>`: moves the wearer's head on a rig whose headset cannot
//! (SteamVR's null headset stands still and looks level, so nothing on a table, at the hip or
//! behind the player was ever in its picture). The file holds one line, read again ten times a
//! second: `<right m> <up m> <back m> <yaw left deg> <pitch up deg>`, from where the runtime has
//! the head, level.
//!
//! The game places its eyes by the moved head; the runtime is still told the headset's own
//! pose, so its picture is the moved head's view. The interface's quads, which the runtime
//! places in the room, are moved to match ([`drawn`]).

use bevy::prelude::*;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// The moved head for the headset's own `head` (stage space), if the aid is on.
pub fn moved(head: &Transform) -> Option<Transform> {
    static FILE: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    static LAST: Mutex<Option<(Instant, [f32; 5])>> = Mutex::new(None);
    let file = FILE.get_or_init(|| std::env::var_os("NVF_VR_TEST_HEAD").map(Into::into)).as_ref()?;
    let mut last = LAST.lock().unwrap();
    if last.is_none_or(|(at, _)| at.elapsed().as_millis() >= 100) {
        // A file being written reads short: the last line holds.
        let read = std::fs::read_to_string(file).ok().and_then(|s| parse(&s));
        *last = Some((Instant::now(), read.or(last.map(|l| l.1)).unwrap_or_default()));
    }
    Some(place(head, last.as_ref()?.1))
}

fn parse(line: &str) -> Option<[f32; 5]> {
    let n: Vec<f32> = line.split_whitespace().map_while(|w| w.parse().ok()).collect();
    n.try_into().ok()
}

fn place(head: &Transform, [x, y, z, yaw, pitch]: [f32; 5]) -> Transform {
    let level = Quat::from_rotation_y(head.rotation.to_euler(EulerRot::YXZ).0);
    let turn = Quat::from_rotation_y(yaw.to_radians()) * Quat::from_rotation_x(pitch.to_radians());
    Transform { translation: head.translation + level * Vec3::new(x, y, z), rotation: level * turn, scale: Vec3::ONE }
}

/// From where something is drawn for the moved head to where the runtime has to put it for the
/// headset's own to see it there.
pub fn drawn(head: &Transform, moved: &Transform) -> Transform {
    Transform::from_matrix(head.to_matrix() * moved.to_matrix().inverse())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_head_looks_down_and_the_quads_stay_where_the_room_has_them() {
        let head = Transform::from_xyz(0.0, 1.6, 0.0).with_rotation(Quat::from_rotation_y(1.0));
        let down = place(&head, parse("0.1 0 0 0 -90").unwrap());
        assert!((down.rotation * Vec3::NEG_Z).abs_diff_eq(Vec3::NEG_Y, 1e-4));
        // What stands before the moved head's eyes stands before the headset's.
        let ahead = down * Vec3::new(0.2, 0.1, -1.0);
        assert!((drawn(&head, &down) * ahead).abs_diff_eq(head * Vec3::new(0.2, 0.1, -1.0), 1e-4));
        assert_eq!(parse("0 0"), None);
    }
}
