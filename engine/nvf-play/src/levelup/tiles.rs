//! The level-up menu's tiles for mods' scripts (`fnv_game::levelup_tiles`, levelup.md §10):
//! what the menu shows is put into them before the scripts run ([`write`]), and what the
//! scripts made of them is drawn ([`read`], [`show`]). The rules stay [`super::model`]'s.

use super::model::{LevelUp, Page, View};
use super::{with_game, LevelUpMenu, Op};
use crate::script::ScriptState;
use crate::sim::SimState;
use bevy::prelude::*;
use fnv_game::levelup_tiles::{self as rules, Pressed, Seen, Shown};
use fnv_game::Game;

/// How a script's click is told from the player's: its events have run.
pub(super) const SCRIPT: &str = "a script's click";

/// What `m` shows, for its tiles.
fn shown(m: &LevelUp, g: &mut Game) -> Shown {
    let view = m.view(g);
    let mut s = match (&m.page, &m.perks) {
        (Page::Perks, Some(p)) => Shown::perks(g, p),
        _ => Shown::skills(g, &m.skills, !(m.perk_due || m.preview_perks)),
    };
    s.title = view.title;
    s.counter = view.counter;
    s.info = view.info;
    s.icon = view.icon;
    s.selected = m.selected;
    s
}

/// The open menu into its tiles, before the pointer's step and the scripts.
pub(crate) fn write(st: Res<LevelUpMenu>, script: Option<ResMut<ScriptState>>, sim: Option<ResMut<SimState>>) {
    let Some(m) = st.open.as_ref().filter(|_| !st.answered) else { return };
    let (Some(mut script), Some(mut sim)) = (script, sim) else { return };
    with_game(&mut script, &mut sim, |g| {
        if g.ui_files.is_none() {
            return;
        }
        let s = shown(m, g);
        if rules::write(g, &s) {
            rules::focus(g, s.selected, st.by_key);
        }
    });
}

/// The tiles after the scripts: what is drawn, and the count a script set (`_MaxPoints`).
pub(super) fn read(st: ResMut<LevelUpMenu>, script: Option<Res<ScriptState>>) {
    if st.open.is_none() || st.answered {
        return;
    }
    let seen = script.as_ref().and_then(|s| s.rt.as_ref()).and_then(|rt| rules::read(&rt.game));
    if st.seen == seen {
        return;
    }
    let st = st.into_inner();
    if let Some((m, seen)) = st.open.as_mut().zip(seen.as_ref()) {
        take_count(m, seen);
    }
    st.seen = seen;
    st.dirty = true;
}

/// A script's `_MaxPoints` is the page's count.
fn take_count(m: &mut LevelUp, seen: &Seen) {
    if seen.perks != (m.page == Page::Perks) {
        return;
    }
    let most = seen.most.max(0);
    match m.perks.as_mut() {
        Some(p) => {
            if p.count != most as usize {
                info!("levelup: a script sets the perks to take to {most}");
                p.count = most as usize;
                if p.chosen.len() > p.count {
                    p.chosen.clear();
                }
            }
        }
        None if m.skills.points != most => {
            info!("levelup: a script sets the skill points to {most}");
            m.skills.points = most;
            if m.skills.remaining() < 0 {
                m.skills.reset();
            }
        }
        None => {}
    }
}

/// What the tiles hold over what the menu shows.
pub(super) fn show(m: &LevelUp, view: &mut View, seen: &Seen) {
    if seen.perks != (view.page == Page::Perks) || seen.rows.len() != view.rows.len() {
        return;
    }
    for (r, t) in view.rows.iter_mut().zip(&seen.rows) {
        r.text.clone_from(&t.text);
        if seen.perks {
            r.seen = Some((t.alpha as f32, t.mark.clone()));
        }
    }
    view.title.clone_from(&seen.title);
    view.counter.clone_from(&seen.counter);
    // The text is of the row it was written for; a row chosen since shows its own.
    let key = match &m.perks {
        Some(p) => p.perks.get(m.selected).map(|id| id.0),
        None => m.skills.skills.get(m.selected).map(|&s| u32::from(s)),
    };
    if key.is_some() && key == seen.key {
        view.info.clone_from(&seen.info);
    }
}

/// The part of the menu an op presses, when it can be pressed: a hidden arrow, a dim button
/// takes no click.
fn part(m: &LevelUp, op: &Op) -> Option<Pressed> {
    let perks = m.page == Page::Perks;
    match op {
        Op::Continue => m.can_continue().then_some(Pressed::Continue),
        Op::Back => (perks && !m.perks_only).then_some(Pressed::Back),
        Op::Reset => Some(Pressed::Reset),
        Op::Click(i) if perks && *i < m.rows() => Some(Pressed::Row(*i)),
        Op::Raise(r) if !perks => Some(r.unwrap_or(m.selected)).filter(|&i| i < m.rows() && m.skills.can_raise(i)).map(Pressed::Plus),
        Op::Lower(r) if !perks => Some(r.unwrap_or(m.selected)).filter(|&i| i < m.rows() && m.skills.can_lower(i)).map(Pressed::Minus),
        _ => None,
    }
}

/// The scripts hear of a press before the menu acts. Whether it may: a perk not while a
/// script holds its list.
pub(super) fn press(m: &LevelUp, script: &mut ScriptState, sim: &mut SimState, op: &Op) -> bool {
    let Some(part) = part(m, op) else { return true };
    let may = with_game(script, sim, |g| {
        rules::clicked(g, part);
        !matches!(part, Pressed::Row(_)) || rules::perks_enabled(g)
    });
    if may == Some(false) {
        info!("levelup: a script keeps the perk from being taken");
    }
    may.unwrap_or(true)
}

/// The scripts' own clicks on the menu's tiles, as ops.
pub(super) fn script_presses(script: &mut ScriptState, sim: &mut SimState) -> Vec<Op> {
    let pressed = with_game(script, sim, rules::take_pressed).unwrap_or_default();
    let op = |p| match p {
        Pressed::Reset => Op::Reset,
        Pressed::Continue => Op::Continue,
        Pressed::Back => Op::Back,
        Pressed::Plus(i) => Op::Raise(Some(i)),
        Pressed::Minus(i) => Op::Lower(Some(i)),
        Pressed::Row(i) => Op::Click(i),
    };
    pressed.into_iter().map(op).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::levelup::model::RowView;
    use fnv_game::levelup::{PerkSheet, SkillSheet};
    use fnv_game::levelup_tiles::RowSeen;
    use fnv_sim::FormId;

    fn menu(perks: bool) -> LevelUp {
        let mut m = LevelUp::new(4, SkillSheet::new(vec![32, 34], vec![17, 100], vec![1, 1], 3), true);
        if perks {
            m.page = Page::Perks;
            m.perks = Some(PerkSheet { perks: vec![FormId(1), FormId(2)], available: vec![true, false], chosen: Default::default(), count: 1 });
        }
        m
    }

    fn view(m: &LevelUp) -> View {
        let row = |t: &str| RowView { text: t.into(), value: None, minus: false, plus: false, marked: false, dim: false, seen: None };
        View {
            page: m.page,
            title: "t".into(),
            rows: vec![row("a"), row("b")],
            selected: m.selected,
            scroll: 0,
            text_scroll: 0,
            icon: None,
            info: "own".into(),
            counter: "c".into(),
            next: "Done",
            next_on: true,
            back: true,
            hover: None,
            labels: Default::default(),
        }
    }

    fn seen(perks: bool, key: u32, most: i32) -> Seen {
        let row = |t: &str, alpha, mark: Option<&str>| RowSeen { text: t.into(), alpha, mark: mark.map(Into::into) };
        Seen { perks, key: Some(key), most, title: "T".into(), counter: "C".into(), info: "script's".into(), rows: vec![row("A", 200.0, Some("square.dds")), row("B", 64.0, None)] }
    }

    /// A script's rows are drawn on the page they were read for, its text on the row it was
    /// written for.
    #[test]
    fn a_scripts_rows_and_text_are_shown_where_they_belong() {
        let m = menu(true);
        let mut v = view(&m);
        show(&m, &mut v, &seen(true, 1, 1));
        assert_eq!((v.rows[0].text.as_str(), v.rows[0].seen.clone()), ("A", Some((200.0, Some("square.dds".to_string())))));
        assert_eq!((v.rows[1].seen.clone(), v.info.as_str(), v.counter.as_str()), (Some((64.0, None)), "script's", "C"));
        // Of the row chosen before this one: its own text stays.
        let mut v = view(&m);
        show(&m, &mut v, &seen(true, 2, 1));
        assert_eq!((v.rows[0].text.as_str(), v.info.as_str()), ("A", "own"));
        // Of the other page: nothing.
        let mut v = view(&m);
        show(&m, &mut v, &seen(false, 1, 1));
        assert_eq!(v, view(&m));
    }

    #[test]
    fn a_scripts_count_is_the_pages() {
        let mut m = menu(true);
        m.perks.as_mut().unwrap().toggle(FormId(1));
        take_count(&mut m, &seen(false, 1, 9));
        assert_eq!(m.perks.as_ref().unwrap().count, 1, "read on the other page");
        take_count(&mut m, &seen(true, 1, 0));
        let p = m.perks.as_ref().unwrap();
        assert_eq!((p.count, p.chosen.len()), (0, 0));
        assert!(m.can_continue(), "none to take");
        let mut m = menu(false);
        assert!(m.skills.raise(0) && m.skills.raise(0));
        take_count(&mut m, &seen(false, 32, 5));
        assert_eq!((m.skills.points, m.skills.remaining()), (5, 3));
        take_count(&mut m, &seen(false, 32, 1));
        assert_eq!((m.skills.points, m.skills.remaining()), (1, 1), "more given out than there are: none are");
    }

    /// Only what can be pressed is a press for the scripts.
    #[test]
    fn a_press_is_of_a_part_that_takes_one() {
        let m = menu(false);
        assert_eq!(part(&m, &Op::Raise(None)), Some(Pressed::Plus(0)));
        assert_eq!(part(&m, &Op::Raise(Some(1))), None, "at its most");
        assert_eq!(part(&m, &Op::Lower(Some(0))), None, "nothing added");
        assert_eq!(part(&m, &Op::Click(0)), None, "a skill's row takes no press");
        assert_eq!((part(&m, &Op::Continue), part(&m, &Op::Back)), (None, None));
        assert_eq!(part(&m, &Op::Reset), Some(Pressed::Reset));
        let mut m = menu(true);
        assert_eq!((part(&m, &Op::Click(1)), part(&m, &Op::Click(2)), part(&m, &Op::Back)), (Some(Pressed::Row(1)), None, Some(Pressed::Back)));
        assert_eq!((part(&m, &Op::Step(1)), part(&m, &Op::Raise(None))), (None, None));
        m.perks_only = true;
        assert_eq!(part(&m, &Op::Back), None);
    }
}
