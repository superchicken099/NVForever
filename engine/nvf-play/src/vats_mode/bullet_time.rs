//! The Bullet Time style (`vats_classic::VatsStyle::BulletTime`, docs/design/vats-mode.md
//! §22): the V.A.T.S. key turns slow motion on and off instead of starting V.A.T.S. The
//! world runs at [`WORLD_SCALE`] while the player moves, attacks and reloads at
//! [`PLAYER_SCALE`]; the player aims and fires as usual. Every [`DRAIN_EVERY`] real
//! seconds it takes [`AP_SHARE`] of the weapon's attack AP (after the Action Point Cost
//! perks); short of that it takes what is left and ends. It starts only with a weapon out
//! and the AP for one drain, and ends with the key again, the weapon away, a menu, a
//! conversation, death, a script disabling fighting or Turbo. AP do not come back while
//! it runs.
//!
//! Modelled on the mod "VATS Alternative - Bullet Time" 2.6 (Nexus 62278, by its author)
//! in its key toggle mode [observed: the mod's INI comments and its scripts
//! `VATSAltKeyQuestSCRIPT`, `VATSAltFnToggleSloMo`, `VATSAltFnAPDrain`, `VATSAltFnAPCost`,
//! `VATSAltFnMaxPayne`: SGTM to fTimeFactor, the player's speed perk at
//! fTimePlayer / fTimeFactor, a drain every fDrainDelay = the multiplier in game seconds,
//! one real second, of the weapon's AP (GetAP, perk entry point 40) × fAPMult; the
//! UIVATSEnter, UIVATSExit and UIVATSInsufficientAP sounds]. The numbers are the owner's
//! own tuning of that mod in their earlier build: fTimeFactor 40, fTimeFactorPlayer 65,
//! fAPMult 50 [observed: its Config INI; design, owner 2026-12-21: "add in bullet time
//! using the bullet time mod as a reference/inspiration"]. Not taken from the mod: its
//! perk rewrites (Paralyzing Palm, Mysterious Stranger, Miss Fortune, Grim Reaper's
//! Sprint), its aim trigger mode and its optional V.A.T.S. bonuses and screen filter (off
//! in the owner's INI). That AP do not regenerate meanwhile is a hypothesis from the mod's
//! `VATSAltAPStall` perk, whose effect was not read.

/// The world's speed in bullet time: 40 % of real time.
pub const WORLD_SCALE: f32 = 0.40;
/// The player's own speed in bullet time (movement, attacks, reloads): 65 % of real time,
/// faster than the world it slows.
pub const PLAYER_SCALE: f32 = 0.65;
/// The share of the weapon's attack AP a drain takes.
pub const AP_SHARE: f32 = 0.5;
/// Real seconds between drains.
pub const DRAIN_EVERY: f32 = 1.0;

/// Bullet time's state, kept in `VatsMode` (nothing of it is saved).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BulletTime {
    pub on: bool,
    /// Real seconds since the last drain (or since it began).
    since: f32,
    /// AP taken since it began, for the log.
    pub taken: f32,
}

/// What a frame of bullet time does to the AP.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drain {
    /// Nothing due this frame.
    None,
    /// Take this many AP and go on.
    Take(f32),
    /// Take what is left (this many) and end.
    Out(f32),
}

impl BulletTime {
    /// Begins it (the caller checked the AP: [`BulletTime::can_start`]).
    pub fn start(&mut self) {
        *self = BulletTime { on: true, since: 0.0, taken: 0.0 };
    }

    /// Ends it.
    pub fn stop(&mut self) {
        self.on = false;
        self.since = 0.0;
    }

    /// Enough AP to begin: one drain's worth (the mod's `VATSAltFnAPCost <= GetAV
    /// ActionPoints`).
    pub fn can_start(cost: f32, ap: f32) -> bool {
        ap >= cost
    }

    /// The frame's drain after `real_dt` real seconds, at `cost` a drain with `ap` left.
    pub fn tick(&mut self, real_dt: f32, cost: f32, ap: f32) -> Drain {
        if !self.on {
            return Drain::None;
        }
        self.since += real_dt.max(0.0);
        if self.since < DRAIN_EVERY {
            return Drain::None;
        }
        self.since -= DRAIN_EVERY;
        if ap - cost < 0.0 {
            let left = ap.max(0.0);
            self.taken += left;
            Drain::Out(left)
        } else {
            self.taken += cost;
            Drain::Take(cost)
        }
    }

    /// The world's clock speed it asks for (`script::time_multiplier`).
    pub fn time_scale(&self) -> f32 {
        if self.on {
            WORLD_SCALE
        } else {
            1.0
        }
    }

    /// How much faster than the world's clock the player runs (`script::PlayerTimeScale`).
    pub fn player_scale(&self) -> f32 {
        if self.on {
            PLAYER_SCALE / WORLD_SCALE
        } else {
            1.0
        }
    }
}

/// One drain's AP for a weapon whose attack costs `attack_ap` (after the perks).
pub fn drain_cost(attack_ap: f32) -> f32 {
    attack_ap.max(0.0) * AP_SHARE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_world_runs_at_forty_percent_and_the_player_at_sixty_five() {
        let mut b = BulletTime::default();
        assert_eq!((b.time_scale(), b.player_scale()), (1.0, 1.0), "off: nothing slowed");
        b.start();
        assert_eq!(b.time_scale(), 0.40);
        assert!((b.time_scale() * b.player_scale() - 0.65).abs() < 1e-6, "the player's own speed against real time");
        b.stop();
        assert_eq!((b.time_scale(), b.player_scale()), (1.0, 1.0));
    }

    #[test]
    fn half_the_attack_ap_goes_every_real_second_and_the_last_drain_ends_it() {
        let cost = drain_cost(20.0);
        assert_eq!(cost, 10.0);
        assert!(BulletTime::can_start(cost, 10.0) && !BulletTime::can_start(cost, 9.9));
        let mut b = BulletTime::default();
        assert_eq!(b.tick(5.0, cost, 100.0), Drain::None, "nothing while off");
        b.start();
        assert_eq!(b.tick(0.6, cost, 25.0), Drain::None);
        assert_eq!(b.tick(0.6, cost, 25.0), Drain::Take(10.0), "one real second in");
        assert_eq!(b.tick(0.9, cost, 15.0), Drain::Take(10.0), "the remainder carried over: 0.2 + 0.9");
        assert_eq!(b.tick(1.0, cost, 5.0), Drain::Out(5.0), "short of a drain: what is left, and out");
        assert_eq!(b.taken, 25.0);
    }
}
