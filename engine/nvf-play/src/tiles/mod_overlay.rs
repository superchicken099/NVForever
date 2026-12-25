//! Tiles mods add to menus that NVForever draws by hand and has no tile drawing of: the two
//! terminal menus (`HackingMenu`, `ComputersMenu`) and the casino's games (`BlackJackMenu`,
//! `RouletteMenu`, `SlotMachineMenu`, `CaravanMenu`), and the level-up menu. The menu's file is in the tile tree
//! while the menu is open (`fnv_game::ui_loading::sync`), so a mod's UIO injection and its
//! scripts find what they look for; this module has the added tiles drawn over the hand-built
//! page (`super::draw::overlay_page`) and gives them the pointer and the keys
//! (`super::input::feed`) [design: docs/design/ui-tile-tree.md §6.2].
//!
//! The file's own tiles are not drawn: the hand-built page is. A mod may put its own page in
//! place of the terminal's by hiding the file's (`crate::terminal::ModPage`).
//!
//! The terminal's tiles are drawn into the terminal's own picture, whose canvas is the
//! menu's 960 x 720 units [observed: `hacking_depth_rect` 920 x 630 at 32, 48 in
//! `menus\hacking_menu.xml`, the place the hand-built page draws at], so they are on the
//! monitor in the window and on the terminal in the room in VR alike. The casino's are drawn
//! over the window's page, in the view's middle as every menu, and so are the level-up menu's
//! ([`Place::LevelUp`]), whose own tiles stand where the page draws them; the pointer and the
//! keys stay that menu's (`crate::levelup::tiles` tells the scripts of them), so a tile added
//! to it takes no click [design: no enabled mod seen adds one].

use fnv_game::Game;
use fnv_ui::input::HitCandidate;
use fnv_ui::{TileId, Ui};
use std::collections::HashSet;

/// Where a menu's added tiles are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The terminal's picture ([`crate::terminal::TerminalImage`]).
    Terminal,
    /// The window, over the hand-built page.
    Window,
    /// The same, over the level-up menu, which keeps the pointer.
    LevelUp,
}

/// The menus, by their MenuMode codes.
const MENUS: [(u16, Place); 7] = [
    (crate::terminal::MENU_HACKING, Place::Terminal),
    (crate::terminal::MENU_TERMINAL, Place::Terminal),
    (crate::slots::MENU_SLOTS, Place::Window),
    (crate::blackjack::MENU_BLACKJACK, Place::Window),
    (crate::roulette::MENU_ROULETTE, Place::Window),
    (crate::caravan::MENU_CARAVAN, Place::Window),
    (fnv_game::game::menus::LEVEL_UP, Place::LevelUp),
];

/// The stacking level in the window: over the casino's hand-built pages (106), under the
/// message box (`super::draw::MESSAGE_Z`) [design].
pub const WINDOW_Z: i32 = 107;
/// Over the level-up menu's page and its arrows [design].
pub const LEVEL_UP_Z: i32 = crate::interface::TOP_MENU_Z + 1;
/// The level in the terminal's picture: over the page's fills and the text on them
/// (`crate::terminal::screen`, 1 and 2) [design].
pub const TERMINAL_Z: i32 = 3;

/// An open menu with mods' tiles to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub menu: TileId,
    pub place: Place,
    /// No other menu lies over it: its tiles have the pointer and the keys.
    pub on_top: bool,
}

/// The open menu of [`MENUS`] that mods added tiles to, if one is open.
pub fn shown(game: &Game<'_>) -> Option<Shown> {
    game.ui_files.as_ref()?;
    let place = |code: Option<u16>| MENUS.iter().find(|(c, _)| Some(*c) == code);
    let (&(code, place), on_top) = place(game.menu).map(|m| (m, true)).or_else(|| place(game.menu_under).map(|m| (m, false)))?;
    let menu = game.ui_tree.menu(fnv_ui::value::menu_class_name(code)?)?;
    game.ui_tree.has_mod_added_tiles(menu).then_some(Shown { menu, place, on_top })
}

/// The places the pointer can hit: the mods' tiles only, where they are drawn. The file's
/// own are not on the screen, so nothing of them is hit [design].
pub fn hits(ui: &Ui, menu: TileId, measure: &fnv_ui::input::Measure<'_>) -> Vec<HitCandidate> {
    let mut added = HashSet::new();
    let mut stack = ui.mod_added_tiles(menu);
    while let Some(t) = stack.pop() {
        if added.insert(t) {
            stack.extend(ui.tile(t).children.iter().copied());
        }
    }
    let mut out = fnv_ui::input::hit_candidates_by_locus(ui, menu, measure);
    out.retain(|h| added.contains(&h.under));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnv_ui::MemSource;

    /// A menu file of the engine's with a mod's button injected into it by a UIO list.
    fn tree() -> (Ui, TileId) {
        let src = MemSource::default()
            .with("menus/some_menu.xml", "<menu name=\"HackingMenu\"><locus>&true;</locus><rect name=\"page\"><locus>&true;</locus><x>32</x><y>48</y><width>900</width><height>600</height><image name=\"own\"><target>&true;</target><width>900</width><height>600</height></image></rect></menu>")
            .with_loose("menus/prefabs/added.xml", "<hotrect name=\"board\"><locus>&true;</locus><x>100</x><y>200</y><width>50</width><height>40</height><hotrect name=\"key\"><id>2030</id><target>&true;</target><x>10</x><y>5</y><width>20</width><height>20</height></hotrect></hotrect>")
            .with("uio/public/list.txt", "added.xml::HackingMenu\ntrue");
        let mut ui = Ui::new();
        ui.configure_uio(&src, |_| false);
        let menu = ui.load_menu(&src, "menus\\some_menu.xml").unwrap();
        ui.update();
        (ui, menu)
    }

    #[test]
    fn only_the_mods_tiles_take_the_pointer() {
        let (ui, menu) = tree();
        let all = fnv_ui::input::hit_candidates_by_locus(&ui, menu, &fnv_ui::input::no_measure);
        assert!(all.iter().any(|h| ui.tile(h.under).name == "own"), "the file's own page takes one by its rules");
        let hits = hits(&ui, menu, &fnv_ui::input::no_measure);
        assert_eq!(hits.iter().map(|h| ui.tile(h.under).name.as_str()).collect::<Vec<_>>(), ["key"]);
        assert_eq!((hits[0].area.left, hits[0].area.top), (110.0, 205.0), "where it is drawn");
    }
}
