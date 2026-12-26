# VR checklist: Reborn's behaviours one by one

[vr-reborn-parity.md](vr-reborn-parity.md) lists Reborn's *modules*; a module can be there and a
behaviour in it not. This lists what the player gets, from Reborn's README and its whole change log
(v0.1.0 to `issues-33-35`), and says how each was checked, not only that it is there.

Checked: **P** seen in the headset's picture on the fake-headset rig, **L** by the rig's log, **U** by
unit tests, **C** only read against Reborn's code, **H** wants a person in a headset (feel, sound,
vibration). A row with C alone has not been seen working.

## The view

| Behaviour | Here | Checked |
|---|---|---|
| Stereo at the headset's own eye size and field of view; sky and sun centred on each eye | vr/stereo.rs, vr/render.rs | P |
| Menus, HUD and messages on panels ahead, their distance and size in Settings › VR | vr/stereo.rs, vr/comfort.rs | P |
| The view stays in the head: third-person saves and keys put back, no idle camera, no kill camera flight | vr/mod.rs `keep_first_person`, nvf_play `kill_cam` | P, L (the third-person key); kill camera C |
| Recoil, hits and a conversation do not turn the view | vr/input.rs `follow_head`, nvf_play `dialogue_look` | P (shots, a conversation) |
| Snap or smooth turning; none from a stick still pushed when a menu closes; sideways in conversations | vr/comfort.rs `Turning` | P (snap), U |
| The opening's film on its panel in a black room, B ends it; waking up: the ceiling first, then up with the animation | nvf_play `intro`, vr/stereo.rs `place_panel`, `take_game_eye` | P |
| Sitting down and getting up with the eyes in the body's head, the body seen, the view turning with it, the head free | player_body.rs `headset_seat_heading`, vr/stereo.rs `EyeEase` | P (a chair, a bed), U |
| Eating a corpse is seen from behind, the stick and the room do not move the player | vr/mod.rs `keep_first_person`, vr/body.rs `eating` | P |
| V.A.T.S. starts with its target ahead of the head, the horizon level | nvf_play `vats_mode`, vr/input.rs `follow_head` | P |
| Fades cover both eyes whole | vr/stereo.rs | P |
| Room-scale walking (option) | vr/body.rs | P (the head stops at the bar with it on), U |
| Sneaking by the stick's click or by really crouching | vr/body.rs | P, L (crouching), U |
| The runtime recentring, a lost or refused session | vr/mod.rs `recover`, `create_session` | L; a real headset going to sleep: H |
| Leaves do not turn with the head | tree.rs `LEAVES_FACE_EYE` | C |
| Binoculars at the eyes, the camera's picture tube, scopes as lenses with their reticles | vr/binoculars.rs, vr/camera_screen.rs, vr/mod.rs | P |

## Controls

| Behaviour | Here | Checked |
|---|---|---|
| Mouse and keyboard do nothing in VR (asked for by the fork owner, beyond Reborn) | vr/input_lock.rs, vendored winit glue | P, L, U |
| Touch and Steam Frame bindings, triggers at 55/40 %, grips at 40/15 % | vr/input.rs | L |
| Tap Y waits, hold Y pauses, right stick click is V.A.T.S. | vr/input.rs | U, L |
| Every menu by laser and by buttons; both hands' lasers; X clicks for the left one in talks and on the companion wheel | vr/laser.rs | P, U; the round dot and the layers' fixed order: P (225 s of lasers on and off a menu, 2026-12-25, without the flash the build before it showed), U |
| A trigger over nothing to click is the pad's trigger | vr/laser.rs `over_nothing` | L (roulette's stake) |
| Arms and weapon away while the lasers work a menu, and before the player may move in the intro | vr/free_hands.rs `arms_away` | P |
| Typing a name with the lasers on the panel's keyboard | nvf_play chargen name menu | P |
| Texts, tutorials and help name the VR controls | nvf_play `headset_texts` | U, P |

## The hands

| Behaviour | Here | Checked |
|---|---|---|
| Hands at the controllers, sleeves cut at the wrist, fingers by touch, tracking or grip | vr/free_hands.rs, vr/fingers.rs | P; tracked fingers H |
| The world hides hands and weapon behind it | vr/stereo.rs, first-person depth | P |
| Grab by touch, pull from afar, weight, both hands on one thing, corpses by the limb, away at the chest | nvf_play `hand_grab`, fnv-phys `grab` | P, L, U |
| Fingers close on what is held, the drawn hand stays on it | vr/fingers.rs, vr/free_hands.rs `Glue` | P, L, U |
| Open hands push things | fnv-phys `hands`, nvf_play `grab::hand_pushers` | P (a pitcher knocked over), L, U |
| Living people and creatures held by a limb: Strength, action points, dragging, shoving, yanking, their words and anger | vr/limb_hold.rs, vr/manhandle.rs | P, L (a person's arm, his words, pulling free), U; feel H |
| The brahmin skull can be taken while fighting is off | nvf_play `hand_grab` (no fighting lock) | P (a bottle, with fighting switched off) |
| Titans of the New West, other body mods' extra hand bones | bones found by name, player_body.rs | C |
| Hands stay while swimming and cannot strike | vr/hands.rs | P |
| What a hand points at or reaches is used; the prompt floats at that hand; X uses at the left one | nvf_play `activate::choose_hand`, vr/hand_hud.rs | P, U |
| Vibration for every deed that has it | vr/haptics.rs | U; H |

## Weapons

| Behaviour | Here | Checked |
|---|---|---|
| The weapon in the right hand, shots along its barrel, no auto-aim; the reticle option | vr/input.rs `hold_weapon`, nvf_play `HandAim` | P, U |
| Both hands on long guns, a braced pistol; both steadier | vr/input.rs `TwoHands` | P, U |
| Holsters at the hip and the shoulder; the weapon stays drawn otherwise | vr/hands.rs, vr/weapon_drawn.rs | P, L (the shoulder), U |
| A heavy weapon just drawn stays out of view until the game has it in the hand | vr/weapon_drawn.rs `Settle` | P, L |
| Reload by hand: magazines, racks, round by round, break actions, revolvers, launchers, box locks, jams | vr/reload.rs, vr/magazine.rs | P, L (23 weapons, one or more of every kind: pistol, rifles, lever guns, pump, drum and break-action shotguns, four revolvers, energy weapons, launchers, both box locks; the BB gun has no part Reborn knows either; jams of a worn-out pistol, laser rifle and revolver, each cleared its own way); the 9mm pistol and the heavy-frame 10mm, whose models have an empty node of the magazine's name before the magazine: P (the 9mm), L, U (in the first playtest in a headset, 2026-12-25, the 9mm's magazine was not seen in the hand) |
| The left grip does what an empty weapon needs next, as the left trigger; a new magazine is at the belt too, and goes in from the side as from below | vr/reload.rs `by_grip`, `at_belt`, `entered` | P, L, U; feel: H |
| A works the weapon while it would use nothing; the parts to work glow; the no-ammunition message | vr/reload.rs `WeaponButton`, vr/highlights.rs | P, L (a 10mm pistol: the magazine dropped, the slide glowing, let go), U |
| Ammunition kinds by X with the label over the hand | vr/magazine.rs, vr/ammo_label.rs | P |
| Melee by the swing, a hit once a swing, the tip tested finely, blocking before the face | nvf_play `hand_melee`, vr/hands.rs | P, L (a sledge, fists, the block), U |
| Fists: punches from a closed hand, the bare left beside a weapon, a held person punched | vr/hands.rs `Strikes` | P, L, U |
| Blows on things: sound, mark, scripts, damage, and the push | nvf_play `combat`, `hand_melee::blow_push` | P, L, U |
| Power attacks by the ring; the message when the action points are short | vr/charge_ring.rs, vr/hands.rs | P (the ring), L, U |
| Grenades, mines, dynamite, spears armed and thrown by hand; the lighter and the sparking fuse | vr/throw_arm.rs, vr/throw_parts.rs | P, U |
| Laser beams and flames leave the muzzle in the hand | vr/input.rs, beam views | P |

## Quick wheel and aid

| Behaviour | Here | Checked |
|---|---|---|
| The wheel at the right hand; an item chosen by moving the hand | nvf_play `weapon_wheel::HandWheel`, vr/hands.rs | P |
| Hotkeys set in the Pip-Boy: the grip held, the stick towards the slot | nvf_play `pipboy::hotkey_panel`, vr/pipboy.rs `hotkey_hand` | P, L |
| Aid items used at the mouth, the arm or the eyes, with the animations of the player's own B42 Inject pack | vr/aid.rs, vr/consume.rs, vr/use_anim.rs | P (Nuka-Cola and Stimpak with the real pack, others by the same path), U |

## Pip-Boy

| Behaviour | Here | Checked |
|---|---|---|
| Opens at a look at the wrist, closes by looking away; its size and angle | vr/pipboy.rs | P, U |
| Stays shut while the left hand brings ammunition, works the slide, arms a throw, grips or uses an item, and while the right hand is at the light | vr/pipboy.rs `wrist` | L (a magazine in the hand: shut; before and after it: open), C |
| The finger on the glass: tap, slide, long press, maps; the light by the right grip | vr/pipboy_touch.rs | U, P |
| Every page and tab whole and readable, on the arm and, sitting, on the panel; each action's button named | nvf_play `tiles/mod.rs` `pad_pictures`, `tiles/inventory_menu.rs` `hand_key` | P |

## HUD

| Behaviour | Here | Checked |
|---|---|---|
| Health and compass on the right hand, action points and ammunition beside them | vr/hand_hud.rs | P |
| Radiation, experience, the sneak word and the breath meter ahead of the head | vr/hand_hud.rs | P (the breath meter), U |
| Long prompts and messages whole; subtitles | vr/hand_hud.rs | P, U |
| Blood on the screen before the eyes | vr/splatter.rs | P |

## In the room

| Behaviour | Here | Checked |
|---|---|---|
| The lock, turned with both hands | vr/lock_hands.rs, vr/room_menu.rs | P, L |
| Terminals on their own glass, hacking too; the monitor in the room for one without | vr/terminal_room.rs | P |
| The console on the terminal with its folding keyboard | vr/console_terminal.rs, vr/console_keyboard.rs | P |
| Roulette and blackjack at the world's table, from a seat; the dealer stays, who is in the way is not drawn | vr/minigame_seat.rs | P |
| Roulette's stake by the triggers at the felt, A places, Y takes back | vr/minigame_seat.rs, vr/laser.rs | L, U |
| Blackjack by hand: a tap hits, a wave stays | vr/table_signals.rs | L, U |
| The slot machine from its stool, the lever pulled by a grip | vr/slot_lever.rs | P, L |
| Caravan on a table or counter in the world, the hand's fan, the challenger's hand | vr/caravan_table.rs | P, L |
| Casino, Caravan and the vigor tester while the world goes on; it stops in combat, messages, the console | vr/mod.rs `live_minigames` | L |
| The vigor tester on the machine in Doc Mitchell's room | vr/vigor_room.rs | P, L |
| The Reflectron in the room, the face on its glass | vr/reflectron_room.rs | P |

## People

| Behaviour | Here | Checked |
|---|---|---|
| They look at the headset, not at the game's eye | head_look.rs, dialogue_look.rs, nvf_play `HandAim::head` | P |
| The challenger raises a hand for the cards | vr/caravan_table.rs | P |

## Left out on purpose

- The decal limit and performance mode's hidden decals: the fork owner's choice.
- Foveation by a lower shading rate: not wanted. The real thing is being built in phases: the
  VR tab's Foveated rendering, Fixed, with FSR and DLSS too (vr/fovea.rs, checked on the rig,
  not yet in a headset); following the gaze is still to come
  ([vr-foveated-rendering.md](vr-foveated-rendering.md)).
- What only the 32-bit game needs: its heap, timers, occlusion and engine patches, the launcher in the
  headset, the 4 GB patch, patches for other mods' plugins, the OpenVR backend.
