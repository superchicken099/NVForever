# Script changes to combat's records, and projectiles scripts place

What a script changes of a weapon, ammunition, ammo effect, projectile, explosion or body
part record has to reach the shot, the blow and the blast. The script side always kept such
changes and read them back; combat's own tables are read from the records once, so until
2026-12-24 most of them did nothing in a fight. The mods this was found with [observed: their
scripts, as a player's list holds them]: Ammo Script Fixes, Critical and Effects, JIP
Localized Damage Fix, a fix for the .50 MG's explosive rounds.

## 1. The changes

- `Game::record_changes_since(stamp, records)` (`fnv_game::nvse`): the forms changed after a
  stamp, each with every change that stands. A change is a schema field path
  (`DNAM/fire_rate`) and a number or a form. A clone (TempCloneForm) counts as changed when
  it is made.
- `CombatForms::put_script_changes` (`fnv_combat::script_fields`) makes the form's entry
  again: the entry as the record has it, with all the changes put on. So a change taken back
  leaves the record's own value, and saying the same twice changes nothing.
- `script_record_changes` (`nvf_play::combat`) carries them over before the frame's shots.
  After a load or a new game (`Game::field_changes_session`) the forms the session before
  changed go back to their records, but for what the new one says.
- A clone gets an entry of its own. A weapon's starts from the original as it stands when
  the clone is first seen, since a weapon's fields read through to the original's changes;
  the others' from the record [design]. It sounds and looks as its original
  (`FxForms::copy_form`).
- Fields taken: see `script_fields.rs` (`set_field` for each record). Not taken: a
  projectile's lights and sounds, impact data [follow-up: no mod seen asks].

Body parts: a base's body part data can be changed for all who share it
(`BPND#<location>/<field>`), the player's included.

## 2. A shot's weapon

SetProjectileRefWeapon gives a live shot another weapon, as a rule a clone of the one that
fired it with one figure changed [observed: Ammo Script Fixes gives a weapon's plasma rounds a
clone with another resistance]. The hit is then that weapon's: damage type, critical
hit, effects and the weapon the hit events name; a blast's too (`Cause::of_shot`). The mods stay those of the weapon that fired
[design]; the shot's damage is what the shot has (SetProjectileRefDamage) [observed: proj1].

## 3. Projectiles scripts place

`PlaceAtMe` of a PROJ makes a live projectile that lies where it is put
(`Game::projectile_placed`):

- The projectile functions work on it as on a shot. It is nobody's, of its record's default
  weapon, until SetProjectileRefSource and SetProjectileRefWeapon say otherwise [design].
- SetDetonationTimer starts its fuse; with 0 it goes off on the next frame [observed: Critical
  and Effects sets its placed blasts off so; documented: the function]. An explosive with an
  alternate trigger, no proximity and a timer starts burning when it is placed, as a thrown
  grenade does [design]. A mine waits to be stepped on (`nvf_play::mines`) unless it has a
  fuse; a charge waits for its detonator.
- When the fuse is down, ShowOff:OnPreProjectileExplode is asked. If a handler prevents the
  blast, it is asked again the next frame [documented: ext-showoff.md §2a]. Else the
  projectile's explosion goes off there, its hits the source's with the weapon
  (`CombatRequest::Burst`), and the reference goes.
- One that is deleted before its time is over without a blast. While a script has it
  disabled its fuse stands still [design].
- They are not in the save: after a load a placed projectile lies there without its fuse
  [design; the original keeps projectiles in the save, hypothesis].

## 4. Checking

`crates/fnv-combat/src/script_fields.rs` (the fields, clones, changes taken back),
`crates/fnv-game/tests/placed_projectiles.rs` (what the engine is told; fuses, events).
In the game with `RUST_LOG=nvf_play=debug`: `combat: N records are as scripts set them`,
`combat: a projectile a script placed goes off at …`.
