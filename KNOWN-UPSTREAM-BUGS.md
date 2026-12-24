# Known bugs from upstream

Bugs in upstream's own code that `master` still carries, or fixed here first. We leave upstream's
code as it is unless the table needs the fix, so that syncs stay cheap; nothing here is reported
upstream (see [`CONTRIBUTING.md`](CONTRIBUTING.md)).

Checked against upstream `main` at `0bc042a` (2026-12-24).
**Seen**: a test showed it. **Read**: the code shows it; not run. **Claimed**: a reviewer's
report; not checked. Paths: `core/src/` for `.rs`, `assets/registries/` for `.lua`.

| Bug | Where | Check | On `master` |
|---|---|---|---|
| An unused Extra Attack charge carries into the next turn (a Goblin Boss attacks three times) | `effects/extra_attack_common.lua` and the three Extra Attack effects | Seen | Fixed, `6590f11` (core #97) |
| `FirstN(0)` and `LastN(0)` select every matching item, so removing zero copies removes all | `components/items/inventory.rs`, `find_item` | Seen | Open |
| Redirect Attack fires on an attacker the goblin can't see; SRD: "a creature the goblin can see" | `actions/monster/redirect_attack.lua` | Read | Open |
| A `Choose` reaction's broad phase measures from the reactor's centre, so an ally within reach surface to surface can be left out | `systems/actions.rs` with `systems/geometry.rs`, `entities_in_range_of_entity` | Read | Open |
| Turn-boundary lifetimes are handed over to encounter participants only; an outsider's effect can wait for a turn that never comes | `systems/combat.rs`, `handover_lifetimes` | Read | Open |
| A redirect also rewrites later area phases: an ally already in the area takes it twice and the boss none (Ice Knife) | `components/actions/execution.rs`, `run` and `PhaseState::retarget` | Read | Open |
| Two instances of one Stack-policy effect (Restrained from a net and from Web) key their modifiers on the same effect id, so ending one removes the Speed and roll modifiers while the other stays | `registry/serialize/effect.rs`, `EffectModifier::evaluate` | Read | Open |
| The test scenario forces initiative order with +20 a place, which a d20 roll plus a Dexterity gap can beat, so a test can start with the wrong creature (`concentration_expiry` failed once in CI on core #103) | `test_utils/scenario.rs`, `ScenarioEncounterBuilder::build` | Seen | Fixed, `354b1b5` (core #104) |
| A creature with a granted spell (from an item, feat, species or effect) can't be saved: the spellbook's granted spells are a map keyed by an enum, and JSON map keys must be strings | `components/spells/spellbook.rs`, `Spellbook::granted` | Seen | Fixed, `bb534b8` (core #106) |
| GUI: the XP bar underflows for a character levelled with no XP; "Add Experience" panics on a monster | `gui/src/render/ui/components.rs`, `gui/src/windows/creature_debug.rs` | Read | Open; the GUI is not maintained here |
| Temporary Hit Points never end: nothing clears them at the end of a Long Rest, and the effect modifier's Unapply arm can't run (it waits for an action context an ending effect never has), so Temporary Hit Points from False Life or Adrenaline Rush outlast every rest | `systems/time.rs`, `on_rest_end`; `registry/serialize/effect.rs`, `EffectModifier::TemporaryHitPoints` | Seen (Long Rest), Read (Unapply) | Fixed for the Long Rest, `a28af78` (core #107); the dead Unapply arm is left as upstream wrote it, since the SRD keeps them past their effect |
| The Shortsword deals Slashing damage; SRD 5.2.1: 1d6 Piercing | `items/shortsword.json` | Seen (the MON-13 pilot's attack comparison, Skeleton) | Fixed in the MON-13 pilot PR |
| The Shortbow's description reads "A lightweight bMass::new::<pound>(ow,) ideal for quick shots", a code edit run over the data | `items/shortbow.json` | Seen (the Things starting gear PR) | Fixed in the Things starting gear PR |
| The Crossbow (`item.crossbow`, the Light Crossbow the Bandit carries) is a test item: 1 GP, no Ammunition or Loading, the description "If you're reading this, that means the deserialization worked!"; SRD 5.2.1: Light Crossbow, 25 GP | `items/crossbow.json` | Seen (the Things equipment seed) | Open; the SRD's Light Crossbow is `item.light_crossbow`, added beside it |
| A dropped item took up a space: it made an Unoccupied area occupied (Misty Step couldn't land on it) | `components/actions/targeting.rs`, `AreaFilter::Unoccupied`; `systems/actions.rs`, area targets | Seen (core #161's `misty_step_lands_on_an_item`) | Fixed in core #161 |
| Two creatures picking up one item at once: the second's payload builds the target's identifier from the despawned item and panics | `components/actions/execution.rs`, `apply_payload` | Read | Open; the table plays turn by turn |
| Pick up ignores line of sight, so an item within 5 feet can be taken through a wall | `actions/pick_up.json`, `line_of_sight.trajectory: ignore` | Read | Open |
| Sight and projectile rays hit items on the ground and projectiles in flight as well as creatures (upstream's own commented-out test `only_the_cursor_hits_items`) | `systems/geometry.rs`, `RaycastFilter::All`, `all_except` | Read | Open |
| Pick up costs only the free object interaction, so a second pick-up in one turn is never offered; SRD 5.2.1 lets a creature spend its action on a second interaction | `actions/pick_up.json`, `resource_cost` | Read | Open; owed in the table's API-81 |
| The object interaction recharges only at a turn boundary, so outside a fight a creature picks up one item and no more | `resources/object_interaction.json` | Claimed | Open; the table's own pick up outside a fight won't spend it |
| `RaycastResult::creature_hit` returns the first creature hit in query order, not the nearest (nothing here calls it) | `systems/geometry.rs`, `RaycastResult::creature_hit` | Read | Open |
| A conditional phase whose payload holds only scripts reports `Unconditional`: `ActionResult::resolution()` skips `Script`, so a Lua result hook or a rider can't tell that the roll failed and the script was skipped (no action has such a phase; `pick_up` is unconditional) | `components/actions/action.rs`, `ActionResultComponent::Script` | Read (review on core #161) | Open |
| An odd ability score below 10 gets a modifier one too high (5 gives -2, not -3): integer division rounds toward zero. A score bonus is also halved on its own, not added to the score first (15 with a +1 bonus gives +2, not the +3 of a 16); the GUI's level-up window repeats the rounding | `components/ability.rs`, `AbilityScore::ability_modifier`; `gui/src/windows/level_up.rs` | Seen (the Lemure's Dex 5 gives AC 10, not the SRD's 9) | Fixed in core #120 |
| A Cone's area is built from the angle its file states, and upstream's files state 60 degrees (Burning Hands, the Dragonborn's breath), so a 15-foot Cone is 17.3 feet wide at its end; SRD 5.2.1: a Cone's width at any point equals that point's distance from the origin | `components/actions/targeting.rs`, `AreaShape::parry3d_shape` | Seen (review finding 12 on core #141) | Fixed in core #166 |
| A level 1 character's Hit Points leave out its Constitution modifier: the level sets them before the ability scores are chosen, and nothing sets them again until level 2 | `systems/level_up.rs`, the `AbilityScores` decision | Seen (`class_paladin::a_level_1_paladin_has_the_srd_numbers`) | Fixed in the Paladin's levels 1 and 2 pull request |
| Multiclass caster levels round down: a level 1 Paladin or Ranger counts as no caster and gets no spell slot; SRD 5.2.1 rounds half casters up | `systems/spells.rs`, `spellcaster_levels` | Seen (`class_paladin::a_level_1_paladin_has_the_srd_numbers`) | Fixed in the Paladin's levels 1 and 2 pull request |
| A background whose feat the character already has panics (a Human who takes Savage Attacker with Versatile, then Soldier) | `systems/backgrounds.rs`, `set_background` | Read, then Seen as a refusal (`origin_feats::a_background_whose_feat_is_already_taken_is_refused`) | Fixed in the Magic Initiate slots pull request: the level-up refuses the choice |

| The content hash doesn't follow a linked folder, which the registry loader does, so a symlink under the registry root fails every registry load; it also left our overlay folders out | `registry/content_hash.rs`, `collect_files`; `registry/registry.rs`, `load_from_root_directories` | Read (review of the 0bc042a sync) | Fixed in the 0bc042a sync pull request |
| The fix for "an AI-controlled player gets no XP" moved the bug rather than ending it: a creature is left to the AI only when it has no owner, and a creature without an owner is not in the party, so an AI-run party member still gets no XP. A character spawns with no owner, so core's AI acts for it | `systems/control.rs`, `controller`; `systems/experience.rs`, `party`; `entities/creature.rs`, `Character::new` | Read (review of the 0bc042a sync) | Open; the table gives every creature it spawns an owner |
| An unconscious creature's skipped turn throws away `end_turn`'s error: if its death save opens a reaction prompt, the turn never passes and the fight stalls (upstream's own TODO there) | `systems/combat.rs`, `start_turn` | Read (review of the 0bc042a sync) | Open |
| The host's Rest debug command unwraps `start_rest`, so resting a creature in a fight panics | `engine/command.rs`, `DebugCommand::Rest` | Read (review of the 0bc042a sync) | Open; the table doesn't use the command layer |
| Dropping an item missing from the registry despawns its world items through the world, not `EngineState::despawn`, so no departure is recorded and the log can't name them | `persistence/registry.rs`, the `Item` policy | Read (review of the 0bc042a sync) | Open; the table loads no saves |
| A replica doesn't get the event log's reactors or action events, so it never knows a creature already reacted; the replication test helper sorts every array, so order differences pass | `replication.rs`, `Changes`; `test_utils/replication.rs` | Claimed (review of the 0bc042a sync) | Open; the table doesn't replicate |
| net: a newcomer never times out, accepts are unbounded, each connection's two threads are never joined, a frame header alone can allocate 64 MiB, and a whole world over 64 MiB (a long event log) silently drops the joiner | `net/src/server.rs`, `net/src/connection.rs` | Claimed (review of the 0bc042a sync) | Open; the table doesn't use net |
| The Warlock knows 2 cantrips at levels 4 and 5; SRD 5.2.1: 3 (the file's own `_cantrips_per_level` has the SRD's numbers) | `classes/warlock.json`, `cantrips_per_level` | Seen (`srd_trades_seed::class_tables_match_the_srd`) | Fixed in this row's PR for levels 4 and 5; its prepared spells from level 5 on are still below the SRD's |
| The Fighter's skill list lacks Persuasion | `classes/fighter.json`, `skill_proficiencies` | Seen (`srd_trades_seed::class_tables_match_the_srd`) | Fixed in this row's PR |
| The Wizard has Light armor training and its skill list lacks Nature; SRD 5.2.1: no armor training | `classes/wizard.json` | Seen (`srd_trades_seed::class_tables_match_the_srd`) | Fixed in this row's PR |
| Hex is a Necromancy spell; SRD 5.2.1: Enchantment | `spells/hex.json`, `school` | Seen (`srd_trades_seed::core_spells_match_the_spell_seed`) | Fixed in this row's PR |
| Expeditious Retreat is cast with an action; SRD 5.2.1: a Bonus Action | `spells/expeditious_retreat.json`, `resource_cost` | Seen (`srd_trades_seed::core_spells_match_the_spell_seed`) | Fixed in this row's PR |
| A creature left to the AI with nothing to do never ends its turn when INFO logging is off: `end_turn` is called inside the `info!` that reports it, and a disabled log line doesn't run its arguments (`srd_bestiary_cr_1_4::the_giant_centipede_s_bite_poisons_until_the_start_of_its_next_turn` fails under `RUST_LOG=warn`) | `entities/creature.rs`, `handle_ai` | Seen | Fixed in this row's PR |
| An Ability Score Improvement that raises Constitution doesn't recount Hit Points until the next level (a Barbarian at level 4 with Constitution 16 to 18 keeps 45 instead of 49) | `systems/level_up.rs`, the `AbilityScoreImprovement` decision; the TODO in `systems/class.rs` | Seen (`level_four::every_class_in_core_reaches_level_4_by_ability_score_improvement`) | Fixed in this row's PR |

## Keeping it current

- Found an upstream bug, fixed or not? Add a row in the same pull request that found it, with
  its check. A reviewer's comment is **Claimed** until someone runs or reads it.
- Fixed one on `master`? Put the commit in the last column.
- An open row is a record, not a task. When the table needs the fix, it gets a task in
  nat20-table's `tasks/`, and the row names it.
- Every `core/sync-upstream` pull request re-checks each row against the new upstream `main`,
  drops the rows upstream fixed, and updates the commit in the "Checked against" line.
