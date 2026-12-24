//! The game's help and tutorial messages in VR (nvforever `vr`): FNVVR Reborn shows the
//! game's tutorials "with the VR controls" [observed: Reborn's README, "the game's tutorials
//! describe the VR controls"; vr_tutorials.h, texts_english.txt]. Reborn swaps the text of
//! the messages that teach controls for its own, by form ID, and names the VR controls where
//! a message names a control. Here:
//!
//! - **The messages**: in a VR run ([`set_run`], before the game data is built), the
//!   messages below get this port's text in place of the game's ([`apply`], after
//!   `GameData::build`), wherever a message is shown (the tutorial menu, a message box, the
//!   HUD). Both the PC message and its gamepad copy, as Reborn sends the PC ones to the
//!   gamepad's [observed: vr_texts.cpp `TextSources`]. Reborn's texts rewritten for this
//!   port's controls (docs/design/vr.md, vr/input.rs's layout) [design]; Reborn's ammunition
//!   page, which keeps most of the game's own words, is not taken: this repository ships no
//!   game text. The other messages keep the game's text.
//! - **The controls' names**: a message's control strings (`&-sUActnJump;`) name the VR
//!   control that does it while playing ("B" for Jump), through `crate::pad::pad_shown_in_play`
//!   and its headset names (`crate::pad::set_headset_names`).

use std::sync::atomic::{AtomicBool, Ordering};

use std::collections::HashMap;

use fnv_game::data::{GameData, MessageDef};
use fnv_sim::FormId;

static RUN: AtomicBool = AtomicBool::new(false);

/// This run plays in a headset: the messages get their VR text when the data is built.
pub fn set_run() {
    RUN.store(true, Ordering::Relaxed);
}

/// Whether this run plays in a headset ([`set_run`]).
pub fn is_run() -> bool {
    RUN.load(Ordering::Relaxed)
}

const GENERAL: &str = "Left stick: Move, where you are looking
Right stick: Turn
Right stick pushed down and held: Your hotkeys, at your right hand

Right trigger: Attack. Swing a melee weapon with your arm; hold the trigger to charge a power attack
A melee weapon held level before your face: Block
A closed fist, swung: Punch
Left grip at the weapon: Hold it with both hands, which steadies your aim

A: Activate what your hand points at
Left trigger at the magazine: Take it out; left trigger behind your left shoulder: Take ammunition, then bring it to the weapon
X: Reload; with ammunition in your left hand, next ammunition type

Look at your left forearm, or the menu button: Pip-Boy 3000
Right grip at your left wrist: Pip-Boy light
Right grip at your right hip or behind your right shoulder: Holster or draw your weapon

Left stick (click): Sneak
B: Jump
Either grip, with a free hand: Grab
Right stick (click): Vault-Tec Assisted Targeting System
Y: Wait; held, pause menu";

const HOTKEYS: &str = "You can hotkey inventory items, then use or equip them without opening your Pip-Boy.

To hotkey an item, highlight it in your Pip-Boy, hold the right grip and push the left stick towards a slot.

When the Pip-Boy is closed, push the right stick down and hold it: the wheel of your hotkeys appears at your right hand. Move your hand towards a slot and let go of the stick to use or equip its item. An aid item comes to your hand: bring it to your mouth to use it.";

/// The messages and their VR text: (FalloutNV.esm form ID, text) [observed: the form IDs
/// from Reborn's texts_english.txt and vr_texts.cpp `TextSources`, the names in its
/// comments].
pub const MESSAGES: &[(u32, &str)] = &[
    // HelpGeneral and HelpGeneralXBox
    (0x0006_D914, GENERAL),
    (0x000B_B215, GENERAL),
    // HelpHotkeys and its gamepad copy
    (0x0007_234C, HOTKEYS),
    (0x0007_34EE, HOTKEYS),
    // CGTutorialPipboy
    (0x0009_871A, "To bring up your Pip-Boy, look at your left forearm, or press the menu button."),
    // CGTutorialPipboyLight
    (0x000A_CD94, "To switch your Pip-Boy light, bring your right hand to your left wrist and press the right grip."),
    // CGTutorialAccessHelpPC and CGTutorialAccessHelpXBox
    (0x000A_BF9A, "For more information, hold the Y button and select Help."),
    (0x000A_BF9B, "For more information, hold the Y button and select Help."),
    // CGTutorialFireWeapon2
    (0x000A_BF9D, "To aim, raise your weapon to your eye and look along its sights. Bring your left hand to the weapon and hold the left grip to hold it with both hands, which steadies your aim."),
    // VCGTutorialGrab, VCGTutorialGrabSuccess, VCGTutorialGrab2 (Doc Mitchell's garden)
    (0x0010_4C20, "To grab the Brahmin skull, reach for it or point at it with a free hand and hold that hand's grip. Your right hand is free once your weapon is holstered."),
    (0x0010_4C21, "Good! Now let go of the grip to drop the skull."),
    (0x0016_740F, "To grab an object, reach for it or point at it with a free hand and hold that hand's grip."),
];

/// Give the messages their VR text in a VR run ([`set_run`]); the game's text otherwise.
/// Returns how many were changed (a message the data does not have is skipped).
pub fn apply(data: &mut GameData) -> usize {
    if !is_run() {
        return 0;
    }
    replace(&mut data.messages)
}

fn replace(messages: &mut HashMap<FormId, MessageDef>) -> usize {
    let mut n = 0;
    for &(id, text) in MESSAGES {
        if let Some(m) = messages.get_mut(&FormId(id)) {
            m.text = Some(text.to_string());
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vr_texts_replace_only_the_messages_the_data_has() {
        let mut messages = HashMap::new();
        messages.insert(FormId(0x0006_D914), MessageDef { title: Some("Help".into()), text: Some("game words".into()), ..Default::default() });
        messages.insert(FormId(0x0000_0183), MessageDef { text: Some("V.A.T.S.".into()), ..Default::default() });
        assert_eq!(replace(&mut messages), 1);
        let general = &messages[&FormId(0x0006_D914)];
        assert!(general.text.as_deref().is_some_and(|t| t.starts_with("Left stick: Move")));
        assert_eq!(general.title.as_deref(), Some("Help"), "the title is the game's");
        assert_eq!(messages[&FormId(0x0000_0183)].text.as_deref(), Some("V.A.T.S."), "other messages keep the game's text");
    }

    #[test]
    fn every_vr_text_names_no_keyboard_or_gamepad_code() {
        for (id, text) in MESSAGES {
            assert!(!text.contains('&'), "{id:#x} keeps a control string");
            assert!(!text.contains("LB") && !text.contains("RB"), "{id:#x} names a bumper, which the VR controllers do not have");
        }
    }
}
