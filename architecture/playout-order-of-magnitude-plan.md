# Playout order-of-magnitude plan

Successor to `architecture/playout-throughput-refactor.md`. That plan was executed for
two days and produced about 1.8x (14.3 s -> ~8 s for the five-game bench). This document
explains why it stalled and sets out a different approach.

## Where we are

Bench: `BENCH_MAX_DECISIONS=150 ./target/release/bench_playouts modern 6 1 40`
(five games, ~2,935 decisions, ~3,483 menus, ~340 real actions; 94% of decisions are passes).

| | Five-game engine total | Per decision |
|---|---|---|
| Before any work (unbounded menus) | minutes per game | 18.6 ms per menu |
| Start of refactor campaign | 14.3 s | ~4.9 ms |
| Now (main `bc850843c`, quiet machine) | ~8 s | ~2.1-2.7 ms |
| This plan's target | <= 0.7 s | <= 240 us |
| Cantrip (24 ms per whole cube game) | — | roughly 20-50 us |

Reaching 0.7 s puts us within about 5-10x of Cantrip per decision, which is the
"same ballpark" this plan aims for. Matching Cantrip outright is not a goal: it uses
hand-written per-card Rust and an aggregate mana tally; we interpret compiled Oracle text.

Profile at `bc850843c` (19,876 samples):

- By phase: menus 52.4%, announce-time payment planning 13.8%, turn steps 12.9%,
  other announce 5.9%, SBA + triggers 5.5%, resolution 4.0%, paying 3.3%.
- By mechanism: characteristic lookup 21.0%, layer calculation 12.4%, mutation
  observation 10.2%, state clone/drop 9.5%, static/replacement regeneration 9.4%,
  planner/payment 8.7%, snapshots 7.4%.
- 55% of self time is copying, allocating or hashing.
- Cost scales with deck size, not board size: derivations read library cards
  millions of times per game.

## Why local fixes stalled (measured, do not retry)

1. **Skipping unchanged menus**: consecutive menus for one player differ in phase or step
   97% of the time. Whole-menu reuse is dead.
2. **What-if copies**: clone/drop inside hypothetical evaluation is 2.4%; refresh on the
   copy 6%. Removing copies is worth at most ~14%.
3. **Coarse world-unchanged detector** (`Stamped<T>` on every `GameState` field): reads
   "changed" 100% of the time because derived data lives inside `EffectStore` and is
   rewritten in place each refresh. Optimistic ceiling: ~15-20%, menus excluded.
   Prototype patch is described in the memory note `ironsmith-playout-refactor-campaign`.
4. **Per-field read tracking on `Object`** (X value): snapshots copy every field, so
   every field always reads as "read". Reverted twice.
5. **Single hot-spot fixes**: 3-5% each; about a dozen landed.

Common cause: every query is answered at *world* scale. The engine keeps one global
derived state, re-derives it to a fixed point, and answers hypothetical questions by
actually executing them on a copy of the world. No amount of caching around that
shape gives 10x, because the cache key is "the whole world".

## Thesis

Three structural levers, in descending expected size. Each is a hypothesis until its
ceiling experiment (Phase 1) is run; the percentages are my estimates, not measurements.

### A. Specialize the game to what its cards can actually do

Most machinery exists for mechanics that neither deck contains. At game start, compute
a **capability census**: the closed set of mechanisms reachable from the card
definitions in the game (both decks, sideboards if reachable, plus the transitive
closure over tokens, copies and created cards those definitions name). Anything that
can introduce an arbitrary outside definition (conjure-any, copy-any outside the game)
sets the census to "everything".

When a mechanism is absent from the census, its scan is skipped outright, not cached:

- zone-activation permissions, linked-exile entitlements, library-top reveals, plot;
- control-change publication (`publish_completed_control_transitions`, 4.6%);
- replacement-effect discovery when no definition has a replacement ability;
- cant-effect rebuilds, goad, mana-spend restrictions, cost modifiers;
- characteristics of hidden-zone cards when no effect in the census can reach them;
- variant state (Grand Melee lanes are touched 4,796 times in a two-player game).

Exactness: the census is a static over-approximation, so a skip can never be wrong if
the closure is right. Paranoid builds run every skipped scan anyway and assert it is
empty. Expected: 1.5-2.5x. This is the cheapest lever and comes first.

### B. Answer menu questions from the root state, per candidate

Menus are 52%, and 94% of them end in a pass. Today each castable candidate builds a
proposed-spell game, refreshes it and rebuilds the mana-source inventory (13.4%).

- **Plain-candidate path**: when the census and the candidate show no X, no
  alternative or additional cost, no cost modifier and no cast trigger that affects
  payment, affordability is a function of (cost, mana world). Compute it on the root
  state with no proposal game.
- **Mana world key**: untapped mana sources and their summaries, pools, and the
  census-live modifiers. Build the source inventory once per mana world, not once per
  candidate, and keep it across passes. It does not depend on phase or step, which is
  what killed whole-menu reuse.
- **Split the menu** into timing legality (cheap, phase/step dependent, recomputed) and
  affordability (expensive, mana-world dependent, cached per candidate).

Exactness: the fast path must return the same answer as the existing path; paranoid
builds compute both and assert equality. Expected: 2-3x on top of A.

### C. Make derived state demand-driven and per-object

Replace "refresh the world to a fixed point, then read" with "ask for one object's
characteristics; recompute only if something it depends on changed".

- Split `EffectStore` into authoritative state and derived state (today's detector
  finding; 4,264 use sites, mechanical with the `Stamped` technique).
- Give each derived value an explicit dependency epoch: effects revision, the object's
  own `Arc` identity, and the specific context it read (controller, zone, combat role).
- Hidden-zone cards with no reaching effect return printed characteristics directly
  (88% of objects already qualify as inert; extend from validation to every reader).
- Turn steps and SBA become candidate-indexed rather than scanning all objects.

This is the largest and riskiest item. Expected: 2x on top of A and B. Do it last, and
only the parts Phase 1 shows are still hot after A and B.

### D. Data layout (only after A-C)

With structure fixed, the remaining copy/alloc/hash cost is addressable: `GameState`
is 18 KB, `Object` 920 B, `LegalAction` 472 B; `CharacteristicCalculationGuard::update`
clones characteristics per layer step; snapshots are captured eagerly.

## Method: ceiling first

The previous campaign built things and then measured them. This one measures first.

**Phase 0 — baseline (half a day).** Native release build of `playout-throughput`
tip (`f260e33ad`), all gates, quiet-machine timing. Merge to main only with the
user's say. Record the number; every later figure is relative to it.

**Phase 1 — ceiling experiments (throwaway code, never committed).** For each lever,
hack in the cheapest possible version that is valid *for the bench decks only*
(hard-coded skips, an unsound cache, a stubbed scan) and require the six digests to
stay identical. That gives the lever's ceiling in an hour or two under Relax counts
plus one native build per batch.

- E1: skip every scan for mechanisms the modern bench decks lack.
- E2: derivations never touch library cards.
- E3: mana-source inventory built once per mana world.
- E4: no proposal game for plain candidates.
- E5: no refresh or publish when nothing authoritative changed.

Decision rule: build a lever properly only if its ceiling is >= 1.3x alone. Order
the build by measured ceiling. **If the product of all ceilings is under 5x, stop and
report** — do not start Phase 2.

**Phase 2 — build A, B, C in measured order**, each as: exact implementation ->
paranoid cross-check -> digests -> commit. One native release build per lever, not
per change.

**Phase 3 — data layout**, then the final build and full gates.

## Correctness gates (unchanged from the previous plan)

1. `BENCH_DIGEST=1` digests `8be4dcaef2bd09d0 6f69a93a6438ef91 43302a699d997719
   1edc297cc78b3597 2d2822d8b9c1f757`; `BENCH_EXACT_MENU=1 BENCH_ONLY=0` gives
   `22d77fed1ad2d952`.
2. Engine lib suite (features `engine-integration-tests,serialization`): 5,888 pass,
   the same 71 failures.
3. Core + front-end libs: 8,252 pass / same 3 failures in the sparse worktree.
   `-p ironsmith-text --lib` is mandatory: it catches stale-state bugs digests miss.
4. Paranoid-invariants bench completes five games; every new fast path has a paranoid
   assertion against the slow path.
5. Workspace and wasm32 checks warning-free.
6. Add a second and third bench deck pair (different archetypes, e.g. one with
   replacement effects and one with X costs) before Phase 2, with their own recorded
   digests, so that census skips are exercised both on and off.

Behaviour must not change. A fast path that cannot be shown equal to the slow path
does not ship. Never weaken or delete a test.

## Working rules

- Worktree `~/ironsmith-throughput`, branch `playout-throughput`. No merge to main
  without the user's say.
- Iterate under Relax (`relax check` ~12 s, bench ~1.5 min) using work counts; wall
  time under Relax is not a metric. One native release build per lever.
- Commits: short messages, no Co-Authored-By trailer. No crate-wide `cargo fmt`.
- Never run the compiler-runtime integration suites. Keep 15 GB of disk free.
- Record progress and every negative result in the memory note
  `ironsmith-playout-refactor-campaign`.

## Honest risk statement

Nothing measured so far proves 11x is reachable with identical behaviour. Lever A is
the least uncertain; lever C is the largest and could cost weeks. Phase 1 exists so
that the answer is known within one or two days rather than discovered at the end.
A stop-and-report after Phase 1 is a valid outcome of this plan.
