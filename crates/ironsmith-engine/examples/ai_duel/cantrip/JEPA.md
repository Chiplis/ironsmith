# Next-decision prediction on the Cantrip v125 teacher panel

For experiments against the completed v125 models, see the
[action-conditioned JEPA planner and Rust scorer](JEPA-v125.md).

This experiment compares a fresh Cantrip control (A) with an identical network
trained to also predict the next observation (B). It uses the teacher phase
of [scale125.py](scale125.py). Neither arm receives expert refinement or
supplemental bridge games. The comparison measures this one training change.
It does not compare against a fully trained v125 model or the Lobby opponent.

## Reproduce

Run from a prepared v125 directory. Set `src` to the absolute path of this
Cantrip directory and `out` to a new directory outside the input run. The
commands use Python 3.12 with PyTorch, NumPy and zstandard. They read the
pinned upstream tree checked by [build.py](build.py), names.json, train.json,
the frozen card text table from v124.pt and numbered teacher shards from
[volume.py](volume.py). The arena also needs the matching native actor,
v115.json and the held-out catalogs and schedule used by [evaluate.py](evaluate.py).

```sh
python3 -B "$src/test_jepa.py" -v
python3 -B "$src/jepa.py" "$out" --shards 48 --width 32 --seed 125 --weight 0.5 --decay 0.99
python3 -B "$src/jepa_arena.py" "$out" --count 12 --workers 2
```

Each training stage processes 12 consecutive six-game shards, starting at
0000. For a new corpus, generate the shards in a separate prepared run with
`python3 -B "$src/volume.py" 48 2`. The sixth deal of each of the first
48 shards is reserved for validation. Other deals train both arms, with
identical initial weights, optimizer settings, labels, minibatches and order.
The script rejects missing shards and unexpected seeds or matchup IDs.
Failed games are counted and excluded. The decks in validation also occur in
training. Only the separate arena holds out entire mainboards.

## What B learns

For a complete teacher game, pair each recorded decision with the next
recorded decision of the same seat. Pair before shuffling and never cross a
game boundary. The other player can act between observations, and the adapter
can skip prompts. This is a prediction of the next **available observation**,
not a single engine step. Both players' final decisions still contribute to
the ordinary losses. Search logs are unsuitable because the sampled move can
differ from both the teacher's recommendation and the most visited option.

The online encoder already computes a game summary and one embedding per
option. Gather the token at the first option offset plus the teacher's
zero-based selection. A two-layer predictor reads that token and the summary,
then predicts the future summary computed by a frozen moving-average copy of
the encoder. Only the compact observation goes into that copy. The ordinary
hand-belief labels stay separate. After each optimizer step the target
parameters move 1% toward the online parameters by default.

```text
loss_B = loss_A_objective(B) + weight * mean(1 - cosine(prediction, target))
```

The additional term averages over valid pairs in the batch. Both arms use
the same supervised objective, including the existing Q loss where labeled.
The teacher shards contain no search Q labels. The predictor and target are
separate training modules. A.train.pt and B.train.pt contain the original
network only. A.pt and B.pt also omit the Q head through [export.py](export.py).
The trainer checks all four outputs for exact CPU parity on one validation
batch. These are native experiment checkpoints. The browser model is unchanged.

## Interpret the reports

- `results.json` records input shard hashes, counts, settings and validation
  metrics. Stage losses A and B exclude the auxiliary term. Smaller policy
  loss and Brier scores are better. Accuracy means agreement with the teacher.
- `jepa.distance` compares the prediction to the observed future.
  `alternate_distance` substitutes the next legal option cyclically while
  keeping the observed future fixed. `actual_closer` counts strict wins as a
  fraction of pairs. This checks action sensitivity only. There is no
  counterfactual rollout. A small distance alone can reflect how little
  changes between prompts. Check target variation (`target_std`) and gameplay.
- `arena-12/results.json` scores B against A on the first 12 held-out deals,
  playing each shuffle twice with seats reversed. Both models use direct
  inference on serve125 prompts with v115 fallback. The first game places B
  in seat 0. A draw scores half a point. An error removes both games from
  the estimate and remains in the per-deal output. The interval uses 10,000
  bootstrap samples of complete deals. A small panel is a smoke test.

## Pilot results on December 14, 2026

The default command ran on MPS with seed 125, width 32, 48 shards and one
pass. A failed teacher game (seed 125000201, invalid planned mana ability)
was excluded from both arms. The remaining 239 training games supplied
41,119 decisions and 40,641 same-seat transitions. The adapter skipped
1,742 prompts in training and 251 in validation.

| Metric | Control A | JEPA B |
| --- | ---: | ---: |
| Teacher agreement over 7,094 decisions in 48 validation deals | 83.42% | 84.71% |
| Policy cross-entropy | 0.4242 | 0.3988 |
| Outcome Brier score | 0.1686 | 0.1775 |
| Hand-belief Brier score | 0.11572 | 0.11558 |
| Total validation loss without the JEPA term | 1.3811 | 1.3922 |
| Serving parameters | 71,909 | 71,909 |
| Wins in 24 held-out games | 11 | 13 |

B predicted the observed future more closely with the actual action than
with the cyclic alternative on 69.48% of 6,998 validation pairs. Mean cosine
distances were 0.0510 and 0.0608 respectively. A separate CPU audit confirmed
exact export parity for both models over all validation decisions. The two
policies disagreed on 252 decisions.

All 12 paired deals finished. Eleven split evenly. B won both seats on deal
009 (Pioneer UR Aggro versus Mono White Control). The observed advantage
therefore rests on one deal. This pilot supports further testing of teacher
imitation, while outcome prediction regressed and playing strength remains
uncertain. Repeat on independent seeds and more held-out matchups before
selecting a replacement.
