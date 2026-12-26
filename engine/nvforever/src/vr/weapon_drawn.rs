//! The player's weapon kept drawn, without the draw and holster animations, as FNVVR Reborn
//! keeps it [observed: the fork owner's FNVVR fork, src/d3d9/vr/vr_weapon_drawn.h]: in VR the weapon
//! is held in the right hand, so holstering it only hides it and the draw only delays the
//! first shot.
//!
//! - The draw and holster clips are skipped: they play at once
//!   ([`crate::player_body::INSTANT_EQUIP`]), so the weapon changes hands in the frame it is
//!   asked for.
//! - Every frame in play, the weapon is drawn again unless something holsters it on purpose:
//!   furniture holding the player (the walk up to it included), fighting controls locked by
//!   a script, aiming down the sights; the swim is refused by the body itself
//!   (`player_body.rs`, `want_out`).
//! - The player holsters and draws with the hand (vr/hands.rs, Reborn's `VrHolsterHand`):
//!   holstered so, the weapon stays away until the hand draws it, or something else does
//!   (the game, a script, an item from the quick wheel: here another weapon equipped), or
//!   until no weapon that has a holster is equipped (fists).
//! - Holding Ready Item no longer holsters: the weapon is drawn again the next frame.
//!
//! [design: a dead player is not checked: play stops at death.]

use bevy::prelude::*;

use super::VrState;

/// Whether the hand put the weapon away, so that it stays so.
#[derive(Resource, Default, Debug)]
pub struct WeaponDrawn {
    pub by_hand: bool,
    /// Away for an aid item in the hands (vr/consume.rs), the fists too, until it is used.
    pub for_item: bool,
    said: bool,
    /// The weapon in use last frame: another one equipped (a script, the quick wheel, the
    /// Pip-Boy) draws it.
    weapon: Option<String>,
}

/// Keeps the weapon drawn (see the module's doc).
#[allow(clippy::too_many_arguments)]
pub fn keep_drawn(
    state: Res<VrState>,
    mut w: ResMut<WeaponDrawn>,
    control: Option<ResMut<nvf_play::control::PlayerControl>>,
    locks: Option<Res<nvf_play::control::ControlLocks>>,
    seat: Option<Res<nvf_play::furniture::PlayerSeat>>,
    body: Option<Res<crate::player_body::PlayerBody>>,
    (play, paused): (Option<Res<State<nvf_play::PlayState>>>, Option<Res<nvf_play::pause::Paused>>),
    combat: Option<Res<nvf_play::combat::Combat>>,
) {
    let Some(mut c) = control else { return };
    if !state.tracking {
        return;
    }
    let weapon = combat.as_ref().and_then(|c| c.weapon_edid());
    if weapon != w.weapon {
        if w.weapon.is_some() && w.by_hand {
            info!("VR: another weapon equipped ({}): drawn", weapon.as_deref().unwrap_or("none"));
        }
        if w.weapon.is_some() {
            w.by_hand = false;
        }
        w.weapon = weapon;
    }
    // The character creator shows the player's face: they stand at ease, not in the fists' or
    // the weapon's stance, turned aside with the head down [observed: rig 2026-12-24]. Drawn
    // again when it closes.
    if w.for_item || c.portrait.is_some() {
        if c.weapon_out {
            c.weapon_out = false;
        }
        return;
    }
    if c.weapon_out {
        w.by_hand = false;
        return;
    }
    // Fists have no holster: put away by the hand only for an item held there.
    let prefix = body.as_ref().map_or("h2h", |b| b.weapon_prefix());
    if w.by_hand && super::hands::holster_for(prefix) == super::hands::Holster::None {
        w.by_hand = false;
    }
    let playing = play.as_ref().is_none_or(|s| *s.get() == nvf_play::PlayState::Playing) && !paused.is_some_and(|p| p.0);
    let reason = w.by_hand || locks.is_some_and(|l| l.fighting) || seat.is_some_and(|s| s.hold.is_some() || s.on.is_some()) || c.aiming;
    if !playing || reason {
        return;
    }
    c.weapon_out = true;
    c.holstered_by_input = false;
    c.ready_held = None;
    if !w.said {
        w.said = true;
        info!("VR: the weapon is drawn again unless the hand holstered it (Reborn's kept-drawn weapon)");
    }
}

/// Waits for the game to bring the right hand onto a weapon just drawn (Reborn's
/// `VrDrawSettle`): the arms are placed so that the weapon lies at the controller, and with a
/// minigun or a grenade machine gun the game first holds the hand still up to 1.65 m from it,
/// which would show far ahead of the controller. Settled once the hand stayed within
/// [`Settle::TOLERANCE`] for [`Settle::TIME`] within [`Settle::REACH`] of the weapon's node, or
/// after [`Settle::MOST`]; once settled a reload that moves the hand hides nothing.
#[derive(Default, Debug)]
pub struct Settle {
    weapon: Option<Entity>,
    start: Option<Vec3>,
    steady: f32,
    waited: f32,
    distance: f32,
    settled: bool,
    /// How long the hand was shown away from its controller, and how far at most, for the log.
    pub away_time: f32,
    pub farthest: f32,
}

impl Settle {
    pub const TIME: f32 = 0.15;
    pub const TOLERANCE: f32 = 0.01;
    pub const MOST: f32 = 1.5;
    pub const REACH: f32 = 0.5;
    /// This near the weapon's node the hand shows close enough to its controller.
    pub const NEAR: f32 = 0.1;

    /// A frame with `weapon`'s model in the hand (none: put away) and the right hand's place in
    /// the weapon node's frame, metres; whether it settled in this one.
    pub fn update(&mut self, weapon: Option<Entity>, hand: Vec3, dt: f32) -> bool {
        if weapon != self.weapon {
            *self = Settle { weapon, ..Settle::default() };
        }
        if self.settled || weapon.is_none() {
            return false;
        }
        self.distance = hand.length();
        self.farthest = self.farthest.max(self.distance);
        self.waited += dt;
        match self.start {
            Some(s) if s.distance(hand) <= Settle::TOLERANCE && self.distance <= Settle::REACH => self.steady += dt,
            _ => (self.start, self.steady) = (Some(hand), 0.0),
        }
        self.settled = self.steady >= Settle::TIME || self.waited >= Settle::MOST;
        if self.away() {
            self.away_time += dt;
        }
        self.settled
    }

    /// Whether the hand would show away from its controller.
    pub fn away(&self) -> bool {
        self.weapon.is_some() && !self.settled && self.distance > Settle::NEAR
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weapon_just_drawn_waits_for_the_hand_to_come_onto_it() {
        const DT: f32 = 1.0 / 90.0;
        let gun = Entity::from_raw_u32(1);
        // Held still 1.65 m away, then brought in: hidden all the while.
        let mut s = Settle::default();
        for _ in 0..40 {
            assert!(!s.update(gun, Vec3::X * 1.65, DT) && s.away(), "still, but far away");
        }
        let mut at = 1.65;
        while at > 0.12 {
            at -= 0.05;
            s.update(gun, Vec3::X * at, DT);
            assert_eq!(s.away(), at > Settle::NEAR);
        }
        assert!((0..20).any(|_| s.update(gun, Vec3::X * 0.09, DT)) && !s.away());
        // A reload that takes the hand off hides nothing; another weapon waits again.
        assert!(!s.update(gun, Vec3::X * 0.6, DT) && !s.away());
        assert!(!s.update(Entity::from_raw_u32(2), Vec3::X * 0.6, DT) && s.away());
        // Never longer than the longest wait.
        let frames = (0..400).position(|i| s.update(Entity::from_raw_u32(2), Vec3::X * (0.6 + 0.02 * i as f32), DT)).unwrap();
        assert!((frames as f32 * DT - Settle::MOST).abs() < 0.05 && !s.away(), "{frames}");
        assert!(!s.update(None, Vec3::ZERO, DT) && !s.away(), "put away");
    }
}
