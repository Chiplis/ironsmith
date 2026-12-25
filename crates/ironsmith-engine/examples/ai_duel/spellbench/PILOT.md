# Direct pilot training

The [first three experiments](DIVERSE.md) refitted the evaluator and
the move reader. They reached 48, 49 and 50 wins on separate 96-game
tests. The promotion target stays at 58 outright wins against build 11
with the frozen UI pilot, evaluator, reader, search settings and London
mulligans. The browser continues to expose one IronSmith player.

## Fourth test result

The [fourth panel](diverse-pilot.tsv) produced 42 wins, 49 losses and
five timeouts. The candidate won 43.75% of scheduled games. On complete
pairs, it swept one, split 37 and lost six. That gives 39–49 with a
paired bootstrap 95% interval of 38.6–50.0%. The three games completed
in incomplete pairs were all wins. No extended retries were run because
even 47/96 would miss the threshold. Keep the current UI default.

| Format | Wins | Losses | Timeouts |
| --- | ---: | ---: | ---: |
| Pauper | 7 | 9 | 0 |
| Standard | 8 | 8 | 0 |
| Pioneer | 6 | 8 | 2 |
| Modern | 7 | 8 | 1 |
| Legacy | 7 | 7 | 2 |
| Vintage | 7 | 9 | 0 |

The fourth panel changed the decks and deals as well as the pilot.
The difference from the third panel cannot isolate the effect of
retraining the pilot. A controlled comparison would evaluate both
candidates on the same deals with the same rules build.

## Can the reader improve on a decision search left unchanged?

Across 617 training games, search scored 26,440 alternatives to the
pilot in 14,023 menus. Each comparison uses one hidden-world sample
shared by both moves. The first reader regresses the difference in
search scores. The second weights pairwise ranking loss by the
magnitude of that difference. Each menu gets equal total weight
before applying these losses. Only scored alternatives enter training.

Early stopping used 24 games at seed 310000000. Another 24 games at
370000000 on the same validation lists used more search. Among 624
menus where search kept the original move, the regression model
suggested 64 changes at a 50% confidence threshold. Ten raised the
first-world estimate and 21 lowered it. The ranking model suggested
26 changes, with three higher and four lower estimates. The other
changes tied. These are estimates from a single sampled world.
Neither model earned a direct override.

Run from the repository root with the paths, saved game batches and
text features in the [previous study](DIVERSE.md).

```sh
D=crates/ironsmith-engine/examples/ai_duel
P=$D/spellbench
W=target/diverse
reader=crates/ironsmith-duel-ai/reader.bin
python3 -B "$P/diverse.py" "$W" --split validation --seed 370000000 --games 2 \
  --workers 1 --policy "ironsmith:budget=24,probes=8,worlds=3,value=$W/mirror.bin" --timeout 240
python3 -B "$D/cantrip/train_advantage_reader.py" "$W" "$reader" "$W/adv.bin"
python3 -B "$D/cantrip/train_advantage_reader.py" "$W" "$reader" "$W/regret.bin" --rank
for file in adv regret; do
  python3 -B "$D/cantrip/train_advantage_reader.py" "$W" "$reader" "$W/$file.bin" \
    --check --validation 370000000
done
```

## Intervention data

The next experiment refits the direct pilot used to suggest moves and
simulate each side of the game. Training starts from the UI's original
v115 weights. Both players use the direct pilot for data collection.
For each deal, play once with no intervention. Then vary one recorded
decision in each continuation and play to the end. Select the first and
one randomly chosen later occurrence within each decision family,
independently of the baseline result. The first collection covers land
plays, other priority decisions and attacks. The second covers the
ordinary prompts such as selecting targets and answering optional effects.

Reject a mismatched deal, changed decision prefix or altered public
history. Give winner changes the strongest signal. For unchanged
winners, use the difference in public material over the following two
turns as a weaker label. Multiple continuations of a single deal are
correlated. Counts of reversals are diagnostics only.

```sh
python3 -B "$P/pilot_trials.py" "$W" --split train --seed 380000000
python3 -B "$P/pilot_trials.py" "$W" --split validation --seed 390000000 --rounds 3
python3 -B "$P/pilot_trials.py" "$W" --prompts --split train --seed 400000000
python3 -B "$P/pilot_trials.py" "$W" --prompts --split validation --seed 410000000 --rounds 3
python3 -B "$D/train_diverse_pilot.py" "$W" "$W/pilot.json" --prompts
```

The same 24 validation lists play three rounds each in each collection,
six deals per format. Of 160 strategic changes, one rescued a loss and
six lost a win. Of 221 ordinary prompt changes, 11 rescued a loss and
nine lost a win. The selection procedure allows epoch zero in both fits.

## Pilot comparison

The arena accepts a second direct pilot for the trial controller only.
Both players use the same rules executable. Each controller uses its
own direct pilot for both sides of its private search simulations.
The arena build here incorporates unrelated rules-engine changes in
the working tree since the earlier frozen executable. The control
weights remain the same. In a parity check on the first development
deal, passing the same weights to both sides reproduced every field
except wall time and the swapped controller names.

Training retained 222 strategic deals from 444 lists and 221 prompt
deals from 442 lists. There were 510 priority changes and 402 attack
changes. Fifteen changes rescued a loss and 20 lost a win. The 1,273
prompt changes rescued 37 losses and lost 39 wins. Each continuation
starts from the unchanged reference deal. The two training schedules
are separate, so these numbers cannot be added to a head-to-head score.

The strategic fit selected epoch 12. On validation, board log loss went
from 0.4084 to 0.4065, attack ranking loss from 0.3761 to 0.3474 and
priority ranking loss from 0.8443 to 0.8523. Prompt ranking loss favored
the unchanged head. With that head and the third study's guide and
reader, the new strategic fit [won 20 games and lost 14](diverse-pilot-dev.tsv)
on the development schedule. One pair timed out.

As a separate experiment, selecting prompt weights by the number of
correct terminal reversals before ranking loss chose epoch 72. It ranked
11 of the 20 decisive validation cases correctly, up from nine. Overall
prompt ranking loss rose from 0.6950 to 0.7569. This selection rule was
adopted after inspecting the validation curve. The fourth panel provides
the independent test.

The fourth panel excludes all six previous pools by list ID and
mainboard. Within each format sort the remaining local catalog by
SHA-256 of `fourth/<id>`. Keep 60-card lists using supported single-face
layouts, rejecting cards that fail the native encoder. Take eight
distinct names per format. The pinned IDs in [the manifest](diverse-lists.jsonl)
reproduce this selection with `diverse.py --restore`. The test uses two
rounds of 24 paired deals, with no changes to the control settings.

```sh
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
cp target/release/examples/ai_duel "$W/arena"
python3 -B "$D/train_diverse_pilot.py" "$W" "$W/terminal.json" --terminal-first
# For an exact checkpoint replay use the archived fit instead.
gzip -dc "$P/diverse-pilot.json.gz" > "$W/archived.json"
python3 -B "$P/duels.py" "$W/compare-pilot" --binary "$W/arena" \
  --player ironsmith --candidate-pilot "$W/archived.json" \
  --candidate-value "$P/diverse-deep.bin" --candidate-reader "$P/diverse-reader.bin" \
  --pool "$W/fourth.json" --v115 "$W/ui115.json" --first 420000000 \
  --panel --rounds 2 --london --timeout 600 --workers 3 --export "$W/compare-pilot.tsv"
```

The [candidate pilot](diverse-pilot.json.gz) decompresses to SHA-256
`a32077ace8fd048cfbad6eac22a208fab5594877d452236b079f39341675de4e`.
The control pilot's SHA-256 is
`599be67d04562d1b75940af737db7c6213d61d8744dc8c1d23fec598064d928f`.
The arena executable had SHA-256
`903a16e698d871e446566d3560e3744c567f451b2688e7708840fed61e415d19`.
