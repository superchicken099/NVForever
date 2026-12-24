//! Test aid `NVF_VR_TEST_PARTS=<file>`: where the parts of the weapon in the hand are for the
//! reload by hand (vr/reload.rs `Geometry`), written ten times a second, so that a rig's script
//! can lead the left controller to them. One thing a line, its name first; places in metres in
//! the stage, as the controllers' poses are; directions of unit length.

use bevy::prelude::*;
use std::fmt::Write;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::reload::{Frame, Geometry, ManualReload};

/// The frame's hands and parts, if the aid is on. `stage` is the stage's origin in the world.
pub fn write(stage: Transform, frame: &Frame, manual: &ManualReload) {
    static FILE: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let Some(file) = FILE.get_or_init(|| std::env::var_os("NVF_VR_TEST_PARTS").map(Into::into)).as_ref() else { return };
    let mut last = LAST.lock().unwrap();
    if last.is_some_and(|at| at.elapsed().as_millis() < 100) {
        return;
    }
    *last = Some(Instant::now());
    // Whole or not at all: the script reads while this is written.
    let part = file.with_extension("part");
    if std::fs::write(&part, text(stage, frame, manual)).is_ok() {
        let _ = std::fs::rename(&part, file);
    }
}

fn text(stage: Transform, frame: &Frame, manual: &ManualReload) -> String {
    let back = stage.rotation.inverse();
    let place = |p: Vec3| back * (p - stage.translation) / super::UNITS_PER_METER;
    let mut out = String::new();
    let mut line = |name: &str, v: &[Vec3], n: &[f32]| {
        let _ = write!(out, "{name}");
        for x in v.iter().flat_map(|v| v.to_array()).chain(n.iter().copied()) {
            let _ = write!(out, " {x:.4}");
        }
        out.push('\n');
    };
    for (name, at) in [("head", frame.head), ("left", frame.left), ("right", frame.right)] {
        if let Some(t) = at {
            line(name, &[place(t.translation)], &[]);
        }
    }
    line("held", &[place(frame.held)], &[]);
    if let Some(Geometry { well, axis, rack, barrel, port, lock, roll, .. }) = frame.geometry {
        line("well", &[place(well), back * axis], &[]);
        if let Some((at, way, travel)) = rack {
            line("rack", &[place(at), back * way], &[travel]);
        }
        if let Some(way) = barrel {
            line("barrel", &[back * way], &[]);
        }
        if let Some(at) = port {
            line("port", &[place(at)], &[]);
        }
        if let Some((pivot, way, arm, angle)) = lock {
            line("lock", &[place(pivot), back * way, back * arm / super::UNITS_PER_METER], &[angle]);
        }
        if let Some(way) = roll {
            line("roll", &[back * way], &[]);
        }
    }
    let _ = writeln!(out, "state {:?}", manual.situation());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_the_stage_s_and_directions_keep_their_length() {
        let stage = Transform { translation: Vec3::new(100.0, 20.0, -5.0), rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), scale: Vec3::ONE };
        let world = |p: Vec3| stage.translation + stage.rotation * p * super::super::UNITS_PER_METER;
        let geometry = Geometry { well: world(Vec3::new(0.1, -0.2, -0.4)), axis: stage.rotation * Vec3::NEG_Y, ..default() };
        let frame = Frame { left: Some(Transform::from_translation(world(Vec3::new(-0.3, 0.5, 0.25)))), geometry: Some(geometry), ..default() };
        let text = text(stage, &frame, &ManualReload::default());
        let numbers = |name: &str| -> Vec<f32> { text.lines().find_map(|l| l.strip_prefix(name)).unwrap().split_whitespace().map(|n| n.parse().unwrap()).collect() };
        for (got, want) in [(numbers("left "), vec![-0.3, 0.5, 0.25]), (numbers("well "), vec![0.1, -0.2, -0.4, 0.0, -1.0, 0.0])] {
            assert!(got.len() == want.len() && got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-3), "{got:?} is not {want:?}");
        }
        assert!(!text.lines().any(|l| l.starts_with("rack")), "a weapon without one: {text}");
    }
}
