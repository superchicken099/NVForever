//! JIP's live-projectile functions over the shots in flight: GetProjectileRef… and
//! SetProjectileRef… speed multiplier, damage and source, the lifetime, distance and
//! weapon [documented: their pages; observed: proj1, the peer's capture of 2026-10-27].
//!
//! The engine fires and flies the shots (`nvf_play::combat`); for each one it asks the rules
//! for a temporary reference of the shot's PROJ base ([`Game::projectile_fired`]), which a
//! script finds with GetFirstRef 51 in the frame the shot is fired, says each frame how far
//! it has gone, takes back what a script set, and removes the reference when the shot has
//! landed or expired.
//!
//! Known difference: a script's FireWeapon shot is fired at the engine's next frame
//! (`CombatRequest::Fire`), so a walk finds it one frame later than the original did
//! [observed: proj1, GetFirstRef 51 found it in FireWeapon's own frame].

use crate::game::Game;
use fnv_script::vm::XVal;
use fnv_sim::FormId;
use std::collections::HashMap;

/// A shot in flight, by its temporary reference.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub source: FormId,
    pub weapon: FormId,
    /// The base damage it deals on impact: the weapon's own at first [documented:
    /// GetProjectileRefDamage, "By default, this equals the base damage of the source
    /// weapon"; observed: proj1, 22 for the 10mm pistol].
    pub damage: f32,
    pub speed_mult: f32,
    /// Seconds since it was fired.
    pub age: f32,
    /// Seconds left of a flight the engine found over at once (a hitscan shot that met
    /// nothing): the reference stays that long, as the bullet would fly.
    pub left: Option<f32>,
    /// What it hit, once it has: the reference (0 for the terrain) and the Havok material.
    pub impact: Option<(FormId, Option<u32>)>,
    /// Game units flown.
    pub travelled: f32,
    /// The ammunition it was fired with: the one the shooter's weapon uses when it is the
    /// weapon fired [hypothesis: the engine does not say which round it fired]
    /// (GetProjectileRefAmmo, `crate::nvse_one111`).
    pub ammo: Option<FormId>,
    /// `Some` for a projectile a script placed ([`Game::projectile_placed`]).
    pub placed: Option<Placed>,
}

/// A projectile a script placed in the world: nothing flies, but its fuse can burn down.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Placed {
    /// Seconds until it goes off: the PROJ's own timer, or SetDetonationTimer's.
    pub fuse: Option<f32>,
}

/// This file's session state (not saved: shots do not outlive a save's load).
#[derive(Debug, Default)]
pub struct ProjState {
    pub shots: HashMap<FormId, Shot>,
    /// Successful script SetPos requests, consumed once by the actual flight.
    /// Engine projectile_moved publication must not queue its own writes.
    pub position_sets: HashMap<FormId, [f32; 3]>,
    /// Shots over: their references are no longer valid forms (IsFormValid 0).
    pub gone: std::collections::HashSet<FormId>,
}

/// PROJ `DATA/flags` bits [documented: xEdit PROJ].
const EXPLODES: u16 = 1 << 1;
const ALT_TRIGGER: u16 = 1 << 2;
const DETONATES: u16 = 1 << 10;

impl Game<'_> {
    pub(crate) fn projectile_placed_by_script(&mut self, r: FormId, at: [f32; 3]) {
        if self.gaps.projs.shots.get(&r).is_some_and(|s| s.placed.is_none()) {
            self.gaps.projs.position_sets.insert(r, at);
        }
    }

    /// A shot was fired: its temporary reference of the PROJ base `proj` at `at`, in the
    /// shooter's cell; `None` when none could be placed.
    pub fn projectile_fired(&mut self, proj: FormId, source: FormId, weapon: FormId, damage: f32, at: [f32; 3]) -> Option<FormId> {
        let cell = self.cell_of(source).or_else(|| self.cell_of(FormId::PLAYER_REF));
        let r = self.world.place(proj, cell, at, [0.0; 3], 1).ok()?;
        // Not drawn or collided as a dropped item: the shot's flying model is the engine's
        // (`RefState::shot`, #2186).
        if let Ok(st) = self.world.get(r) {
            st.shot = true;
        }
        let ammo = if crate::functions::items::equipped_weapon(self, source) == Some(weapon) { self.ammo_in_use(source) } else { None };
        self.gaps.projs.shots.insert(r, Shot { source, weapon, damage, speed_mult: 1.0, age: 0.0, travelled: 0.0, left: None, impact: None, ammo, placed: None });
        self.showoff_projectile_create(r, source, weapon);
        // NPC shots and scripted FireWeapon shots enter `fnv-game` here rather than
        // through `Game::weapon_fired`; same-frame deduplication prevents double-firing
        // after `weapon_fired` or across a shotgun's pellets.
        self.fire_weapon_jip_event(source, weapon, true);
        self.showoff_on_fire_weapon(source, weapon, true);
        Some(r)
    }

    /// A script placed the projectile `r` of the PROJ base `proj` (PlaceAtMe): it is a live
    /// projectile like a shot, so the projectile functions work on it [observed: Critical
    /// and Effects places its critical effects' projectiles, gives them a source with
    /// SetProjectileRefSource and sets them off with SetDetonationTimer 0]. Nobody's, of its
    /// PROJ's default weapon, until a script says otherwise [design]. An explosive that goes
    /// off by its timer alone (a grenade, no proximity) starts burning at once [design: as a
    /// thrown one's]; a mine waits to be stepped on (`nvf_play::mines`), a charge for its
    /// detonator.
    pub(crate) fn projectile_placed(&mut self, r: FormId, proj: FormId) {
        let Some(t) = self.projectile_traits(proj) else { return };
        let flags = self.projectile_flags(proj).unwrap_or(0);
        let timed = flags & EXPLODES != 0 && flags & ALT_TRIGGER != 0 && flags & DETONATES == 0 && t.alt_trigger_proximity <= 0.0;
        let weapon = match crate::nvse::record_value(self, proj, "DATA", "default_weapon_source") {
            Some(XVal::Ref(w)) => FormId(w),
            _ => FormId(0),
        };
        let damage = match crate::nvse::record_value(self, weapon, "DATA", "base_damage") {
            Some(XVal::Num(d)) => d as f32,
            _ => 0.0,
        };
        let placed = Some(Placed { fuse: (timed && t.alt_trigger_timer > 0.0).then_some(t.alt_trigger_timer) });
        self.gaps.projs.shots.insert(r, Shot { source: FormId(0), weapon, damage, speed_mult: 1.0, age: 0.0, left: None, impact: None, travelled: 0.0, ammo: None, placed });
        self.showoff_projectile_create(r, FormId(0), weapon);
    }

    /// GetDetonationTimer for a placed one: the seconds left; FLOAT_MAX for a mine or a
    /// proximity charge not set off; -1 for the rest [documented].
    pub(crate) fn placed_fuse_left(&self, r: FormId) -> f64 {
        if let Some(left) = self.gaps.projs.shots.get(&r).and_then(|s| s.placed?.fuse) {
            return f64::from(left);
        }
        let waits = self.world.peek(r).is_some_and(|w| {
            let set = EXPLODES | ALT_TRIGGER;
            self.projectile_flags(w.base).is_some_and(|f| f & set == set) && self.projectile_traits(w.base).is_some_and(|t| t.alt_trigger_proximity > 0.0)
        });
        if waits { f64::from(f32::MAX) } else { -1.0 }
    }

    /// The projectiles scripts placed whose fuse burns: mines among them go off by it, not
    /// by who comes near.
    pub fn placed_fuses(&self) -> impl Iterator<Item = FormId> + '_ {
        self.gaps.projs.shots.iter().filter(|(_, s)| s.placed.is_some_and(|p| p.fuse.is_some())).map(|(r, _)| *r)
    }

    /// One frame of `dt` seconds for the placed projectiles' fuses. One that burnt down goes
    /// off where it stands, its explosion the hits of its source with its weapon
    /// ([`crate::combat::CombatRequest::Burst`]), unless ShowOff:OnPreProjectileExplode's
    /// handlers prevent it: then they are asked again the next frame [documented: GECK wiki
    /// ShowOff:OnPreProjectileExplode, a prevented grenade is held a frame and asked again].
    fn placed_fuses_tick(&mut self, dt: f32) {
        let (mut due, mut over) = (Vec::new(), Vec::new());
        for (r, s) in self.gaps.projs.shots.iter_mut() {
            if s.placed.is_none() {
                continue;
            }
            // Taken away (by a script, or picked up), or a mine that went off
            // (`nvf_play::mines` disables it); a fuse a script disabled stands still.
            match self.world.peek(*r) {
                Some(w) if !w.deleted() && w.enabled() => {}
                Some(w) if !w.deleted() && s.placed.is_some_and(|p| p.fuse.is_some()) => continue,
                _ => {
                    over.push(*r);
                    continue;
                }
            }
            s.age += dt;
            if let Some(left) = s.placed.as_mut().and_then(|p| p.fuse.as_mut()) {
                *left -= dt;
                if *left <= 0.0 {
                    due.push(*r);
                }
            }
        }
        over.sort_unstable();
        for r in over {
            self.projectile_gone(r);
        }
        due.sort_unstable();
        for r in due {
            let Some((base, at)) = self.world.peek(r).map(|w| (w.base, w.pos)) else { continue };
            let Some(source) = self.gaps.projs.shots.get(&r).map(|s| s.source) else { continue };
            if !self.pre_projectile_explode(r, (source != FormId(0)).then_some(source)) {
                continue;
            }
            let explosion = self.projectile_traits(base).and_then(|t| t.explosion).filter(|_| self.projectile_flags(base).is_some_and(|f| f & EXPLODES != 0));
            let Some(s) = self.projectile_gone(r) else { continue };
            if let Some(explosion) = explosion {
                self.combat_requests.push(crate::combat::CombatRequest::Burst { explosion, at, source, weapon: s.weapon });
            }
        }
    }

    /// The engine's frame for a shot in flight: its place, its age and how far it went.
    pub fn projectile_moved(&mut self, r: FormId, at: [f32; 3], age: f32, travelled: f32) {
        if let Some(s) = self.gaps.projs.shots.get_mut(&r) {
            s.age = age;
            s.travelled = travelled;
            if let Ok(st) = self.world.get(r) {
                st.pos = at;
            }
        }
    }

    /// A shot whose flight the engine found over at once: its reference stays `seconds`
    /// more, ageing, then goes ([`Game::projectiles_tick`]).
    pub fn projectile_flies_on(&mut self, r: FormId, seconds: f32) {
        if let Some(s) = self.gaps.projs.shots.get_mut(&r) {
            s.left = Some(seconds.max(0.0));
        }
    }

    /// One frame of `dt` seconds for the shots flying on ([`Game::projectile_flies_on`]).
    pub fn projectiles_tick(&mut self, dt: f32) {
        let mut done = Vec::new();
        for (r, s) in self.gaps.projs.shots.iter_mut() {
            if let Some(l) = s.left.as_mut() {
                s.age += dt;
                *l -= dt;
                if *l <= 0.0 {
                    done.push(*r);
                }
            }
        }
        for r in done {
            self.projectile_gone(r);
        }
        self.placed_fuses_tick(dt);
    }

    /// The shot hit `what` (0: the terrain or nothing placed) of Havok material `material`:
    /// what the scripts set on it, for the hit; the reference stays one frame more with the
    /// impact on it (GetProjectileRefImpactRef) [hypothesis: the original keeps a shot
    /// that hit for its impact's frame]. JIP's projectile-impact event runs then, on the
    /// shot's reference, with no arguments, for anything hit, the terrain too
    /// [documented: SetOnProjectileImpactEventHandler; the filter is the PROJ form or a
    /// list of them, matched against the reference's base].
    pub fn projectile_impact(&mut self, r: FormId, what: FormId, material: Option<u32>) -> Option<Shot> {
        let s = self.gaps.projs.shots.get_mut(&r)?;
        s.impact = Some((what, material));
        s.left = Some(self.cfg.frame_seconds as f32);
        let (owner, weapon) = (s.source, s.weapon);
        self.jip_event("projectileimpact", Some(r), Vec::new());
        // ShowOff's, after JIP's [hypothesis: the order] (ext-showoff.md §2a).
        self.showoff_projectile_impact(r, owner, weapon, what);
        self.gaps.projs.shots.get(&r).cloned()
    }

    /// Whose a live shot is and with which weapon, as scripts left them
    /// (SetProjectileRefSource, SetProjectileRefWeapon).
    pub fn shot_of(&self, r: FormId) -> Option<(FormId, FormId)> {
        self.gaps.projs.shots.get(&r).map(|s| (s.source, s.weapon))
    }

    /// The shot is over: its reference goes [observed: proj1, IsFormValid 0 on the kept
    /// reference 30 frames on]. What the scripts left set on it, for the hit.
    pub fn projectile_gone(&mut self, r: FormId) -> Option<Shot> {
        self.showoff_projectile_destroy(r);
        self.gaps.projs.position_sets.remove(&r);
        let s = self.gaps.projs.shots.remove(&r)?;
        self.retire_projectile(r);
        Some(s)
    }

    /// Retire a deleted engine shot, including its fuse if its session entry has
    /// already gone. Ordinary references and reversible Disable are not cancellation
    /// requests. The engine supplies only references associated with its own shots.
    pub fn retire_deleted_projectile(&mut self, r: FormId) -> bool {
        if !self.world.peek(r).is_some_and(|s| s.shot && s.deleted()) {
            return false;
        }
        self.showoff_projectile_destroy(r);
        self.gaps.projs.shots.remove(&r);
        self.retire_projectile(r);
        true
    }

    fn retire_projectile(&mut self, r: FormId) {
        self.gaps.projs.position_sets.remove(&r);
        // Its fuse goes with it (`crate::nvse_jip14`, #2018).
        self.other.jip14.fuses.remove(&r);
        self.other.jip14.fuse_sets.retain(|&(x, _)| x != r);
        let _ = self.world.set_deleted(r, true);
        self.gaps.projs.gone.insert(r);
    }
}

fn num(args: &[XVal], k: usize) -> Option<f64> {
    match args.get(k)? {
        XVal::Num(n) => Some(*n),
        _ => None,
    }
}

fn form(args: &[XVal], k: usize) -> Option<FormId> {
    match args.get(k)? {
        XVal::Ref(r) if *r != 0 => Some(FormId(*r)),
        _ => None,
    }
}

/// The functions of this file; `None` for any other name. Called on anything but a shot
/// in flight, the getters read 0 and the setters do nothing [hypothesis].
pub(crate) fn call(g: &mut Game, name: &str, subject: Option<FormId>, args: &[XVal]) -> Option<Result<XVal, String>> {
    let zero = XVal::Num(0.0);
    let shot = subject.and_then(|r| g.gaps.projs.shots.get_mut(&r));
    let v = match (name, shot) {
        ("getprojectilerefspeedmult", Some(s)) => XVal::Num(f64::from(s.speed_mult)),
        ("getprojectilerefdamage", Some(s)) => XVal::Num(f64::from(s.damage)),
        ("getprojectilereflifetime", Some(s)) => XVal::Num(f64::from(s.age)),
        ("getprojectilerefdistancetraveled", Some(s)) => XVal::Num(f64::from(s.travelled)),
        ("getprojectilerefsource", Some(s)) => XVal::Ref(s.source.0),
        ("getprojectilerefweapon", Some(s)) => XVal::Ref(s.weapon.0),
        // What the shot hit and its material, once it has hit [documented:
        // GetProjectileRefImpactRef, GetProjectileRefImpactMaterial; hypothesis: before a
        // hit 0 and -1].
        ("getprojectilerefimpactref", Some(s)) => XVal::Ref(s.impact.map_or(0, |(r, _)| r.0)),
        ("getprojectilerefimpactmaterial", Some(s)) => XVal::Num(s.impact.and_then(|(_, m)| m).map_or(-1.0, f64::from)),
        // The setters return 0 and hold from then on [observed: proj1, speed 0.5, damage
        // 5 and the source NPC read back that frame and the frames after].
        ("setprojectilerefspeedmult", Some(s)) => {
            if let Some(m) = num(args, 0) {
                s.speed_mult = m as f32;
            }
            zero
        }
        ("setprojectilerefdamage", Some(s)) => {
            if let Some(d) = num(args, 0) {
                s.damage = d as f32;
            }
            zero
        }
        ("setprojectilerefsource", Some(s)) => {
            if let Some(a) = form(args, 0) {
                s.source = a;
            }
            zero
        }
        ("getprojectilerefspeedmult" | "getprojectilerefdamage" | "getprojectilereflifetime" | "getprojectilerefdistancetraveled", None) => zero,
        ("getprojectilerefsource" | "getprojectilerefweapon" | "getprojectilerefimpactref", None) => XVal::Ref(0),
        // Non-projectile refs return 0, while live unimpacted projectiles return -1
        // [observed: w6d6_38_proj_ref_getters_nonproj_and_live_shot, w6d6p2_38_proj_ref_live_shot].
        ("getprojectilerefimpactmaterial", None) => zero,
        ("setprojectilerefspeedmult" | "setprojectilerefdamage" | "setprojectilerefsource", None) => zero,
        _ => return None,
    };
    Some(Ok(v))
}
