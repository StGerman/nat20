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
3. Run `cargo test --locked -p nat20_core` and `cargo deny check` before you push. `ci-ok` must be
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
