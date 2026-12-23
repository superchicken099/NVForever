# FNVVR Reborn → NVForever VR: module-by-module parity

Every module of FNVVR Reborn's VR layer (the user's fork, `src/d3d9/vr/`, HEAD 2945b6e8,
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
| vr_openxr_* (actions, backend, convert, input, loader, image copy, vulkan device, failure log) | ported | vr/xr.rs, vr/input.rs (OpenXR only) |
| vr_openvr_*, vr_emulator_*, vr_preview_window, vr_backend*, vr_d3d9_bridge, vr_eye_transition, vr_extension_provider | native | NVForever renders through OpenXR directly |
| vr_game_camera, vr_culling_camera, vr_render_passes, vr_repeated_passes, vr_pass_tracking, vr_render_profile, vr_gpu_timer, vr_gpu_profile, vr_spike_log, vr_frame_stats, vr_cpu_sampler, vr_cpu_samples | native | each eye is a Bevy camera with its own culling and passes |
| vr_game_resolution, vr_interface_shape, vr_game_window | native | eye size from the runtime; the interface lays out on its own panel image |
| vr_dlss, vr_dlss_math, vr_dlss_protocol, dlss_host | ported | upscaler/, late upscale (vr/stereo.rs) |
| vr_foveation*, vr_foveated_inset* | missing | left out by the user's choice (2026-12-15) |
| vr_sky_anchor | native | the sky is drawn around each eye's camera |
| vr_water_reflection | native | reflections are rendered per view |
| vr_tree_leaves, vr_tree_leaves_rules | ported (2026-12-16) | tree.rs `LEAVES_FACE_EYE`, tree.wesl: cards face the eye's position, no roll |
| vr_occlusion_culling, vr_occlusion_rules, vr_loader_queue, vr_tile_texture_retry, vr_depth_resolve | native | the engine's own culling and streaming |
| vr_fader_overlay, vr_fader_size | native | fades are image-space effects on every camera, the eyes included |
| Loading screens (vr_stereo_renderer: "no 3D scene", the panel alone) | ported (2026-12-20) | vr/stereo.rs `place_panel`, render.rs `XrFrameInfo::world_hidden`: behind a loading screen or a seamless door's black the frame holds only the panel, placed in the room, on black |
| vr_comfort_settings | ported (2026-12-16) | kill camera and idle vanity off (nvf_play `HeadsetView`, `IdleVanityOff`); third person put back to first (vr/mod.rs `keep_first_person`) |
| vr_body_view | ported (2026-12-16) | vr/stereo.rs `take_game_eye`: the view stays in the body's head (seats, scripted cameras, third person); an animation that drives the view keeps its tilt under the head's turn, eased |
| vr_menu_scenes, vr_minigame_space, vr_minigames | ported | vr/stereo.rs `SceneView` (mini-games in the room); the character creator's portrait is seen from its camera, level (Reborn draws the Reflectron on the panel) |
| vr_hud_layers, vr_head_hud, vr_hand_hud | ported (head HUD 2026-12-16) | vr/hand_hud.rs: the head panel's upper half (the top left messages and objectives) moved a sixth of its width towards the middle, above the crosshair |
| vr_hud_meters | ported (2026-12-17) | nvf_play `tiles::vanilla::write_meters_column` (on with the hand HUD, `hud::HeadHudMeters`): the radiation meter in the messages' row, the XP meter 120 units under it, the sneak and breath meters 30 units below the middle; the XP meter's raise by the HUD's visibility mode is not kept |
| Menu panel placement (vr_stereo_renderer `submitMenu`, `placePanel`, `placeMenuPanel`) | ported (2026-12-16) | vr/stereo.rs `place_panel`: placed once in the room, level, when a menu appears; a conversation's panel on the line to the speaker's face, moved when the speaker changes or the stick turns |
| vr_menu_cursor, vr_menu_pointer | ported (two lasers 2026-12-22) | vr/laser.rs: a laser in each hand, the one whose trigger clicks takes the pointer, the pointer left alone under the stick until the laser moves 3 %; drawn as quad layers over the panel (render.rs), not as meshes behind it |
| vr_paint, vr_painter, vr_paint_panel, vr_bitmap_font, vr_game_images, vr_dds | native | drawing helpers; NVForever's UI draws its own |
| vr_launcher_*, vr_large_address*, vr_module_path, vr_crash_log | native | NVForever's own menus, launcher and crash reports |
| vr_texts, vr_text_files | native | NVForever's localisation |
| vr_tube_screen | missing | the camera's (`weapons\1handpistol\camera.nif`) picture tube on its back: Reborn draws the view from its taking lens through a tube shader (curved glass, scanlines, static, hum bar, phosphor, framing marks); NVForever's lens table has no entry for the camera, which keeps the game's own sight [earlier rows called this the console terminal's look, wrongly] |
| vr_scope_*, binoculars | ported | vr/mod.rs `scopes`, vr/binoculars.rs |

## Hands and weapons

| Reborn module | Status | Where / difference |
|---|---|---|
| vr_weapon_hand (Hands mode), vr_weapon_aim | ported | vr/input.rs `hold_weapon`, two-handed hold |
| vr_weapon_hand (FreeHands mode: `placeFreeHands`, `placeOtherHand`) | ported (2026-12-16) | vr/free_hands.rs: the game's own hands at the controllers, Reborn's measured free-hand pose. The stand-in blocks of vr/input.rs show only while no first-person body is drawn (2026-12-20: they showed beside the game's hands on the weapon and at the Pip-Boy) |
| vr_weapon_hand `hideArms`, vr_sleeve_cut, vr_forearm_cut | ported (2026-12-16) | vr/free_hands.rs `gather_arms`: the sleeves cut 1.5 cm inside the Pip-Boy band's far edge on both arms (18.6 cm from the wrist on the rig), at the wrists without a Pip-Boy; triangles beyond the cut left out of a copy of the mesh where Reborn clips with a plane |
| vr_hand_fingers, vr_grab_fingers, vr_openxr finger curls | ported (grab fingers 2026-12-17) | vr/fingers.rs: the free and supporting hands curl with the controls; a hand holding something closes each finger until it meets the object (8 steps, rays along the bones and 0.8 of the last's length past the tip), blended in over 0.1 s, never further than the player's own curl |
| vr_holster | ported | vr/hands.rs |
| vr_weapon_drawn | ported (2026-12-16) | vr/weapon_drawn.rs, player_body.rs `INSTANT_EQUIP`: drawn again unless the hand holstered it (furniture, locked fighting, aiming excepted), another weapon equipped draws it, the draw and holster clips play at once |
| vr_quick_wheel*, vr_game_hotkeys | ported (2026-12-17) | vr/hands.rs opens the weapon wheel at the hand; vr/hand_hud.rs draws it there, 30 cm across, facing the head, cut out of the head panel [design: NVForever's own wheel from the game's pictures, not Reborn's painted ring] |
| vr_manual_reload, vr_magazine, vr_reload_animation, vr_weapon_parts, vr_part_highlight, vr_ammo_label, vr_game_ammo | ported (2026-12-17) | vr/reload.rs (Reborn's state machines), vr/magazine.rs: the weapon's own `##` parts (magazine, rack, rounds, cylinder, hinge, lock) posed from its reload clip, their sounds, the parts lit in the HUD colour, the ammunition label, X to change it. 2026-12-20: the magazine in the left hand is held as the clip's hand holds it (`magazineInHand`, its fingers, `vrFindMagazineHold`), in the game's hand at the controller, and the gestures measure from it; not ported: Reborn's turning of a magazine held upside down (`vrUprightMagazineHold`) and the hand following a magazine seated in its well |
| vr_melee, vr_melee_swing, vr_melee_object_hit | ported | nvf_play `hand_melee`, `combat::melee` |
| vr_bare_hand | ported (2026-12-16) | vr/hands.rs `HandAim::bare`, nvf_play `combat::melee`: the left fist with a gun or grenade in hand, both holstered, strike with the Fists' blow; not beside a melee weapon [design] |
| vr_power_attack, vr_power_attack_rules, vr_charge_ring | ported | vr/charge_ring.rs, combat's hand power cost |
| vr_throw, vr_hand_throw | ported (arming 2026-12-16) | vr/hands.rs throws by the hand's motion; vr/throw_arm.rs: the left grip pulls the pin, the left trigger lights a fuse or presses a button; unarmed, a grenade stays in the hand |
| vr_throw_animation | ported (2026-12-17) | vr/throw_arm.rs: the attack clip's sounds before the arming as the left hand nears the part, the rest at the arming [design: split at the last sound key before the release, not at the left hand bone's nearest]; mines armed by their parts or a button anywhere, placed by a press of the trigger as fast as the hand moves (vr/hands.rs, nvf_play `HandAim::throw_max`) |
| vr_consumables, vr_consumable_gesture, vr_consumable_animation | ported | vr/aid.rs (the B42 Inject animations are not played) |
| vr_grab, vr_physics_grab, vr_hand_body | ported (in-hand grab 2026-12-17) | nvf_play `hand_grab`, fnv-phys `grab::HandGrip`: either hand's grip takes what it touches (14 rays from 10 cm) at the touch point, or pulls what its ray names into the hand (4 m/s, slower over 10 kg); springs per hand, both hands on one body share it; let go at the chest, an item goes in the inventory; vr/free_hands.rs keeps the drawn hand on it (3 cm / 0.15 rad settle, palm turned up to 0.6 rad, 0.12 s blend). [Corrected: until 2026-12-17 this row said ported while the VR grab was the flat game's ray grab.] |
| vr_npc_limb | ported | vr/limb_hold.rs |
| vr_npc_manhandle, vr_npc_drag, vr_npc_reaction, vr_npc_temper | ported (2026-12-17) | vr/manhandle.rs: temper (attack or complain), anger (complaints, an assault past 9), the grip's Strength margin, the drag, yanks and shoves, small creatures knocked down, action points. [design: the actor's heading is left to it and the player is not slowed; hypothesis: the complaint topics are tried by name; observed on the rig 2026-12-17: none of `PlayerInIronSights`, `PlayerAiming`, `ShootBow`, `PlayerFiring` is in FalloutNV.esm + DLC, so the actor complains with no line and only anger counts] |
| vr_npc_gaze, vr_head_look | ported | nvf_play `HandAim::head`, vr head look |
| vr_activate_target, vr_hand_activate_pick, vr_action_filter | ported | nvf_play `activate::choose_hand`, vr/input.rs |
| vr_prompt_icon, vr_hand_hud `VrPromptHand` | ported (2026-12-17) | vr/hand_hud.rs `prompt_hand`: the prompt at the hand nearest its target (5 cm margin); at the left hand the prompt names X and X activates (vr/input.rs `feed_gamepad`, nvf_play `activate::prompt_at_left`) |

## Pip-Boy, menus, text

| Reborn module | Status | Where / difference |
|---|---|---|
| vr_pipboy_gaze, vr_pipboy_control, vr_pipboy_size, vr_pipboy_render | ported (on the wrist 2026-12-20) | vr/pipboy.rs: opened by a look at the left wrist, closed by looking away 0.6 s or the buttons; it stays on the wrist, the arms at their controllers (vr/free_hands.rs); the VR tab's size grows the device while open (0.25 s) and its angle turns it about the forearm (`place_device`) |
| vr_pipboy_float | removed (2026-12-20) | not Reborn's: untracked files in the fork, absent from its releases; the owner asked for it out |
| vr_pipboy_touch, vr_pipboy_touch_game | ported | vr/pipboy_touch.rs |
| vr_pipboy_animation | ported (2026-12-17) | vr/mod.rs `skip_pipboy_clips`, nvf_play `pipboy::PipBoy::instant`: up and down on the next step |
| vr_options, vr_options_file, vr_options_menu | ported | vr/comfort.rs (Settings › VR) |
| vr_text_field_keyboard, vr_field_keyboard, vr_game_text_edit | ported | nvf_play chargen name menu's headset keyboard |
| vr_console_terminal, vr_console_screen, vr_terminal_*, vr_game_console | partly | vr/console_keys.rs: a laser keyboard over the console on the panel; Reborn's 3D terminal and its keyboard are not built |
| vr_caravan_pick, vr_caravan_reach, vr_caravan_values | native | NVForever's Caravan is its own flat menu (nvf_play `caravan::screen`), on the menu panel where the laser clicks cards, places and buttons; the track values and cards left are on it. Reborn's picks on the original's 3D table have no table here to pick on |
| vr_live_casino, vr_live_casino_state | ported | vr/mod.rs `live_minigames` |
| vr_tutorials, vr_texts | ported | nvf_play headset_texts.rs (the Grab tutorials added 2026-12-16); Reborn's ammunition page, mostly the game's words, keeps the game's text |

## Playing

| Reborn module | Status | Where / difference |
|---|---|---|
| vr_controls, vr_controller_pad, vr_virtual_gamepad, vr_gamepad_hook, vr_gamepad_head, vr_jip_gamepad | ported | vr/input.rs (a gamepad of its own) |
| vr_turn_input | ported | vr/comfort.rs |
| vr_sneak, vr_sneak_rules, vr_roomscale, vr_roomscale_rules | ported | vr/body.rs |
| vr_game_state, vr_game_space, vr_types, vr_math | native | helpers |
| vr_game_settings, vr_performance_mode, vr_engine_patches, vr_engine_patch_table, vr_engine_math_stubs, vr_fast_math, vr_game_heap, vr_block_heap, vr_game_memory, vr_game_addresses, vr_game_nodes, vr_game_file, vr_kf_reader, vr_game_sequence, vr_game_sound, vr_sound_keys, vr_game_timer*, vr_game_depth, vr_scene_model, vr_weapon_types | native | the executable's patches and readers; NVForever has its own engine (decal limits left out by the user's choice) |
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
- Aid caps and corks, and the items' own use animations, stay left out (vr/aid.rs); throw,
  melee and use-zone values were checked equal. The magazine pouch and the eject reach are
  wider than Reborn's on purpose.

Checked on the rig [observed]: the lasers over the main and pause menus and clicking them,
Menu button opening the pause menu, the right arm's end, a pointing left hand, the two-handed
rifle, blood before the eyes.

Known and left: while the player eats a corpse Reborn holds movement (`VrBodyView::holdsMove`);
the quick-loot list's stick scroll (`vrApplyLootListScroll`) has no list here to scroll.

## Second pass over every module, 2026-12-23

All of Reborn's `vr_*` modules were listed with their own summaries and checked against the
port (by feature, not line by line). Added and tested [design]. On the fake-headset rig the
label, the item model, the camera screen and the fade were seen; the grabbed actor's line
was not heard (only that both topics exist), and nothing was tried in a real headset:

- The label of the ammunition in the left hand (it was worked out and never drawn).
- Fades to black fill the eyes, not only the menu panel (vr_fader_overlay).
- The aid item in the left hand is its own model, not a plain shape.
- The camera's back screen shows its lens's view, in one colour (no tube effects).
- Grabbed actors complain: the topics are `PLAYERINIRONSITES` and `PLAYERFIREWEAPON`.

Not ported, and why:

- Item use animations with caps and corks: they come from the B42 Inject Anim Pack, a
  separate mod.
- Holding movement while eating a corpse: no eating animation was found in the engine.
- Caravan played on a table in the room: the engine's Caravan is a flat screen.
- The 3D console terminal: the console is on the menu panel with a laser keyboard.
- Foveated rendering and the decal limit: left out by the user's choice.
- Patches and fixes to the original 32-bit game (heap, timers, occlusion, launcher,
  Direct3D): they have no counterpart here.
