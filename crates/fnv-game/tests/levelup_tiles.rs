//! The level-up menu's tiles for mods' scripts (`fnv_game::levelup_tiles`): rows at the
//! opening, what scripts change of them, clicks, and ShowLevelUpMenuEx. Own menu file, own
//! plugin.

use crate::common::*;
use fnv_esm::{LoadOrder, Plugin, Schema};
use fnv_game::game::{menus, Game, GameConfig, RunCtx};
use fnv_game::levelup::{self, PerkSheet, SkillSheet};
use fnv_game::levelup_tiles::{self as tiles, Pressed, Shown};
use fnv_game::{ui_loading, GameData};
use fnv_script::vm::XVal;
use fnv_script::FunctionTable;
use fnv_sim::{FormStore, RefTable, SimConfig, World};
use fnv_ui::MemSource;
use serde_json::Value as Json;

const PERKS: [(u32, &str, u8); 3] = [(0x900, "Alpha Perk", 1), (0x901, "Beta Perk", 1), (0x902, "Late Perk", 40)];
const FILE: &str = r"menus\levelup_menu.xml";
const LIST: &str = "LevelUpMenu/Wrap/LUM_MainRect/LUM_PerkList";

struct Fixture {
    data: GameData,
    forms: FormStore,
    refs: RefTable,
}

fn fixture() -> Fixture {
    let perks: Vec<u8> = PERKS
        .iter()
        // DATA: trait, least level, ranks, playable, hidden.
        .flat_map(|(id, name, level)| record(b"PERK", 0, *id, &[sub(b"EDID", z(&name.replace(' ', ""))), sub(b"FULL", z(name)), sub(b"DESC", z(&format!("About {name}."))), sub(b"DATA", vec![0, *level, 1, 1, 0])]))
        .collect();
    let npc = record(b"NPC_", 0, 0x7, &[sub(b"EDID", z("Player"))]);
    let every = record(b"GMST", 0, 0x910, &[sub(b"EDID", z("iLevelsPerPerk")), sub(b"DATA", 2i32.to_le_bytes().to_vec())]);
    let bytes = [tes4(), top(b"GMST", &every), top(b"PERK", &perks), top(b"NPC_", &npc)].concat();
    let plugins = vec![Plugin::parse(&bytes, "LevelUpTilesTest.esm".into()).unwrap()];
    let lo = LoadOrder::new(&plugins).unwrap();
    let schema = Schema::load_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../schemas/fnv")).unwrap();
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/script/functions.json");
    let j: Json = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    let table = FunctionTable::load(&p).unwrap();
    let forms = FormStore::build(&lo, &schema);
    let refs = RefTable::build(&lo, &schema);
    let data = GameData::build(&lo, &schema, table, &j, &refs);
    Fixture { data, forms, refs }
}

/// A level-up menu of our own with the original's names in it.
fn files() -> MemSource {
    MemSource::default().with(
        FILE,
        r#"<menu name="LevelUpMenu"><class>&LevelUpMenu;</class><_CurrentPage>0</_CurrentPage><_EndPage>1</_EndPage><_CurrPoints></_CurrPoints><_MaxPoints></_MaxPoints>
<rect name="Wrap"><rect name="LUM_MainRect">
<text name="LUM_Headline_Title"></text>
<hotrect name="LUM_SkillList"><_enabled>1</_enabled></hotrect>
<hotrect name="LUM_PerkList"><_enabled>1</_enabled></hotrect>
<image name="LUM_SelectionIcon"></image>
<rect name="Info"><text name="LUM_SelectionText"><id>4</id></text><text name="LUM_PointCounter"><id>5</id></text></rect>
<hotrect name="LUM_ResetButton"><id>6</id></hotrect><hotrect name="LUM_ContinueButton"><id>7</id></hotrect><hotrect name="LUM_BackButton"><id>8</id></hotrect>
</rect></rect>
<template name="LUM_SkillTemplate"><hotrect name="row"><text name="ListItemText"><string><copy src="parent()" trait="string"/></string></text><image name="LUM_Template_LeftArrow"><id>13</id></image><image name="LUM_Template_RightArrow"><id>14</id></image></hotrect></template>
<template name="LUM_PerkTemplate"><hotrect name="row"><_TextAlpha>255</_TextAlpha><text name="ListItemText"><string><copy src="parent()" trait="string"/></string><alpha><copy src="parent()" trait="_TextAlpha"/></alpha></text>
<image name="LUM_Template_ItemMarker"><filename>square_filled.dds</filename><visible><copy src="parent()" trait="_selected"/></visible></image></hotrect></template>
</menu>"#,
    )
}

fn game(f: &Fixture) -> Game<'_> {
    let world = World::new(&f.forms, &f.refs, SimConfig::default());
    let mut g = Game::new(&f.data, world, GameConfig { strict: true, ..GameConfig::default() });
    ui_loading::load(&mut g, Box::new(files()), [FILE.into()]);
    g.player.level = Some(6);
    g
}

fn q(g: &mut Game, body: &str) -> XVal {
    g.run_query(&format!("Begin Function {{ }}\n{body}\nEnd\n"), RunCtx::default()).unwrap_or_else(|e| panic!("{body}: {e}"))
}

fn aux(g: &mut Game, name: &str) -> f64 {
    match q(g, &format!("SetFunctionValue (Player.AuxVarGetFlt \"{name}\")")) {
        XVal::Num(x) => x,
        v => panic!("{name}: {v:?}"),
    }
}

/// The perks page with `sheet`, the row `selected` and its text.
fn perks_page(g: &mut Game, sheet: &PerkSheet, selected: usize) -> Shown {
    let mut s = Shown::perks(g, sheet);
    s.selected = selected;
    s.info = format!("text of {selected}");
    s.title = "Title".into();
    assert!(tiles::write(g, &s));
    tiles::focus(g, selected, false);
    g.ui_tree.update();
    s
}

/// A mod's menu-open script finds the skills' rows, by the skills' names, and what it writes
/// on them stays while the menu's own values change.
#[test]
fn the_rows_are_there_when_the_menu_opens() {
    let f = fixture();
    let mut g = game(&f);
    let skill = fnv_game::chargen::skill_name(&g, levelup::menu_skills(&g)[2]);
    let row = format!("LevelUpMenu/Wrap/LUM_MainRect/LUM_SkillList/{skill}");
    q(&mut g, &format!(
        "SetOnMenuOpenEventHandler (begin function {{int id}}\nPlayer.AuxVarSetFlt \"*Index\" (GetUIFloat \"{row}/listindex\")\nSetUIStringAlt \"{row}/string\" \"Marked\"\nend) 1 1027"
    ));
    levelup::open(&mut g);
    assert_eq!(aux(&mut g, "*Index"), 2.0, "{row}");
    let level = g.player_level() as i32;
    let mut sheet = SkillSheet::of_player(&mut g, level);
    assert!(sheet.points > 0 && sheet.raise(2));
    let s = Shown::skills(&g, &sheet, false);
    assert!(tiles::write(&mut g, &s));
    g.ui_tree.update();
    let seen = tiles::read(&g).unwrap();
    assert!(!seen.perks);
    assert_eq!((seen.rows.len(), seen.rows[2].text.as_str(), seen.most), (13, "Marked", sheet.points));
    assert_ne!(seen.rows[1].text, "Marked");
    let f = |g: &Game, t: &str| g.ui_tree.get_float(&format!("{row}/{t}")).unwrap();
    assert_eq!((f(&g, "_BaseValue"), f(&g, "_AddedValue")), (f64::from(sheet.start[2]), f64::from(sheet.value(2) - sheet.start[2])));
    assert_eq!((g.ui_tree.get_float("LevelUpMenu/_CurrPoints"), g.ui_tree.get_float("LevelUpMenu/_EndPage")), (Some(1.0), Some(1.0)));
}

/// What a script makes of the perks' rows, texts and count is what is drawn, until the menu
/// shows something else there.
#[test]
fn the_perks_rows_take_a_scripts_changes() {
    let f = fixture();
    let mut g = game(&f);
    levelup::open(&mut g);
    let mut sheet = PerkSheet::of_player(&mut g, 6);
    assert_eq!(sheet.available, [true, true, false], "the last asks for level 40");
    perks_page(&mut g, &sheet, 0);
    assert_eq!(g.ui_tree.get_float("LevelUpMenu/_CurrentPage"), Some(1.0));
    assert_eq!(q(&mut g, "SetFunctionValue (GetActiveUIComponentFullName)"), XVal::Str(format!("{LIST}/LUM_Perk:2")), "counted from the last");
    // The rows as Perk Scout walks them: the last without an index, then up from it.
    let alphas = ["LUM_Perk", "LUM_Perk:1", "LUM_Perk:2", "LUM_Perk:3"].map(|r| q(&mut g, &format!("SetFunctionValue (GetUIFloatAlt \"{LIST}/{r}/_TextAlpha\")")));
    assert_eq!(alphas, [128.0, 255.0, 255.0, -999.0].map(XVal::Num));
    assert_eq!(q(&mut g, &format!("SetFunctionValue (GetUIString \"{LIST}/LUM_Perk/string\")")), XVal::Str("Late Perk".into()));
    q(&mut g, &format!(
        "SetUIFloatAlt \"{LIST}/LUM_Perk/_TextAlpha\" 64\nSetUIStringAlt \"{LIST}/LUM_Perk/ListItemText/string\" \"Late Perk *\"\nSetUIStringAlt \"{LIST}/LUM_Perk:1/LUM_Template_ItemMarker/filename\" \"square.dds\"\nSetUIFloatAlt \"{LIST}/LUM_Perk:1/LUM_Template_ItemMarker/visible\" 1\nSetUIStringAlt \"LevelUpMenu/Wrap/LUM_MainRect/Info/LUM_SelectionText/string\" \"More\"\nSetUIFloat \"LevelUpMenu/_MaxPoints\" 0"
    ));
    let s = perks_page(&mut g, &sheet, 0);
    let seen = tiles::read(&g).unwrap();
    assert_eq!((seen.rows[2].text.as_str(), seen.rows[2].alpha), ("Late Perk *", 64.0));
    assert_eq!((seen.rows[1].mark.as_deref(), seen.rows[0].mark.as_deref()), (Some("square.dds"), None));
    assert_eq!((seen.info.as_str(), seen.most, seen.key), ("More", 0, Some(s.rows[0].key)));
    // Another row: its own text. Back on the first, the first's again, not the script's.
    perks_page(&mut g, &sheet, 1);
    assert_eq!(tiles::read(&g).unwrap().info, "text of 1");
    perks_page(&mut g, &sheet, 0);
    assert_eq!(tiles::read(&g).unwrap().info, "text of 0");
    // Two rows alike in their text: the second still shows its own, not what a script wrote.
    for i in [0, 1] {
        let mut same = Shown::perks(&g, &sheet);
        (same.selected, same.info) = (i, "alike".into());
        assert!(tiles::write(&mut g, &same));
        assert_eq!(tiles::read(&g).unwrap().info, "alike");
        q(&mut g, "SetUIStringAlt \"LevelUpMenu/Wrap/LUM_MainRect/Info/LUM_SelectionText/string\" \"More\"");
    }
    // A perk taken: its square.
    assert!(sheet.toggle(sheet.perks[0]));
    perks_page(&mut g, &sheet, 0);
    let seen = tiles::read(&g).unwrap();
    assert_eq!(seen.rows[0].mark.as_deref(), Some("square_filled.dds"));
    assert_eq!(g.ui_tree.get_float("LevelUpMenu/_CurrPoints"), Some(1.0));
}

/// With the perks' page to come its rows are there at the opening too, for the menu-open
/// scripts; what those made of them lasts to the page's first look, not past a turn back.
#[test]
fn the_perks_rows_are_there_at_the_opening_when_their_page_is_to_come() {
    let f = fixture();
    let mut g = game(&f);
    q(&mut g, &format!("SetOnMenuOpenEventHandler (begin function {{int id}}\nPlayer.AuxVarSetFlt \"*Alpha\" (GetUIFloatAlt \"{LIST}/LUM_Perk/_TextAlpha\")\nSetUIFloatAlt \"{LIST}/LUM_Perk/_TextAlpha\" 64\nend) 1 1027"));
    levelup::open(&mut g);
    assert_eq!((aux(&mut g, "*Alpha"), g.ui_tree.get_float("LevelUpMenu/_CurrentPage")), (128.0, Some(0.0)));
    let sheet = PerkSheet::of_player(&mut g, 6);
    let skills = SkillSheet::of_player(&mut g, 6);
    let last = |g: &Game| tiles::read(g).unwrap().rows[2].alpha;
    perks_page(&mut g, &sheet, 0);
    assert_eq!(last(&g), 64.0);
    let s = Shown::skills(&g, &skills, false);
    assert!(tiles::write(&mut g, &s));
    assert_eq!(tiles::read(&g).unwrap().rows.len(), 13);
    perks_page(&mut g, &sheet, 0);
    assert_eq!(last(&g), 128.0, "a new look at the page");
    // Level 5: no perks to come, no rows.
    let mut g = game(&f);
    g.player.level = Some(5);
    levelup::open(&mut g);
    assert_eq!(q(&mut g, &format!("SetFunctionValue (GetUIFloatAlt \"{LIST}/LUM_Perk/_TextAlpha\")")), XVal::Num(-999.0));
}

/// The scripts hear of a press on a row, an arrow or a button, and can hold the perk list.
#[test]
fn presses_reach_the_scripts_first() {
    let f = fixture();
    let mut g = game(&f);
    q(&mut g, &format!(
        "SetOnMenuClickEventHandler (begin function {{int iMenu, int iTile, string_var sName}}\nPlayer.AuxVarSetFlt \"*Tile\" iTile\nif iTile == 12\nSetUIFloat \"{LIST}/_enabled\" 0\nPlayer.AuxVarSetStr \"*Path\" (GetActiveUIComponentFullName)\nendif\nend) 1 \"LevelUpMenu\""
    ));
    levelup::open(&mut g);
    for (part, id) in [(Pressed::Plus(1), 14.0), (Pressed::Minus(3), 13.0), (Pressed::Reset, 6.0), (Pressed::Continue, 7.0), (Pressed::Back, 8.0)] {
        assert_eq!(tiles::clicked(&mut g, part), 1, "{part:?}");
        assert_eq!(aux(&mut g, "*Tile"), id, "{part:?}");
    }
    assert!(tiles::perks_enabled(&g));
    let sheet = PerkSheet::of_player(&mut g, 6);
    perks_page(&mut g, &sheet, 0);
    assert_eq!(tiles::clicked(&mut g, Pressed::Row(2)), 1);
    assert_eq!(q(&mut g, "SetFunctionValue (Player.AuxVarGetStr \"*Path\")"), XVal::Str(format!("{LIST}/LUM_Perk:0")), "the row pressed is the highlighted one");
    assert!(!tiles::perks_enabled(&g));
    // A script's own click on a tile is the menu's to act on.
    let reset = g.ui_tree.find_tile("LevelUpMenu/Wrap/LUM_MainRect/LUM_ResetButton").unwrap();
    let title = g.ui_tree.find_tile("LevelUpMenu/Wrap/LUM_MainRect/LUM_Headline_Title").unwrap();
    assert!(tiles::script_clicked(&mut g, reset) && !tiles::script_clicked(&mut g, title));
    assert_eq!(tiles::take_pressed(&mut g), [Pressed::Reset]);
    assert_eq!(tiles::take_pressed(&mut g), []);
}

/// Mode 0 is a look at the menu: no skill points, and the perks when one is due by the
/// setting as it stands at the call.
#[test]
fn show_level_up_menu_ex_browses() {
    let f = fixture();
    for (every, due) in [(1, true), (4, false)] {
        let mut g = game(&f);
        let r = q(&mut g, &format!(
            "SetNumericGameSetting \"iLevelsPerPerk\" {every}\nShowLevelUpMenuEx 0\nSetNumericGameSetting \"iLevelsPerPerk\" 2\nSetFunctionValue (GetActiveMenuMode)"
        ));
        assert_eq!(r, XVal::Num(1027.0));
        assert_eq!(g.player_level(), 6.0, "no level gained");
        let ask = g.showoff.b5.levelup.open_as.clone().unwrap();
        assert_eq!((ask.perks_only, ask.count, ask.then_perks), (false, Some(0), due), "every {every} levels");
        let seen = tiles::read(&g).unwrap();
        assert_eq!((seen.perks, seen.most, seen.rows.len()), (false, 0, 13));
        // Not over an open menu.
        g.showoff.b5.levelup.open_as = None;
        q(&mut g, "ShowLevelUpMenuEx 0");
        assert!(g.showoff.b5.levelup.open_as.is_none());
    }
    let mut g = game(&f);
    q(&mut g, "ShowLevelUpMenuEx 1");
    assert!(g.menu_open(menus::LEVEL_UP) && g.showoff.b5.levelup.open_as.is_none());
}

/// Without the menu's file nothing is written and nothing is read.
#[test]
fn no_menu_file_no_tiles() {
    let f = fixture();
    let world = World::new(&f.forms, &f.refs, SimConfig::default());
    let mut g = Game::new(&f.data, world, GameConfig::default());
    levelup::open(&mut g);
    let sheet = SkillSheet::of_player(&mut g, 2);
    let s = Shown::skills(&g, &sheet, true);
    assert!(!tiles::write(&mut g, &s) && tiles::read(&g).is_none());
    assert!(!tiles::holds_highlight(&g) && tiles::perks_enabled(&g));
    assert_eq!(tiles::clicked(&mut g, Pressed::Continue), 0);
}
