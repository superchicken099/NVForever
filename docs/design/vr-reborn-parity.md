# FNVVR Reborn → NVForever VR: module-by-module parity

Every module of FNVVR Reborn's VR layer (the fork owner's fork, `src/d3d9/vr/`, HEAD 2945b6e8,
203 headers, about 101,000 lines) set against what NVForever's VR (`engine/nvforever/src/vr/`,
nvf_play's VR parts) does for it. [observed: the headers' class documentation, read
2026-12-16; this port's code.]

Status:

- **native**: plumbing a D3D9 hook needs and a native engine does not (hooks, addresses,
  the game's heap, D3D9-to-Vulkan bridging, the game's own windowing and timers). Nothing to
  port: NVForever draws each eye itself.
- **ported**: the behaviour is here; *where* names the place.
- **partly**: here in a simpler form; the difference is named.
- **missing**: not here yet.

## Seeing the game

| Reborn module | Status | Where / difference |
|---|---|---|
| vr_stereo_renderer, vr_frame_submitter, vr_system | ported | vr/stereo.rs, vr/render.rs, vr/xr.rs |
| vr_openxr_* (actions, backend, convert, input, loader, image copy, vulkan device, failure log) | ported (lost sessions 2026-12-23) | vr/xr.rs, vr/input.rs (OpenXR only); vr/mod.rs `recover`: a session or runtime that is lost is made again and the game goes on; vr/render.rs `fitting`: never more layers a frame than the runtime takes |
| vr_openvr_*, vr_emulator_*, vr_preview_window, vr_backend*, vr_d3d9_bridge, vr_eye_transition, vr_extension_provider | native | NVForever renders through OpenXR directly |
| vr_game_camera, vr_culling_camera, vr_render_passes, vr_repeated_passes, vr_pass_tracking, vr_render_profile, vr_gpu_timer, vr_gpu_profile, vr_spike_log, vr_frame_stats, vr_cpu_sampler, vr_cpu_samples | native; hands' depth ported (2026-12-24) | each eye is a Bevy camera with its own culling and passes; hands and weapon at their true depth, hidden by what stands before them |
| vr_game_resolution, vr_interface_shape, vr_game_window | native | eye size from the runtime; the interface lays out on its own panel image |
| vr_dlss, vr_dlss_math, vr_dlss_protocol, dlss_host | ported | upscaler/, late upscale (vr/stereo.rs) |
| vr_foveation*, vr_foveated_inset* | other way | shading at a lower rate is not wanted (user, 2026-12-15); the edges are drawn into a smaller image instead, with a fixed middle so far, not the gaze's (`vr-foveation`, vr/fovea.rs): [vr-foveated-rendering.md](vr-foveated-rendering.md) |
| vr_sky_anchor | native | the sky is drawn around each eye's camera |
| vr_water_reflection | native | reflections are rendered per view |
| vr_tree_leaves, vr_tree_leaves_rules | ported (2026-12-16) | tree.rs `LEAVES_FACE_EYE`, tree.wesl: cards face the eye's position, no roll |
| vr_occlusion_culling, vr_occlusion_rules, vr_loader_queue, vr_tile_texture_retry, vr_depth_resolve | native | the engine's own culling and streaming |
| vr_fader_overlay, vr_fader_size | native | fades are image-space effects on every camera, the eyes included |
| Loading screens (vr_stereo_renderer: "no 3D scene", the panel alone) | ported (2026-12-20) | vr/stereo.rs `place_panel`, render.rs `XrFrameInfo::world_hidden`: behind a loading screen or a seamless door's black the frame holds only the panel, placed in the room, on black |
| vr_comfort_settings | ported (2026-12-16) | kill camera and idle vanity off (nvf_play `HeadsetView`, `IdleVanityOff`); third person put back to first (vr/mod.rs `keep_first_person`) |
| vr_body_view | ported (2026-12-16; seats 2026-12-24) | vr/stereo.rs `take_game_eye`: the view stays in the body's head (seats, scripted cameras, third person); an animation that drives the view keeps its tilt under the head's turn, eased; eating a corpse is seen from behind (2026-12-24, vr/mod.rs `keep_first_person`) |
| vr_menu_scenes, vr_minigame_space, vr_minigames | ported (2026-12-24) | in the room, at the world's own table, machine or terminal: vr/room_scene.rs, vr/room_menu.rs, vr/lock_hands.rs, vr/minigame_seat.rs, vr/table_signals.rs, vr/slot_lever.rs, vr/vigor_room.rs, vr/reflectron_room.rs (fifth pass below) |
| vr_hud_layers, vr_head_hud, vr_hand_hud | ported (head HUD 2026-12-16) | vr/hand_hud.rs: the head panel's upper half (the top left messages and objectives) moved a sixth of its width towards the middle, above the crosshair |
| vr_hud_meters | ported (for both HUDs 2026-12-23) | vr/hand_hud.rs `head_parts`: the panel's own pieces are cut out and shown where Reborn's `vrComputeHeadHudLayout` puts them: the radiation meter left of the messages as far as there is room, the XP meter under it, the sneak word and the breath meter just below the crosshair. Until then only the tile-drawn HUD moved its meters; with the usual one the radiation meter was cut off |
| Menu panel placement (vr_stereo_renderer `submitMenu`, `placePanel`, `placeMenuPanel`) | ported (2026-12-16) | vr/stereo.rs `place_panel`: placed once in the room, level, when a menu appears; a conversation's panel on the line to the speaker's face, moved when the speaker changes or the stick turns |
| vr_menu_cursor, vr_menu_pointer | ported (two lasers 2026-12-22) | vr/laser.rs: a laser in each hand, the one whose trigger clicks takes the pointer, the pointer left alone under the stick until the laser moves 3 %; drawn as quad layers over the panel (render.rs), not as meshes behind it |
| vr_paint, vr_painter, vr_paint_panel, vr_bitmap_font, vr_game_images, vr_dds | native | drawing helpers; NVForever's UI draws its own |
| vr_launcher_*, vr_large_address*, vr_module_path, vr_crash_log | native | NVForever's own menus, launcher and crash reports |
| vr_texts, vr_text_files | native | NVForever's localisation |
| vr_tube_screen | ported (2026-12-23) | the camera's (`weapons\1handpistol\camera.nif`) picture tube on its back: vr/camera_screen.rs draws the view from its taking lens, tube_screen.wgsl Reborn's tube over it (curved glass, scanlines, static, hum bar, phosphor, framing marks); a picture taken is held on it for 0.7 s after a flash |
| vr_scope_*, binoculars | ported | vr/mod.rs `scopes`, vr/binoculars.rs |

## Hands and weapons

| Reborn module | Status | Where / difference |
|---|---|---|
| vr_weapon_hand (Hands mode), vr_weapon_aim | ported | vr/input.rs `hold_weapon`, two-handed hold (two-handed melee weapons too, 2026-12-23); a gun held in both hands or braced has the spread of an aimed one without the slower walk (`HandAim::steady`, 2026-12-23) |
| vr_weapon_hand (FreeHands mode: `placeFreeHands`, `placeOtherHand`) | ported (2026-12-16) | vr/free_hands.rs: the game's own hands at the controllers, Reborn's measured free-hand pose. The stand-in blocks of vr/input.rs show only while no first-person body is drawn (2026-12-20: they showed beside the game's hands on the weapon and at the Pip-Boy) |
| vr_weapon_hand `hideArms`, vr_sleeve_cut, vr_forearm_cut | ported (2026-12-16) | vr/free_hands.rs `gather_arms`: the sleeves cut 1.5 cm inside the Pip-Boy band's far edge on both arms (18.6 cm from the wrist on the rig), at the wrists without a Pip-Boy; triangles beyond the cut left out of a copy of the mesh where Reborn clips with a plane |
| vr_hand_fingers, vr_grab_fingers, vr_openxr finger curls | ported (grab fingers 2026-12-17) | vr/fingers.rs: the free and supporting hands curl with the controls; a hand holding something closes each finger until it meets the object (8 steps, rays along the bones and 0.8 of the last's length past the tip), blended in over 0.1 s, never further than the player's own curl |
| vr_holster | ported | vr/hands.rs |
| vr_weapon_drawn | ported (2026-12-16) | vr/weapon_drawn.rs, player_body.rs `INSTANT_EQUIP`: drawn again unless the hand holstered it (furniture, locked fighting, aiming excepted), another weapon equipped draws it, the draw and holster clips play at once |
| vr_quick_wheel*, vr_game_hotkeys | ported (2026-12-17) | vr/hands.rs opens the weapon wheel at the hand; vr/hand_hud.rs draws it there, 30 cm across, facing the head, cut out of the head panel [design: NVForever's own wheel from the game's pictures, not Reborn's painted ring]; hotkeys set in the Pip-Boy by grip and stick (2026-12-24, vr/pipboy.rs `hotkey_hand`) |
| vr_manual_reload, vr_magazine, vr_reload_animation, vr_weapon_parts, vr_part_highlight, vr_ammo_label, vr_game_ammo | ported (2026-12-17) | vr/reload.rs (Reborn's state machines), vr/magazine.rs: the weapon's own `##` parts (magazine, rack, rounds, cylinder, hinge, lock) posed from its reload clip, their sounds, the parts lit in the HUD colour, the ammunition label, X to change it. 2026-12-20: the magazine in the left hand is held as the clip's hand holds it (`magazineInHand`, its fingers, `vrFindMagazineHold`), in the game's hand at the controller, and the gestures measure from it; 2026-12-23: a magazine is held upright (`vrUprightMagazineHold`), the hand follows one seated in its well, speed loaders take their timing from the clip (`vrFindLoaderTiming`), and a revolver's flick is timed by the clock (60 degrees in 0.15 s, Reborn's issue #33) |
| vr_melee, vr_melee_swing, vr_melee_object_hit | ported (blade from the model 2026-12-23, the push on things 2026-12-24) | nvf_play `hand_melee`, `combat::melee`; the blade's reach is the weapon's own model's, not a fixed length |
| vr_bare_hand | ported (2026-12-16) | vr/hands.rs `HandAim::bare`, nvf_play `combat::melee`: the left fist with a gun or grenade in hand, both holstered, strike with the Fists' blow; not beside a melee weapon [design] |
| vr_power_attack, vr_power_attack_rules, vr_charge_ring | ported | vr/charge_ring.rs, combat's hand power cost; the charge is spent by a blow that lands, once a hold of the trigger (2026-12-23) |
| vr_throw, vr_hand_throw | ported (arming 2026-12-16) | vr/hands.rs throws by the hand's motion; vr/throw_arm.rs: the left grip pulls the pin, the left trigger lights a fuse or presses a button; unarmed, a grenade stays in the hand |
| vr_throw_animation | ported (2026-12-17) | vr/throw_arm.rs: the attack clip's sounds before the arming as the left hand nears the part, the rest at the arming [design: split at the last sound key before the release, not at the left hand bone's nearest]; mines armed by their parts or a button anywhere, placed by a press of the trigger as fast as the hand moves (vr/hands.rs, nvf_play `HandAim::throw_max`). 2026-12-23: a spear or a throwing knife turns to its throwing grip as the clip lets go of it (player_body.rs `thrown_grip`); vr/throw_parts.rs: the dynamite's lighter in the left fist with its flame, the lit fuse's sparks until the throw, the pulled pin in the hand, a mine's light and its pressed button |
| vr_consumables, vr_consumable_gesture, vr_consumable_animation | ported (animations 2026-12-23) | vr/aid.rs: the zones; vr/use_anim.rs reads the player's own copy of Hit - B42 Inject Anim Pack (loose files, none shipped), vr/consume.rs plays it by hand: the prop and the fingers, the cap taken by the right hand or the cork bitten off, the parts and sounds on the use clock. [Corrected: until 2026-12-23 this row said ported with the animations missing.] |
| vr_grab, vr_physics_grab, vr_hand_body | ported (in-hand grab 2026-12-17) | nvf_play `hand_grab`, fnv-phys `grab::HandGrip`: either hand's grip takes what it touches (14 rays from 10 cm) at the touch point, or pulls what its ray names into the hand (4 m/s, slower over 10 kg); springs per hand, both hands on one body share it; let go at the chest, an item goes in the inventory; vr/free_hands.rs keeps the drawn hand on it (3 cm / 0.15 rad settle, palm turned up to 0.6 rad, 0.12 s blend). [Corrected: until 2026-12-17 this row said ported while the VR grab was the flat game's ray grab.] |
| vr_npc_limb | ported | vr/limb_hold.rs |
| vr_npc_manhandle, vr_npc_drag, vr_npc_reaction, vr_npc_temper | ported (2026-12-17) | vr/manhandle.rs: temper (attack or complain), anger (complaints, an assault past 9), the grip's Strength margin, the drag, yanks and shoves, small creatures knocked down, action points. 2026-12-23: the held actor turns with the pull and the twist of two hands, and dragging slows the player (Reborn's `VrNpcPlayerBrake`). [hypothesis: the complaint topics are tried by name; observed on the rig 2026-12-17: none of `PlayerInIronSights`, `PlayerAiming`, `ShootBow`, `PlayerFiring` is in FalloutNV.esm + DLC, so the actor complains with no line and only anger counts] |
| vr_npc_gaze, vr_head_look | ported (the one talked to 2026-12-24) | nvf_play `HandAim::head`, vr head look |
| vr_activate_target, vr_hand_activate_pick, vr_action_filter | ported | nvf_play `activate::choose_hand`, vr/input.rs |
| vr_prompt_icon, vr_hand_hud `VrPromptHand` | ported (2026-12-17) | vr/hand_hud.rs: the prompt at the hand whose ray named its target (2026-12-23), without rays at the hand nearest it (`prompt_hand`, 5 cm margin); at the left hand the prompt names X and X activates (vr/input.rs `feed_gamepad`, nvf_play `activate::prompt_at_left`) |

## Pip-Boy, menus, text

| Reborn module | Status | Where / difference |
|---|---|---|
| vr_pipboy_gaze, vr_pipboy_control, vr_pipboy_size, vr_pipboy_render | ported (on the wrist 2026-12-20) | vr/pipboy.rs: opened by a look at the left wrist, closed by looking away 0.6 s or the buttons; it stays on the wrist, the arms at their controllers (vr/free_hands.rs); the VR tab's size grows the device while open (0.25 s) and its angle turns it about the forearm (`place_device`) |
| vr_pipboy_float | removed (2026-12-20) | not Reborn's: untracked files in the fork, absent from its releases; the fork owner asked for it out |
| vr_pipboy_touch, vr_pipboy_touch_game | ported | vr/pipboy_touch.rs |
| vr_pipboy_animation | ported (2026-12-17) | vr/mod.rs `skip_pipboy_clips`, nvf_play `pipboy::PipBoy::instant`: up and down on the next step |
| vr_options, vr_options_file, vr_options_menu | ported | vr/comfort.rs (Settings › VR) |
| vr_text_field_keyboard, vr_field_keyboard, vr_game_text_edit | ported | nvf_play chargen name menu's headset keyboard |
| vr_console_terminal, vr_console_screen, vr_terminal_*, vr_game_console | ported (2026-12-23; the world's terminals on their own glass 2026-12-24, vr/terminal_room.rs) | vr/console_terminal.rs, vr/console_keyboard.rs, nvf_play `terminal::console_page`: the console on the game's own terminal in the room, its keyboard folds out and types by the lasers; the panel with vr/console_keys.rs only where the models or the font are missing |
| vr_caravan_pick, vr_caravan_reach, vr_caravan_values | ported (2026-12-23) | vr/caravan_table.rs: a table in the room with the challenger across it, the hand's fan, the cards picked and laid by the lasers, the challenger reaching to lay his, the values on the mat. [Corrected: until 2026-12-23 this row said native, "no table here to pick on"; that was a reason not to build one, not a fact about the game.] |
| vr_live_casino, vr_live_casino_state | ported (2026-12-24) | vr/mod.rs `live_minigames`; the world stops in combat, under a message and under the console |
| vr_tutorials, vr_texts | ported | nvf_play headset_texts.rs (the Grab tutorials added 2026-12-16); since 2026-12-24 the keyboard's help on V.A.T.S., lockpicking, ammunition and moving shows the gamepad's text with the VR controls' names |

## Playing

| Reborn module | Status | Where / difference |
|---|---|---|
| vr_controls, vr_controller_pad, vr_virtual_gamepad, vr_gamepad_hook, vr_gamepad_head, vr_jip_gamepad | ported | vr/input.rs (a gamepad of its own) |
| vr_turn_input | ported | vr/comfort.rs |
| vr_sneak, vr_sneak_rules, vr_roomscale, vr_roomscale_rules | ported | vr/body.rs |
| vr_game_state, vr_game_space, vr_types, vr_math | native | helpers |
| vr_game_settings, vr_performance_mode, vr_engine_patches, vr_engine_patch_table, vr_engine_math_stubs, vr_fast_math, vr_game_heap, vr_block_heap, vr_game_memory, vr_game_addresses, vr_game_nodes, vr_game_file, vr_kf_reader, vr_game_sequence, vr_game_sound, vr_sound_keys, vr_game_timer*, vr_game_depth, vr_scene_model, vr_weapon_types | native | the executable's patches and readers; NVForever has its own engine (decal limits left out by the fork owner's choice) |
| vr_sound_focus | native | NVForever's audio does not stop without focus |
| vr_developer_mode | native | NVForever's console and test aids |

## Line-by-line pass, 2026-12-22

Rows above that said "ported" and were not, or differed; fixed in this pass:

- Vibration (every `applyHaptic`): the port had none. vr/haptics.rs: holsters, quick wheel,
  aid, grabs, the manual reload, melee blows, the charged swing, grenade arming, the console's
  keys, the Pip-Boy's finger.
- One laser (the right hand's) instead of one in each.
- The gun hung at the aim pose, ahead of the hand; Reborn holds it at the grip's position
  turned as the aim (`handInGame`).
- No braced pistol grip (`BracedGripDistance`), and the reticle ignored the two-handed turn.
- Fingers curled with the controls only, added on top of the animation's pose; now tracked
  joints (`XR_EXT_hand_tracking`) or touch sensors, between Reborn's open and fist poses.
- No stick turning in conversations (`vrDialogueTurnStick`); the trigger attacked with the
  weapon holstered (`handsFree`).
- Laser trigger at 60 % where Reborn's is 55 %.
- The sleeve cut dropped whole triangles (a jagged, see-through arm end); it now cuts at the
  plane, as Reborn's clip plane does, and closes the end.
- Aid caps and corks, and the items' own use animations, stayed left out here (done on
  2026-12-23, fourth pass); throw, melee and use-zone values were checked equal. The magazine pouch and the eject reach are
  wider than Reborn's on purpose.

Checked on the rig [observed]: the lasers over the main and pause menus and clicking them,
Menu button opening the pause menu, the right arm's end, a pointing left hand, the two-handed
rifle, blood before the eyes.

Left then, done on 2026-12-23: movement held while the player eats a corpse
(`VrBodyView::holdsMove`), the quick-loot list's stick scroll (`vrApplyLootListScroll`).

## Second pass over every module, 2026-12-23

All of Reborn's `vr_*` modules were listed with their own summaries and checked against the
port (by feature, not line by line). Added and tested [design]. On the fake-headset rig the
label, the item model, the camera screen and the fade were seen; the grabbed actor's line
was not heard (only that both topics exist), and nothing was tried in a real headset:

- The label of the ammunition in the left hand (it was worked out and never drawn).
- Fades to black fill the eyes, not only the menu panel (vr_fader_overlay).
- The aid item in the left hand is its own model, not a plain shape.
- The camera's back screen shows its lens's view (its tube effects came with the third pass).
- Grabbed actors complain: the topics are `PLAYERINIRONSITES` and `PLAYERFIREWEAPON`.

Not ported, and why:

- The decal limit: left out by the fork owner's choice. Foveation at a lower shading rate: not wanted;
  the real thing is being built ([vr-foveated-rendering.md](vr-foveated-rendering.md)).
- (Item use animations, Caravan at a table and the console's terminal stood here with reasons
  that were none. They are ported: fourth pass, below.)
- Patches and fixes to the original 32-bit game (heap, timers, occlusion, launcher,
  Direct3D): they have no counterpart here.

## Third pass: a review of the port, 2026-12-23

The port was read again against Reborn's newest state (`issues-33-35`, 52bae7ef; the table was
made from 2945b6e8), its fixes since then included. Faults of the port's own, fixed:

- A lost session closed the game (LOSS_PENDING); it is made again (vr/mod.rs `recover`).
- A frame with more layers than the runtime takes would have been refused whole; the smallest
  parts are left out (vr/render.rs `fitting`).
- The head panel's cut for the prompt took the subtitles below it away.
- With the usual HUD the head panel's shifted upper half cut the radiation meter off.
- A living limb let go by the rules (a small creature knocked down) was taken again every other
  frame while the grip stayed held.
- The arming's vibration was felt for the first grenade of a session only.
- V.A.T.S. shots waited for the manual reload.
- SteamVR going away closed the game at once, whatever was not saved lost: the runtime sends
  EXITING when its server dies too [observed: rig, vrserver.exe killed]. The game autosaves
  first (vr/mod.rs `close_saved`). Reborn's game stays open without VR; here it closes, since
  SteamVR's own "quit game" sends the same event [design].
- A session the runtime refused at the start was never asked for again (SteamVR refuses one
  while the game before is still closing [observed: rig]); it is asked for every 2 s (vr/mod.rs
  `create_session`). That alone never got one; see the fourth pass.
- The throwing spear was taken for a grenade: whether a weapon is thrown was read from its
  model's folder, and the game keeps the spear's among the grenades'. It is read from the
  weapon's type, as Reborn reads it (vr/throw_arm.rs), so the spear gets its throw's grip.
- The throw's clip was read once, in the frame the weapon came into the hand, before combat had
  named its attack: a spear's grip and a grenade's pin sounds were never found [observed: rig].
  It is read once the weapon has settled, and asked for again until it is there (`SETTLED`).
- A living actor held by an upper arm folded over backwards: the chest its arm hangs from went
  limp with it. The limb now goes limp up to the first body other limbs hang from, the whole
  arm with a held hand (vr/limb_hold.rs `limb_at`; Reborn's `vrLimbLoosen`).
- A living actor too strong to drag stayed held from any distance; it pulls free of the hand at
  0.6 m, or at 1.4 m where the grip keeps it in place (`pulled_free`; Reborn's
  `PullFreeStretch`, `MaxStretch`).
- An outfit's short sleeves hung in the air above the moved arms: meshes of the upper arms and
  the body alone were neither cut nor hidden (vr/free_hands.rs `above_forearms`).
- The help texts named the left trigger for aiming, which it does not do in VR.

Reborn's behaviour that was missing or differed, ported (the table's rows of this date), and:

- Turning waits until the stick has rested at the centre for 0.1 s after a menu (issue #29);
  the snap's release and the dead zones are Reborn's.
- Roulette: the laser only moves the chip's marker, the triggers raise and lower the stake, A
  places a chip and Y takes it back (issue #35).
- Fists strike when closed, and not while the hand holds or works something; the guard is
  Reborn's pose.
- Quick Loot's list moves with the stick of the hand it is shown at (vr/input.rs
  `feed_gamepad`); the left one does not walk meanwhile, the right one does not open the wheel.
- While the player eats a corpse neither the stick nor the room moves them (vr/body.rs
  `eating`).
- A hot-tempered actor that is grabbed attacks only if it has no line to complain with and none
  of its factions idolizes the player (vr/manhandle.rs `has_complaint`, `idolized`); the port
  had constants for both.
- In a conversation X clicks with the left laser while it points at the panel; on the companion
  wheel X and A click with the two lasers (vr/laser.rs `x_clicks`, `a_clicks`).

Reborn's options that only its configuration file has (melee speed and hits a second, the
actors' handling factors, the crouch's depth, the flick's angle) are fixed here at its defaults
[design]. While an aid item without an animation of its own is in the hand the weapon stays in
the other [design]; with one it is put away, as Reborn does, for the right hand to take the cap.

## Fourth pass: what the first three had left out, 2026-12-23

The owner asked for every item the lists above had set aside. Each was ported from Reborn's
sources, with its distances and times, then run on the rig (SteamVR's null headset, the vrtest
controllers, pictures from the headset's own window). [observed] says seen there.

**Headset only.** In VR neither the mouse nor the keyboard reaches the game, in play, in any menu,
in the console or while loading (vr/input_lock.rs); the flat game is as it was. [observed: keys, clicks,
the wheel and Alt+F4 sent to the game's window do nothing and are named once in the log; the
same keys work in the flat game.] The window's own close button still closes the game.

**The console's terminal** (vr/console_terminal.rs, vr/console_keyboard.rs). [observed: it stands
before the player, the keyboard folds out, keys typed by the laser appear on the glass, a
trigger on the screen picks nothing behind it, B folds it away.]

**Caravan at a table** (vr/caravan_table.rs). [observed: the table before the player and the
challenger behind it, his cards in the raised hand, the fan in the left hand, a whole game
played by the rules, the challenger's arm reaching to lay a card.]

**Throwing** (vr/throw_parts.rs). [observed: the lighter in the fist, its flame while the trigger is
held, the fuse lit by it, sparks at its end.]

**Item use animations** (vr/consume.rs, vr/use_anim.rs). The pack is not on the rig's PC: its clip
format was checked with two clips other mods ship for it, on a stand-in model. [observed: the item in
the hand, the cap taken by the right hand and dropped, the use clock at the mouth, the item gone
and the message.] With the real B42 Inject pack a Nuka-Cola was drunk on 2026-12-24, its own bottle
and cap seen [observed].

Faults the rig showed, which no unit test had, fixed:

- Alt alone over the game's window, a drag of its title bar or its menu stopped the picture in
  the headset until let go: Windows runs a loop of its own meanwhile (vendored winit
  `modeless.rs`; the title bar still drags the window).
- The sparks of the fuse, and any smoke or flame a held weapon's own model gives off, came from
  where the flat game holds the weapon, 25 cm off the hand; a beam that follows the muzzle did
  so from its second frame on (particles.rs `HandHeld`, vr/input.rs `from_the_hand`).
- Started again while the game before was still closing, the game stayed without a picture for
  good. The third pass had it ask for a session every 2 s, and nobody had watched one being
  given: SteamVR forgets the application when the older one of its name is gone, and refuses
  the instance made until then. Each try now has a new instance (vr/mod.rs `create_session`).
- The buttons' names in Caravan, blackjack, roulette, slots and lockpicking were cut off at the
  panel's right edge, a headset's being longer than a pad's ("Right Trigger)"); the column moves
  in as far as they need (nvf_play `casino_hud::column_right`, `caravan::screen::buttons_right`).

Deliberate differences [design]:

- Without the animation pack an item is still brought to the mouth, the arm or the eyes; Reborn
  then uses it at once.
- Only loose files of the pack are found, as in Reborn: installed from an archive that is not
  unpacked it is not seen.

What the rig cannot tell, and only a headset can: whether distances feel right, vibration, the
sound's impression, and how the hands look while they really move.

## Fifth pass: behaviour by behaviour, 2026-12-24

The four passes above went by module or by the item someone had noticed. This one went through
Reborn's README and its whole change log line by line; the result is
[vr-reborn-checklist.md](vr-reborn-checklist.md), which says of every behaviour how it was checked.
Several rows above said "ported" for modules whose behaviours were not all there. [Corrected]:

- **Mini-games in the room.** `vr_menu_scenes`, `vr_minigames`: until this pass the lock, the
  tables, the vigor tester and the creator were pictures around the head or on the panel. The row
  also claimed "Reborn draws the Reflectron on the panel"; it stands it in the room since v0.14.
  Now, as in Reborn: the lock before the player, turned by both hands (vr/lock_hands.rs);
  a terminal's text on its own glass (vr/terminal_room.rs); roulette and blackjack on the world's
  own table from a seat at it, whoever is in the way not drawn, a tap and a wave as signals
  (vr/minigame_seat.rs, vr/table_signals.rs); the slot machine's lever pulled by a grip
  (vr/slot_lever.rs); the vigor tester on the machine in the room (vr/vigor_room.rs); the
  Reflectron with the face on its glass (vr/reflectron_room.rs).
- **Hands behind things.** `vr_render_passes`: hands and weapon were drawn over the world; they are
  at their true depth, what stands before them hides them.
- **Arms in menus.** They stayed in view while the lasers worked a menu (vr/free_hands.rs `arms_away`).
- **Triggers over nothing** are the pad's (vr/laser.rs `over_nothing`), so they raise and lower a bet.
- **The live casino** went on in combat, under a message and under the console; Reborn stops it.
- **Hotkeys from the Pip-Boy**: the help said to hold the grip and push the stick towards a slot; it
  now does that (nvf_play `pipboy::hotkey_panel`).
- **Blows push things** (`vr_melee_object_hit`): the sound, the mark and the scripts were there, the
  push was not.
- **Eating a corpse** is seen from behind the player (`vr_body_view`); only the standing still was there.
- **V.A.T.S.** (`adjustVatsCamera`): the view was held on the target, so the whole room turned with
  the head, and the hands and the weapon were left out. Now the player is turned onto each target
  once, the head looks about from there, and hands and weapon stay in view (nvf_play `vats_mode`,
  `VatsMode::headset`; vr/input.rs `follow_head`).
- **Marks on things in view** (V.A.T.S.'s chances, a grenade's mark) were placed by the flat view's
  camera on a panel that is narrower than the view and stands still in a menu, so they slid off
  their thing as the head turned. They are on the line from the eye through the panel now, and so
  is the pointer's line into the world (nvf_play `panel_sight`).
- **A weapon just drawn** (`VrDrawSettle`): with a minigun the hand showed up to 2 m from its
  controller for the moment the game needs to bring it onto the grip (vr/weapon_drawn.rs `Settle`).
- **Hands with 4x anti-aliasing and no upscaler** were hazed over by the fog: the first version of
  the true depth wrote it in the fragment stage. Ordinary pipelines do now (nvf-assets
  `nif_material.rs`).
- **Grey stand-in hands** showed in menus and beside a meal, where Reborn shows none
  (vr/free_hands.rs `none_wanted`).
- **The Reflectron's face** was the fighting stance's, turned aside with the head down: the weapon
  that is kept drawn is put away while the creator is open (vr/weapon_drawn.rs).
- **A start that failed**: one of this pass's systems asked twice for the same data and stopped the
  game as it started, which compiling does not show; a test starts every system of vr/ now
  (`the_headset_s_systems_can_all_be_started`).
- **Sitting down** (`vr_body_view`): the view kept the heading the player stood with, so a chair
  used from behind left the eyes before its back, and grey stand-in hands floated over it. The
  eyes are the seated body's now, the body is seen (all but its head), the view turns with it and
  the head looks about freely (player_body.rs `headset_seat_heading`), with a short ease between
  standing and sitting (vr/stereo.rs `EyeEase`).
- **Binoculars** (`vrComputeScopeGlass`): one disc half a metre ahead, seen by both eyes at that
  distance, still dim at half way and with the world beside it. It is a view before each eye now,
  as far away as the world, opening and brightening as they come up, the dark of the barrels
  around it (vr/binoculars.wesl).
- **The opening's film** played on its panel in a glaring white room; the room is black.
- **Who is talked to** looked at the game's eye, past a player who had stepped aside; everybody else
  looked at the headset already (`vr_npc_gaze`; nvforever `dialogue_look.rs`).
- **A blow of a hand whose tracking jumps** threw things at the speed of the jump; a blow counts for
  a fast swing at most (nvf_play `hand_melee::blow_push`).
- **The melee weapon's hits lay off the weapon**: the blade was measured once, 26 ms after it
  was equipped, with the turn the drawing clip had there. A super sledge swept through Easy
  Pete hit nothing; its hit line ended half a metre left of the hand while the drawn head was
  up and right of it. The blade now follows the weapon as it rests in the hand, and the
  clip that brings it out does not count as a swing (vr/input.rs `hold_weapon`, vr/hands.rs
  `held_still`). The same swing now touches Easy Pete; a blade held across the face blocks.
- **An unarmed right hand took nothing**: with bare fists raised or a weapon worn on the fist
  the right grip was dead, where Reborn's takes things (`updatePhysicsGrab`). One rule now says
  what either hand may take or keep (vr/hands.rs `may_take`), for things, limbs and pushes. A
  thing carried in the left hand past the gun stays in the hand instead of being dropped for
  the gun, one carried past the holster is kept, and the living are neither held nor shoved
  while a script keeps the player from fighting.
- **A thing pulled into the hand hung beside it**: it was held by its origin, a bottle's foot,
  not its centre of mass, and the drawn hand then turned its palm towards where the thing had
  lain, which Reborn does only for a thing touched. The bottle floated 15 cm over the fist; now
  its middle is at the hand (fnv-phys `grip_centre`, nvf_play `hand_grab`, vr/free_hands.rs).
  Nor does one hand pull a thing out of the other.
- **Bare fists were drawn 10 cm too low**: with fists raised or a weapon worn on the fist the
  empty weapon node was put at the controller, not the hand (Reborn's `fist` in `placeModel`),
  and the right hand stayed the game's fist whatever the player's fingers did. The hand is now
  where the controller is, its fingers the player's while nothing is worn on it
  (vr/free_hands.rs `rig_to_hand`).
- **A stool taken for the table**: a card table's own stools are named after it, and a menu opened
  without its table picked the nearest of them (nvf_play `roulette::table_model`).
- **The load in the hand could not be seen** (`placeMagazine`'s `m_shownRound`): the game's clips
  switch a speed loader, a stripper clip or a missile's shapes off, and the reload clip that
  switches them on again is not played when the hands reload. A new missile, mini-nuke or speed
  loader was an empty hand, and after its first shot a launcher looked empty for ever, while the
  log said the round was pushed home. What the hand holds is seen now, and a launcher's round in
  its tube (player_body.rs `first_person_shapes_under`, vr/magazine.rs).
- **The grenade machinegun could not be reloaded** (`readHinge`, `closedAtStart`): its model has the
  lid over the drum open, which was taken for shut, and its turn was read the long way round
  (215 degrees), so the lid did not follow the hand and the drum had no way out (vr/reload.rs
  `find_opening`, `short_turn`). The minigun's was right.
- **Shells and speed loaders floated beside the hand** on the weapons that open: they hang from
  the crane or the barrels, which had swung out, and the hand's place was worked out with them
  shut. A caravan shotgun's shell was a hand's breadth above the fingers (vr/magazine.rs
  `drawn_of`).
- **The lever-action shotgun's lever** (`readRack`, `placeRack`): it stood open when the hand took
  it and shut when pulled, because its way was read from the middle of its meshes. By its node's
  place, as Reborn reads it, it has none, and it comes 4 cm straight back like every part no clip
  pulls.
- **The right hand on a launcher** had its fingers stretched past the grip: the launchers' aim clip
  keys the left hand's fingers only, and the idle's open hand showed, out of view on the flat
  screen. The fingers stay as the draw clip leaves them (player_body.rs `drawn_fingers_clip`).
- **The Pip-Boy's menu flashed before the eyes** as the forearm was looked at: for the one frame
  before the arm's screen has the picture, the big panel showed it. On the flat screen the arm's
  raise covers that moment, and VR has no raise. The panel waits for the arm now (nvf_play
  `pipboy.rs` `MODEL_WAIT`), also through a change of clothes, which builds the arm again. Six
  flashes were caught in 42 openings before, none in 81 after.
- **Grey shapes at the first look after a new build**: the arms were left out behind the loading
  screen, as in a menu, so their shaders were built only when they were first seen, and the whole
  Pip-Boy or its screen stood there as a plain grey shape for up to a quarter of a second. They
  are drawn behind the loading screen now, which the headset does not show
  (vr/free_hands.rs `away`), and the Pip-Boy's warm-up watches the eyes (pipboy_ready.rs).
- **The names of the controls in the menus** (Reborn draws the game's own button pictures; ours are
  words, "Right Grip)" where the flat game says "RB)", and some did not fit):
  - The Pip-Boy's STATS and DATA pages, and its mod menu, named no button at all: with a controller
    the menu files hide the words for a picture of an Xbox button. They are not told of a headset's
    controllers now (nvf_play `tiles/mod.rs` `pad_pictures`): "Stimpak A)", "Place Marker X)".
  - ITEMS' "Right Grip)" and "Left Grip)" ran under the device's frame, and on a chair, where the
    Pip-Boy shows on the panel, were cut off at the picture's edge. They read "R Grip)" and
    "L Grip)" there and stand further left (`tiles/inventory_menu.rs` `hand_key`,
    `HEADSET_HINT_INSET`; `pipboy.rs` `flat_crop`).
  - A container's and a merchant's "Left Trigger)" and "Right Trigger)" were struck through by
    the lists' lines; the line is cut around them, as around a heading (`menu/look.rs`
    `pick_hint_place`).
- **Help that told a VR player to use the mouse** (`vrTutorialTextSource`): the pages on V.A.T.S.,
  lockpicking, ammunition, healing limbs and moving kept the keyboard's text, "left-click on a
  limb". They show the gamepad version's from the player's own data now, its buttons by the VR
  controls' names; healing limbs has words of its own, as its gamepad page describes a limb mode
  this Pip-Boy does not have (nvf_play `headset_texts.rs` `SOURCES`).
- **The Pip-Boy opened over a reload** (`leftHandBusy`, both of them): a look at the left hand
  while it brought a magazine or rounds, worked the slide, held a grenade's pin or a lit lighter
  could count as a look at the wrist. It stays shut until the hand is done (vr/pipboy.rs `wrist`)
  [observed: rig 2026-12-24, a 10mm pistol's magazine in the hand: open before, shut after].
