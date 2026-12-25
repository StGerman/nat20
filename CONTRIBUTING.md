# Contributing

Upstream ([MadsWedendahlKruse/nat20](https://github.com/MadsWedendahlKruse/nat20)) does not accept
AI-generated contributions. If you have AI-assisted changes to Nat20's core, send them here
instead. Please don't report this fork's behaviour upstream.

## Before you start

- Changes land when they fit what [nat20-table](https://github.com/StGerman/nat20-table) needs.
  This fork does not take issues, so describe the problem in your pull request.
- Rules follow the 2024 rules as written in SRD 5.2.1. Older SRD data may fill a gap, never
  override a 2024 rule.
- Rules content comes only from the SRD (CC-BY-4.0) or your own words. Never copy text from
  published books or D&D Beyond. No strong-copyleft code or data.

## Pull requests

1. Branch from `master` as `core/<topic>` and open the pull request against `master`. One concern per
   pull request.
2. Follow upstream's patterns: registry JSON over code, Lua only where a rule needs logic, a test
   in `core/tests/`, and regenerated schemas in `assets/registries/.schemas`.
3. Run `cargo test --locked -p nat20_core` and `cargo deny check` before you push. A function over the
   limits in `clippy.toml` fails the `lint` job: split it, never mark or allow it. `ci-ok` must be
   green.
4. Describe the change as **Before / After / How**, and say which parts an AI tool wrote.
5. Pull requests merge with a merge commit. Never rebase or force-push `master`.
6. A bug you find in upstream's code goes into [`KNOWN-UPSTREAM-BUGS.md`](KNOWN-UPSTREAM-BUGS.md)
   in the same pull request, fixed or not; a `core/sync-upstream` pull request re-checks every row.

By contributing you agree that your work is licensed under the MIT licence in [`LICENSE`](LICENSE).

## Adding an SRD stat block

A monster stat block is JSON under `assets/registries/monsters/`, built from parts core already
has: items for attacks, effects for traits, actions for the rest.

**Three inputs.** The block's row in the SRD seed, `core/tests/data/srd-5.2.1-monsters.json`
(numbers and entry names, made by `gen_seed.py`); the monster's page in SRD 5.2.1, for what each
entry does; and the blocks already in the registry, for how a part is written (`wolf.json`,
`guard_captain.json`). Use no other source.

**Rules.**

- **B1.** A block pull request holds only JSON under `monsters/`, `items/`, `actions/monster/` and
  `effects/monster/`, one account file per block, one new test file
  `core/tests/srd_bestiary_<batch>.rs`, and rows in the Monsters table of `docs/PROGRESS.md`. No
  Lua, nothing under `core/src/` or `.schemas/`, never the seed. A block that needs more waits for
  a pull request that adds the part, or is held.
- **B2.** Every block has an account file, `core/tests/data/monsters/<id>.test.json`, whose
  `source` names its seed row. Upstream's blocks are accounted for in a map in
  `core/tests/srd_bestiary_seed.rs` instead; blocks that are not the SRD's are on a short list
  there.
- **B3.** Every trait, action, bonus action and reaction in the seed row is in `entries`, with the
  id of the item, effect or action of the block that carries it, or in `dropped`, with the box that
  will bring it: `own-hero`, `wings`, `water`, `new-trades`, `summons`, `walls`, `long-tail`,
  `godmother`, or `none` when no box will.
- **B4.** So is every other speed (`Climb Speed`), sense (`Darkvision`), damage resistance,
  immunity and vulnerability (`Resistance: Fire`, `Immunity: Poison`) and condition immunity
  (`Immunity: Poisoned`). Darkvision 60 ft. is carried by `effect.senses.darkvision_60`; other
  speeds and senses are dropped today.
- **B5.** `stat_blocks_match_the_srd` compares the block, as the engine spawns it, with its seed
  row: Armor Class, Hit Points and hit dice, Speed, size, type, Challenge Rating, XP, Proficiency
  Bonus, Initiative, the six scores and every save and skill bonus. Attacks are compared in the
  batch's test file: `srd_bestiary_pilot.rs::pilot_attacks_match_the_srd` compares each attack's
  bonus, damage dice and damage type, as the engine derives them from the block's weapon, with the
  seed's `attacks` for the pilot blocks, compares each seed `saves` with the `attack_rider` on the
  attack it names (ability and DC) or with the action the account file names for it (ability, DC,
  damage dice and type, and half damage on a success), and fails on an `escape_dcs` or `check_dcs` it does not compare
  yet; a later batch adds its blocks to that comparison. A CR 0 block states
  its XP (`"experience": 10`) when the SRD gives 10.
- **B6.** Each action or trait that lays a condition or uses a rule of the box gets its own test
  in the batch's test file.
- **B7.** A seed row is landed or `held` with a reason, and `held` changes only in a pull request
  of its own.

**The one rule.** When a sentence of the block has no part that does what it says, drop it by
name in the account file or stop and hold the block. Never approximate it.

## Adding an SRD class or spell

A class is JSON under `assets/registries/classes/` and `subclasses/`, with its effects, actions,
resources and spells beside the others; the rules it needs that core lacks come first, each in a
pull request of its own.

**Three inputs.** The class's row in the class seed, `core/tests/data/srd-5.2.1-classes.json`
(numbers and feature names of levels 1 to 4 and its subclass, made by `gen_trade_seed.py`); its
pages in SRD 5.2.1, for what each feature does; and the classes already in the registry, for how a
part is written. A spell's inputs are its row in `core/tests/data/srd-5.2.1-spells.json`, its page,
and the spells already there. Use no other source.

**Rules.**

- **K1.** `srd_trades_seed::class_tables_match_the_srd` compares the class, as the engine builds it
  from its test fixture at each level, with its seed row: hit die, saves, armor and weapon training,
  the skills offered and how many, cantrips, prepared spells, spell slots, and each column the
  account gives a resource for. A class pull request never edits the seed, and adds its class's
  fixture levels to the test.
- **K2.** Every class has an account file, `core/tests/data/classes/<id>.test.json`. Every feature
  of its seed row is in `entries`, with the id of the registry entry, the prompt id or
  `spellcasting` that carries it; in `told`, a sheet line the Narrator reads, allowed only for a
  feature that changes no roll, no number and no legal action; or in `dropped`, with the box that
  brings it (`new-trades`, `wings`, `summons`, `godmother`, `climb-and-jump`, `long-tail`, or
  `none`). A clause of a carried feature is dropped as `"<feature> / <clause>"`. Each column of the
  class table other than the spell columns is in `columns`: a `resource` the test compares, an
  `effect` whose own test checks the number, or `dropped` with its box.
- **K3.** Every carried feature has a test per SRD clause in `core/tests/class_<id>.rs` (and
  `subclass_<id>.rs`), and a row in the class's table in `docs/PROGRESS.md`.
- **S1.** `core_spells_match_the_spell_seed` compares each spell of levels 0 to 2 with its seed
  row: level, school, Concentration, casting time, range and the save's ability. A spell core casts
  in a way the SRD doesn't name is fixed, never approximated.
- **S2.** A landed spell is on the list of every class in core its row names.
- **S3.** A seed row is landed or `held` in `core/tests/data/spells.test.json` with its box; the
  pull request that lands a spell removes its row, and a row moves to another box only in a pull
  request of its own.
