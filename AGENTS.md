# AGENTS.md

Codex reads this file when it reviews a PR here. This is StGerman's permanent fork of Nat20, kept for nat20-table; nothing goes upstream. `FORK.md` says what `master` adds and how it moves, `CONTRIBUTING.md` holds the rules for a change (B1 to B7 for stat blocks, K1 to K3 and S1 to S3 for classes and spells), and `KNOWN-UPSTREAM-BUGS.md` lists upstream's bugs. CI already runs the tests, `cargo deny` and the schema freshness test; this file holds what a reviewer should flag that CI does not.

## Code Review Rules

Do a full engineering review first: correctness, concurrency, error handling, resource leaks, security. The rules below add what this repo needs; they never narrow that review. Name the input or path that triggers a finding. Breaking a rule below is P1, except under Keep it simple, which is P2. Do not flag style, naming or a PR's size; a gap that the account file drops or holds with its box is not a finding.

### SRD 5.2.1 as written

- Check every changed rule, registry entry, stat block, class feature and spell against SRD 5.2.1, and name the SRD section in the finding: numbers, action and resource costs, range and targets, saves and DCs, damage dice and type, duration and Concentration, stacking, level scaling, conditions. The 2024 rules win; 2014 data only fills a missing field. If you are not sure what the SRD says, report nothing.
- A sentence of the SRD with no part that does what it says is dropped by name or held, never approximated (`CONTRIBUTING.md`, "The one rule"). Flag a block, feature or spell that does something close to the SRD but not what it says, and a seed file (`core/tests/data/srd-5.2.1-*.json`) edited by a PR that lands content.
- Known data bugs: the Goblin Warrior's extra 1d4 needs Advantage; Ancient Red Dragon, Remorhaz and Will-o'-Wisp take 5e-bits ability scores.

### The engine's own guarantees

- Only the engine rolls, from its seeded dice; a session replays from its seed. Flag an unseeded random source, a roll a caller can set, and an outcome that differs between two runs on one seed.
- Flag state changed before validation (a cost spent on an action that is then refused), an effect applied twice or never expired, an event or reaction missed on a path other than the happy one, and an event sequence that no longer matches what happened.

### Keep it simple

- Flag, with the shorter version named: an abstraction with one user (a trait with one implementation, a generic with one type, Lua where registry JSON is enough), an option or parameter nobody sets, code for a case that cannot happen, a compatibility path nothing reads, and dead code the PR leaves behind. Judge what the PR adds, not what was there, and do not ask for a new abstraction to remove a small repetition.

### What the table depends on

- nat20-table pins a `master` commit and uses only `nat20_core`'s public API and its re-exports (`nat20_core::<crate>`). Flag a changed or removed public item, registry id or event shape that the table's adapter uses, with no note in the PR of the table change it needs.
- Core holds no API vocabulary (session, viewer, projection, roll id, prompt id, request id, JSON wire, AI) and nothing of the game: no server, contract, prompts, scenario data or lore. Adventure-only content belongs in nat20-table's `content/registries/` overlay.

### Fork upkeep

- Upstream's `LICENSE` and history stay as they are, and upstream's own workflow files are left as he wrote them. Flag a change to either outside a `core/sync-upstream` PR.
- A bug found in upstream's code gets a row in `KNOWN-UPSTREAM-BUGS.md` in the same PR. A rules feature gets its row in `docs/PROGRESS.md` in its existing format; regenerated `assets/registries/.schemas` come from the generator, never by hand.
- Content comes only from SRD 5.1 or 5.2, the A5E SRD files on a5esrd.com (attributed in `NOTICE.md`), Foundry structured fields from CC-BY-4.0 records, 5e-bits numbers, or our own words. Flag book or D&D Beyond text, Foundry text or art, and GPL, AGPL, LGPL-only or CC-BY-SA code or data.
- Flag a skipped, ignored or weakened test, and a changed behaviour with no test in `core/tests/` that fails without it.
