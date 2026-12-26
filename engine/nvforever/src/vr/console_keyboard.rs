//! The keyboard of the console's terminal in VR (vr/console_terminal.rs): where the keys of
//! the world's terminals (`textures\terminals\terminal01.dds` on `meshes\terminals\
//! terminal01.nif`) lie on the model, what they type, and the names, the lit key and the
//! Shift light drawn over them, as FNVVR Reborn has them [observed: the fork owner's FNVVR fork,
//! vr_terminal_keyboard.cpp, vr_terminal_keyboard_mount.h `VrTerminalKeyboardPlate`,
//! vr_terminal_image.cpp].
//!
//! The model's keys are blank. A sheet of the size of the key tops lies a hair over them with
//! the names printed on it; the key a laser points at is lighter, a pressed one darker with its
//! name pushed down. The sheet takes the light the keys take (its material is the keys' own
//! with this picture), and the orange light glows by itself.

use bevy::input::keyboard::{Key, KeyboardInput, NativeKeyCode};
use bevy::input::ButtonState;
use bevy::prelude::*;

/// A rectangle on the terminal's texture, texels: left, top, right, bottom.
pub type Texels = [f32; 4];

/// The keyboard's plate, and the part of it the key tops take.
pub const PLATE: Texels = [2.0, 287.0, 294.0, 386.0];
pub const KEY_TOPS: Texels = [46.0, 295.0, 249.0, 379.0];

/// The plane of the key tops in the frame of the model's `T01Keyboard01` node: the point of
/// texel (`AT.x`, `AT.y`), and a texel's step to the right and down.
const ORIGIN: Vec3 = Vec3::new(-2.86965, -16.88709, 4.16388);
const AT: Vec2 = Vec2::new(46.0643, 294.9954);
const RIGHT: Vec3 = Vec3::new(0.0, 0.166829, 0.0);
const DOWN: Vec3 = Vec3::new(0.166722, 0.0, -0.021101);

/// The light that shows Shift or Caps: its middle and radius, texels.
pub const LIGHT: Vec2 = Vec2::new(84.2, 364.0);
pub const LIGHT_RADIUS: f32 = 2.6;
/// How far its glow reaches, in its radius.
pub const GLOW: f32 = 3.0;

/// How far around a key its press reaches, texels.
const MARGIN: f32 = 0.6;
const KEY_WIDTH: f32 = 9.6;
const KEY_PITCH: f32 = 10.73;
const FUNCTION_ROW: [f32; 2] = [297.5, 306.25];
const ROWS: [[f32; 2]; 5] = [[313.5, 323.5], [325.0, 334.5], [336.0, 345.5], [347.0, 357.0], [359.0, 368.5]];

/// The point of a texel in the frame of `T01Keyboard01`, `lift` units over the key tops.
pub fn plate_point(u: f32, v: f32, lift: f32) -> Vec3 {
    ORIGIN + RIGHT * (u - AT.x) + DOWN * (v - AT.y) + out_of_keys() * lift
}

/// Out of the key tops.
pub fn out_of_keys() -> Vec3 {
    RIGHT.cross(-DOWN).normalize()
}

/// Where a ray in the frame of `T01Keyboard01` meets the plate from above: the texel and the
/// distance along `dir` (in its lengths).
pub fn plate_hit(origin: Vec3, dir: Vec3) -> Option<(Vec2, f32)> {
    let n = out_of_keys();
    let along = dir.dot(n);
    if along >= -1e-6 {
        return None;
    }
    let t = (ORIGIN - origin).dot(n) / along;
    if t <= 0.0 {
        return None;
    }
    let d = origin + dir * t - ORIGIN;
    // The two texel steps are at right angles.
    let at = AT + Vec2::new(d.dot(RIGHT) / RIGHT.length_squared(), d.dot(DOWN) / DOWN.length_squared());
    let [l, top, r, b] = PLATE;
    (at.x >= l && at.x <= r && at.y >= top && at.y <= b).then_some((at, t))
}

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// Types a character: plain, and with Shift.
    Char(char, char),
    Edit(Edit),
    Shift,
    Caps,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    PageUp,
    PageDown,
    Backspace,
    Delete,
    Enter,
    Home,
    End,
    Left,
    Up,
    Down,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalKey {
    pub does: Does,
    pub at: Texels,
    /// The name printed on it; a character key shows its character.
    pub name: Option<&'static str>,
}

/// Every key of the terminal, in the order they are looked for.
pub fn keys() -> &'static [TerminalKey] {
    static KEYS: std::sync::OnceLock<Vec<TerminalKey>> = std::sync::OnceLock::new();
    KEYS.get_or_init(|| {
        let span = |row: [f32; 2], l: f32, r: f32| [l, row[0], r, row[1]];
        let key = |does, at, name| TerminalKey { does, at, name: Some(name) };
        let chars = |out: &mut Vec<TerminalKey>, row: [f32; 2], left: f32, plain: &str, shifted: &str| {
            for (i, (a, b)) in plain.chars().zip(shifted.chars()).enumerate() {
                let l = left + i as f32 * KEY_PITCH;
                out.push(TerminalKey { does: Does::Char(a, b), at: span(row, l, l + KEY_WIDTH), name: None });
            }
        };
        let (f, r) = (FUNCTION_ROW, ROWS);
        let mut k = vec![
            key(Does::Edit(Edit::PageUp), span(f, 74.5, 86.25), "PGUP"),
            key(Does::Edit(Edit::PageDown), span(f, 86.75, 99.25), "PGDN"),
            key(Does::Close, span(f, 100.0, 111.75), "EXIT"),
            key(Does::Close, span(r[0], 55.6, 55.6 + KEY_WIDTH), "ESC"),
        ];
        chars(&mut k, r[0], 55.6 + KEY_PITCH, "1234567890-=", "!@#$%^&*()_+");
        k.push(key(Does::Edit(Edit::Backspace), span(r[0], 195.6, 211.9), "BACK"));
        k.push(key(Does::Edit(Edit::Delete), span(r[1], 56.2, 70.6), "DEL"));
        chars(&mut k, r[1], 72.5, "qwertyuiop[]\\", "QWERTYUIOP{}\\");
        k.push(key(Does::Caps, span(r[2], 56.0, 73.1), "CAPS"));
        chars(&mut k, r[2], 75.6, "asdfghjkl;'", "ASDFGHJKL:\"");
        k.push(key(Does::Edit(Edit::Enter), span(r[2], 193.1, 211.25), "ENTER"));
        k.push(key(Does::Shift, span(r[3], 56.0, 79.4), "SHIFT"));
        chars(&mut k, r[3], 80.6, "zxcvbnm,./", "ZXCVBNM<>?");
        k.push(key(Does::Shift, span(r[3], 188.1, 211.25), "SHIFT"));
        k.push(key(Does::Edit(Edit::Home), span(r[4], 55.6, 65.0), "HOME"));
        k.push(key(Does::Edit(Edit::End), span(r[4], 66.9, 76.2), "END"));
        k.push(key(Does::Char(' ', ' '), span(r[4], 91.2, 168.0), ""));
        k.push(key(Does::Edit(Edit::Left), span(r[4], 170.0, 179.4), "<"));
        k.push(key(Does::Edit(Edit::Up), span(r[4], 181.0, 190.6), "^"));
        k.push(key(Does::Edit(Edit::Down), span(r[4], 191.9, 200.6), "v"));
        k.push(key(Does::Edit(Edit::Right), span(r[4], 201.9, 211.0), ">"));
        k
    })
}

/// The key at a texel.
pub fn key_at(at: Vec2) -> Option<usize> {
    keys().iter().position(|k| {
        let [l, t, r, b] = k.at;
        at.x >= l - MARGIN && at.x <= r + MARGIN && at.y >= t - MARGIN && at.y <= b + MARGIN
    })
}

/// What the keyboard looks like.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct View {
    pub shift: bool,
    pub caps: bool,
    /// The keys a laser points at, and those pressed a moment ago.
    pub lit: [Option<usize>; 2],
    pub pressed: Option<usize>,
}

/// What a press types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed {
    Char(char),
    Edit(Edit),
    Close,
}

impl View {
    /// The character a key gives now: Caps turns the letters alone.
    pub fn char_of(&self, plain: char, shifted: char) -> char {
        let up = if plain.is_ascii_alphabetic() { self.shift != self.caps } else { self.shift };
        if up { shifted } else { plain }
    }

    /// A key is pressed: Shift holds for the next character, Caps until it is pressed again.
    pub fn press(&mut self, key: usize) -> Option<Typed> {
        self.pressed = Some(key);
        match keys().get(key)?.does {
            Does::Char(a, b) => {
                let c = self.char_of(a, b);
                self.shift = false;
                Some(Typed::Char(c))
            }
            Does::Edit(e) => Some(Typed::Edit(e)),
            Does::Shift => {
                self.shift = !self.shift;
                None
            }
            Does::Caps => {
                self.caps = !self.caps;
                None
            }
            Does::Close => Some(Typed::Close),
        }
    }
}

/// The keyboard's own messages of a press, down and up: what the console reads from a real
/// one. A character carries no key of its own, so none of the game's keys is pressed with it.
pub fn messages(typed: Typed, window: Entity) -> [KeyboardInput; 2] {
    let (key_code, logical_key, text) = match typed {
        Typed::Char(' ') => (KeyCode::Unidentified(NativeKeyCode::Unidentified), Key::Space, Some(' ')),
        Typed::Char(c) => (KeyCode::Unidentified(NativeKeyCode::Unidentified), Key::Character(c.to_string().into()), Some(c)),
        Typed::Close => (KeyCode::Escape, Key::Escape, None),
        Typed::Edit(e) => {
            let (code, key) = match e {
                Edit::PageUp => (KeyCode::PageUp, Key::PageUp),
                Edit::PageDown => (KeyCode::PageDown, Key::PageDown),
                Edit::Backspace => (KeyCode::Backspace, Key::Backspace),
                Edit::Delete => (KeyCode::Delete, Key::Delete),
                Edit::Enter => (KeyCode::Enter, Key::Enter),
                Edit::Home => (KeyCode::Home, Key::Home),
                Edit::End => (KeyCode::End, Key::End),
                Edit::Left => (KeyCode::ArrowLeft, Key::ArrowLeft),
                Edit::Up => (KeyCode::ArrowUp, Key::ArrowUp),
                Edit::Down => (KeyCode::ArrowDown, Key::ArrowDown),
                Edit::Right => (KeyCode::ArrowRight, Key::ArrowRight),
            };
            (code, key, None)
        }
    };
    let down = KeyboardInput { key_code, logical_key, state: ButtonState::Pressed, text: text.map(|c: char| c.to_string().into()), repeat: false, window };
    let up = KeyboardInput { state: ButtonState::Released, text: None, ..down.clone() };
    [down, up]
}

// ---- the sheet over the keys ---------------------------------------------------------------

/// Pixels of the sheet to a texel of the terminal's texture, and the sheet's size.
const SCALE: f32 = 4.0;
pub const SHEET: UVec2 = UVec2::new(812, 336);
/// Its smaller pictures, for a keyboard seen aslant: each half the last.
pub const SHEET_MIPS: u32 = 3;

/// The names' ink and how much of the key it covers.
const INK: [f32; 3] = [46.0, 43.0, 34.0];
const INK_ALPHA: f32 = 0.9;
/// A name's size (1 is the font's own), at least, and the share of the key it may take.
const CHAR_SCALE: f32 = 1.2;
const NAME_SCALE: f32 = 0.72;
const MIN_SCALE: f32 = 0.44;
const NAME_SHARE: f32 = 0.85;
/// A pressed key's name moves down so many pixels.
const PRESSED_SHIFT: f32 = 1.6;
/// The lit key takes this share of white and the pressed one of black: Reborn multiplies the
/// texture's display values (by 1.3 and 24 more, by 0.7), this blends in linear light
/// [design: worked out for the keys' middle tone].
const LIT: f32 = 0.38;
const PRESSED: f32 = 0.54;

/// The terminal's font as it is in its file ([`nvf_play::terminal::screen::glyph_coverage`]).
pub struct Ink {
    pub font: fnv_font::Font,
    pub size: UVec2,
    pub coverage: Vec<f32>,
}

impl Ink {
    /// The coverage at a point of the texture (0 to 1 each way), between its texels.
    fn at(&self, u: f32, v: f32) -> f32 {
        let (w, h) = (self.size.x as i32, self.size.y as i32);
        let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let texel = |dx: i32, dy: i32| {
            let (i, j) = ((x0 as i32 + dx).clamp(0, w - 1), (y0 as i32 + dy).clamp(0, h - 1));
            self.coverage.get((j * w + i) as usize).copied().unwrap_or(0.0)
        };
        let (fx, fy) = (x - x0, y - y0);
        (texel(0, 0) * (1.0 - fx) + texel(1, 0) * fx) * (1.0 - fy) + (texel(0, 1) * (1.0 - fx) + texel(1, 1) * fx) * fy
    }
}

/// A picture painted here: straight alpha, display colours.
pub(super) struct Sheet {
    size: UVec2,
    px: Vec<[f32; 4]>,
}

impl Sheet {
    pub fn new(size: UVec2) -> Sheet {
        Sheet { size, px: vec![[0.0; 4]; (size.x * size.y) as usize] }
    }

    /// The picture as RGBA bytes.
    pub fn bytes(&self) -> Vec<u8> {
        self.px.iter().flat_map(|p| [p[0].round() as u8, p[1].round() as u8, p[2].round() as u8, (p[3] * 255.0).round() as u8]).collect()
    }

    pub fn over(&mut self, x: usize, y: usize, colour: [f32; 3], alpha: f32) {
        let (w, h) = (self.size.x as usize, self.size.y as usize);
        if x >= w || y >= h || alpha <= 0.0 {
            return;
        }
        let p = &mut self.px[y * w + x];
        let a = alpha + p[3] * (1.0 - alpha);
        for (i, c) in colour.iter().enumerate() {
            p[i] = (c * alpha + p[i] * p[3] * (1.0 - alpha)) / a;
        }
        p[3] = a;
    }

    /// A rectangle in pixels, its edges soft by how much of the pixel it covers.
    pub fn fill(&mut self, [l, t, r, b]: [f32; 4], colour: [f32; 3], alpha: f32) {
        let cover = |lo: f32, hi: f32, i: usize| (hi.min(i as f32 + 1.0) - lo.max(i as f32)).clamp(0.0, 1.0);
        for y in t.max(0.0) as usize..=(b.max(0.0) as usize).min(self.size.y as usize - 1) {
            for x in l.max(0.0) as usize..=(r.max(0.0) as usize).min(self.size.x as usize - 1) {
                self.over(x, y, colour, alpha * cover(l, r, x) * cover(t, b, y));
            }
        }
    }

    /// `text` with its middle at (`cx`, `cy`), by the height of the capitals.
    fn print(&mut self, ink: &Ink, text: &str, cx: f32, cy: f32, widest: f32) {
        let wanted = if text.chars().count() > 1 { NAME_SCALE } else { CHAR_SCALE };
        let scale = wanted.min(widest / ink.font.width(text).max(1e-3)).max(MIN_SCALE);
        self.print_at(ink, text, Vec2::new(cx, cy), scale, INK, INK_ALPHA);
    }

    /// `text` with its middle at `at`, its font at `scale`.
    pub fn print_at(&mut self, ink: &Ink, text: &str, at: Vec2, scale: f32, colour: [f32; 3], alpha: f32) {
        let full = ink.font.width(text);
        if full <= 0.0 {
            return;
        }
        let (cx, cy) = (at.x, at.y);
        let base = cy + 0.5 * ink.font.glyph_of('A').ascent * scale;
        let mut x = cx - 0.5 * full * scale;
        for c in text.chars() {
            let g = ink.font.glyph_of(c);
            if g.drawn() {
                let (l, t) = (x + g.before * scale, base - g.ascent * scale);
                let (r, b) = (l + g.width * scale, t + g.height * scale);
                let [u0, v0, u1, v1] = g.uv;
                for py in t.floor().max(0.0) as usize..b.ceil().max(0.0) as usize {
                    for px in l.floor().max(0.0) as usize..r.ceil().max(0.0) as usize {
                        // Four samples a pixel: the names are drawn smaller than the font is.
                        let mut a = 0.0;
                        for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                            let (sx, sy) = ((px as f32 + dx - l) / (r - l), (py as f32 + dy - t) / (b - t));
                            if (0.0..1.0).contains(&sx) && (0.0..1.0).contains(&sy) {
                                a += ink.at(u0 + (u1 - u0) * sx, v0 + (v1 - v0) * sy) * 0.25;
                            }
                        }
                        self.over(px, py, colour, a * alpha);
                    }
                }
            }
            x += g.advance() * scale;
        }
    }
}

/// The sheet's picture for `view`: its levels one after the other, RGBA, display values.
pub fn paint(view: &View, ink: &Ink) -> Vec<u8> {
    let mut sheet = Sheet::new(SHEET);
    let place = |[l, t, r, b]: Texels| [(l - KEY_TOPS[0]) * SCALE, (t - KEY_TOPS[1]) * SCALE, (r - KEY_TOPS[0]) * SCALE, (b - KEY_TOPS[1]) * SCALE];
    for (i, k) in keys().iter().enumerate() {
        let at = place(k.at);
        if view.pressed == Some(i) {
            sheet.fill(at, [0.0; 3], PRESSED);
        } else if view.lit.contains(&Some(i)) {
            sheet.fill(at, [255.0; 3], LIT);
        }
        let own = match k.does {
            Does::Char(a, b) => view.char_of(a, b).to_string(),
            _ => String::new(),
        };
        let down = if view.pressed == Some(i) { PRESSED_SHIFT } else { 0.0 };
        sheet.print(ink, k.name.unwrap_or(&own), (at[0] + at[2]) * 0.5, (at[1] + at[3]) * 0.5 + down, (at[2] - at[0]) * NAME_SHARE);
    }
    let mut out = Vec::new();
    let (mut w, mut h, mut level) = (SHEET.x as usize, SHEET.y as usize, sheet.px);
    for i in 0..SHEET_MIPS {
        if i > 0 {
            // Half the size: four pixels to one, their colours by how much each covers.
            let mut half = Vec::with_capacity(w / 2 * (h / 2));
            for y in 0..h / 2 {
                for x in 0..w / 2 {
                    let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| level[(y * 2 + dy) * w + x * 2 + dx]);
                    let a: f32 = four.iter().map(|p| p[3]).sum();
                    let c = |i: usize| if a > 0.0 { four.iter().map(|p| p[i] * p[3]).sum::<f32>() / a } else { 0.0 };
                    half.push([c(0), c(1), c(2), a * 0.25]);
                }
            }
            (w, h, level) = (w / 2, h / 2, half);
        }
        out.extend(level.iter().flat_map(|p| [p[0].round() as u8, p[1].round() as u8, p[2].round() as u8, (p[3] * 255.0).round() as u8]));
    }
    out
}

/// The Shift light's picture: the light in the middle, its glow fading out to the edge.
pub const LIGHT_SIDE: u32 = 64;
pub fn paint_light() -> Vec<u8> {
    let n = LIGHT_SIDE as f32;
    let mut out = Vec::new();
    for y in 0..LIGHT_SIDE {
        for x in 0..LIGHT_SIDE {
            let d = Vec2::new(x as f32 + 0.5 - n * 0.5, y as f32 + 0.5 - n * 0.5).length() / (n * 0.5) * GLOW;
            let edge = (1.0 - (d - 1.0) * n * 0.5 / GLOW).clamp(0.0, 1.0);
            let glow = 0.6 * (1.0 - (d - 1.0) / (GLOW - 1.0)).clamp(0.0, 1.0);
            out.extend([255, 168, 64, (edge.max(glow.min(1.0)) * 255.0) as u8]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> usize {
        keys().iter().position(|k| k.name == Some(name)).unwrap()
    }

    fn typing(c: char) -> usize {
        keys().iter().position(|k| matches!(k.does, Does::Char(a, _) if a == c)).unwrap()
    }

    #[test]
    fn every_key_is_found_at_its_middle_and_lies_on_the_key_tops() {
        for (i, k) in keys().iter().enumerate() {
            let [l, t, r, b] = k.at;
            assert_eq!(key_at(Vec2::new((l + r) * 0.5, (t + b) * 0.5)), Some(i), "{k:?}");
            assert!(l >= KEY_TOPS[0] && r <= KEY_TOPS[2] && t >= KEY_TOPS[1] && b <= KEY_TOPS[3], "{k:?}");
        }
        assert_eq!(key_at(Vec2::new(20.0, 340.0)), None, "the plate beside the keys");
    }

    #[test]
    fn shift_holds_for_one_character_and_caps_turns_the_letters_alone() {
        let mut v = View::default();
        assert_eq!(v.press(typing('a')), Some(Typed::Char('a')));
        assert_eq!(v.press(named("SHIFT")), None);
        assert_eq!(v.press(typing('9')), Some(Typed::Char('(')));
        assert_eq!(v.press(typing('9')), Some(Typed::Char('9')), "Shift let go");
        assert_eq!(v.press(named("CAPS")), None);
        assert_eq!(v.press(typing('a')), Some(Typed::Char('A')));
        assert_eq!(v.press(typing('9')), Some(Typed::Char('9')));
        v.press(named("SHIFT"));
        assert_eq!(v.press(typing('a')), Some(Typed::Char('a')), "Shift under Caps");
        assert_eq!(v.press(named("ENTER")), Some(Typed::Edit(Edit::Enter)));
        assert_eq!(v.press(named("EXIT")), Some(Typed::Close));
    }

    #[test]
    fn every_character_of_a_console_line_can_be_typed() {
        for c in "player.additem f 100 coc \"x\" (1) == _ ; : [a] {b} + - * / < > ! ? ' , & | % # @ $ ^ \\".chars().filter(|c| *c != '|') {
            assert!(keys().iter().any(|k| matches!(k.does, Does::Char(a, b) if a == c || b == c)), "{c}");
        }
    }

    #[test]
    fn a_ray_down_onto_a_key_meets_it_and_one_from_below_does_not() {
        for (i, k) in keys().iter().enumerate() {
            let [l, t, r, b] = k.at;
            let on = plate_point((l + r) * 0.5, (t + b) * 0.5, 0.0);
            let from = on + out_of_keys() * 12.0 + Vec3::new(1.0, 2.0, 0.0);
            let (at, d) = plate_hit(from, (on - from).normalize()).unwrap();
            assert_eq!(key_at(at), Some(i));
            assert!((d - from.distance(on)).abs() < 1e-2);
            assert!(plate_hit(on - out_of_keys(), out_of_keys()).is_none());
        }
        assert!(out_of_keys().z > 0.9, "the keys face up in the keyboard's own frame");
    }

    #[test]
    fn a_character_carries_no_key_and_escape_closes() {
        let w = Entity::PLACEHOLDER;
        let [down, up] = messages(Typed::Char('E'), w);
        assert!(matches!(down.key_code, KeyCode::Unidentified(_)) && down.text.as_deref() == Some("E"));
        assert_eq!((up.state, up.text), (ButtonState::Released, None));
        assert_eq!(messages(Typed::Close, w)[0].key_code, KeyCode::Escape);
        assert_eq!(messages(Typed::Edit(Edit::PageUp), w)[0].logical_key, Key::PageUp);
    }

    #[test]
    fn the_lit_and_the_pressed_key_are_painted_and_the_picture_has_its_levels() {
        let ink = Ink { font: nvf_play::interface::plain_font(25.0, 17.0), size: UVec2::ONE, coverage: vec![0.0] };
        let (a, enter) = (typing('a'), named("ENTER"));
        let px = paint(&View { lit: [Some(a), None], pressed: Some(enter), ..default() }, &ink);
        assert_eq!(px.len(), (0..SHEET_MIPS).map(|i| ((SHEET.x >> i) * (SHEET.y >> i) * 4) as usize).sum::<usize>());
        let at = |k: usize| {
            let [l, t, r, b] = keys()[k].at;
            let (x, y) = ((((l + r) * 0.5 - KEY_TOPS[0]) * SCALE) as usize, (((t + b) * 0.5 - KEY_TOPS[1]) * SCALE) as usize);
            let i = (y * SHEET.x as usize + x) * 4;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        assert_eq!(at(a), [255, 255, 255, (LIT * 255.0).round() as u8]);
        assert_eq!(at(enter), [0, 0, 0, (PRESSED * 255.0).round() as u8]);
        assert_eq!(at(typing('k'))[3], 0);
    }
}
