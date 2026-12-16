# JEPA targeting and longer simulations against v115

**Keep v115 as the default.** Longer simulations finished 290 paired
comparisons where the [six-turn experiment](JEPA-worlds.md) finished
103. The checked player made seven changes, lost two games and rescued
none. On a separate set of fresh deals chosen for targeting opportunities,
the player using the source of each target request rescued one game and
lost none. That result warrants more testing.

## Full game results

The same 59 matchups from five formats were played from each seat. Each
player can deviate from v115 once. The direct player acts on the first
qualifying proposal. The checked players can test two proposals on distinct
turns. All 118 games per policy completed.

| Proposal model | Simulation | W–L vs v115 | Changes | Rescued | Lost |
| --- | --- | ---: | ---: | ---: | ---: |
| Previous paired | None | 55–63 | 91 | 4 | 8 |
| With source | None | 54–64 | 90 | 4 | 9 |
| Previous paired | Six turns | 59–59 | 2 | 0 | 0 |
| With source | Six turns | 59–59 | 2 | 0 | 0 |
| Previous paired | Adaptive | 57–61 | 7 | 0 | 2 |
| With source | Adaptive | 57–61 | 7 | 0 | 2 |

Both adaptive players made the same seven changes. Their 48.3% score
had a 95% bootstrap interval of 45.8% to 50.0% by matchup. Five changes
left the winner unchanged. The two losses reproduced on a separate
restart of the reference executable.

| Seed | v115 move | Approved alternative | Sampled results for the alternative |
| --- | --- | --- | --- |
| 132504141 | Target Stitcher’s Supplier | Target Scythecat Cub | One win gained, one unchanged, one unfinished |
| 132505353 | Cast Tyvar, Jubilant Brawler | Cast Badgermole Cub | One win gained, two unchanged |

Each loss was approved on a single favorable sample. The next experiment
should spend extra samples on these marginal approvals and test that
rule on new deals. Selecting a stricter cutoff on this benchmark would
give an optimistic estimate.

## Where the extra search helped

All 156 previous probes reproduced exactly at six turns, including
rejected samples and unfinished branches. Holding those **same proposals**
fixed isolates the simulation change.

| Measure | Six turns | Adaptive |
| --- | ---: | ---: |
| Completed move pairs | 103 | 290 |
| Unfinished pairs | 224 | 37 |
| Proposals with any complete pair | 51 | 110 |
| Proposals with at least two complete pairs | 29 | 100 |
| Proposals with all three complete pairs | 23 | 80 |
| Winner-changing proposals with a complete pair | 1 of 12 | 8 of 12 |

Of 156 probes, 74 stopped at six turns, 24 at twelve and 58 at
twenty-four. The sum of reported turn advances across branches rose
from 3,653 to 6,407. This measures work approximately and omits the
failed branch without a reported end turn. In actual play an earlier
approval can skip a later probe. The adaptive paired player used 152
probes and completed 284 pairs. The adaptive source player used 148
and completed 275.

Of the twelve previous direct moves that changed a winner, eight had
sampled games still running with no completed pair at six turns. Seven
of those eight yielded a complete pair after extension. Three other
decisions had no valid sample to extend. Across the full panel, 187
samples changed the visible observation, 84 invalidated the prefix,
and six had an unordered group of known library cards. All were
rejected. One continuation failed. Longer simulations leave the
sampling problem open.


## Can the target model recover wins?

The [target-only evaluation](jepa_source_panel.py) gives each player one
intervention from turn four. It requires an estimated gain of 0.10, a
stricter threshold than the all-decision benchmark. No simulation gate
runs in this test. The masked model keeps the same labels, target
features and paired predictor but removes source matching from the memory.

| Target model | Fresh deals | Changed | Rescued | Lost | Previously identified prompts | Changed | Rescued | Lost |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| v115 | 95–93 | 0 | 0 | 0 | 21–19 | 0 | 0 | 0 |
| Previous paired model | 95–93 | 0 | 0 | 0 | 21–19 | 0 | 0 | 0 |
| Memory with source masked | 94–94 | 10 | 0 | 1 | 24–16 | 28 | 3 | 0 |
| Memory with source | **96–92** | 14 | **1** | 0 | **26–14** | 34 | **5** | 0 |

**Fresh deals.** Sixteen new shuffles per matchup across the twelve
previously studied matchups gave 192 games. The player piloted the
second deck on alternating seats, with no filter on the requested card
or target. The comparison is with v115 controlling that same deck on
that same deal. Four reference games hit the 1,800-prompt limit and
were excluded for every model. The source model changed six Fury,
six Boomerang Basics and two Force of Will choices. One change mattered.

On seed 135012726, v115 declined Fury’s targets and lost on turn 11.
The model targeted the opposing Eldrazi Linebreaker and won on turn 16
with seven life. On seed 135011414 the masked model redirected Monstrous
Rage from Soul-Scar Mage to Thor, God of Thunder and lost a game that
v115 won. The source model stayed with v115. A one-game gain on
previously studied matchups gives little evidence about other decks.

**Retrospective check.** The forty historical prompts were selected by
the two earlier rules. Here the player could choose any legal alternative
at exactly that prompt. Both memory models recovered all three Boomerang
Basics wins. Only the source-aware model recovered two additional Fury
wins, targeting Wirewood Symbiote and Ignoble Hierarch. This is a
diagnostic on known examples. The counts stay separate from the fresh
deals. All winner changes in both samples were replayed independently.

**Live checks on training positions.** The native adaptive player picked
Stormchaser’s Talent for Boomerang Basics on seed 131001414. One sampled
pair favored that play and two tied at six turns. On seed 131008888 it
picked Scion of Draco for Fury. At six turns all three pairs were
unfinished. At twelve, two favored the change and one tied. These two
checks start at the studied decision with the search budget available.

### Validation on individual alternatives

For 180 targets from different shuffles of the training decks, 165
alternatives left the winner unchanged and 15 cost a win. None improved
the result. The table measures how often a model ranked an unchanged
outcome above a harmful one, giving half credit for ties. The selection
diagnostic takes the first sampled alternative over the original 0.005
threshold for each seat, including earlier prompts.

| Estimator | Unchanged above harmful | Selected | Harmful selections |
| --- | ---: | ---: | ---: |
| Previous paired model | 53.9% | 34 | 3 |
| Memory with source masked | 49.9% | 49 | 5 |
| Memory with source | 61.8% | 26 | 3 |

The ranking improved, but the source-aware model still chose three
harmful alternatives. This sample cannot measure recall of winning moves.

## What changed

[The native actor](../cantrip_lab.rs) can now preserve both branches of
a sampled decision. `roll_save` returns a positive node handle when it
reaches a turn boundary. `resume` accepts only a sampled checkpoint,
continues the stored game and teacher, and returns another checkpoint or
a terminal result. The first step of the next turn still has to run.
Committing a real action clears the saved nodes. Neither command can
simulate node zero, which holds the real hidden cards.

[The planner](jepa_adaptive.py) looks six turns ahead in up to three
sampled worlds. In each world v115 plays out both its original move and
the proposed move. Only unfinished branches continue to twelve and then
twenty-four turns. The planner stops once it has an approval, a loss, a
simulation error, too few possible pairs to qualify, or no remaining
branches. Approval still requires at least two complete pairs, a net gain
of one game point, no harm and no failures. Failed samples and unfinished
games never contribute wins, losses or ties.

[The target model](jepa_source.py) adds a small memory of 190 training
decisions to the frozen paired predictor. It uses the current prompt's
visible source first. When that pointer is absent, it accepts an adjacent
same-turn cast or activation by the same seat. The model records the card,
role, controller and available cast or ability index. A permanent can be
identified without identifying an individual triggered ability on it.
The observation format limits what can be distinguished. Sources absent
from both observations stay unknown and get the paired estimate.

For each legal alternative, the memory matches source and target roles
including zone, controller, owner and number already chosen. Similarity
then depends on target identity, card types and combat stats, and the
paired model's predicted effects and action scores. Each training decision
contributes at most one vote, even if its label came from several sampled
worlds. The paired estimate contributes one vote. Reversing the moves
reverses the estimated advantage. Other decision families use the
unchanged paired model. There are no spell-specific rules in the player.

[History recovery](jepa_source_history.py) replays the frozen v115 games
and checks the target prompt against the saved observation before keeping
the previous action. Of 190 training decisions, 59 had visible source
pointers and another 114 followed a cast. The remaining 17 had no reliable
identifier. On the 180 validation decisions those counts were 64, 98 and
18. These data did not include an inferred activation. A synthetic test
covers activation indices. Training uses the same original and resampled
labels as the paired model. It excludes follow-up experiments, transfer
examples, validation and arena results.

### Live research use

From the prepared v125 directory, instantiate
`ContextPlayer(w / "fit/paired.adv2", out / "target.adv3")`. Wrap it in
`AdaptivePlayer(policy, seat)` from `jepa_adaptive`. Start a game on a
`Host` using `actor-adaptive` and `serve-policy-full125`. Call
`player.decide(host, row, prev)` at that seat's live prompt, then submit
the returned index through `play`. Pass the immediately preceding prompt
only if it was that seat's, otherwise pass `None`. Reset with
`player.new_game()` between deals. Internal probes stay on the research
host. No web or Lobby integration is required.

## Reproduce

Use the frozen v125 working directory and native dependencies from the
[previous experiment](JEPA-worlds.md#reproduce). Set `src` to this source
directory, `release` to the engine release directory, `adv` and `w` to the
previous intervention and world runs, and `out` to a fresh output directory.
Use absolute paths. Keep the reference executable at `./actor`. The input
manifests check file digests including the original sampled-world actor.

```sh
set -eu
mkdir -p "$out"
export PYTHONPATH="$src:${PYTHONPATH:-}"
python3 -B "$src/build.py" --release "$release" --actor-output "$out/actor-adaptive"
export JEPA_ROLLER="$out/actor-adaptive"
python3 -B -m unittest -v test_jepa_adaptive test_jepa_worlds test_jepa_advantage test_jepa_v125 test_jepa
for split in pairs more
do
  python3 -B "$src/jepa_source_history.py" "$adv/$split" "$out/$split"
done
python3 -B "$src/jepa_source.py" "$adv" "$w" "$out"
python3 -B "$src/jepa_adaptive_arena.py" "$w" "$out"
python3 -B "$src/jepa_adaptive_play.py" "$w" "$out"
python3 -B "$src/jepa_source_panel.py" "$w" "$out" --verify-swings
python3 -B "$src/jepa_source_panel.py" "$w" "$out" --prior-prompts --verify-swings
```

The [replay audit](jepa_adaptive_arena.py) checks first-stage equality
with the old probes, the random sample stream, terminal outcomes and
stage transitions. The [game evaluator](jepa_adaptive_play.py) chooses
moves chronologically for both seats before scoring either. Identical
proposals share their sampled results. A realized outcome is reused only
for the same reference, seat, prompt, observation, teacher move and
alternative. Other moves restart the unmodified actor and verify the
whole prefix before intervening. The two-seat intervals resample the 59
matchups. These runs measure decisions and game outcomes. Live latency was not measured.
