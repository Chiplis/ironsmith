## 65721 — Teleportal

An actual overloaded cast had no targets. The existing creature received the correct +1/+0 and could not be blocked. The later entrant correctly received no boost, but the same untapped opponent could block it. The restriction should include all creatures its caster controls when blockers are declared. Inspect how overload chooses the affected set for restrictions separately from power changes.

## 71441 — Unite the Coalition

The stack validated an artifact creature as both the phase-out target and the final destruction target, with three draws in between. The creature should phase out and be unavailable to the last mode. It was not phased out afterward. The rerun diagnostic reports final zone and hand size to distinguish a destruction from a skipped effect. This symptom alone does not establish whether modes ran out of order.

## Fixture correction for The Twelfth Doctor

Six cases starting at 67571 used a synthetic cast from exile. The initial event had no object snapshot, so the cast-order filter in `src/filter.rs` saw the cast record but could not count it. The revised fixture runs the cast-proposal grant hook and records a stack snapshot. Recheck before attributing these to an engine issue.
