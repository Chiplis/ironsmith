# Six-format retraining

The opponent to beat is the UI default from [build 11](COMPETITIVE.md).
The arena loads its embedded weights for the baseline and loads the refitted
heads only for the candidate. Both seats use the default search settings,
the same rules engine and London mulligans. The first two tests use the
shipped reader on both sides. The third also replaces the candidate's
move reader. The archived weights are for offline testing only.

## Promotion decision

The sixth checkpoint became the baseline for [manual tuning](MANUAL.md). The closest candidate won 50 of 96
scheduled games, eight wins short of the 58 required. Each test used
48 distinct mainboards across six formats. No lists were reused between
tests or included in the 450 training lists.

| Candidate | Wins | Losses | Timeouts | Wins / scheduled |
| --- | ---: | ---: | ---: | ---: |
| [First fit](diverse-retry.tsv) | 48 | 47 | 1 | 50.0% |
| [With mirrors](diverse-confirm.tsv) | 49 | 47 | 0 | 51.0% |
| [Guide and reader](diverse-deep.tsv) | 50 | 46 | 0 | 52.1% |

A [fourth test with a retrained direct pilot](PILOT.md) used 48 more
held-out lists. It yielded 42 wins, 49 losses and five timeouts. This candidate was rejected.

The [fifth test](WORLD.md) combined a new sampled-hand evaluator and
opening policy with the third test's reader. It finished with 47 wins,
44 losses and five timeouts.

The [sixth test](CARD_VALUE.md) added a card evaluator trained on
1,762 more games to the third experiment's configuration. It finished
with 50 wins, 43 losses and three timeouts.

The [seventh test](RETENTION.md) added a learned sampler for the
opponent's unknown cards. It finished with 48 wins, 47 losses and
one timeout. The separate development comparison of fixed and learned
evaluation weights tied at 18–18 each.

## Data and evaluation design

[Catalog IDs and pool checksums](diverse-lists.jsonl) pin the exact
mainboards. Lists are unique by both ID and mainboard. The split uses
a hash of the list ID within each format. The formats are Pauper,
Standard, Pioneer, Modern, Legacy and Vintage. Archetypes can occur
in more than one split. These lists are held out from this training run.
Some may have been seen during development of earlier policies.

| Purpose | Lists | Use |
| --- | ---: | --- |
| Training | 450 | Fit four position networks and three race networks |
| Validation | 24 | Select when to stop fitting each network |
| Development | 36 | Compare full controllers during development |
| First test | 48 | Evaluate the full initial fit |
| Confirmation | 48 | Evaluate the mirror-trained fit |
| Third test | 48 | Evaluate the new reader and evaluator together |

The first training pass uses direct v115 self-play to generate positions.
Each game records both players' views at the first decision of each turn.
The inputs include the acting player's hand, public cards and counts of
hidden cards. The target is the game's winner from that player's perspective.
Only games with a winner and no engine error enter training. Each format
gets equal total weight, and each game within a format gets equal weight
regardless of length. Epoch zero is eligible for early stopping.

The first test uses two rounds with seed 280000000. Each list meets a
random opponent in its format per round. Both pilots play each side of
each deal with the same cards, deck order and starter. This gives 48
paired deals and 96 scheduled games. Report outright wins over all scheduled
games, the results on complete pairs, errors and paired uncertainty.
Prediction accuracy on validation games is a separate metric.

## Reproduce the first training pass

Run from the repository root with the catalog, Scryfall bulk file,
Python 3.11 or later, NumPy and CPU PyTorch. Freeze the default before
updating embedded weights. The base guide SHA-256 is
`e3c757aad77a58d880a8fb63b16489b55e00d777f575db7e4b802c301e559d9a`.

```sh
D=crates/ironsmith-engine/examples/ai_duel
P=$D/spellbench
W=target/diverse
mkdir -p "$W"
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
cp target/release/examples/ai_duel "$W/frozen"
cp crates/ironsmith-duel-ai/guide-long.bin "$W/base.bin"
PYTHONPATH="$D" python3 -B -c 'from study_checkpoint import reconstruct, Path, json; print(json.dumps(reconstruct(Path("crates/ironsmith-duel-ai"), 115)))' > "$W/ui115.json"
python3 -B "$P/diverse.py" "$W" --restore
python3 -B "$P/diverse.py" "$W" --split validation --seed 250000000 --games 12
python3 -B "$P/diverse.py" "$W"
python3 -B "$D/cantrip/train_diverse.py" "$W" "$W/base.bin" "$W/refit.bin"
```

The collection logs print the pair index, format, accepted games and
returned games. Time limits can affect how many games finish. The
manifest in each output directory binds the pool, pilot and engine to
the game schedule. Reusing a directory with changed inputs fails.

## First pass results

The archived [refitted evaluator](diverse-guide.bin) has SHA-256
`22af5f9864116c415a15a64312daad64f8270c5b24b6172f3c08d295ee354b59`.
Validation used 144 games and 5,324 positions from 24 disjoint lists.

| Training games | Lists | Positions | Validation accuracy | Balanced log loss |
| ---: | ---: | ---: | ---: | ---: |
| Original | | | 61.76% | 0.6118 |
| 476 | 120 | 15,820 | 64.86% | 0.5507 |
| 1,184 | 300 | 39,582 | 65.95% | 0.5334 |
| 1,758 | 448 | 59,424 | 66.34% | 0.5290 |

The two intermediate fits used the first 60 and 150 scheduled pairs.
The complete fit had 424 Pauper games, 280 Standard, 78 Pioneer, 318
Modern, 354 Legacy and 304 Vintage. Eight games returned no valid winner
and 34 were missing when their batches timed out. Every validation game
finished. The retained epochs were 5, 6, 7 and 8 for the position heads
and 3, 6 and 4 for the race heads. On turns one and two, balanced log
loss increased slightly from 0.6454 to 0.6490.

Run the development matches on the frozen build with the archived weights.

```sh
python3 -B "$P/duels.py" "$W/compare" --binary "$W/frozen" \
  --player ironsmith --candidate-value "$P/diverse-guide.bin" \
  --pool "$W/dev.json" --v115 "$W/ui115.json" --first 270000000 \
  --panel --rounds 1 --london --timeout 600 --workers 2 --export "$W/compare.tsv"
```

The [476-game fit](diverse-early.tsv) went 19–17 on the development
panel. The [1,758-game fit](diverse-dev.tsv) went 21–15, or 58.3%.
The later fit recovered the Jeskai Control seat against Lotus Field
and the Loam Pox seat against Dimir Bilbo. All other winners were
unchanged. It won both games of four pairs, split thirteen and lost
one pair. The 95% paired bootstrap interval was 47.2–69.4%.

The frozen full checkpoint was selected for the held-out test. To run
it, use the same command with a new result directory, `test.json`,
`--first 280000000`, `--rounds 2` and a fresh export filename.

The [initial test](diverse-test.tsv) had 46 wins and 46 losses on
complete pairs. Three games timed out, leaving one additional win and
two incomplete pairs. Even three more wins would give 50/96. The
promotion threshold is 58 outright wins from 96 scheduled games.
To retry the three timeouts, repeat the test command with the same
directory and add `--retry-timeouts 1800`. Use a different export
filename to keep the original results.

The [extended results](diverse-retry.tsv) have 48 wins, 47 losses
and one timeout. The candidate won 50% of scheduled games. On 47
complete pairs it swept four, split 39 and lost both games of four.
That gives 47–47 with a paired bootstrap 95% interval of 43.6–56.4%.
The remaining game of UG Elves against Sultai Control exceeded 1,800
seconds. The first game in that pair was a win. This checkpoint does
not qualify for promotion.

## Further training

For a matched ranking loss, add `--matched` to the first training pass.
The 25,710 comparisons each contrast a win with a loss in the same
matchup, seat, starting order and turn. On 4,792 validation comparisons
the ranking fit ordered 67.26% correctly, below the first fit's 68.16%.

Next, collect self-play with a smaller search budget using the first fit.
Save the first checkpoint under the same path used during collection.

```sh
policy="ironsmith:budget=8,probes=4,worlds=2,value=$W/refit.bin"
python3 -B "$P/diverse.py" "$W" --policy "$policy" --split validation \
  --seed 310000000 --games 2 --workers 1 --timeout 150
python3 -B "$P/diverse.py" "$W" --policy "$policy" --split train \
  --seed 320000000 --games 1 --workers 1 --timeout 90
"$W/frozen" card-texts "$W/train.json" > "$W/train-texts.json"
"$W/frozen" card-texts "$W/validation.json" > "$W/val-texts.json"
python3 -B "$D/cantrip/refit_reader.py" "$W" crates/ironsmith-duel-ai/reader.bin \
  "$W/top2.bin" --top-two
python3 -B "$D/cantrip/train_diverse.py" "$W" "$W/base.bin" "$W/mixed.bin" \
  --train 240000000 320000000 --validation 250000000 310000000
python3 -B "$D/cantrip/train_diverse.py" "$W" "$W/base.bin" "$W/td.bin" \
  --train 240000000 320000000 --validation 250000000 310000000 --teacher "$W/mixed.bin"
```

The reader saw 23,358 distinct decision menus in 220 games. The top-two
loss used 1,310 ranking examples after excluding tied preferences. In 2,629 validation menus from 24 games,
170 had at least three alternatives and a unique teacher preference for one of
them over the pilot. Both readers proposed the preferred alternative in
139 cases. The other 58 apparent preferences came from resolving ties by
menu order. The shipped
reader stayed in use.

Training the evaluator on both sources gave 66,324 positions across
1,978 games from all 450 lists. Validation below uses the combined
6,140 positions in 168 games, with 28 games per format. The TD fit uses
the mixed evaluator's next-turn prediction for the same seat, weighted
by 0.2, and the remaining return weighted by 0.8. The final target
for each seat is the actual outcome. All validation labels remain real
outcomes.

| Evaluator | Validation accuracy | Balanced log loss |
| --- | ---: | ---: |
| Frozen | 62.15% | 0.6111 |
| Mixed | 66.55% | 0.5250 |
| TD | 66.61% | 0.5197 |
| TD with mirrors | 66.55% | 0.5171 |

The mixed model had exactly the [same winners](diverse-dev.tsv)
as the first complete fit in all 36 development games.

The mirror pass schedules two games per training deck against itself.
Of 900 scheduled games, 857 returned a usable winner, 10 returned no
usable winner and 33 did not return within their batch timeout. Adding
these games brings the total to 2,835 games and 100,656 positions. The
largest reduction in log loss compared with the frozen evaluator came
on turns 11 and later (0.6262 to 0.4738). On turns one and two the
improvement was smaller (0.6558 to 0.6515).

```sh
python3 -B "$P/diverse.py" "$W" --mirrors --seed 330000000 --games 2 --workers 1 --timeout 25
python3 -B "$D/cantrip/train_diverse.py" "$W" "$W/base.bin" "$W/mirror.bin" \
  --train 240000000 320000000 330000000 --validation 250000000 310000000 \
  --teacher "$W/mixed.bin"
```

## Second test protocol

The confirmation pool adds 48 catalog lists to the original 558. It
excludes every prior list by both ID and mainboard. Each list has 60
cards and uses only cards already supported in the first four pools.
Within each format, sort catalog IDs by SHA-256 of `holdout2/<id>`,
taking new deck names first and filling any remaining slots with other
lists. Pioneer has five names across eight distinct lists. The other
formats each have eight names. The pinned manifest and `--restore`
also reconstruct this pool.

Use the development games to compare new weights. Reserve
`confirm.json` for one selected checkpoint. Set `--first 340000000`,
`--panel --rounds 2 --london --timeout 600` on the same frozen arena,
retrying only timeouts with `--retry-timeouts 1800`. The same 58/96
outright wins are required. Do not combine these results with those
of another checkpoint or an earlier opponent.

The [mirror-trained evaluator](diverse-mirror.bin), SHA-256
`6cadb25aa63968c2647d4a374f2f1e6a2f62ac59090527163bd807dee051936d`,
qualified for the second test after reaching 22 development wins.
On the [development schedule](diverse-mirror-dev.tsv) it won 22 of
36 scheduled games (61.1%). It won five pairs and split 12 for a
22–12 record on completed games. The Mono White Control and Mono
Green Aggro pair timed out. The wins gained relative to the first
fit were Maverick against Eldrazi Aggro and both seats of Classic Elves
against Mono Green Infect. These are selection results.

The [second test](diverse-confirm.tsv) finished **49–47 (51.0%)**.
One timeout completed on retry. The candidate swept three pairs, split
43 and lost two. The paired bootstrap 95% interval was 46.9–55.2%.
It went 10–6 in Modern, 7–9 in Vintage and 8–8 in each of the other
four formats. The result fell nine wins short of promotion.

## Historical comparison

Using the first 1,758-game fit on the first test schedule against the
earlier player with all five build 11 switches off gave
[57 wins and 37 losses](diverse-original.tsv). The two games in the
UG Elves and Sultai Control pair timed out again after 1,800 seconds.
That gives 60.6% of finished games (paired bootstrap 95% interval
54.3–67.0%) and 59.4% of scheduled games. There were 11 sweeps,
35 splits and one pair lost. To reproduce, add
`--opponents ironsmith:attachments=0,strategy=0,proactive=0,responses=0,opening=0`
to the first test and retry commands with a fresh result directory.
This estimates performance against the earlier configuration and
does not measure improvement over the current UI default.

## Decision labels

Using `--decisions` trains on the final move after tactical corrections.
On the first 220 games, validation agreement with the final move rose
from 78.70% to 88.32%. Recall of useful alternative moves fell from
123/150 to 114/150. Weighting departures from the pilot by four
(`--change-weight 4`) gave 115/150. Neither version was promoted.

A new self-play pass increases the per-game search budget from 8
to 24, the ensemble budget from 4 to 8 and the number of sampled worlds
from two to three. It used the mirror-trained evaluation weights.

```sh
python3 -B "$P/diverse.py" "$W" --split train --seed 350000000 --games 2 \
  --workers 1 --policy "ironsmith:budget=24,probes=8,worlds=3,value=$W/mirror.bin" --timeout 140
python3 -B "$D/cantrip/refit_reader.py" "$W" crates/ironsmith-duel-ai/reader.bin \
  "$W/deeprank.bin" --train 320000000 350000000 --top-two
python3 -B "$D/cantrip/train_diverse.py" "$W" "$W/base.bin" "$W/deep.bin" \
  --train 240000000 320000000 330000000 350000000 --validation 250000000 310000000 \
  --teacher "$W/mixed.bin"
```

The larger search produced 397 usable games from 450 scheduled. Three
returned no usable winner and 50 did not finish in time. The combined
training set had 3,232 games, 113,370 positions and 450 decks. The new
guide achieved 66.55% validation accuracy with balanced log loss 0.5153.
Of 64,967 recorded multi-option decisions from the 617 games with move
labels, 4,381 entered the ranking loss. The reader proposed 141/170
unique teacher preferences in its two alternative slots, up from
139/170. Only the two proposals are used in default search.

For the joint test, the same list selection procedure used the prefix
`holdout3/` after excluding all earlier pools. Pioneer had four names
across eight lists, including five Jund Biotech Sacrifice builds.
All other formats have eight different names each. The new guide and
reader were fixed before selecting the lists. The reference still
loads both original embedded models.

```sh
python3 -B "$P/duels.py" "$W/test-deep" --binary "$W/frozen" --player ironsmith \
  --candidate-value "$W/deep.bin" --candidate-reader "$W/deeprank.bin" \
  --pool "$W/third.json" --v115 "$W/ui115.json" --first 360000000 \
  --panel --rounds 2 --london --timeout 600 --workers 3 --export "$W/test-deep.tsv"
```

The [joint test](diverse-deep.tsv) finished **50–46 (52.1%)** after
one successful retry with `--retry-timeouts 1800`. The candidate swept
four pairs, split 42 and lost two. The paired bootstrap 95% interval
was 46.9–57.3%. It scored 9–7 in Modern, Standard and Legacy, 8–8 in
Pioneer and Vintage and 7–9 in Pauper. All 96 games completed.

Use the archived [guide](diverse-deep.bin) and [reader](diverse-reader.bin)
as the two candidate files for an exact checkpoint replay. Training
timeouts may change a fresh fit. All three test panels have different
decks and deals, so their scores cannot establish an improvement from
one fit to the next.
