# JEPA planners for the completed v125 baseline

For the subsequent player trained to override v115 using paired terminal
outcomes, see [Learning when to depart from v115](JEPA-v115.md).

This is a native research path alongside the [first pilot](JEPA.md). It does
not replace the Lobby player. The default benchmark uses the final v125
adapter with independent combat choices, full casting and selection support,
and v115 fallback on decisions outside that adapter.

**Lobby comparison.** The compact player beat v125-144 in direct play
but won only 87 of 236 games against the shipped v115 policy. See the
[v115 results and reproduction steps](#native-v115-comparison) before
choosing a baseline for promotion.

## Measurements

The strongest evidence for the compact player comes from the unused
mainboards. The model was fixed before these 59 pairings were generated.
Both players used the same observation adapter. The direct JEPA player
won 15 pairs outright, split 42 and lost two against v125-144. The
two-sided sign test on the 17 decisive pairs gives p = 0.00235.

| Unused mainboards, training seed 126 | Rival | W–L | Score | 95% paired interval |
| --- | --- | ---: | ---: | ---: |
| Compact JEPA | v125-144 direct | 72–46 | 61.0% | 55.1–66.9% |
| Compact control | v125-144 direct | 70–48 | 59.3% | 53.4–65.3% |
| Compact JEPA | v125-144 with three PUCT attempts | 68–50 | 57.6% | 50.8–64.4% |
| Compact JEPA | Compact control | 57–61 | 48.3% | 43.2–53.4% |

**The compact design improved direct play with 16.6 times fewer trainable
parameters.** The extra future loss contributed an estimated 1.7 points
against the same direct opponent, with a paired 95% interval from −3.4 to
+6.8 points. That estimate includes zero. Both compact models share the
goal and action prediction architecture. The compact control is a viable
lower-complexity training option.

Search reduced the compact player's score by 3.4 points on identical
deals. The opponent used 354 attempts, obtained visits at 307 roots and
changed 27 moves. Against search the compact policy swept 14 pairs and
lost five outright. With only 19 decisive pairs the exact two-sided
sign test gives p = 0.064. The positive bootstrap lower limit is sensitive
to the uncertainty method, so the advantage against search is tentative.
The search and control-versus-v125 comparisons were added after the direct
comparison. All four used identical shuffles and unchanged weights.

### Original v125 schedule

Both direct comparisons use the same 58 scheduled matchups, one shuffled
deal per matchup per run, and both seat assignments. The v125-144 opponent
is the finished 1,242,869-parameter model. All scores below are from the
engine. A policy-only comparison turns off tree search on both sides.

| Candidate | Rival | W–L | Score | 95% paired interval |
| --- | --- | ---: | ---: | ---: |
| Compact JEPA, seed 126 | v125-144 direct | 72–44 | 62.1% | 55.2–69.0% |
| Compact JEPA, seed 127 | v125-144 direct, fresh shuffles | 65–51 | 56.0% | 49.1–62.9% |
| Compact control, seed 126 | v125-144 direct | 65–51 | 56.0% | 49.1–62.9% |
| Compact JEPA, seed 126 | Compact control, seed 126 | 61–55 | 52.6% | 47.4–57.8% |
| Compact JEPA, seed 127 | Compact control, seed 127 | 58–58 | 50.0% | 44.0–56.0% |
| Compact JEPA, seed 126 | v125-144 with three PUCT attempts | 61–55 | 52.6% | 44.8–60.3% |
| Full JEPA, seed 126 | v125-64 direct | 61–55 | 52.6% | 46.6–58.6% |
| Full JEPA, seed 126 | Full control, seed 126 | 55–61 | 47.4% | 43.1–51.7% |

Pooling the two compact JEPA runs gives **137–95**, or 59.1% with a
53.9–63.8% interval when resampling scheduled matchups. There are only
56 unique mainboards. Resampling groups linked by any shared deck gives
a wider 49.3–67.8% interval. On identical shuffles against v125-144, seed
126 gains 6.0 percentage points over its control (0.0–12.9 points).
Some variants were evaluated after seeing earlier results. Treat the
original schedule as exploratory.

Against the same compact architecture trained without future losses,
the two seeds together scored 119–113 (51.3%, 48.3–54.3%). On unused
mainboards the control led by four wins. There is no clear evidence of a
large playing advantage caused by the future losses. The goal and effect
networks, cosine scores, engineered inputs and pass weighting are common
to both arms. The comparison against v125-144 changes all of these together.

In the asymmetric search comparison the compact model made 9,877 direct
decisions. The opponent attempted 348 searches, obtained visits at 316
roots and changed 13 decisions. It is unclear which player is stronger
with that budget. This comparison uses different shuffles from the two
direct panels, so the change in score does not isolate the effect of search.

The full planner with the updated critic scored 15–9 against v125-144
with PUCT and 15–9 with bilateral lookahead. Both used the same 12 deals
and have 41.7–83.3% intervals. On development deals against v125-64, the
pass-bias adjustment alone went 19–17. The full planner went 26–22 and
adding action-effect scores went 24–24. These pilots give little evidence
for deploying either search change.

### Prediction and speed

| Validation measure | Compact JEPA 126 / 127 | Compact control 126 / 127 |
| --- | ---: | ---: |
| Teacher moves matched out of 7,094 | 6,655 / 6,633 | 6,653 / 6,606 |
| Mean policy cross-entropy | 0.159 / 0.162 | 0.150 / 0.153 |
| Matches when cosine scores are removed after training | 6,472 / 6,465 | 6,507 / 6,251 |
| Action-to-future assignments out of 666 | 417 / 428 | 296 / 355 |
| Assignments after fitting the same linear readout procedure | 457 / 451 | 441 / 449 |

The control learns its own coordinates. The linear readout closes most of
the raw assignment gap. Removing cosines without retraining tests whether
the trained policy uses the pathway. Both arms do. In the full model,
mean policy cross-entropy over three seeds was about 0.166 with future
prediction and 0.183 without it. The frozen v125-64 scored 0.283.

At epoch five, state-only win prediction had a Brier score of 0.162 for
the predictive critic, 0.178 for its matched control and 0.192 for the
frozen v125-64 estimate on the same cached inputs. The effect predictor
matched the critic's ordering on 71.3% of 275 held-out branch pairs versus
64.4% for scalar training. These diagnostics measure different targets
from the full-game comparisons.

| Runtime | Trainable parameters | Median | 90th percentile |
| --- | ---: | ---: | ---: |
| v125-144, Python | 1,242,869 | 5.620 ms | 8.303 ms |
| v125-64, Python | 260,549 | 3.600 ms | 5.308 ms |
| Full planner, Python | 409,670 | 3.778 ms | 4.765 ms |
| Compact, Python | 75,009 | 1.173 ms | 1.571 ms |

These single-thread CPU timings cover the same 288 observations, decoding
and all available heads, after warmup. The compact model omits the search
heads. Parameter counts exclude the shared frozen text features. The Rust
file is 838,960 bytes including that table. On all 7,094 validation
observations the Rust export matched Python's choices with maximum logit
error below 0.00001 for seed 126. Its median was 38.1 microseconds and
90th percentile 71.5 microseconds for binary decoding and scoring only.
That timing excludes hex parsing, process communication and engine work.
The first three paired deals also produced identical game records across
the Python and Rust implementations.

## How the planner works

The target encoder is the **frozen, fully refined v125-64** transformer. Its
128-dimensional summary concatenates the game token and the mean of the
non-padding tokens. Each acting player has a separate sequence. Two targets
are the change in summary by the next available decision and by the first
available decision on a later turn. A turn can be skipped. Terminal and
unchanged summaries contribute no directional target. No transition crosses
a game, seat or train/validation boundary.

For each legal option, an action-conditioned network predicts two normalized
changes. A second network sees the current state and the mean embedding of
the offered options. It predicts the changes that a teacher would seek.
The policy adds the cosine agreement at the two horizons (weights 4 and 2)
to a direct logit. The full model also includes 0.35 times the frozen policy
logit. The current turn, player resources, battlefield summaries, action
category, visible referenced object and frozen text vector are available at
decision time. There is no teacher index, outcome or hidden label in the
policy input.

Training uses cross-entropy over legal options. Pass examples receive weight
0.15 in **both** arms. The future loss aligns both the action prediction
and the goal with the observed change. A second cross-entropy rewards a
higher match to the observed change for the chosen action. Other moves are
distractors. No unchosen future is assumed to have occurred. The plain arm
keeps all parameters, the same computation, labels, initialization and
minibatches with the future loss set to zero. The comparison to plain
separates predictive training from extra fitting, board features and the
change in pass weighting.

The **compact** model takes only the structured features and frozen text
table at inference. It omits the v125 body, prior logit, belief and value
heads. Its artifacts include the text table. The adapter returns no search
values, and the league refuses to run it with search. It still needs the
same card vocabulary and compact observation schema. The full challenger
and compact child both learn from the same 198,027 training prompts.
Neither uses the 7,094 validation observations to update weights.

## Serving the compact player

The standalone archive contains the seed 126 compact policy, frozen text
table, matching vocabulary, two Rust source files, audit, checksum list and
a sample observation. From the extracted directory run

```sh
shasum -a 256 -c SHA256SUMS
rustc --edition 2024 -O -D warnings jepa_score.rs -o jepa-score
vocab=$(shasum -a 256 names.json | cut -d ' ' -f 1)
./jepa-score compact.bin "$vocab" < example.hex
```

The example returns option 3. Each line of input is an observation's hex
`x` field and each output is a zero-based legal option index. For an
in-process player, load [CompactPolicy](jepa_native.rs) once and call
`choose` on binary observations. The caller must provide the v125 schema-4
adapter and map the index back to the exact option order. The engine still
handles mulligans, payments and unsupported decisions. The scorer by itself
has no access to hidden hands, game rules or search.

## Reproduction

Use a prepared v125 run directory as described in the [duel README](../README.md).
The commands below assume that directory is current. Set `src` to the
absolute path of this directory and `out` to a fresh absolute output
directory. Use Python 3.12 with PyTorch, NumPy and zstandard. No writes are
made to the baseline archive. The data cache contains half-precision
features and takes about 125 MiB. Training is on CPU. Feature generation
uses MPS when available. The audit computes metrics again at full precision.

```sh
set -eu
mkdir -p "$out"
python3 -B "$src/test_jepa_v125.py" -v
python3 -B "$src/jepa_features.py" "$out/cache"
python3 -B "$src/jepa_policy.py" "$out/cache" "$out/models" \
    --arms '{"plain":0,"future":1,"strong":4}'
for seed in 127 128; do
    python3 -B "$src/jepa_policy.py" "$out/cache" "$out/models$seed" --seed "$seed"
done
python3 -B "$src/jepa_policy.py" "$out/cache" "$out/small" --compact
python3 -B "$src/jepa_policy.py" "$out/cache" "$out/small127" --compact --seed 127
python3 -B "$src/jepa_audit.py" "$out/validation.json" \
    "$out"/models{,127,128}/{plain,future}-5.jepa "$out"/models/strong-5.jepa
python3 -B "$src/jepa_audit.py" "$out/compact-validation.json" "$out"/small{,127}/{plain,future}-5.jepa
python3 -B "$src/jepa_audit.py" "$out/removed.json" "$out"/small{,127}/{plain,future}-5.jepa --remove-match
full="$out/models/future-5.jepa"
small="$out/small/future-5.jepa"
python3 -B "$src/jepa_profile.py" "$out/profile.json" v125-64.pt v125-144.pt "$full" "$small"
rustc --edition 2024 -O -D warnings "$src/jepa_score.rs" -o "$out/jepa-score"
python3 -B "$src/jepa_export.py" "$small" "$out/compact.bin" \
    --check "$out/jepa-score" --bundle "$out/ironsmith-jepa-compact.zip"
python3 -B "$src/jepa_export.py" "$out/small/plain-5.jepa" "$out/plain-126.bin" --check "$out/jepa-score"
for arm in plain future; do
    python3 -B "$src/jepa_export.py" "$out/small127/$arm-5.jepa" "$out/$arm-127.bin" --check "$out/jepa-score"
done
```

The default is five epochs with seed 126. The input consists of all 192
teacher shards and all 24 supplemental shards. Failed games are excluded.
The sixth deal of the first 48 teacher shards is held out exactly as in
v125. The 499 sparse search roots are already reflected in the frozen
encoder. They are unsuitable as training transitions because their sampled
actions were not logged. The 7,094 validation observations are from training
decklists with new shuffles. Validation agreement is imitation of v115,
not a measure of winning.

## Paired simulations and value learning

```sh
python3 -B "$src/jepa_critic.py" "$out/cache" "$out/critics"
python3 -B "$src/jepa_branches.py" "$out/branches"
critic="$out/critics/predict-5.critic"
python3 -B "$src/jepa_effects.py" "$out/cache" "$out/branches" "$critic" "$out/effects"
python3 -B "$src/jepa_audit.py" "$out/paired.json" \
    "$out"/models{,127,128}/{future,plain}-5.jepa "$out/models/strong-5.jepa" \
    --branches "$out/branches"
python3 -B "$src/jepa_audit.py" "$out/readout.json" \
    "$out"/small{,127}/{plain,future}-5.jepa "$out"/models{,127,128}/{plain,future}-5.jepa \
    --branches "$out/branches"
```

The critic predicts the final outcome both from state and from state plus
the chosen action. A moving-average encoder supplies an additional target
at least two turns ahead when one is available. Weights 0, 2 and 8 correspond
to control, temporal and predict. Measure outcome error on the state-only
estimate. Its input cannot include the future action or final result.

The branch collector requests a hypothetical world from the native host,
checks the original seat's encoded observation, then branches twice from
the same node. The two options are the teacher move and a sampled alternative.
The teacher continues both sides up to 18 prompts per line. A missing or
invalid line drops the pair. World rejection and incomplete rollouts are
counted. These sampled positions test response to interventions. They are
drawn from training lists and fresh deals, not the held-out gameplay panel.

Two different probes use these branches.

* **Future assignment** measures whether the two action predictions match
  their respective observed latent changes better than the swapped pairing.
  It uses all distinct nonterminal observations, including horizons ending
  on different turns. The policy models never train on these branches.
  The raw comparison favors models trained in the target coordinate system.
  A second comparison fits a linear map with ridge regularization to
  predict the difference between observed changes from the difference
  between predicted effects. Six folds by deal index keep all decisions
  from one game together. Each prediction uses a map fitted on other folds.
  This readout is a diagnostic and never enters gameplay.
* **Effect ranking** fits a separate predictor of changes in the critic's
  penultimate representation. An identical control learns scalar changes
  only. Both pretrain on teacher transitions, then train on matched
  interventions from deals 0–47 and test on 48–95. This probe excludes
  terminal, identical and different-turn outcomes. The ordering is defined
  by the critic, so it is not ground truth about which action wins the game.

## Full-game comparisons

```sh
league() { python3 -B "$src/jepa_league.py" "$out/$1" "${@:2}"; }
league bias bias:2.5 v125-64.pt --count 18
league dev1 "$full" v125-64.pt --count 24
effect="$out/effects/latent.effect"
league dev2 "$full@1@0@$effect@$critic@6" v125-64.pt --count 24
league test1 "$full" v125-64.pt --group test --seed 128000000 --count 58
league ablation "$full" "$out/models/plain-5.jepa" --group test --seed 128000000 --count 58
league lite-v144 "$small" v125-144.pt --group test --seed 128500000 --count 58
league lite-control "$small" "$out/small/plain-5.jepa" --group test --seed 128500000 --count 58
league plain-v144 "$out/small/plain-5.jepa" v125-144.pt --group test --seed 128500000 --count 58
league lite-repeat "$out/small127/future-5.jepa" v125-144.pt --group test --seed 128900000 --count 58
league native "$out/compact.bin" v125-144.pt --group test --seed 128500000 --count 3 --rust "$out/jepa-score"
league control-repeat "$out/future-127.bin" "$out/plain-127.bin" --group test --seed 128900000 --count 58 --rust "$out/jepa-score"
league extended "$out/compact.bin" v125-144.pt --group test --seed 129300000 --count 58 --rust "$out/jepa-score" --rival-search 3
league unseen "$out/compact.bin" v125-144.pt --group unused --seed 129500000 --count 59 --rust "$out/jepa-score"
league unseen-control "$out/compact.bin" "$out/plain-126.bin" --group unused --seed 129500000 --count 59 --rust "$out/jepa-score"
league unseen-search "$out/compact.bin" v125-144.pt --group unused --seed 129500000 --count 59 --rust "$out/jepa-score" --rival-search 3
league unseen-plain "$out/plain-126.bin" v125-144.pt --group unused --seed 129500000 --count 59 --rust "$out/jepa-score"
for method in 'search 3' 'lookahead 48'; do
    read -r name budget <<< "$method"
    league "$name" "$full@1@0@$effect@$critic@0" v125-144.pt \
        --group test --seed 128700000 --count 12 "--$name" "$budget"
done
python3 -B "$src/jepa_report.py" "$out"
```

Use Bash for these commands. A full policy specification accepts optional
fields separated by @ in order of prior blend, cast-versus-pass adjustment,
effect checkpoint, critic checkpoint and strength. At strength zero the new
critic supplies search values without reranking the direct logits.

The test schedule uses the existing 58 deck pairings, with deck mainboards
disjoint from training. Some lists repeat. Each deal swaps seats under the
same shuffle. A draw scores half. An error removes the entire pair from the
estimate while preserving both records. Intervals resample deals, so they
describe this particular panel. In the first game the candidate occupies
seat 0, in the second seat 1. The code checks file hashes and can resume a
partial panel with identical settings. The report exports one row per
game to games.csv and writes verified.json with the panel summaries.
The sign test conditions on non-tied deals and is two-sided. Its unadjusted
probability assumes independent deals. The native panel repeats the first
three lite-v144 deals solely to check parity. To audit a completed panel run

```sh
PYTHONPATH="$src:${PYTHONPATH:-}" python3 -B -c \
 'from jepa_league import audit; from pathlib import Path; import sys; print(audit(Path(sys.argv[1])))' "$out/test1"
```

Search uses v125 PUCT with three attempted roots per seat. The separate
lookahead experiment compares the top two choices in a shared sampled
world at uncertain prompts and scores the next available later-turn
observation. Both players get the same limit of 48 branch steps each.
Lookahead has a different allocation and stopping rule from PUCT.
The extended test gives three PUCT attempts only to v125-144, using
the same eligibility rule, sampled worlds, simulation count, per-seat
random streams and visit tie-break as the completed baseline.

The repeated direct comparisons use fixed epoch 5 and independently
change the training seed and gameplay shuffle. The report averages
two seats and both runs before resampling the original 58 matchups
10,000 times. It also reports a sensitivity check that resamples connected
groups of matchups sharing mainboards. Fourteen groups contain one matchup
each, and the largest two contain 21 and 23. Few independent groups make
that estimate imprecise.

The extra panel excludes every training mainboard and every mainboard
on the original schedule. The deterministic pairing uses the test decks
in fresh.json and shifted.json, within each file and format and without
replacement. It drops unpaired remainders. All 118 mainboards are distinct.
The resulting panel includes 17 Pauper, 14 Legacy, 11 Vintage, 9 Modern
and 8 Standard matchups. No unused Pioneer matchup was available there.
Freeze weights before running these comparisons. Neither panel establishes
performance against human players, in multiplayer games or on later sets.

## Native v115 comparison

The compact JEPA model scored **87–149 (36.9%, paired 95% interval
32.2–41.5%)** against the assembled Lobby policy across two training
seeds and fresh shuffles. Across the two runs it swept 3 pairs, split
81 and lost 34 outright. The largest deficits were in Modern (9–27)
and Pauper (17–51). These breakdowns are exploratory and involve few
distinct matchups in each format.

| Challenger versus frozen v115 | W–L | Score | Paired 95% interval |
| --- | ---: | ---: | ---: |
| Compact JEPA, seed 126 | 44–74 | 37.3% | 30.5–44.1% |
| Compact JEPA, seed 127 and fresh shuffles | 43–75 | 36.4% | 29.7–42.4% |
| Compact control, seed 126 | 45–73 | 38.1% | 31.4–44.9% |
| v125-144 with three PUCT attempts | 37–81 | 31.4% | 24.6–38.1% |

On identical deals, seed 126 scored 5.9 percentage points above
v125-144 (paired interval −0.8 to +12.7) and 0.8 points below the
compact control (−7.6 to +5.9). Both differences are uncertain. All
472 games finished with no draws or errors. A separate replay of the
first archived v125-144 versus v115 matchup reproduced the terminal
states and decision statistics from both seats. That replay is excluded
from all scores.

Use the prepared v125 directory and the same frozen models from the
reproduction steps above. The rival argument `v115.json` selects the
native opponent as in [arena125.py](arena125.py). The game host loads
the frozen v115 policy for the opposing seat. At that seat the driver
always returns the engine's own choice. It records the prompt count and
never calls an external policy or search for v115. Only the challenger
chooses through the v125 adapter. It still relies on the engine for
unsupported decisions. The compact models learned from v115 trajectories.

```sh
league() { python3 -B "$src/jepa_league.py" "$out/$1" "${@:2}"; }
league jepa-v115 "$out/compact.bin" v115.json --group unused --seed 129500000 --count 59 --rust "$out/jepa-score"
league plain-v115 "$out/plain-126.bin" v115.json --group unused --seed 129500000 --count 59 --rust "$out/jepa-score"
league v125-v115 v125-144.pt v115.json --group unused --seed 129500000 --count 59 --search 3
league repeat-v115 "$out/future-127.bin" v115.json --group unused --seed 130100000 --count 59 --rust "$out/jepa-score"
python3 -B "$src/jepa_report.py" "$out" --v115
```

The report reconstructs the Lobby model from its shipped assets and
compares the assembled parameters to the full checkpoint. It checks
the file hashes in the manifests, the native
opponent seat, the shuffled deals and search budgets. It writes
`v115-games.csv` and `v115-verified.json` separately from the v125 report.
The first three panels reuse the same deals as the original 59-pair
comparison. The repeat changes both training seed and shuffle. Its deck
pairings stay fixed. The pooled interval resamples the 59 matchups after
averaging both seats and both runs. These lists were excluded from the
v125 training panel. This does not establish their status in v115's
earlier development history.
