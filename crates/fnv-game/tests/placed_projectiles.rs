//! Projectiles scripts place (`fnv_game::nvse_proj`), ShowOff's create, destroy and
//! read-book events, what scripts changed of combat's records as the engine is told it, and
//! ITR's corner messages, on a synthetic plugin.

use crate::common::*;
use fnv_esm::{LoadOrder, Plugin, Schema};
use fnv_game::combat::CombatRequest;
use fnv_game::game::{Game, GameConfig, RunCtx};
use fnv_game::itr_corner::{CornerKind, CornerMessage};
use fnv_game::GameData;
use fnv_script::vm::XVal;
use fnv_script::FunctionTable;
use fnv_sim::{FormId, FormStore, RefTable, SimConfig, World};
use serde_json::Value as Json;

const CELL: u32 = 0x200;
const GUARD_REF: FormId = FormId(0x300);
const GUARD: u32 = 0x800;
const RIFLE: u32 = 0x810;
const LAUNCHER: u32 = 0x811;
/// Goes off when stepped on (proximity), as a mine.
const SPORES: u32 = 0x818;
/// Goes off by its own timer.
const FUSED: u32 = 0x819;
const BLAST: u32 = 0x820;
const BOOK: u32 = 0x821;
const CLIMATE: u32 = 0x822;

struct Fixture {
    data: GameData,
    forms: FormStore,
    refs: RefTable,
}

fn weap(id: u32, edid: &str) -> Vec<u8> {
    let data = [10i32.to_le_bytes().to_vec(), 100i32.to_le_bytes().to_vec(), 1.0f32.to_le_bytes().to_vec(), 40i16.to_le_bytes().to_vec(), vec![6]].concat();
    record(b"WEAP", 0, id, &[sub(b"EDID", z(edid)), sub(b"DATA", data), sub(b"DNAM", vec![0; 204])])
}

/// A lobbed explosive with the alternate trigger [documented: xEdit PROJ DATA].
fn proj(id: u32, edid: &str, proximity: f32, timer: f32) -> Vec<u8> {
    let mut d = vec![0u8; 84];
    d[0..2].copy_from_slice(&0b110u16.to_le_bytes());
    d[2..4].copy_from_slice(&2u16.to_le_bytes());
    d[28..32].copy_from_slice(&proximity.to_le_bytes());
    d[32..36].copy_from_slice(&timer.to_le_bytes());
    d[36..40].copy_from_slice(&BLAST.to_le_bytes());
    d[64..68].copy_from_slice(&LAUNCHER.to_le_bytes());
    record(b"PROJ", 0, id, &[sub(b"EDID", z(edid)), sub(b"DATA", d)])
}

fn npc(id: u32, edid: &str) -> Vec<u8> {
    let mut acbs = vec![0u8; 20];
    acbs.extend(0i16.to_le_bytes());
    acbs.extend(0u16.to_le_bytes());
    record(b"NPC_", 0, id, &[sub(b"EDID", z(edid)), sub(b"ACBS", acbs), sub(b"DATA", [100i32.to_le_bytes().to_vec(), vec![5; 7]].concat())])
}

fn placed(id: FormId, edid: &str, base: u32) -> Vec<u8> {
    record(b"ACHR", 0, id.0, &[sub(b"EDID", z(edid)), sub(b"NAME", base.to_le_bytes().to_vec()), sub(b"DATA", vec![0; 24])])
}

fn fixture() -> Fixture {
    let refs = [placed(FormId::PLAYER_REF, "PlayerREF", 0x7), placed(GUARD_REF, "GuardRef", GUARD)].concat();
    let cell = [
        record(b"CELL", 0, CELL, &[sub(b"EDID", z("TestCell"))]),
        group(CELL.to_le_bytes(), 6, &group(CELL.to_le_bytes(), 9, &refs)),
    ]
    .concat();
    // DATA: flags, the skill taught (Barter), value, weight.
    let book = [vec![0u8, 0], 1i32.to_le_bytes().to_vec(), 1f32.to_le_bytes().to_vec()].concat();
    let bytes = [
        tes4(),
        top(b"EXPL", &record(b"EXPL", 0, BLAST, &[sub(b"EDID", z("TestBlast"))])),
        top(b"WEAP", &[weap(RIFLE, "TestRifle"), weap(LAUNCHER, "TestLauncher")].concat()),
        top(b"PROJ", &[proj(SPORES, "TestSpores", 0.1, 3.0), proj(FUSED, "TestFused", 0.0, 2.0)].concat()),
        top(b"BOOK", &record(b"BOOK", 0, BOOK, &[sub(b"EDID", z("TestBook")), sub(b"DATA", book)])),
        top(b"CLMT", &record(b"CLMT", 0, CLIMATE, &[sub(b"EDID", z("TestClimate"))])),
        top(b"NPC_", &[npc(0x7, "Player"), npc(GUARD, "TestGuard")].concat()),
        top(b"CELL", &group(0i32.to_le_bytes(), 2, &group(0i32.to_le_bytes(), 3, &cell))),
    ]
    .concat();
    let plugins = vec![Plugin::parse(&bytes, "PlacedProjectiles.esm".into()).unwrap()];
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

fn game(f: &Fixture) -> Game<'_> {
    Game::new(&f.data, World::new(&f.forms, &f.refs, SimConfig::default()), GameConfig { strict: true, ..GameConfig::default() })
}

fn q(g: &mut Game, body: &str) -> XVal {
    g.run_query(&format!("Begin Function {{ }}\n{body}\nEnd\n"), RunCtx { self_ref: Some(FormId::PLAYER_REF), ..Default::default() })
        .unwrap_or_else(|e| panic!("{body}: {e}"))
}

fn num(g: &mut Game, expr: &str) -> f64 {
    match q(g, &format!("SetFunctionValue ({expr})")) {
        XVal::Num(n) => n,
        v => panic!("{expr}: {v:?}"),
    }
}

fn aux_ref(g: &mut Game, key: &str, idx: u32) -> u32 {
    match q(g, &format!("SetFunctionValue (PlayerREF.AuxVarGetRef \"{key}\" {idx})")) {
        XVal::Ref(r) => r,
        v => panic!("AuxVarGetRef {key}[{idx}]: {v:?}"),
    }
}

fn place(g: &mut Game, what: &str, then: &str) -> FormId {
    match q(g, &format!("ref r\nset r to GuardRef.PlaceAtMe {what} 1\n{then}\nSetFunctionValue r")) {
        XVal::Ref(r) => FormId(r),
        v => panic!("PlaceAtMe {what}: {v:?}"),
    }
}

fn bursts(g: &mut Game) -> Vec<(u32, u32, u32)> {
    std::mem::take(&mut g.combat_requests)
        .into_iter()
        .filter_map(|r| match r {
            CombatRequest::Burst { explosion, source, weapon, .. } => Some((explosion.0, source.0, weapon.0)),
            _ => None,
        })
        .collect()
}

fn listen(g: &mut Game) {
    for (event, key) in [("OnProjectileCreate", "new"), ("OnProjectileDestroy", "over")] {
        q(
            g,
            &format!(
                "SetEventHandlerAlt \"ShowOff:{event}\" (Begin Function {{ref rOwner, ref rWeapon}}\n\
                 PlayerREF.AuxVarSetRef \"*{key}\" (GetSelf) -1\n\
                 PlayerREF.AuxVarSetRef \"*{key}_by\" rOwner -1\n\
                 PlayerREF.AuxVarSetRef \"*{key}_with\" rWeapon -1\n\
                 End)"
            ),
        );
    }
}

#[test]
fn a_placed_projectile_goes_off_by_the_scripts_timer() {
    let f = fixture();
    let mut g = game(&f);
    listen(&mut g);
    let r = place(&mut g, "TestSpores", "r.SetProjectileRefSource PlayerREF\nr.SetProjectileRefWeapon TestRifle");
    assert_eq!((aux_ref(&mut g, "*new", 0), aux_ref(&mut g, "*new_by", 0), aux_ref(&mut g, "*new_with", 0)), (r.0, 0, LAUNCHER));
    // Nothing has set it off: it waits for whoever steps near.
    assert_eq!(g.placed_fuses().count(), 0);
    assert_eq!(num(&mut g, "(PlayerREF.AuxVarGetRef \"*new\" 0).GetDetonationTimer"), f64::from(f32::MAX));
    for _ in 0..5 {
        g.tick();
    }
    assert!(bursts(&mut g).is_empty());
    assert!(g.world.peek(r).is_some_and(|s| !s.deleted()));
    q(&mut g, &format!("ref r\nset r to PlayerREF.AuxVarGetRef \"*new\" 0\nr.SetDetonationTimer 0"));
    assert_eq!(g.placed_fuses().collect::<Vec<_>>(), [r]);
    g.tick();
    assert_eq!(bursts(&mut g), [(BLAST, FormId::PLAYER_REF.0, RIFLE)]);
    assert!(g.world.peek(r).is_none_or(|s| s.deleted()));
    assert_eq!((aux_ref(&mut g, "*over", 0), aux_ref(&mut g, "*over_by", 0), aux_ref(&mut g, "*over_with", 0)), (r.0, FormId::PLAYER_REF.0, RIFLE));
    assert_eq!(num(&mut g, "PlayerREF.AuxVarSize \"*over\""), 1.0);
    for _ in 0..5 {
        g.tick();
    }
    assert!(bursts(&mut g).is_empty(), "once");
}

#[test]
fn a_timed_explosive_burns_down_by_itself_and_one_taken_away_does_not() {
    let f = fixture();
    let mut g = game(&f);
    listen(&mut g);
    let step = g.cfg.frame_seconds;
    let r = place(&mut g, "TestFused", "");
    let gone = place(&mut g, "TestFused", "");
    assert!((num(&mut g, "(PlayerREF.AuxVarGetRef \"*new\" 0).GetDetonationTimer") - 2.0).abs() < 1e-6);
    for _ in 0..(1.9 / step) as usize {
        g.tick();
    }
    assert!(bursts(&mut g).is_empty());
    g.world.set_deleted(gone, true).unwrap();
    for _ in 0..(0.2 / step) as usize + 2 {
        g.tick();
    }
    assert_eq!(bursts(&mut g), [(BLAST, 0, LAUNCHER)], "nobody's, of the projectile's own weapon");
    let over = [aux_ref(&mut g, "*over", 0), aux_ref(&mut g, "*over", 1)];
    assert_eq!(over, [gone.0, r.0]);
}

#[test]
fn a_prevented_blast_is_asked_again() {
    let f = fixture();
    let mut g = game(&f);
    q(&mut g, "SetEventHandlerAlt \"ShowOff:OnPreProjectileExplode\" (Begin Function {}\nif PlayerREF.AuxVarGetFlt \"*let\" == 0\nSetFunctionValue 0\nendif\nEnd)");
    let r = place(&mut g, "TestSpores", "r.SetDetonationTimer 0");
    for _ in 0..3 {
        g.tick();
    }
    assert!(bursts(&mut g).is_empty());
    assert!(g.world.peek(r).is_some_and(|s| !s.deleted()));
    q(&mut g, "PlayerREF.AuxVarSetFlt \"*let\" 1");
    g.tick();
    assert_eq!(bursts(&mut g), [(BLAST, 0, LAUNCHER)]);
}

#[test]
fn a_fired_shot_is_announced_and_takes_another_weapon() {
    let f = fixture();
    let mut g = game(&f);
    listen(&mut g);
    let r = g.projectile_fired(FormId(SPORES), GUARD_REF, FormId(RIFLE), 10.0, [0.0; 3]).unwrap();
    assert_eq!((aux_ref(&mut g, "*new", 0), aux_ref(&mut g, "*new_by", 0), aux_ref(&mut g, "*new_with", 0)), (r.0, GUARD_REF.0, RIFLE));
    q(&mut g, "ref r\nset r to PlayerREF.AuxVarGetRef \"*new\" 0\nr.SetProjectileRefWeapon TestLauncher");
    assert_eq!(g.projectile_impact(r, FormId(0), None).unwrap().weapon, FormId(LAUNCHER));
    // A clone of a weapon is one too.
    let clone = q(&mut g, "ref r\nset r to PlayerREF.AuxVarGetRef \"*new\" 0\nref w\nset w to TempCloneForm TestRifle\nr.SetProjectileRefWeapon w\nSetFunctionValue w");
    assert_eq!(g.shot_of(r).map(|(by, with)| (by, XVal::Ref(with.0))), Some((GUARD_REF, clone)));
    q(&mut g, "ref r\nset r to PlayerREF.AuxVarGetRef \"*new\" 0\nr.SetProjectileRefWeapon TestLauncher");
    g.projectile_gone(r);
    assert_eq!(aux_ref(&mut g, "*over_with", 0), LAUNCHER);
    g.projectile_gone(r);
    assert_eq!(num(&mut g, "PlayerREF.AuxVarSize \"*over\""), 1.0, "once");
}

#[test]
fn the_engine_is_told_what_changed_of_the_records() {
    let f = fixture();
    let mut g = game(&f);
    let sigs: [&[u8; 4]; 2] = [b"WEAP", b"PROJ"];
    assert_eq!(g.field_changes_stamp(), 0);
    q(&mut g, "SetWeaponCritDamage 40 TestRifle\nSetBaseKarma 500 TestGuard");
    let first = g.field_changes_stamp();
    let changes = g.record_changes_since(0, &sigs);
    assert_eq!(changes.keys().copied().collect::<Vec<_>>(), [FormId(RIFLE)], "the actor's is not combat's");
    assert!(changes[&FormId(RIFLE)].iter().any(|(field, v)| field.starts_with("CRDT/") && *v == Ok(40.0)), "{changes:?}");
    // The same value again is no change; a clone is one from the start.
    q(&mut g, "SetWeaponCritDamage 40 TestRifle");
    assert_eq!(g.field_changes_stamp(), first);
    let XVal::Ref(clone) = q(&mut g, "SetFunctionValue (TempCloneForm TestSpores)") else { panic!("a clone") };
    let changes = g.record_changes_since(first, &sigs);
    assert_eq!(changes.keys().map(|f| f.0).collect::<Vec<_>>(), [clone]);
    assert_eq!(g.unclone(FormId(clone)), FormId(SPORES));
    // Another game's changes are its own.
    assert_ne!(game(&f).field_changes_session(), g.field_changes_session());
}

#[test]
fn base_karma_and_climate_files_are_as_scripts_set_them() {
    use fnv_game::crime::Alignment;
    let f = fixture();
    let mut g = game(&f);
    assert_eq!(g.kill_alignment(GUARD_REF), Alignment::Neutral);
    q(&mut g, "SetBaseKarma -5000 TestGuard");
    assert_eq!(g.kill_alignment(GUARD_REF), Alignment::VeryEvil);
    assert_eq!(num(&mut g, "GuardRef.GetActorValue Karma"), -5000.0);
    assert_eq!(g.climate_look(FormId(CLIMATE)), [None; 3]);
    q(&mut g, "SetClimateNightSkyModel TestClimate \"Sky\\stars_alt.nif\"\nSetClimateSunGlareTexture TestClimate \"Sky\\glare.dds\"");
    assert_eq!(g.climate_look(FormId(CLIMATE)), [None, Some("Sky\\glare.dds"), Some("Sky\\stars_alt.nif")]);
}

#[test]
fn a_skill_book_and_the_corner_messages_are_told_to_their_handlers() {
    let f = fixture();
    let mut g = game(&f);
    let message = || CornerMessage { text: "COMPLETED: a thing".into(), icon: "icons\\a.dds".into(), sound: "UIThing".into(), seconds: 4.0, kind: CornerKind::ObjectiveDone };
    // Nobody listens: nothing is kept for later.
    g.itr_corner_message(message());
    q(
        &mut g,
        "SetEventHandlerAlt \"ShowOff:OnReadBook\" (Begin Function {ref rBook}\n\
         PlayerREF.AuxVarSetRef \"*reader\" (GetSelf)\nPlayerREF.AuxVarSetRef \"*book\" rBook\nEnd)\n\
         SetEventHandler \"ITR:OnCornerMessage\" (Begin Function {string_var sText, int iType, string_var sIcon, string_var sSound, float fTime, int iMeta}\n\
         PlayerREF.AuxVarSetStr \"*said\" ($sText + \"|\" + $sIcon + \"|\" + $sSound) -1\n\
         PlayerREF.AuxVarSetFlt \"*time\" (fTime * 10 + iMeta)\nEnd)",
    );
    g.read_book(FormId::PLAYER_REF, FormId(BOOK)).expect("teaches a skill");
    assert_eq!((aux_ref(&mut g, "*reader", 0), aux_ref(&mut g, "*book", 0)), (FormId::PLAYER_REF.0, BOOK));
    g.itr_corner_message(message());
    g.tick();
    assert_eq!(q(&mut g, "SetFunctionValue (PlayerREF.AuxVarGetStr \"*said\" 0)"), XVal::Str("COMPLETED: a thing|icons\\a.dds|UIThing".into()));
    assert_eq!((num(&mut g, "PlayerREF.AuxVarSize \"*said\""), num(&mut g, "PlayerREF.AuxVarGetFlt \"*time\"")), (1.0, 42.0));
}
