# AGENTS.md

Read `FORK.md`, `KNOWN-UPSTREAM-BUGS.md` and `CONTRIBUTING.md` before making changes. Work on StGerman's fork, not upstream. The rule source is SRD 5.2.1; never introduce material from non-SRD books.

## Code Review Rules

- Flag changed rules or registry entries that produce incorrect SRD mechanics, action/resource costs, targeting, saves, durations, stacking, or level scaling. Check interactions with the existing event and reaction system, not just the happy path.
- Flag state mutation before validation, duplicate effects, missed expiration, event/roll inconsistencies, and non-deterministic or missing regression coverage for changed behavior.
- Check registry IDs/references, JSON/Lua schemas, public engine API compatibility, and changes that would break the pinned nat20-table adapter.
- Flag generated files changed by hand, license violations, secret exposure, and CI or review-gate bypasses. Do not invent a requirement or report cosmetic preferences.
