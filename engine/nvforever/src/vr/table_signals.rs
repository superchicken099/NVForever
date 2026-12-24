//! Blackjack played with the hands as at a casino's table, as in FNVVR Reborn [observed: the
//! user's FNVVR fork, vr_minigame_space.cpp `VrTableSignals`, vr_minigames.cpp
//! `updateBlackJack`]: a hand tapping the felt asks for a card, one waved from side to side
//! over it stays. Only in the player's turn; the buttons and the lasers work as well.

use bevy::prelude::*;
use nvf_play::blackjack::{BlackjackInput, BlackjackScreen};

use super::haptics;
use super::input::VrInput;
use super::minigame_seat::{Game, MinigameSeat};
use super::{VrState, UNITS_PER_METER};

/// The felt, half sizes in the menu's table's units.
const HALF: Vec2 = Vec2::new(22.75, 37.2);
/// A hand that comes under this height over the felt so fast taps it (metres, metres a
/// second); one between this and the next height that turns back so often, each time within
/// the window and as fast, waves.
const TAP_HEIGHT: f32 = 0.05;
const TAP_SPEED: f32 = 0.5;
const WAVE_HEIGHT: f32 = 0.45;
const WAVE_SPEED: f32 = 0.5;
const WAVE_TURNS: u32 = 3;
const WAVE_WINDOW: f32 = 0.6;
/// No second signal so soon after one, seconds.
const COOLDOWN: f32 = 1.2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Tap,
    Wave,
}

/// A hand at the table: over the felt, its height over it and its place from side to side
/// (metres).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableHand {
    pub over: bool,
    pub height: f32,
    pub side: f32,
}

#[derive(Debug, Default, Clone, Copy)]
struct Track {
    last: Option<TableHand>,
    direction: i32,
    turns: u32,
    since_turn: f32,
}

#[derive(Debug, Default)]
pub struct Signals {
    hands: [Track; 2],
    cooldown: f32,
}

impl Signals {
    pub fn update(&mut self, hands: [Option<TableHand>; 2], dt: f32) -> Option<Signal> {
        self.cooldown = (self.cooldown - dt).max(0.0);
        let mut signal = None;
        for (t, hand) in self.hands.iter_mut().zip(hands) {
            let Some(hand) = hand.filter(|_| dt > 0.0) else {
                *t = Track::default();
                continue;
            };
            if let Some(was) = t.last {
                let down = (was.height - hand.height) / dt;
                if hand.over && was.height > TAP_HEIGHT && hand.height <= TAP_HEIGHT && down >= TAP_SPEED {
                    signal = Some(Signal::Tap);
                }
                let side = (hand.side - was.side) / dt;
                let direction = if side.abs() < WAVE_SPEED { 0 } else { side.signum() as i32 };
                t.since_turn += dt;
                if t.since_turn > WAVE_WINDOW {
                    (t.turns, t.direction) = (0, 0);
                }
                if !(hand.over && hand.height > TAP_HEIGHT && hand.height < WAVE_HEIGHT) {
                    (t.turns, t.direction) = (0, 0);
                } else if direction != 0 && direction != t.direction {
                    if t.direction != 0 {
                        t.turns += 1;
                    }
                    (t.direction, t.since_turn) = (direction, 0.0);
                    if t.turns >= WAVE_TURNS && signal.is_none() {
                        signal = Some(Signal::Wave);
                    }
                }
            }
            t.last = Some(hand);
        }
        signal?;
        for t in &mut self.hands {
            (t.turns, t.direction) = (0, 0);
        }
        if self.cooldown > 0.0 {
            return None;
        }
        self.cooldown = COOLDOWN;
        signal
    }
}

/// Before the blackjack menu reads its input.
pub fn table_signals(
    (vr, state, seat, time): (Res<VrInput>, Res<VrState>, Res<MinigameSeat>, Res<Time<Real>>),
    table: Res<crate::roulette_view::CasinoTable>,
    screen: Option<Res<BlackjackScreen>>,
    mut out: MessageWriter<BlackjackInput>,
    mut signals: Local<Signals>,
) {
    let (Some(s), Some(place), Some(Game::Blackjack), true) = (screen.as_ref().and_then(|s| s.0.as_ref()), table.0, seat.game(), state.tracking) else {
        *signals = Signals::default();
        return;
    };
    let own = place.inverse();
    let scale = place.matrix3.x_axis.length() / UNITS_PER_METER;
    let (yaw, _, _) = state.head.rotation.to_euler(EulerRot::YXZ);
    let hands = [vr.palm_l, vr.palm_r].map(|p| {
        let p = p?;
        let w = state.to_world(&p).translation;
        let at = own.transform_point3(Vec3::new(w.x, -w.z, w.y));
        Some(TableHand { over: at.x.abs() <= HALF.x && at.y.abs() <= HALF.y, height: at.z * scale, side: (Quat::from_rotation_y(-yaw) * p.translation).x })
    });
    let signal = signals.update(hands, time.delta_secs());
    let turn = s.table.phase == fnv_game::blackjack::Phase::Playing && s.help.is_none();
    let (Some(signal), true) = (signal, turn) else { return };
    for (i, h) in hands.iter().enumerate() {
        if h.is_some_and(|h| h.over) {
            haptics::pulse(i, 0.5, 30);
        }
    }
    let (action, said) = match signal {
        Signal::Tap => (fnv_game::blackjack::Action::Hit, "a tap on the blackjack table: hit"),
        Signal::Wave => (fnv_game::blackjack::Action::Stay, "a wave over the blackjack table: stay"),
    };
    info!("VR: {said}");
    out.write(BlackjackInput::Play(action));
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 90.0;

    fn hand(over: bool, height: f32, side: f32) -> [Option<TableHand>; 2] {
        [None, Some(TableHand { over, height, side })]
    }

    #[test]
    fn a_tap_on_the_felt_asks_for_a_card_once() {
        let mut s = Signals::default();
        let mut got = Vec::new();
        // Down at 1 m/s, up again, down again at once: the second is too soon.
        for h in [0.2f32, 0.1, 0.04, 0.0, 0.1, 0.04] {
            got.extend(s.update(hand(true, h, 0.0), 0.06));
        }
        assert_eq!(got, [Signal::Tap]);
        // Laid down slowly, or beside the table: nothing.
        let mut s = Signals::default();
        for i in 0..100 {
            assert_eq!(s.update(hand(true, 0.1 - 0.001 * i as f32, 0.0), DT), None);
        }
        let mut s = Signals::default();
        assert_eq!(s.update(hand(false, 0.2, 0.0), 0.06), None);
        assert_eq!(s.update(hand(false, 0.0, 0.0), 0.06), None);
    }

    #[test]
    fn a_wave_over_the_felt_stays() {
        let wave = |height: f32| {
            let mut s = Signals::default();
            (0..90).filter_map(|i| s.update(hand(true, height, 0.1 * (i as f32 * DT * 12.0).sin()), DT)).next()
        };
        assert_eq!(wave(0.2), Some(Signal::Wave));
        assert_eq!(wave(0.6), None, "too high over it");
        // One move across is no wave.
        let mut s = Signals::default();
        assert!((0..60).all(|i| s.update(hand(true, 0.2, 1.0 * i as f32 * DT), DT).is_none()));
    }
}
