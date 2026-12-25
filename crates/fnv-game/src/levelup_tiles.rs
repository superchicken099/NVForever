//! The level-up menu's tiles beside the menu NVForever draws by hand (levelup.md §10): the
//! rows, texts and points the original's program puts into `menus\levelup_menu.xml`, so a
//! mod's scripts find what they look for, and what the scripts changed of them.
//!
//! - **The rules and the drawing stay the engine's** (`nvf_play::levelup`): it says what the
//!   menu shows ([`Shown`]) before each frame's scripts ([`write`]) and draws what the tiles
//!   hold after them ([`read`]). A value is written when the menu's own changes, so what a
//!   script put there lasts until then (`Ui::write_changed`).
//! - **Opening**: the skills' rows, and the perks' when their page is to come, are there when
//!   the menu-open handlers run ([`opening`]), as a mod's handler counts on [observed: Perk
//!   Scout's names the skill rows anew and dims the perk rows in its
//!   SetOnMenuOpenEventHandler script, and says the menu is not one it knows without them].
//! - **The rows**: a skill's tile is named after the skill, a perk's `LUM_Perk` (the first
//!   without an index, then `LUM_Perk:1`, ...) with the `id` 12, one that cannot be taken at
//!   `_TextAlpha` 128 [observed: the paths, id and value Perk Scout's scripts read].
//! - **Clicks**: [`clicked`] fires the scripts' menu-click event for the part pressed before
//!   the menu acts; a handler that sets the perk list's `_enabled` 0 keeps the perk from
//!   being taken ([`perks_enabled`]) [observed: Perk Scout does so].

use crate::game::{menus, Game};
use crate::levelup::{PerkSheet, SkillSheet};
use fnv_ui::{MemSource, TileId, Ui, Value};

/// The menu's name [documented: levelup_menu.xml].
pub const MENU: &str = "LevelUpMenu";
const SKILL_LIST: &str = "LUM_SkillList";
const PERK_LIST: &str = "LUM_PerkList";
const ROW_TEXT: &str = "ListItemText";
const ROW_MARK: &str = "LUM_Template_ItemMarker";
/// A perk row's `id` [observed: the id Perk Scout's click handler takes for one].
const PERK_ROW_ID: f64 = 12.0;
/// The `_TextAlpha` of a perk that cannot be taken [observed: levelup.md §8; Perk Scout tells
/// such a row by it].
const FAINT: f64 = 128.0;

/// One row of the page shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The skill's code or the perk's form: the row's tile stays with it.
    pub key: u32,
    pub text: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// The value the menu opened with, and what was added in it.
    Skill { start: i32, added: i32 },
    Perk { taken: bool, faint: bool },
}

/// What the menu shows, of the engine's.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    /// The perks page, else the skills.
    pub perks: bool,
    /// The page shown is the last one.
    pub last: bool,
    /// The points or perks given out on the page, and the most.
    pub used: i32,
    pub most: i32,
    pub title: String,
    pub counter: String,
    pub rows: Vec<Row>,
    pub selected: usize,
    /// The chosen row's text and picture.
    pub info: String,
    pub icon: Option<String>,
}

impl Shown {
    /// The skills page of `sheet`, its texts left to the caller.
    pub fn skills(g: &Game<'_>, sheet: &SkillSheet, last: bool) -> Shown {
        let rows = sheet
            .skills
            .iter()
            .enumerate()
            .map(|(i, &s)| Row { key: u32::from(s), text: crate::chargen::skill_name(g, s), kind: Kind::Skill { start: sheet.start[i], added: sheet.value(i) - sheet.start[i] } })
            .collect();
        let left = sheet.remaining();
        Shown { perks: false, last, used: sheet.points - left, most: sheet.points, title: String::new(), counter: crate::levelup::skill_counter(left), rows, selected: 0, info: String::new(), icon: None }
    }

    /// The perks page of `sheet`, its texts left to the caller.
    pub fn perks(g: &Game<'_>, sheet: &PerkSheet) -> Shown {
        let rows = sheet
            .perks
            .iter()
            .zip(&sheet.available)
            .map(|(id, &can)| Row {
                key: id.0,
                text: crate::levelup::perk_row(&g.data.perks.get(id).map_or_else(|| id.to_string(), |d| d.name.clone()), g.player.perks.get(id).copied().unwrap_or(0)),
                kind: Kind::Perk { taken: sheet.chosen.contains(id), faint: !can },
            })
            .collect();
        Shown { perks: true, last: true, used: sheet.chosen.len() as i32, most: sheet.count as i32, title: String::new(), counter: crate::levelup::perk_counter(sheet.left()), rows, selected: 0, info: String::new(), icon: None }
    }
}

/// The rows made, and what was written last.
#[derive(Debug, Default)]
pub struct State {
    menu: Option<TileId>,
    skills: Vec<(u32, TileId)>,
    perks: Vec<(u32, TileId)>,
    /// The page and row the text was written for.
    of: Option<(bool, u32)>,
    /// The page the tiles stand for.
    page: Option<bool>,
    /// The rows are the opening's still, with what the scripts made of them then.
    opened: bool,
    /// Parts the scripts clicked (ClickMenuButton, ClickMenuTile), for the menu to take.
    pressed: Vec<Pressed>,
}

/// A part of the menu that can be pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    Reset,
    Continue,
    Back,
    /// A skill row's "+" and "−", or a perk's row, by its place in the list.
    Plus(usize),
    Minus(usize),
    Row(usize),
}

/// The first tile named `name` under `root`, wherever a mod's file puts it.
fn named(ui: &Ui, root: TileId, name: &str) -> Option<TileId> {
    let mut at = vec![root];
    while let Some(t) = at.pop() {
        let tile = ui.tile(t);
        if tile.name.eq_ignore_ascii_case(name) {
            return Some(t);
        }
        at.extend(tile.children.iter().rev().copied());
    }
    None
}

fn child(ui: &Ui, row: TileId, name: &str) -> Option<TileId> {
    ui.tile(row).children.iter().copied().find(|&c| ui.tile(c).name.eq_ignore_ascii_case(name))
}

fn text_of(ui: &Ui, tile: TileId) -> String {
    ui.tile(tile).get("string").map_or_else(String::new, |v| v.text())
}

/// Rows for `wanted` under `list`: a key's tile stays its own; the others go or are made.
fn rows(ui: &mut Ui, list: TileId, template: &str, had: &mut Vec<(u32, TileId)>, wanted: &[Row], name: impl Fn(&Row) -> String) -> bool {
    let same = had.len() == wanted.len() && had.iter().zip(wanted).all(|((k, t), w)| *k == w.key && ui.is_live(*t));
    if same {
        return true;
    }
    for (_, t) in had.drain(..) {
        ui.unload_tile(t);
    }
    for (i, w) in wanted.iter().enumerate() {
        // The template's includes were spliced in when the file was read.
        let Some(tile) = ui.add_code_tile_from_template_under(&MemSource::default(), list, template, Some(&name(w))) else { return false };
        ui.set_trait(tile, "listindex", Value::Num(i as f64));
        had.push((w.key, tile));
    }
    true
}

/// The rows as the menu opens, before its handlers run ([`crate::Game::open_menu`]): the
/// page the engine will show first.
pub(crate) fn opening(g: &mut Game<'_>) {
    if g.ui_tree.menu(MENU).is_none() {
        return;
    }
    let level = g.player_level() as i32;
    let ask = g.showoff.b5.levelup.open_as.clone();
    let mut shown = if ask.as_ref().is_some_and(|a| a.perks_only) {
        let mut sheet = PerkSheet::of_player(g, level);
        sheet.count = ask.as_ref().and_then(|a| a.count).unwrap_or(1).max(0) as usize;
        Shown::perks(g, &sheet)
    } else {
        let mut sheet = SkillSheet::of_player(g, level);
        if let Some(n) = ask.as_ref().and_then(|a| a.count) {
            sheet.points = n.max(0);
        }
        let more = ask.as_ref().map_or_else(|| crate::levelup::perk_due(g, level), |a| a.then_perks);
        Shown::skills(g, &sheet, !more)
    };
    shown.title = ask.and_then(|a| a.title).unwrap_or_else(|| crate::levelup::title(level));
    let later = (!shown.perks && !shown.last).then(|| {
        let sheet = PerkSheet::of_player(g, level);
        Shown::perks(g, &sheet).rows
    });
    if write(g, &shown) {
        if let Some(rows) = later {
            let mut st = std::mem::take(&mut g.other.levelup_tiles);
            perk_rows(&mut g.ui_tree, &rows, &mut st, false);
            g.ui_tree.update_values();
            g.other.levelup_tiles = st;
        }
        g.other.levelup_tiles.opened = true;
    }
}

/// The perks' rows and what each shows; `anew`: whatever the scripts made of them.
fn perk_rows(ui: &mut Ui, wanted: &[Row], st: &mut State, anew: bool) -> bool {
    let Some(list) = st.menu.and_then(|m| named(ui, m, PERK_LIST)) else { return false };
    if !rows(ui, list, "LUM_PerkTemplate", &mut st.perks, wanted, |_| "LUM_Perk".into()) {
        return false;
    }
    let mut put = |tile: TileId, name: &str, v: Value| {
        ui.write_changed(tile, name, v.clone());
        if anew && ui.tile(tile).get(name) != Some(&v) {
            ui.set_trait(tile, name, v);
        }
    };
    for ((_, tile), r) in st.perks.iter().zip(wanted) {
        let Kind::Perk { taken, faint } = r.kind else { continue };
        put(*tile, "string", Value::Str(r.text.clone()));
        put(*tile, "id", Value::Num(PERK_ROW_ID));
        put(*tile, "_selected", Value::Num(f64::from(u8::from(taken))));
        put(*tile, "_TextAlpha", Value::Num(if faint { FAINT } else { 255.0 }));
    }
    true
}

/// Put what the menu shows into its tiles. False without the menu's file, or with one that
/// has not the lists and row templates of the original's.
pub fn write(g: &mut Game<'_>, s: &Shown) -> bool {
    let mut st = std::mem::take(&mut g.other.levelup_tiles);
    let done = write_with(&mut g.ui_tree, s, &mut st);
    if !done {
        st = State::default();
    }
    g.other.levelup_tiles = st;
    done
}

fn write_with(ui: &mut Ui, s: &Shown, st: &mut State) -> bool {
    let Some(menu) = ui.menu(MENU) else { return false };
    if st.menu != Some(menu) {
        *st = State { menu: Some(menu), ..Default::default() };
    }
    let (Some(skill_list), Some(_)) = (named(ui, menu, SKILL_LIST), named(ui, menu, PERK_LIST)) else { return false };
    let turned = st.page != Some(s.perks);
    let opened = std::mem::take(&mut st.opened);
    // The perks' page after the skills' is a new look at the list: what a script made of
    // the rows for the look before does not hold, but what it made at the opening does.
    let made = if s.perks {
        perk_rows(ui, &s.rows, st, turned && !opened)
    } else {
        rows(ui, skill_list, "LUM_SkillTemplate", &mut st.skills, &s.rows, |r| r.text.clone())
    };
    if !made {
        return false;
    }
    let num = |v: i32| Value::Num(f64::from(v));
    let flag = |b: bool| Value::Num(f64::from(u8::from(b)));
    // A page's counts are its own: a script's of the page before do not hold on this one.
    let page = i32::from(s.perks);
    for (name, v) in [("_CurrentPage", page), ("_EndPage", if s.last { page } else { page + 1 }), ("_CurrPoints", s.used), ("_MaxPoints", s.most)] {
        ui.write_changed(menu, name, num(v));
        if turned && ui.tile(menu).get(name) != Some(&num(v)) {
            ui.set_trait(menu, name, num(v));
        }
    }
    st.page = Some(s.perks);
    for ((_, tile), r) in st.skills.iter().zip(s.rows.iter().filter(|_| !s.perks)) {
        let Kind::Skill { start, added } = r.kind else { continue };
        ui.write_changed(*tile, "string", Value::Str(r.text.clone()));
        for (name, v) in [("_BaseValue", start), ("_ExtraValue", 0), ("_AddedValue", added), ("_OverflowValue", 0)] {
            ui.write_changed(*tile, name, num(v));
        }
        ui.write_changed(*tile, "_DisplayString", Value::Str((start + added).to_string()));
    }
    let of = s.rows.get(s.selected).map(|r| (s.perks, r.key));
    for (name, text) in [("LUM_Headline_Title", &s.title), ("LUM_PointCounter", &s.counter), ("LUM_SelectionText", &s.info)] {
        let Some(t) = named(ui, menu, name) else { continue };
        ui.write_changed(t, "string", Value::Str(text.clone()));
        // Another row's text, whatever a script made of the one before.
        if name == "LUM_SelectionText" && of != st.of && text_of(ui, t) != *text {
            ui.set_trait(t, "string", Value::Str(text.clone()));
        }
    }
    st.of = of;
    if let Some(icon) = named(ui, menu, "LUM_SelectionIcon") {
        ui.write_changed(icon, "visible", flag(s.icon.is_some()));
        ui.write_changed(icon, "filename", Value::Str(s.icon.clone().unwrap_or_default()));
    }
    ui.update_values();
    true
}

/// The highlight on the chosen row, with the scripts' events for it, once the menu is open
/// and its rows and text are written. Whether it moved.
pub fn focus(g: &mut Game<'_>, selected: usize, by_key: bool) -> bool {
    let Some(tile) = row_tile(g, selected) else { return false };
    g.ui_pointer.active(&g.ui_tree) != Some(tile) && crate::ui_input::focus_tile(g, tile, by_key)
}

fn row_tile(g: &Game<'_>, i: usize) -> Option<TileId> {
    let st = &g.other.levelup_tiles;
    let rows = if st.page? { &st.perks } else { &st.skills };
    rows.get(i).map(|r| r.1).filter(|&t| g.ui_tree.is_live(t))
}

/// Whether the open menu's tiles have the highlight, which then stays with them on a frame
/// in which no menu drawn from tiles takes the pointer.
pub fn holds_highlight(g: &Game<'_>) -> bool {
    g.menu == Some(menus::LEVEL_UP) && g.other.levelup_tiles.menu.is_some_and(|m| g.ui_tree.is_live(m)) && !g.ui_pointer.pending()
}

fn part_tile(g: &Game<'_>, part: Pressed) -> Option<TileId> {
    let menu = g.other.levelup_tiles.menu.filter(|&m| g.ui_tree.is_live(m))?;
    let ui = &g.ui_tree;
    match part {
        Pressed::Reset => named(ui, menu, "LUM_ResetButton"),
        Pressed::Continue => named(ui, menu, "LUM_ContinueButton"),
        Pressed::Back => named(ui, menu, "LUM_BackButton"),
        Pressed::Row(i) => row_tile(g, i),
        Pressed::Plus(i) => child(ui, row_tile(g, i)?, "LUM_Template_RightArrow"),
        Pressed::Minus(i) => child(ui, row_tile(g, i)?, "LUM_Template_LeftArrow"),
    }
}

/// The player presses a part of the drawn menu: the scripts' menu-click event for its tile,
/// before the menu acts. How many handlers ran.
pub fn clicked(g: &mut Game<'_>, part: Pressed) -> usize {
    let Some(tile) = part_tile(g, part) else { return 0 };
    if let Pressed::Row(i) = part {
        // The row pressed is the highlighted one for the handler (GetActiveUIComponentFullName).
        focus(g, i, false);
    }
    let ui = &g.ui_tree;
    let (path, id, name) = (ui.indexed_path_of(tile), crate::ui_input::tile_id(ui, tile), ui.indexed_name_of(tile));
    g.jip_menu_click(MENU, &path, f64::from(menus::LEVEL_UP), id, &name)
}

/// A script's click on one of the menu's tiles, fired already: the menu's to take
/// ([`take_pressed`]). Whether it is one.
pub fn script_clicked(g: &mut Game<'_>, tile: TileId) -> bool {
    let st = &g.other.levelup_tiles;
    let n = if st.page == Some(true) { st.perks.len() } else { st.skills.len() };
    let rows = (0..n).flat_map(|i| [Pressed::Row(i), Pressed::Plus(i), Pressed::Minus(i)]);
    let Some(part) = [Pressed::Reset, Pressed::Continue, Pressed::Back].into_iter().chain(rows).find(|&p| part_tile(g, p) == Some(tile)) else { return false };
    g.other.levelup_tiles.pressed.push(part);
    true
}

pub fn take_pressed(g: &mut Game<'_>) -> Vec<Pressed> {
    std::mem::take(&mut g.other.levelup_tiles.pressed)
}

/// Whether the perk list takes clicks: a script's `_enabled` 0 on it says no.
pub fn perks_enabled(g: &Game<'_>) -> bool {
    let Some(menu) = g.other.levelup_tiles.menu.filter(|&m| g.ui_tree.is_live(m)) else { return true };
    named(&g.ui_tree, menu, PERK_LIST).is_none_or(|l| g.ui_tree.tile(l).get("_enabled").is_none_or(Value::truthy))
}

/// A row as the tiles hold it after the scripts.
#[derive(Debug, Clone, PartialEq)]
pub struct RowSeen {
    pub text: String,
    /// Its text's opacity, 0-255.
    pub alpha: f64,
    /// The small square's picture, when it shows.
    pub mark: Option<String>,
}

/// The menu as the tiles hold it after the scripts: what is to be drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Seen {
    pub perks: bool,
    /// The row the text is of.
    pub key: Option<u32>,
    pub most: i32,
    pub title: String,
    pub counter: String,
    pub info: String,
    pub rows: Vec<RowSeen>,
}

pub fn read(g: &Game<'_>) -> Option<Seen> {
    let st = &g.other.levelup_tiles;
    let menu = st.menu.filter(|&m| g.ui_tree.is_live(m))?;
    let ui = &g.ui_tree;
    let perks = st.page?;
    let seen = |&(_, t): &(u32, TileId)| {
        let text = child(ui, t, ROW_TEXT);
        let mark = child(ui, t, ROW_MARK).filter(|&m| ui.tile(m).get("visible").is_some_and(Value::truthy));
        RowSeen {
            text: text.map_or_else(|| text_of(ui, t), |x| text_of(ui, x)),
            alpha: text.and_then(|x| ui.tile(x).get("alpha").map(Value::num)).unwrap_or(255.0),
            mark: mark.and_then(|m| ui.tile(m).get("filename").map(|v| v.text())),
        }
    };
    let text = |name: &str| named(ui, menu, name).map_or_else(String::new, |t| text_of(ui, t));
    Some(Seen {
        perks,
        key: st.of.map(|(_, k)| k),
        most: ui.tile(menu).get("_MaxPoints").map_or(0, |v| v.num() as i32),
        title: text("LUM_Headline_Title"),
        counter: text("LUM_PointCounter"),
        info: text("LUM_SelectionText"),
        rows: (if perks { &st.perks } else { &st.skills }).iter().map(seen).collect(),
    })
}
