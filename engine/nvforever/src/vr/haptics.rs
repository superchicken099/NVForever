//! The controllers' vibration, with FNVVR Reborn's strengths, lengths and occasions
//! [observed: the fork owner's FNVVR fork, src/d3d9/vr/vr_stereo_renderer.cpp, vr_controls.cpp,
//! vr_console_terminal.cpp]. Whoever has an event queues a pulse ([`pulse`]); the
//! controllers' system (vr/input.rs) hands the queue to the runtime.

use std::sync::Mutex;
use std::sync::atomic::Ordering;

use bevy::prelude::*;

pub const LEFT: usize = 0;
pub const RIGHT: usize = 1;

/// One pulse: the hand (left 0, right 1), its strength (0 to 1) and its length (ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pulse(pub usize, pub f32, pub u32);

static PENDING: Mutex<Vec<Pulse>> = Mutex::new(Vec::new());

pub fn pulse(hand: usize, strength: f32, ms: u32) {
    if let Ok(mut p) = PENDING.lock() {
        // With no controllers to take them the pulses are not kept.
        if p.len() < 32 {
            p.push(Pulse(hand, strength.clamp(0.0, 1.0), ms));
        }
    }
}

pub fn both(strength: f32, ms: u32) {
    pulse(LEFT, strength, ms);
    pulse(RIGHT, strength, ms);
}

pub fn take() -> Vec<Pulse> {
    PENDING.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default()
}

/// What a hand took or let go of, and the blows it landed: Reborn's grab and melee pulses.
pub fn grab_and_blows(grabs: Option<Res<nvf_play::hand_grab::HandGrabs>>, limbs: Option<Res<super::limb_hold::Hold>>, mut had: Local<[[bool; 2]; 2]>) {
    for hand in 0..2 {
        let now = [grabs.as_ref().is_some_and(|g| g.held[hand].is_some()), limbs.as_ref().is_some_and(|l| l.holding(hand).is_some())];
        for k in 0..2 {
            match (had[k][hand], now[k]) {
                (false, true) => pulse(hand, 0.4, 20),
                (true, false) => pulse(hand, 0.1, 20),
                _ => {}
            }
        }
        had[0][hand] = now[0];
        had[1][hand] = now[1];
    }
    let blows = nvf_play::hand_melee::BLOWS.swap(0, Ordering::Relaxed);
    for hand in 0..2 {
        if blows & (1 << hand) != 0 {
            pulse(hand, if blows & nvf_play::hand_melee::BLOW_POWER != 0 { 1.0 } else { 0.5 }, 40);
        }
    }
}
