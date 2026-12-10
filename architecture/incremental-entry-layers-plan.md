# Incremental layers for battlefield entries

## Problem

Every permanent that enters bumps the zone and mutation revisions. That
invalidates the whole-board characteristics memo (`DirtyCharacteristicsMemo`,
keyed by `DirtyStateKey`). The next read of any object's characteristics then
reruns `calculate_characteristics_layer_batch_with_effects` over every
permanent. One entry still makes about four of these reads, even after the
2026-11-19 exact cuts:

- replacement regeneration (`update_replacement_effects`);
- the entrant's own characteristics while its entry is prepared;
- its prospective world (`try_prospective_game_state`);
- the creature check after entry.

So N entries cost O(N × board) layer work, and the board grows with N.

Measured with `sunborn_footsteps_upkeep_probe` (`crates/ironsmith-wasm/src/tests/sunborn_probe.rs`;
`SUNBORNS=n cargo test -p ironsmith-web-session --lib sunborn_footsteps_upkeep_probe -- --ignored --nocapture`).
Debug build, 2^n tokens:

| Change | 128 tokens | 512 tokens |
|---|---|---|
| Baseline | 86 s | — |
| Replacement kind filter | 3.0 s | 43.5 s |
| Exact entry cuts | — | ~24 s (machine load ~8) |

The batch-entry path (`prepare_battlefield_entry_batch`) has the same shape:
512 entrants took 50.6 s (`batch_put_scaling_probe`). It refreshes twice per
member while preparing, then commits each member through the per-object
transaction.

## Idea

When the only change since the last complete pass is "object X entered", keep
every other object's calculated characteristics and compute X alone. This is
valid exactly when X's arrival cannot change any other object's result.

## Soundness conditions

The previous pass's results for other objects stay exact after X enters only
if all of the following hold:

1. **No new effects except X's own, and none of those touch others.** The
   regenerated effect list equals the previous one plus effects sourced from X,
   and each of X's effects targets only X (`EffectTarget::Specific(X)`) or
   provably excludes every other object.
2. **No effect's applicability or value depends on board composition.**
   Examples that depend on it: counts ("for each creature you control"),
   presence conditions ("as long as you control an artifact"), and CDAs that
   count. Filters that test only the object they are applied to are fine.
3. **Dependency order (CR 613.8) is unchanged.** It is, if condition 1 holds
   and no dependency reads board composition.
4. **No conditional static switches on.** Every conditional static's condition
   must not read the battlefield set (`is_active` / `static_condition_is_active`).
5. **Control, phasing and attachment of other objects are unchanged.** An entry
   attaching an Aura or Equipment to an existing object changes that object's
   characteristics, so the host must be recomputed too.

## Approach

- **Dynamic tracking first, not static classification.** The tap-read work
  (see `ironsmith-tap-read-tracking`) already records exactly what a
  derivation read. Extend the layer pass to record whether it read
  battlefield membership: iteration over `battlefield`, counts, filter scans
  over other objects, conditions. Keep one flag per pass, plus per-object
  dependency sets if needed.
- **Key the memo on (base key, entered set).** On a read where the previous
  memo's key differs only by entries that satisfy conditions 1–5, and the
  previous pass recorded no board-membership read, reuse its map and compute
  only the entrants with a single-object pass (`calculate_single_with_board_pass`
  already exists for one object).
- **Fail safe.** Any doubt — an unknown modification, an effect sourced from an
  entrant that targets a filter, a membership read — falls back to the full
  pass. Correctness never depends on the fast path firing.

## Validation

- Digest gate: replay recorded sessions and compare `uiState` sha1 after each
  click (`abreplay.mjs` + `abcmp.py` from the 2026-11-10 perf work).
- A debug-only shadow mode that runs both the incremental and the full pass
  and asserts equal characteristics for every object, enabled across the
  engine, text and web-session suites.
- Probes: `sunborn_footsteps_upkeep_probe` at 9 and 11, and
  `batch_put_scaling_probe` at 512.

## Out of scope / follow-ups

- The per-entry transaction (two game copies plus a validating
  `continuous_query_snapshot`). Copies share structure, so this is cheap once
  reads stop recomputing the board.
- A true simultaneous-entry rewrite for tokens (CR 614.12). This is a rules
  change, separate from this performance work.
