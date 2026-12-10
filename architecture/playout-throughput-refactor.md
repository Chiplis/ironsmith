# Playout throughput refactor

Brief for the agent taking over the engine's state-derivation rework. Written
2026-11-12 against `main` at `9b7e268bc`.

## Goal

Random-agent playouts in bounded-menu mode at least 20x faster than
`9b7e268bc`, with no change in engine behaviour.

## Context

Ironsmith compiles every card from Oracle text into data the engine
interprets. It is about 100x slower per game than the cantrip-rs engine
(2.9 s against 24 ms on real decks, same machine). The cheap fixes are done
and committed:

- an opt-in bounded priority menu, `ironsmith::game_loop::set_priority_analysis_bounded`
  (the benchmark turns it on by default);
- `ObjectFilter` as an 8-byte `Arc` handle around `ObjectFilterFields`;
- a per-state memo for replacement discovery,
  `GameState::memoized_replacement_effects_from_abilities`.

All of that is on `main`. No worktree or side branch holds further work: the
worktrees used earlier were deleted, and the leftover `perf-playouts` and
`perf-fork` branches contain nothing that `main` lacks.

What remains is architectural. The memory notes
`ironsmith-playout-throughput-gap.md` and `ironsmith-incidental-invalidation.md`
hold the measurements, tooling and pitfalls; read them first.

## Measured cost per priority decision today

Boards of 10 to 15 permanents, bounded menus:

- about 20 whole-game clones through `continuous_query_snapshot`;
- about 4 static-effect discoveries
  (`try_generate_continuous_effects_from_static_abilities`), each computing
  characteristics for every object in every zone inside
  `validate_final_pt_characteristics`;
- at least one full `refresh_continuous_state`;
- one or two hypothetical games rebuilt from scratch
  (`activation_reference_preflight` X previews, `with_cast_payment_proposal`);
- exact payment at announce time (`plan_prompt_mana_payment`), which runs each
  mana ability through the full effect pipeline on a game copy.

## Work items

Do them in this order. Finish and verify each before starting the next.

### 1. Precise invalidation

Replace "any write marks the whole continuous state dirty and the next read
re-derives everything" with per-object characteristics that are recomputed
only when something they read has changed.

- Derive a read set and a write set for each continuous effect and static
  ability from the compiled model (its filters, conditions and values).
- Run a CR 613.8 dependency pass only for effects whose sets intersect.
- Prerequisite: every mutation goes through a tracked setter. Some state is
  written directly today (`game.combat`, parts of `turn`). The engine survives
  only because `clear_empty_library_draw_attempts_since_sba` takes
  `&mut self.players` on every state-based-action pass, which marks everything
  dirty. That incidental refresh is load-bearing: skipping it made
  `noncombat_source_anthem_tests::turn_runner_endings_restore_warmed_noncombat_bonus`
  fail (a creature kept its attacking power after an end-combat effect).
- Use the engine's `paranoid-invariants` feature, which recomputes on every
  cache hit and asserts equality, to find every mutation that relies on that
  net. Give each an explicit invalidation before removing the net. An earlier
  attempt at this audit was not kept, so start it from scratch.

### 2. Journal and undo instead of hypothetical clones

Route every write through one journalled API so that a "what if" is: apply
the writes, query, undo. Derived values for untouched objects must stay valid
across both the apply and the undo.

Convert the hot call sites first: `with_cast_payment_proposal`,
`activation_reference_preflight`, `with_static_ability_preview`,
`CandidateSearch` in `mana_payment/planner.rs`, and the callers of
`continuous_query_snapshot`.

### 3. Analytic mana payment

Give each mana ability a compiled summary: activation cost, produced units,
restrictions, and whether it has side effects.

- Solve payment as an assignment over those units, for the menu bound and for
  the real payment.
- Execute a chosen side-effect-free activation through a fast path that does
  not run the general effect interpreter.
- Keep the simulating search only for sources whose summary says they have
  side effects.

Starting points: `mana_payment/analytic.rs` and
`ManaSourceAnalysis::project` in `mana_payment/sources.rs`. Today the analytic
path still replays every activation through `prepare_owned_activation`.

### 4. Listener-indexed event dispatch

Maintain an index of which event kinds have at least one trigger or
replacement that could match. When nothing listens for the event being
executed, skip trigger matching, replacement discovery and the
whole-battlefield snapshot diff in `establish_control_transition_boundary`.

### 5. Data layout

Only after items 1 to 4.

- Compiled card definitions in an immutable shared table referenced by index,
  instead of cloned ability data.
- Shrink `GameState` (18,112 bytes), `Object` (920) and `LegalAction` (472).
- Replace persistent maps on hot paths where a flat array works.

## Measuring

Benchmark: `crates/ironsmith-tools/src/bin/bench_playouts.rs`.

```bash
cargo build --release -p ironsmith-tools --bin bench_playouts
```

```bash
BENCH_DIGEST=1 BENCH_MAX_DECISIONS=150 ./target/release/bench_playouts modern 6 1 40
```

- At `9b7e268bc` the 5-game engine total is about 14 s on a quiet machine.
  The target is 0.7 s or less.
- Machine load swings wall time by 3x. Compare builds with interleaved runs
  and user CPU time (`/usr/bin/time -p sh -c '...'`), never one wall-clock
  number.
- Profile before building: `sample <pid> 10 -file out.txt` on the benchmark
  binary itself.
- `BENCH_SIZES=1` prints the main type sizes.

## Correctness gates

Behaviour must not change. Run all of these after each work item.

**Digests** (same seed and same digest means the same game):

| Run | Expected |
|---|---|
| Game 0, bounded | `8be4dcaef2bd09d0` |
| Game 1, bounded | `6f69a93a6438ef91` |
| Game 2, bounded | `43302a699d997719` |
| Game 3, bounded | `1edc297cc78b3597` |
| Game 4, bounded | `2d2822d8b9c1f757` |
| Game 0, `BENCH_EXACT_MENU=1 BENCH_ONLY=0` | `22d77fed1ad2d952` |

**Engine tests:**

```bash
cargo nextest run --cargo-profile test-fast -p ironsmith-engine --lib --features engine-integration-tests,serialization --no-fail-fast
```

Baseline: 5,888 pass, 71 fail. 52 of the failures are the dead "runtime parser
tests moved to ironsmith-registry" tests; the other 19 are assertion failures
that also fail at `19eac0c26`. The failing set must be identical.

**Core and front-end tests:**

```bash
cargo nextest run --cargo-profile test-fast -p ironsmith-core -p ironsmith-text -p ironsmith-compiler-grammar -p ironsmith-compiler-resolve -p ironsmith-compiler-lowering -p ironsmith-compiler-semantic --lib --no-fail-fast
```

Baseline: 8,253 pass, 2 fail
(`pact_surfaces_require_the_complete_typed_program` and
`cohort_labeled_celebration_affects_only_source_and_counts_entry_history`).
The engine suite and the digests do not catch stale-characteristics bugs. The
`ironsmith-text` runtime tests do, so never skip this run.

**Paranoid build:** a `paranoid-invariants` build of the benchmark must finish
the five games without an assertion.

**Compilation:** zero warnings from both of these. The first is clean except
for the pre-existing `cr_complete_audit` test target.

```bash
cargo check --workspace --all-targets --keep-going
```

```bash
cargo check -p ironsmith-engine-wasm --target wasm32-unknown-unknown --no-default-features --features ironsmith-engine-wasm/wasm-lean
```

**Compiler-runtime integration suites** (`-p ironsmith-compiler-runtime`):
never run on this work, because linking them needs more than 35 GB free and
filled the disk once. Free space first, run them one `--test suite_NN` target
at a time, and record a baseline at `9b7e268bc` before comparing.

If a change cannot be shown exact, do not ship it; report it instead. Do not
weaken or delete a test to make it pass.

## Working rules

- Create a new git worktree from `main` for this work; none exists yet. A
  sparse checkout of `crates`, `vendor`, `.cargo` and `scripts` is enough,
  with `cards.json` and `web/ui/public/catalog` symlinked from the main
  checkout, because the benchmark's dependency chain has no build scripts.
  It keeps builds out of the way of other work in the main checkout.
- A release build of the benchmark takes 15 to 25 minutes, and a core-crate
  change rebuilds everything. Batch changes.
- Run the test suites at the end of each work item, not after every edit.
- Stop and clean your own build outputs if free disk drops below 15 GB.
- Never run `cargo fmt` on a whole crate.
- Commit messages short, no `Co-Authored-By` trailer.
- Record progress, measurements and anything reverted in the memory note.

## Final report

Before and after timings per work item, final type sizes, every gate result,
anything attempted and reverted with the reason, and what still separates
Ironsmith from Cantrip.
