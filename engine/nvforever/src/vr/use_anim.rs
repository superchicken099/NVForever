//! The animations of the mod "Hit - B42 Inject Anim Pack" read for consuming an item by hand,
//! as FNVVR Reborn reads them [observed: the fork owner's FNVVR fork,
//! src/d3d9/vr/vr_consumable_animation.h and .cpp]. Nothing of the pack is shipped: its files
//! are read where the player installed them,
//! `Meshes\Characters\_Male\IdleAnims\B42Inject\0\1\<editor ID>\*.kf` (first person, no power
//! armour); an item with several plays them in turn.
//!
//! Such a clip says all that is needed:
//!
//! - The bone `B42AttachPointL` is where the prop is in the left hand.
//! - The text keys give the prop's model (`InjMP`), when it is attached (`InjM` 1) and gone
//!   (`InjM` 3), and the sounds: a file (`InJSP`) or the item's own (`InJS` 1).
//! - Tracks named `##…_B42` move the prop's nodes `##…`: the first with "cap" in its name that
//!   leaves its place is the cap, taken off by hand; the others move with the use.
//! - The file's name says how the item is used ([`gesture_of_file`]).
//!
//! The use runs from just after the cap is off (or the prop is in the hand) until the prop is
//! gone, at the clip's pace; a magazine is read in 1.5 s.

use bevy::prelude::*;
use fnv_nif::anim::TransformTrack;
use std::sync::Arc;

use super::aid::AidGesture;
use super::magazine::pose_at;

/// Where the pack's first-person clips are.
pub const FOLDER: &str = "meshes\\characters\\_male\\idleanims\\b42inject\\0\\1\\";
/// The prop's node the pack puts under the left hand.
const ATTACH: &str = "B42AttachPointL";
/// What the pack's node tracks add to the prop's own names.
const PART_SUFFIX: &str = "_B42";
/// A sound this soon after the item appears comes with it.
const DRAW_SLACK: f32 = 0.05;
/// The cap is off this far from its place, game units.
const CAP_OFF: f32 = 2.0;
const CAP_STEP: f32 = 1.0 / 30.0;
/// The shortest use, the time the clip takes to bring the item up, and a magazine's time.
const SHORTEST_USE: f32 = 0.3;
const BRING_UP: f32 = 0.4;
const READ_SECONDS: f32 = 1.5;

/// A sound: when, and its file under the sound folder; none for the item's own.
pub type Sound = (f32, Option<String>);

/// A node of the prop that moves.
#[derive(Clone, Debug)]
pub struct Part {
    pub node: String,
    pub track: Arc<TransformTrack>,
}

/// What is used of one clip.
#[derive(Clone, Debug)]
pub struct UseAnim {
    pub gesture: AidGesture,
    /// The prop's model under the meshes folder; none for the item's own.
    pub prop: Option<String>,
    /// The prop in the left hand bone's frame while it is used, and the hand's fingers then.
    pub in_hand: Transform,
    pub fingers: Vec<(String, Quat)>,
    /// The cap, and its place while it is on.
    pub cap: Option<(Part, Transform)>,
    pub parts: Vec<Part>,
    /// The clip's stretch that is the use, and its seconds per second of the use clock.
    pub use_start: f32,
    pub use_end: f32,
    pub use_rate: f32,
    /// As the item comes into the hand; as its cap comes off; when a cork taken by the teeth is
    /// spat out (from the cap's sounds on); on the use clock.
    pub draw_sounds: Vec<Sound>,
    pub cap_sounds: Vec<Sound>,
    pub spit_sounds: Vec<Sound>,
    pub use_sounds: Vec<Sound>,
}

impl UseAnim {
    /// Seconds the item stays where it is used.
    pub fn use_seconds(&self) -> f32 {
        (self.use_end - self.use_start) / self.use_rate
    }

    /// The clip's time on the use clock.
    pub fn time(&self, clock: f32) -> f32 {
        self.use_start + clock * self.use_rate
    }
}

/// How an item is used, by its clip's file name (without `.kf`).
pub fn gesture_of_file(name: &str) -> AidGesture {
    match name.to_ascii_lowercase().as_str() {
        "stimpak" | "superstimpak" | "medx" | "psycho" | "fixer" | "radaway" => AidGesture::Body,
        "magazine" => AidGesture::Read,
        "doctorbag" => AidGesture::Instant,
        _ => AidGesture::Mouth,
    }
}

/// The value a `ScriptLine:` key gives the pack's variable: `… "*_<variable>" <value>`, quoted
/// for a string.
fn key_value(text: &str, variable: &str) -> Option<String> {
    let pattern = format!("_{variable}\"").to_ascii_lowercase();
    let at = text.to_ascii_lowercase().find(&pattern)? + pattern.len();
    let rest = text.get(at..)?.trim_start_matches(' ');
    Some(match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or_default(),
        None => rest.split([' ', '\t', '\r', '\n']).next().unwrap_or_default(),
    }
    .to_string())
}

/// A number as C's `atoi` reads it.
fn whole(text: &str) -> i32 {
    let end = text.char_indices().find(|(i, c)| !(c.is_ascii_digit() || (*i == 0 && *c == '-'))).map_or(text.len(), |x| x.0);
    text[..end].parse().unwrap_or(0)
}

/// The left hand's finger bones.
fn left_finger(name: &str) -> bool {
    name.strip_prefix("Bip01 L ").is_some_and(|n| n.starts_with("Finger") || n.starts_with("Thumb"))
}

/// Reads a clip (`name`: its file's, `length`: its end); none when it is not one of the pack's.
pub fn read(name: &str, tracks: &[(String, Arc<TransformTrack>)], keys: &[(f32, String)], length: f32) -> Option<UseAnim> {
    let gesture = gesture_of_file(name);
    let attach = &tracks.iter().find(|t| t.0 == ATTACH)?.1;
    let (mut prop, mut sounds, mut attached, mut gone): (_, Vec<Sound>, Option<f32>, f32) = (None, Vec::new(), None, length);
    for (t, text) in keys {
        if let Some(v) = key_value(text, "InjMP") {
            prop = Some(v).filter(|v| !v.is_empty());
        } else if let Some(v) = key_value(text, "InjM") {
            match whole(&v) {
                1 => attached = attached.or(Some(*t)),
                3 => gone = gone.min(*t),
                _ => {}
            }
        } else if let Some(v) = key_value(text, "InJSP") {
            sounds.push((*t, Some(v)));
        } else if key_value(text, "InJS").is_some_and(|v| whole(&v) == 1) {
            sounds.push((*t, None));
        }
    }
    let attached = attached.filter(|a| gone > *a)?;

    // The parts, and the cap among them: off when it has left its place; one that stays on is
    // only a part.
    let (mut cap, mut parts) = (None, Vec::new());
    for (name, track) in tracks {
        let Some(node) = name.strip_suffix(PART_SUFFIX).filter(|n| n.starts_with("##") && n.len() > 2) else { continue };
        let part = Part { node: node.to_string(), track: track.clone() };
        if cap.is_none() && node.to_ascii_lowercase().contains("cap") {
            cap = Some(part);
        } else {
            parts.push(part);
        }
    }
    let mut ready = attached;
    let cap = cap.and_then(|c: Part| {
        let on = pose_at(&c.track, attached, Transform::IDENTITY);
        let steps = ((gone - attached) / CAP_STEP).floor() as u32;
        let off = (0..=steps).map(|i| attached + i as f32 * CAP_STEP).find(|&t| pose_at(&c.track, t, Transform::IDENTITY).translation.distance(on.translation) > CAP_OFF);
        match off {
            Some(t) => {
                ready = t;
                Some((c, on))
            }
            None => {
                parts.push(c);
                None
            }
        }
    });

    let use_start = ready.max((ready + BRING_UP).min(gone - SHORTEST_USE));
    let use_rate = Some((gone - use_start) / READ_SECONDS).filter(|r| gesture == AidGesture::Read && *r > 0.0).unwrap_or(1.0);
    // The hand holds the prop as it does while it is used.
    let hold = 0.5 * (use_start + gone);
    let fingers = tracks
        .iter()
        .filter(|(n, t)| left_finger(n) && t.rotation_at(hold).is_some())
        .map(|(n, t)| (n.clone(), pose_at(t, hold, Transform::IDENTITY).rotation))
        .collect();

    // The sounds by group. A cork pulled with the teeth is spat out only when it is bitten off.
    let (mut draw, mut taken, mut spits, mut used): (Vec<Sound>, Vec<Sound>, Vec<Sound>, Vec<Sound>) = default();
    let (mut first_draw, mut first_cap) = (None, None);
    for (t, path) in sounds {
        if cap.is_some() && path.as_ref().is_some_and(|p| p.to_ascii_lowercase().contains("spit")) {
            spits.push((t, path));
        } else if t <= attached + DRAW_SLACK {
            draw.push((t - *first_draw.get_or_insert(t), path));
        } else if cap.is_some() && t < ready + DRAW_SLACK {
            taken.push((t - *first_cap.get_or_insert(t), path));
        } else {
            used.push((((t - use_start) / use_rate).max(0.0), path));
        }
    }
    let from = first_cap.unwrap_or(ready);
    for s in &mut spits {
        s.0 = (s.0 - from).max(0.0);
    }
    Some(UseAnim {
        gesture,
        prop,
        in_hand: pose_at(attach, hold, Transform::IDENTITY),
        fingers,
        cap,
        parts,
        use_start,
        use_end: gone,
        use_rate,
        draw_sounds: draw,
        cap_sounds: taken,
        spit_sounds: spits,
        use_sounds: used,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use fnv_nif::anim::{Channel, Key, KeyKind, Keys};

    /// A track through these places, straight between them.
    pub fn track(places: &[(f32, [f32; 3])]) -> Arc<TransformTrack> {
        let keys = places.iter().map(|&(time, value)| Key { time, value, forward: [0.0; 3], backward: [0.0; 3], tbc: [0.0; 3] }).collect();
        Arc::new(TransformTrack {
            translation: Channel::Keys(Keys { kind: KeyKind::Linear, keys }),
            rotation: Channel::Static(Some([1.0, 0.0, 0.0, 0.0])),
            euler: None,
            scale: Channel::Static(None),
            per_cycle: None,
        })
    }

    fn line(variable: &str, value: &str) -> String {
        format!("ScriptLine: Goo1.AuxVarSet \"*_{variable}\" {value}")
    }

    /// A bottle as the pack animates one: in the hand at 0.1 s, its cap off at about 1 s, a sip
    /// at 1.7 s, gone at 3.5 s.
    pub fn bottle(spit: bool) -> UseAnim {
        let mut tracks = vec![
            ("B42AttachPointL".to_string(), track(&[(0.0, [1.0, 2.0, 3.0])])),
            ("Bip01 L Finger1".to_string(), track(&[(0.0, [0.0; 3])])),
            ("Bip01 R Finger1".to_string(), track(&[(0.0, [0.0; 3])])),
            ("##Bottlecap_B42".to_string(), track(&[(0.0, [0.0, 0.0, 5.0]), (0.9, [0.0, 0.0, 5.0]), (1.0, [0.0, 0.0, 9.0])])),
            ("##Label_B42".to_string(), track(&[(0.0, [0.0; 3]), (3.0, [3.0, 0.0, 0.0])])),
        ];
        tracks.push(("##_B42".to_string(), tracks[0].1.clone()));
        let mut keys = vec![
            (0.0, "start".to_string()),
            (0.03, line("InjMP", "\"B42Inject\\bottle.nif\"")),
            (0.06, line("InJSP", "\"fx\\Hit\\Draw.wav\"")),
            (0.1, line("InjM", "1")),
            (0.7, line("InJSP", "\"fx\\Hit\\CapGrab.wav\"")),
            (0.9, line("InJSP", "\"fx\\Hit\\CapOpen.wav\"")),
            (1.7, line("InJSP", "\"fx\\Hit\\Glug.wav\"")),
            (2.0, line("InJS", "1")),
            (3.5, line("InjM", "3")),
        ];
        if spit {
            keys.push((1.2, line("InJSP", "\"fx\\Hit\\Spit.wav\"")));
        }
        read("NukaCola", &tracks, &keys, 3.67).unwrap()
    }

    #[test]
    fn a_bottle_s_clip_is_read_as_reborn_reads_it() {
        let a = bottle(true);
        assert_eq!(a.gesture, AidGesture::Mouth);
        assert_eq!(a.prop.as_deref(), Some("B42Inject\\bottle.nif"));
        assert_eq!(a.in_hand.translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(a.fingers.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["Bip01 L Finger1"], "only the left hand's fingers");
        let (cap, on) = a.cap.as_ref().unwrap();
        assert_eq!((cap.node.as_str(), on.translation.z), ("##Bottlecap", 5.0));
        assert_eq!(a.parts.iter().map(|p| p.node.as_str()).collect::<Vec<_>>(), ["##Label"]);
        // Off two units up, half way through its tenth of a second (looked for in steps of a
        // thirtieth), then 0.4 s to bring the bottle up.
        assert!((a.use_start - 1.4).abs() < 0.05, "{}", a.use_start);
        assert_eq!((a.use_end, a.use_rate), (3.5, 1.0));
        assert!((a.time(0.5) - a.use_start - 0.5).abs() < 1e-6);
        let names = |s: &[Sound]| s.iter().map(|x| x.1.as_deref().unwrap_or("own").rsplit('\\').next().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(names(&a.draw_sounds), ["Draw.wav"]);
        assert_eq!(names(&a.cap_sounds), ["CapGrab.wav", "CapOpen.wav"]);
        assert!((a.cap_sounds[1].0 - 0.2).abs() < 1e-5, "from the first of them");
        assert_eq!(names(&a.use_sounds), ["Glug.wav", "own"]);
        assert!((a.use_sounds[0].0 - (1.7 - a.use_start)).abs() < 1e-5);
        assert_eq!(names(&a.spit_sounds), ["Spit.wav"]);
        assert!((a.spit_sounds[0].0 - 0.5).abs() < 1e-5);
        assert!(bottle(false).spit_sounds.is_empty());
    }

    #[test]
    fn a_magazine_is_read_in_a_fixed_time_and_a_cap_that_stays_is_a_part() {
        let tracks = vec![
            ("B42AttachPointL".to_string(), track(&[(0.0, [0.0; 3])])),
            ("##Cap_B42".to_string(), track(&[(0.0, [0.0; 3]), (4.0, [1.5, 0.0, 0.0])])),
        ];
        let keys = vec![(0.0, line("InjM", "1")), (1.0, line("InJSP", "\"fx\\page.wav\""))];
        let a = read("Magazine", &tracks, &keys, 4.0).unwrap();
        assert_eq!(a.gesture, AidGesture::Read);
        assert!(a.cap.is_none() && a.parts.len() == 1 && a.prop.is_none());
        assert_eq!((a.use_start, a.use_end), (0.4, 4.0));
        assert!((a.use_seconds() - 1.5).abs() < 1e-5);
        assert!((a.time(1.5) - 4.0).abs() < 1e-5);
        assert!((a.use_sounds[0].0 - 0.6 / 2.4).abs() < 1e-5, "on the use clock");
    }

    #[test]
    fn what_is_not_the_pack_s_is_refused() {
        let attach = ("B42AttachPointL".to_string(), track(&[(0.0, [0.0; 3])]));
        assert!(read("x", &[], &[(0.0, line("InjM", "1"))], 1.0).is_none(), "no place for the prop");
        assert!(read("x", std::slice::from_ref(&attach), &[], 1.0).is_none(), "never attached");
        assert!(read("x", std::slice::from_ref(&attach), &[(0.5, line("InjM", "1")), (0.4, line("InjM", "3"))], 1.0).is_none(), "gone before");
        // A short clip still gives the shortest use.
        let a = read("Stimpak", &[attach], &[(0.0, line("InjM", "1"))], 0.5).unwrap();
        assert_eq!(a.gesture, AidGesture::Body);
        assert!((a.use_seconds() - 0.3).abs() < 1e-5);
    }

    #[test]
    fn the_file_s_name_says_how() {
        for (name, g) in [("SuperStimpak", AidGesture::Body), ("magazine", AidGesture::Read), ("DoctorBag", AidGesture::Instant), ("Stimpak2", AidGesture::Mouth), ("SunsetSass", AidGesture::Mouth)] {
            assert_eq!(gesture_of_file(name), g, "{name}");
        }
        assert_eq!(key_value("X \"*_injmp\"  \"a b.nif\"", "InjMP").as_deref(), Some("a b.nif"));
        assert_eq!(key_value("X \"*_InjMP\" \"a\"", "InjM"), None, "another variable");
        assert_eq!((whole("3"), whole("1.0"), whole(""), whole("-2x")), (3, 1, 0, -2));
    }

    /// A pack's own file, when the tester names one (`NVF_TEST_B42_KF`, the schema beside the
    /// repository): nothing of it is kept here.
    #[test]
    fn a_real_clip_is_read() {
        let Ok(path) = std::env::var("NVF_TEST_B42_KF") else { return };
        let bytes = std::fs::read(&path).unwrap();
        let schema = fnv_nif::schema::Schema::load_dir(std::path::Path::new("../../schemas/nif")).unwrap();
        let file = fnv_nif::NifFile::parse(&bytes, Some(&schema)).unwrap();
        let dec = fnv_nif::scene::Decoded::new(&file, &bytes, &schema);
        let clip = fnv_nif::anim::sequences(&file, &dec).first().map(nvf_assets::anim_play::Clip::from_sequence).unwrap();
        let a = read(std::path::Path::new(&path).file_stem().unwrap().to_str().unwrap(), &clip.tracks, &clip.text_keys, clip.stop).unwrap();
        // No prop of its own: the item's model is shown (boxed food, magazines, some chems).
        assert!(a.fingers.len() > 5 && a.use_seconds() > 0.3);
    }
}
