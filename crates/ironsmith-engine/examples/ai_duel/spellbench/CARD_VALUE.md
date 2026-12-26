# Learning card values for search

The [sixth test](diverse-cards.tsv) produced **50 wins, 43 losses and
three timeouts** against the frozen build 11 UI policy. That is 52.1%
of the scheduled games. Even winning all three timeouts would fall
five wins short of 58. No extended retries were run. The [manual tuning run](MANUAL.md) used this checkpoint as its baseline and superseded it in the UI. The arena retains the frozen build 11 opponent.

| Format | Wins | Losses | Timeouts |
| --- | ---: | ---: | ---: |
| Pauper | 9 | 7 | 0 |
| Standard | 9 | 7 | 0 |
| Pioneer | 8 | 8 | 0 |
| Modern | 10 | 6 | 0 |
| Legacy | 7 | 6 | 3 |
| Vintage | 7 | 9 | 0 |

On 46 complete pairs the candidate swept seven, split 36 and lost
three. Its record was 50–42, or 54.3% with a paired 95% bootstrap
interval of 47.8–60.9%. Karn Forge versus Maverick contributed an
additional loss and a timeout. Aluren versus Artifacts Prison timed
out in both seats. Each format had eight previously unused 60-card
lists. Pioneer had four archetype names, including four Lotus Field
variants. All other formats had eight names each.

## Training

The auxiliary Ace evaluator contributes 35% of the estimate at an
ordinary nonterminal search leaf. Its original table contained 120
card names, including 91 of 1,497 names in the training lists. Separate
weights represent a card in the acting player's hand and a card on
the battlefield. An opponent's permanent has the opposite sign.
Only the size of the opposing hand enters the board features.

The card recorder took one observation per seat per turn from direct
v115 self-play with the competitive opening policy. The trainer
verified the original Rust score within 0.00001 on each observation.
Of 1,800 scheduled training games, 1,762 produced usable data spanning
450 training decks and 57,746 observations. The 237 usable validation
games out of 240 scheduled produced 7,974 observations on 24 other decks.

| Format | Training games | Validation games |
| --- | ---: | ---: |
| Pauper | 422 | 40 |
| Standard | 277 | 40 |
| Pioneer | 77 | 39 |
| Modern | 320 | 38 |
| Legacy | 365 | 40 |
| Vintage | 301 | 40 |

The model fits corrections to the original board and card weights
by regularized logistic regression. The vocabulary and inverse document
frequencies for text unigrams and bigrams come from the training pool.
The learner shares weights across cards with similar printed text,
mana costs and types. Card-specific coefficients allow departures
from that prediction. Text projection over the bulk card catalog
produces a static table covering 31,812 names including all 1,497
training cards. No test game or test deck membership enters this fit.

Each format receives equal total outcome weight, divided equally
between its games and then their observations. Model selection required
lower validation log loss both overall and on matched win/loss pairs
with the same decks, seat, starting order and turn. Among passing fits
the one with lowest matched loss used identity scale 0.65, penalty 25
and no additional contrastive objective.

| Validation measure | Original | Refitted |
| --- | ---: | ---: |
| Balanced log loss | 0.5534 | 0.5066 |
| Balanced winner accuracy | 70.4% | 74.0% |
| Matched log loss | 0.5238 | 0.5068 |
| Matched ranking accuracy | 70.2% | 71.8% |

These validation measures assess the standalone evaluator. The match
test combines the [new card table](diverse-cards.json.gz) with the
third experiment's evaluator and reader. The different deals across
panels prevent direct attribution of changes in win rate.

## Reproduction

Use the [six-format setup](DIVERSE.md) and install SciPy and scikit-learn
in the training environment. Restore the versioned deck assignments
before collecting. Run from the repository root.

```sh
D=crates/ironsmith-engine/examples/ai_duel
P=$D/spellbench
W=target/diverse
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
cp target/release/examples/ai_duel "$W/card-arena"
python3 -B "$P/diverse.py" "$W" --cards --split train --seed 460000000 \
  --rounds 2 --games 4 --workers 2 --policy v115-ui --timeout 60
python3 -B "$P/diverse.py" "$W" --cards --split validation --seed 470000000 \
  --rounds 5 --games 4 --workers 1 --policy v115-ui --timeout 60
python3 -B "$D/cantrip/train_card_value.py" "$W" "$W/cardvalue.json"
```

For a replay independent of training timeouts, use the archived fit.

```sh
gzip -dc "$P/diverse-cards.json.gz" >"$W/archived-cards.json"
python3 -B "$P/duels.py" "$W/replay-cards" --binary "$W/card-arena" \
  --player ironsmith --candidate-value "$P/diverse-deep.bin" \
  --candidate-reader "$P/diverse-reader.bin" --candidate-cardvalue "$W/archived-cards.json" \
  --pool "$W/sixth.json" --v115 "$W/ui115.json" --first 480000000 \
  --panel --rounds 2 --london --timeout 600 --workers 3 --export "$W/replay-cards.tsv"
```

The card table decompresses to SHA-256
`e1d77229c0f58c8b74d0c008ae493c6f60ff86d9b0d7ce0fbfdbd7b4c6fbff3e`.
The native runner SHA-256 was
`870c3a416ed190e9f6dbc8797288942af70b25b8ae4a98ff1b57e969cc930e8a`.
