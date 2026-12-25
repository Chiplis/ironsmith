# What cards does the opponent keep?

The [seventh test](diverse-retention.tsv) ended with 48 wins, 47 losses
and one timeout against the frozen build 11 player. The 50% win rate on
96 scheduled games misses the promotion threshold of 58 wins. No
extended retry could change that decision. The UI keeps its single
IronSmith player.

| Format | Wins | Losses | Timeouts |
| --- | ---: | ---: | ---: |
| Pauper | 8 | 8 | 0 |
| Standard | 7 | 8 | 1 |
| Pioneer | 8 | 8 | 0 |
| Modern | 9 | 7 | 0 |
| Legacy | 8 | 8 | 0 |
| Vintage | 8 | 8 | 0 |

The candidate swept three complete pairs, split 41 and lost three.
The paired bootstrap 95% interval was 44.7–55.3%. It won the first game
of Boros Tokens versus Mono Green Aggro before the second timed out.

All 48 lists were new to this experiment, with eight different names
per format. The previous single-face selection had only one unused
Pioneer list available. The catalog names Pathway lands by their front
face. The updated selection links both land faces using the existing
modal land support. It checks both faces with the compiler and leaves
the printed deck counts intact. All 567 face definitions in the test
pool compiled. The pinned pool can be restored from the catalog using
the [six-format instructions](DIVERSE.md).

## Sampling model

The [retention model](diverse-retention.json) rates each possible
opponent card by its printed features, mana requirements, public hand
size, battlefield and turn. The existing sampler draws without
replacement from the open decklist after accounting for visible cards.
The hypothetical library is shuffled after choosing the hand. Cards
that the viewer knows stay pinned. Real hidden identities supply
training labels only. The candidate also uses the [sixth test's
card evaluator](CARD_VALUE.md), guide and reader. The opponent retains
the original uniform sampler and embedded weights.

Training covered 25,519 nonempty hands from 877 usable games out of
900 scheduled on 448 decks. The collector excludes revealed hands,
known library positions and inconsistent pool counts. For each hand,
remove a random prefix of the observed copies, then predict the next
copy using the remaining hand proportions as the target. The loss
gives equal weight to each format and each game within a format.

Validation used 4,357 hands from 142 usable games of 144 on 24 separate
decks. A subset recurrence sums the probabilities of all possible draw
orders of each physical hand. The selected penalty was 0.1 with unit
scale. Balanced mean log probability improved from −9.261 to −8.891
nats per hand. All six formats improved. This is a model selection
metric, and the match test showed no corresponding net gain on complete
pairs.

## Separate development check

The [contextual blend](diverse-blend.json) varies how much search
trusts position, race and card predictions using continuous features
for turn, life totals, available lands, hand sizes and combat pressure.
It learns from both rotations of the card training data. Each
rotation's training predictions use card coefficients fitted to the
other rotation. The base guide comes from the third test. The chosen
model improved matched validation log loss from 0.4810 to 0.4750.

On 36 development games at seed 490000000, the [fixed blend](diverse-cards-dev.tsv)
and [learned blend](diverse-blend-dev.tsv) both scored 18–18 against
the frozen opponent. Two wins gained and two lost canceled out. Both
runs used the same runner, deals and other settings. The seventh test
kept the fixed blend.

## Reproduction

Use the deck pools and original pilot from [DIVERSE.md](DIVERSE.md)
and the archived card table from [CARD_VALUE.md](CARD_VALUE.md).
The blend trainer additionally needs the two rotations of recorded
card games and their original collection executable.

```sh
D=crates/ironsmith-engine/examples/ai_duel
P=$D/spellbench
W=target/diverse
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
cp target/release/examples/ai_duel "$W/hand-arena"
cp "$P/diverse-deep.bin" "$W/deep.bin"
gzip -dc "$P/diverse-cards.json.gz" > "$W/cardvalue.json"
python3 -B "$D/cantrip/train_blend.py" "$W" "$W/blend.json"
python3 -B "$P/diverse.py" "$W" --hands --policy v115-ui --seed 500000000 \
  --games 4 --rounds 1 --workers 2 --timeout 60
python3 -B "$P/diverse.py" "$W" --hands --policy v115-ui --seed 510000000 \
  --split validation --games 4 --rounds 3 --workers 1 --timeout 60
python3 -B "$D/cantrip/train_retention.py" "$W" "$W/retention.json"
python3 -B "$P/duels.py" "$W/replay-retention" --binary "$W/hand-arena" \
  --player ironsmith --candidate-value "$P/diverse-deep.bin" \
  --candidate-reader "$P/diverse-reader.bin" --candidate-cardvalue "$W/cardvalue.json" \
  --candidate-retention "$P/diverse-retention.json" --pool "$W/seventh.json" \
  --v115 "$W/ui115.json" --first 520000000 --panel --rounds 2 --london \
  --timeout 600 --workers 3 --export "$W/replay-retention.tsv"
```

For the two development runs use separate output directories, the dev
pool, one round and seed 490000000. Omit the retention argument for
both. Only the learned variant takes
`--candidate-blend "$P/diverse-blend.json"`.

The hand runner SHA-256 was
`3d2ebfedb0aec7bc06ed7e615f916de2a903a5e61adc116cf2b3f0a42789e2c9`.
The development runner SHA-256 was
`1392683279045e8185fe99f6d6506a9d98f6f8c9b1eacec48d9a3ed73e16c227`.
