//! The console's keyboard in VR (vr/mod.rs): FNVVR Reborn puts "the game's console on a
//! terminal" with a keyboard in front of the player [observed: the user's FNVVR fork, README
//! "Name entry on a keyboard in front of you, the game's console on a terminal"]. Here the
//! console stays NVForever's own (nvf_play `console`, drawn on the interface panel like every
//! menu), and while it is open a keyboard is drawn above it (the console is along the
//! bottom of the screen) whose keys the laser presses
//! (nvf_play `ui_pointer`). A key sends the keyboard's own message (`KeyboardInput`: the
//! key's logical key and text), so the console types, deletes, runs the line and walks its
//! history as from a real keyboard [design].
//!
//! Keys: the digits and letters, the symbols console lines use (`. , _ - " ( ) = + * < >
//! ; ' / [ ]`), Shift (the next key in capitals, or its shifted symbol), Space, Back
//! (Backspace), Enter, ↑ and ↓ (the history), ← and → (the cursor), and Close (the
//! console's own toggle key, the grave accent).

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use nvf_play::ui_pointer::{Button, PointerState};

/// The keyboard's root, while the console is open.
#[derive(Component)]
pub struct ConsoleKeys;

/// A key of the keyboard.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsoleKey {
    Char(char),
    Shift,
    Space,
    Back,
    Enter,
    Up,
    Down,
    Left,
    Right,
    Close,
}

/// The rows of character keys; the last row is the special keys ([`special_row`]).
pub const ROWS: [&str; 4] = ["1234567890-=", "qwertyuiop[]", "asdfghjkl;'\"", "zxcvbnm,./_*"];

/// A key's character with Shift: a capital, or the US keyboard's shifted symbol.
pub fn shifted(c: char) -> char {
    match c {
        '1' => '!', '2' => '@', '3' => '#', '4' => '$', '5' => '%', '6' => '^', '7' => '&', '8' => '(', '9' => ')', '0' => '+',
        '-' => '<', '=' => '>', '[' => '{', ']' => '}', ';' => ':', ',' => '?', '.' => '|', '/' => '\\', '_' => '~', '*' => '`',
        c => c.to_ascii_uppercase(),
    }
}

/// The bottom row: its keys and their widths (in keys).
pub fn special_row() -> [(ConsoleKey, &'static str, f32); 9] {
    [
        (ConsoleKey::Shift, "Shift", 1.5),
        (ConsoleKey::Close, "Close", 1.5),
        (ConsoleKey::Space, "Space", 3.0),
        (ConsoleKey::Left, "<-", 1.0),
        (ConsoleKey::Right, "->", 1.0),
        (ConsoleKey::Up, "Up", 1.0),
        (ConsoleKey::Down, "Down", 1.0),
        (ConsoleKey::Back, "Back", 1.5),
        (ConsoleKey::Enter, "Enter", 1.5),
    ]
}

/// The keyboard message a key sends (`shift`: Shift was pressed before it); `None` for
/// Shift itself.
pub fn message(key: ConsoleKey, shift: bool, window: Entity) -> Option<KeyboardInput> {
    let (key_code, logical_key, text): (KeyCode, Key, Option<String>) = match key {
        ConsoleKey::Shift => return None,
        ConsoleKey::Char(c) => {
            let c = if shift { shifted(c) } else { c };
            (KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified), Key::Character(c.to_string().into()), Some(c.to_string()))
        }
        ConsoleKey::Space => (KeyCode::Space, Key::Space, Some(" ".into())),
        ConsoleKey::Back => (KeyCode::Backspace, Key::Backspace, None),
        ConsoleKey::Enter => (KeyCode::Enter, Key::Enter, None),
        ConsoleKey::Up => (KeyCode::ArrowUp, Key::ArrowUp, None),
        ConsoleKey::Down => (KeyCode::ArrowDown, Key::ArrowDown, None),
        ConsoleKey::Left => (KeyCode::ArrowLeft, Key::ArrowLeft, None),
        ConsoleKey::Right => (KeyCode::ArrowRight, Key::ArrowRight, None),
        ConsoleKey::Close => (KeyCode::Backquote, Key::Character("`".into()), None),
    };
    Some(KeyboardInput { key_code, logical_key, state: ButtonState::Pressed, text: text.map(Into::into), repeat: false, window })
}

/// The keyboard is drawn while the console is open, and its pressed keys are typed.
#[allow(clippy::too_many_arguments)]
pub fn console_keys(
    mut commands: Commands,
    console: Option<Res<nvf_play::console::Console>>,
    shown: Query<Entity, With<ConsoleKeys>>,
    keys: Query<(&PointerState, &ConsoleKey), Changed<PointerState>>,
    window: Query<Entity, With<PrimaryWindow>>,
    mut typed: MessageWriter<KeyboardInput>,
    mut shift: Local<bool>,
    mut said: Local<bool>,
) {
    let open = console.as_ref().is_some_and(|c| c.open);
    match (open, shown.single().ok()) {
        (true, None) => {
            spawn(&mut commands);
            *shift = false;
            if !*said {
                *said = true;
                info!("VR: the console's keyboard is above it, for the laser");
            }
            return;
        }
        (false, Some(e)) => {
            commands.entity(e).despawn();
            return;
        }
        (false, None) => return,
        (true, Some(_)) => {}
    }
    let Ok(window) = window.single() else { return };
    for (s, k) in &keys {
        if *s != PointerState::Pressed {
            continue;
        }
        info!("VR: console key {k:?} pressed");
        super::haptics::pulse(super::haptics::RIGHT, 0.15, 15);
        if *k == ConsoleKey::Shift {
            *shift = !*shift;
            continue;
        }
        if let Some(m) = message(*k, *shift, window) {
            let mut up = m.clone();
            up.state = ButtonState::Released;
            up.text = None;
            typed.write(m);
            typed.write(up);
        }
        *shift = false;
    }
}

fn spawn(commands: &mut Commands) {
    let amber = Color::srgb(1.0, 0.71, 0.26);
    let shade = Color::srgba(0.0, 0.0, 0.0, 0.85);
    let key = |p: &mut ChildSpawnerCommands, k: ConsoleKey, label: String, grow: f32| {
        p.spawn((
            Button,
            k,
            Node {
                flex_grow: grow,
                flex_basis: Val::Px(0.0),
                height: Val::Percent(100.0),
                border: UiRect::all(Val::Px(2.0)),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(shade),
            BorderColor::all(amber),
        ))
        .with_children(|b| {
            b.spawn((Text::new(label), TextFont { font_size: bevy::text::FontSize::Px(22.0), ..default() }, TextColor(amber), bevy::picking::Pickable::IGNORE));
        });
    };
    commands
        .spawn((
            ConsoleKeys,
            nvf_play::console::ConsolePart,
            PointerState::None,
            Name::new("VR console keyboard"),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(6.0),
                width: Val::Percent(88.0),
                top: Val::Percent(8.0),
                height: Val::Percent(36.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                ..default()
            },
            GlobalZIndex(125),
        ))
        .with_children(|root| {
            for row in ROWS {
                root.spawn(Node { flex_grow: 1.0, column_gap: Val::Px(6.0), ..default() }).with_children(|r| {
                    for c in row.chars() {
                        key(r, ConsoleKey::Char(c), c.to_string(), 1.0);
                    }
                });
            }
            root.spawn(Node { flex_grow: 1.0, column_gap: Val::Px(6.0), ..default() }).with_children(|r| {
                for (k, label, w) in special_row() {
                    key(r, k, label.to_string(), w);
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_send_what_a_keyboard_sends() {
        let w = Entity::PLACEHOLDER;
        let a = message(ConsoleKey::Char('a'), false, w).unwrap();
        assert_eq!(a.logical_key, Key::Character("a".into()));
        assert_eq!(a.text.as_deref(), Some("a"));
        let a = message(ConsoleKey::Char('a'), true, w).unwrap();
        assert_eq!(a.text.as_deref(), Some("A"));
        assert_eq!(message(ConsoleKey::Char('9'), true, w).unwrap().text.as_deref(), Some(")"));
        assert_eq!(message(ConsoleKey::Char('\''), false, w).unwrap().text.as_deref(), Some("'"));
        assert_eq!(message(ConsoleKey::Enter, false, w).unwrap().logical_key, Key::Enter);
        assert_eq!(message(ConsoleKey::Back, false, w).unwrap().key_code, KeyCode::Backspace);
        assert!(message(ConsoleKey::Shift, false, w).is_none());
    }

    #[test]
    fn the_keyboard_has_the_characters_console_lines_use() {
        let all: String = ROWS.concat();
        for c in "player.additem f 100 coc goodsprings \"x\" (1) = _ ;".chars().filter(|c| *c != ' ') {
            let plain = all.contains(c.to_ascii_lowercase());
            let by_shift = all.chars().any(|k| shifted(k) == c);
            assert!(plain || by_shift, "{c} cannot be typed");
        }
    }
}
