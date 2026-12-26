//! The game's console on a terminal's screen, for the terminal FNVVR Reborn stands in front of
//! the player while the console is open [observed: the fork owner's FNVVR fork, vr_console_screen.cpp
//! `buildXml`, vr_terminal_text.cpp; its `VrTerminalTextLayout`]: the terminal menu's two header
//! lines, twenty lines of output, the command line at the bottom behind `> ` and a block cursor
//! that blinks, in the terminal's font over its background. The engine puts the picture on the
//! monitor's glass (nvforever vr/console_terminal.rs).

use super::screen::{bright, spawn_background, spawn_scanlines, text_at, words, Faces, CANVAS, CHAR, LINE, MENU_HEADER_Y, MENU_X};
use crate::interface::at;
use bevy::prelude::*;

/// Characters to a line, and lines of output, on the screen.
pub const COLUMNS: usize = 44;
pub const ROWS: usize = 20;
/// What the command line starts with.
pub const PROMPT: &str = "> ";
/// The first line of output, below the header's two lines and an empty one.
const OUTPUT_TOP: f32 = MENU_HEADER_Y + 3.0 * LINE;
/// The command line's foot over the screen's, and the block cursor under its line's top.
const COMMAND_BOTTOM: f32 = 30.0;
const CURSOR: f32 = 17.0;
const CURSOR_DROP: f32 = 4.0;

/// What the screen shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConsolePage {
    /// The lines of output, wrapped, the newest last.
    pub output: Vec<String>,
    /// The command line with its prompt, and the column its cursor stands on.
    pub command: String,
    pub cursor: usize,
}

/// One line of the console on lines of `columns` characters, broken at the last space that
/// fits (Reborn's `vrWrapTerminalLines`).
pub fn wrapped(line: &str, columns: usize) -> Vec<String> {
    let mut rest: Vec<char> = line.trim_end_matches(['\n', '\r']).chars().map(|c| if c == '\t' { ' ' } else { c }).collect();
    let mut out = Vec::new();
    if columns == 0 {
        return out;
    }
    while rest.len() > columns {
        let space = rest[..=columns].iter().rposition(|c| *c == ' ').filter(|i| *i > 0);
        let (keep, skip) = space.map_or((columns, columns), |i| (i, i + 1));
        out.push(rest[..keep].iter().collect());
        rest.drain(..skip);
    }
    out.push(rest.into_iter().collect());
    out
}

/// The part of the command line shown and the cursor's column: a long command moves aside so
/// that the cursor stays on the screen (Reborn's `vrLayoutTerminalCommand`). `cursor` counts
/// characters.
pub fn command_line(prompt: &str, input: &str, cursor: usize, columns: usize) -> (String, usize) {
    let head = prompt.chars().count();
    // The cursor stands on the column after the last character too.
    let visible = columns.saturating_sub(head + 1).max(1);
    let chars: Vec<char> = input.chars().collect();
    let cursor = cursor.min(chars.len());
    let start = cursor.saturating_sub(visible);
    let shown: String = chars.iter().skip(start).take(visible).collect();
    (format!("{prompt}{shown}"), head + cursor - start)
}

/// The page's root on its camera.
#[derive(Component)]
pub struct ConsolePageRoot;

/// The block cursor, shown and hidden by the caller.
#[derive(Component)]
pub struct ConsoleCursor;

/// Draw `page` into the picture `camera` renders.
pub fn spawn(commands: &mut Commands, camera: Entity, faces: &Faces, page: &ConsolePage) -> Entity {
    let canvas = Rect::from_corners(Vec2::ZERO, CANVAS);
    let root = Node { overflow: Overflow::clip(), ..at(0.0, 0.0, CANVAS.x, CANVAS.y) };
    commands
        .spawn((ConsolePageRoot, root, UiTargetCamera(camera), Name::new("Console terminal screen")))
        .with_children(|c| {
            spawn_background(c, faces, canvas);
            let ink = bright();
            for (i, line) in [words::MENU_TITLE, words::MENU_COPYRIGHT].into_iter().enumerate() {
                let w = CHAR * line.chars().count() as f32;
                text_at(c, &faces.text, line, ((CANVAS.x - w) * 0.5).max(0.0), MENU_HEADER_Y + i as f32 * LINE, ink);
            }
            for (i, line) in page.output.iter().take(ROWS).enumerate() {
                text_at(c, &faces.text, line, MENU_X, OUTPUT_TOP + i as f32 * LINE, ink);
            }
            let command = CANVAS.y - LINE - COMMAND_BOTTOM;
            text_at(c, &faces.text, &page.command, MENU_X, command, ink);
            c.spawn((ConsoleCursor, at(MENU_X + page.cursor as f32 * CHAR, command + CURSOR_DROP, CURSOR, CURSOR), BackgroundColor(ink)));
            spawn_scanlines(c, faces, canvas);
        })
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_break_at_the_last_space_that_fits() {
        assert_eq!(wrapped("one two three", 7), ["one two", "three"]);
        assert_eq!(wrapped("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrapped("a\tb\r\n", 10), ["a b"]);
        assert_eq!(wrapped("", 10), [""]);
        // Letters outside ASCII are one column each.
        assert_eq!(wrapped("éé éé", 3), ["éé", "éé"]);
    }

    #[test]
    fn a_long_command_moves_aside_so_its_cursor_stays_on_the_screen() {
        assert_eq!(command_line(PROMPT, "tgm", 3, 44), ("> tgm".into(), 5));
        let (line, column) = command_line(PROMPT, &"x".repeat(100), 100, 44);
        assert_eq!((line.chars().count(), column), (43, 43));
        // Back at its start the first characters are shown again.
        assert_eq!(command_line(PROMPT, &"x".repeat(100), 0, 44).1, 2);
    }

    #[test]
    fn the_page_fits_the_screen() {
        assert!(OUTPUT_TOP + ROWS as f32 * LINE <= CANVAS.y - LINE - COMMAND_BOTTOM + 1.0);
        assert!(MENU_X + COLUMNS as f32 * CHAR <= CANVAS.x);
    }
}
