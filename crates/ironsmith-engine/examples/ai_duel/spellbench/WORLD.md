# Evaluating sampled hands and learning the first mulligan

The [fifth test](diverse-world.tsv) finished with **47 wins, 44 losses
and five timeouts** against the frozen build 11 UI policy. That is
49.0% of 96 scheduled games. Even winning every timeout would leave
the candidate six wins short of the 58 needed, so there were no
extended retries. The UI remains unchanged.

| Format | Wins | Losses | Timeouts |
| --- | ---: | ---: | ---: |
| Pauper | 10 | 6 | 0 |
| Standard | 8 | 8 | 0 |
| Pioneer | 8 | 6 | 2 |
| Modern | 7 | 8 | 1 |
| Legacy | 6 | 8 | 2 |
| Vintage | 8 | 8 | 0 |

On 45 complete pairs the candidate swept three, split 41 and lost one,
for 47–43 or 52.2% with a paired 95% bootstrap interval of 47.8–56.7%.
One additional loss came from an incomplete pair. The 48 mainboards
were distinct from all earlier splits. Pioneer supplied five archetype
names across eight lists. Each other format had eight names. This panel
tests a combination of changes and cannot isolate their contributions.

## Opening decisions

For the same deal and seat, compare keeping seven to taking a London
mulligan. Both players use the direct pilot for speed. The opponent
keeps its usual opening policy. The player can mulligan again and
bottom cards as usual. Each matchup has four deals covering both decks
on play and draw. Reject unmatched hands, inconsistent interventions
and changes in the opponent's mulligan count. Ignore incomplete pairs.

Across six formats, 875 of 900 training pairs were usable, representing
440 of 450 training decks. Changing the default opening choice would
have rescued 112 losses and cost 137 wins. Ridge regression estimates
the redraw improvement from the first hand and the existing opening
recommendations with equal total weight per format. The other hand and
the replacement cards are unavailable to the predictor.

On 238 of 240 usable validation pairs across 24 decks, the default
choice saved 49 wins and missed 33. The selected model used a penalty
of 1250 and a margin of 0.1, switching three decisions for one gain
and no losses. Selection used these results, so this is an optimistic
estimate. The [archived head](diverse-london.json) extends the unchanged
UI pilot.

## Search evaluation

The [evaluator](diverse-world.bin) starts from the third test's seven
networks. The first linear layer absorbs 34 redundant battlefield
differences into their source columns. In their place each network
gets the other seat's hand features except for the excess land bit.
The two observations must come from the same game and turn. At inference
the evaluator runs only in simulated positions after hidden cards are
resampled. It averages the actor's predicted win probability with one
minus the simulated opponent's prediction. The ISWORLD1 header selects
this layout. The original ISGUIDE1 layout retains single-seat scoring.

Training used 56,685 paired positions from 3,232 games on 450 decks.
On 3,070 validation positions in 168 games, using both recorded seats
for both models, balanced log loss fell from 0.5116 to 0.5080 while
classification accuracy fell from 67.0% to 66.7%. This comparison uses
recorded hands. Live search must estimate the missing cards.

## Reproduction

Use the [six-format setup](DIVERSE.md), saved training batches and
the pinned pools restored with diverse.py. Run from the repository
root. Copy the runner to a new working directory before collection.
Each collection manifest checks the binary, pilot, decks and schedule.

```sh
D=crates/ironsmith-engine/examples/ai_duel
P=$D/spellbench
W=target/diverse
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
cp target/release/examples/ai_duel "$W/london-arena"
python3 -B "$P/london_trials.py" "$W" --collect train --workers 2
python3 -B "$P/london_trials.py" "$W" --collect validation --workers 1
python3 -B "$P/london_trials.py" "$W" --fit "$W/london.json"
python3 -B "$D/cantrip/train_world_value.py" "$W" "$P/diverse-deep.bin" "$W/world.bin"
```

To replay the archived weights independently of collection timeouts,
combine the opening head with the original pilot and use the saved
reader and evaluator.

```sh
python3 - "$P" "$W" <<'PY'
import json, sys
from pathlib import Path
p, w = map(Path, sys.argv[1:])
pilot = json.loads((w/'ui115.json').read_bytes())
pilot['london_trial'] = json.loads((p/'diverse-london.json').read_bytes())
(w/'archived-london.json').write_text(json.dumps(pilot, separators=(',', ':')))
PY
python3 -B "$P/duels.py" "$W/replay-world" --binary target/release/examples/ai_duel \
  --player ironsmith --candidate-pilot "$W/archived-london.json" \
  --candidate-value "$P/diverse-world.bin" --candidate-reader "$P/diverse-reader.bin" \
  --pool "$W/fifth.json" --v115 "$W/ui115.json" --first 450000000 \
  --panel --rounds 2 --london --timeout 600 --workers 3 --export "$W/replay-world.tsv"
```

The test runner SHA-256 was
`872409ea7b682b21181651630794c34be72604087a2e37f77488eec31578ac31`.
The combined candidate pilot SHA-256 was
`0c5f92d0796684aaf473f61f94bbceafa08107fe6a335617ebc1f46b20b5c938`.
