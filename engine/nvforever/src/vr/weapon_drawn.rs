//! The player's weapon kept drawn, without the draw and holster animations, as FNVVR Reborn
//! keeps it [observed: the user's FNVVR fork, src/d3d9/vr/vr_weapon_drawn.h]: in VR the weapon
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
