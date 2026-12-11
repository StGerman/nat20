# Known bugs from upstream

Bugs in upstream's own code that `master` still carries, or fixed here first. We leave upstream's
code as it is unless the table needs the fix, so that syncs stay cheap; nothing here is reported
upstream (see [`CONTRIBUTING.md`](CONTRIBUTING.md)).

Checked against upstream `main` at `9627e3a` (2026-12-11).
**Seen**: a test showed it. **Read**: the code shows it; not run. **Claimed**: a reviewer's
report; not checked.

| Bug | Where | Check | On `master` |
|---|---|---|---|
| An unused Extra Attack charge carries into the next turn (a Goblin Boss attacks three times) | `effects/extra_attack_common.lua` | Seen | Fixed, `6590f11` (core #97) |
| `FirstN(0)` and `LastN(0)` select every matching item, so removing zero copies removes all | `items/inventory.rs`, `find_item` | Seen | Open |
| Redirect Attack fires on an attacker the goblin can't see; SRD: "a creature the goblin can see" | `actions/monster/redirect_attack.lua` | Read | Open |
| A `Choose` reaction's broad phase measures from the reactor's centre, so an ally within reach surface to surface can be left out | `systems/actions.rs`, `entities_in_range_of_entity` | Read | Open |
| Turn-boundary lifetimes are handed over to encounter participants only; an outsider's effect can wait for a turn that never comes | `systems/combat.rs`, `handover_lifetimes` | Read | Open |
| A redirect also rewrites later area phases: an ally already in the area takes it twice and the boss none (Ice Knife) | `actions/execution.rs`, `run` | Claimed | Open |
| GUI: the XP bar underflows for a character levelled with no XP; "Add Experience" panics on a monster | `gui/` | Read | Open; the GUI is not maintained here |

## Keeping it current

- Found an upstream bug and not fixing it? Add a row in the same pull request that found it, with
  its check. A reviewer's comment is **Claimed** until someone runs or reads it.
- Fixed one on `master`? Put the commit in the last column; mark the code
  `UPSTREAM(<task-id>)` if the next sync will have to touch it.
- Every `core/sync-upstream` pull request re-checks each row against the new upstream `main`,
  drops the rows upstream fixed, and updates the commit in the line above the table.
