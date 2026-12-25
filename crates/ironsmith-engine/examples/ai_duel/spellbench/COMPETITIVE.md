# Competitive head-to-head evaluation

## UI default (build 11)

IronSmith won **27 of 48 games (56.25%)** against the original UI policy
on [48 competitive mainboards](default-decks.jsonl). Both pilots used
London mulligans. The panel includes eight lists per format, with up to
four selected for the opening rules and the rest sampled by deck ID hash.
It excludes decks named for Auras, Bogles or Hexproof. Each deal used
two different decks in the same format, with the pilots swapped for the
second game. There were no timeouts or engine errors.

| Format | Wins | Losses |
| --- | ---: | ---: |
| Pauper | 4 | 4 |
| Standard | 4 | 4 |
| Pioneer | 4 | 4 |
| Modern | 4 | 4 |
| Legacy | 6 | 2 |
| Vintage | 5 | 3 |

The [match records](default-matches.tsv) show five sweeps, 17 splits and
two pairs lost. The paired 95% bootstrap interval is 45.8–66.7%.
This was the best observed multi-format panel during development.
It does not establish a 60% win rate. The browser exposes only IronSmith.
The arena can still disable the new rules to reproduce the original policy.

## Reproduce

Run from the repository root with the local Scryfall bulk file and Python
3.11 or newer. The printed SHA-256 of the compiler inputs should be
`81c9a8346f0bb2d8bede6f3ede1e0a685bdb137b813a3719f62c96f2d2fa19c6`.

```sh
AI="$PWD/crates/ironsmith-engine/examples/ai_duel"
LAB="$AI/spellbench"
RUN=$(mktemp -d)
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
PYTHONPATH="$AI" python3 -B -c 'from study_checkpoint import reconstruct, Path, json; print(json.dumps(reconstruct(Path("crates/ironsmith-duel-ai"), 115)))' > "$RUN/v115.json"
PYTHONPATH="$AI" python3 -B - "$LAB/default-decks.jsonl" cards.json "$RUN/panel.json" <<'PY'
import hashlib
import json
from pathlib import Path
import sys

from catalog_decks import source

decks = [json.loads(line) for line in Path(sys.argv[1]).read_text().splitlines()]
names = {name for deck in decks for name in deck["main"]}
cards = {}
with open(sys.argv[2]) as src:
    for line in src:
        if line.lstrip().startswith("{"):
            card = json.loads(line.strip().rstrip(","))
            if card["name"] in names:
                cards[card["name"]] = source(card)
assert cards.keys() == names, names - cards.keys()
print(hashlib.sha256(json.dumps(cards, sort_keys=True).encode()).hexdigest())
Path(sys.argv[3]).write_text(json.dumps(dict(decks=decks, cards=cards)))
PY
compare_decks() {
  python3 -B "$LAB/duels.py" "$RUN/results" --binary target/release/examples/ai_duel \
    --player ironsmith \
    --opponents ironsmith:attachments=0,strategy=0,proactive=0,responses=0,opening=0 \
    --pool "$RUN/panel.json" --v115 "$RUN/v115.json" --first 1168420000 \
    --rounds 1 --panel --london --timeout 600 --workers 2 --export "$RUN/results.tsv" "$@"
}
compare_decks
python3 -B "$LAB/duels.py" "$LAB/default-matches.tsv"
```

## First tactical comparison

The first tactical candidate won **51 of 92 games (55.4%)** against
the original UI policy. Excluding the Simic Terror versus Auras pair
leaves 49 wins in 90 games (54.4%). The 60% goal remains open.

The candidate uses the shipped weights. It classifies targeted spells
from compiled effects, holds removal that would only hurt friendly
permanents, and consults Forge on unused priority windows. The comparison
turns off these changes and the [Aura adjustment](CREATURES.md).

| Format | Decks | Wins | Losses | Incomplete pairs |
| --- | ---: | ---: | ---: | ---: |
| Pauper | 16 | 9 | 7 | 0 |
| Standard | 16 | 9 | 7 | 0 |
| Pioneer | 14 | 8 | 6 | 0 |
| Modern | 16 | 9 | 7 | 0 |
| Legacy | 16 | 6 | 8 | 1 |
| Vintage | 16 | 10 | 6 | 0 |

[Deck lists](competitive-decks.jsonl) come from the catalog. The panel
builder used salt `dec23` and excluded the previous lethal panel by
list ID and exact mainboard. Each format has distinct archetype names.
The arena shuffled within format, then swapped controllers on each deal,
keeping deck order, seed and starter fixed. The tests use 60-card
mainboards without sideboards or mulligans. The optional `--london` flag
runs both network players' opening policies in new comparisons.

In the [match records](competitive-matches.tsv), the two digits are the
winners by seat. The candidate swept six pairs (`01`), split 39 and lost
one (`10`). The second Hogaak versus Aluren game timed out even after
a 1,800-second retry. Both games of that pair are excluded. Counting the
unfinished game as a loss and keeping the first win gives 52/94 (55.3%).
The 95% bootstrap interval resampling complete pairs is 50.0–60.9%.
The two-sided sign test gives p = 0.125.

## Development history

The [iteration log](iterations.tsv) records the subsequent completed panels.
Each row is one paired deal. A zero or one identifies the winning seat, T
marks a timeout and E an engine error. Both games of an incomplete pair
are excluded from the table. These were different builds and different
deals. The same archetype and sometimes the same list appeared in several
panels. The results cannot be pooled as a win rate for one policy.

| Build | Change under test | Wins | Losses | Incomplete pairs |
| --- | --- | ---: | ---: | ---: |
| 3 | Tempo choices | 29 | 33 | 1 |
| 4 | Revised tempo choices | 33 | 35 | 2 |
| 9 | Retain activation search with a friendly trigger | 25 | 23 | 0 |
| 10 | Deck-specific opening hands | 24 | 20 | 0 |
| 11 | Reserve temporary boosts for combat | 27 | 21 | 0 |
| 13 | Ability targets and payment retries | 24 | 22 | 1 |
| 14 | Flexible Tron keeps and protection timing | 19 | 15 | 1 |
| 15 | Empty-board attacks and untap timing | 22 | 24 | 1 |
| 16 | Fetch timing and one-land openings | 16 | 18 | 1 |
| 17 | Recheck the complete blocking plan | 18 | 16 | 1 |
| 18 | Pump targets and timing after blocks | 17 | 19 | 0 |

Builds 9–18 used London mulligans. Half the scheduled deals for build 15
were mirrors. Short exploratory runs of builds 5–8 and 12 were stopped
before completing their schedules and are omitted. Historical binaries
are not included. Use the results to track the experiments, since the
same command-line options can have different behavior across revisions.


## Replay alignment experiment (build 19)

The later replay experiment finished **18–18**. Its search receives the
same hand activations, eligible battlefield cost choices and ordered
blocker menus as the live policy. It can compare a spell or activation
together with the first card selected to pay for it. These later changes were excluded from build 11.

The [24 mainboards](replay-decks.jsonl) include one list per format
selected for frequent costs or abilities from hand, plus three sampled
by a hash of the catalog ID after grouping similar archetype names.
The sample excludes decks named for Auras, Bogles or Hexproof.
Each format had two mirror deals and one cross-deck deal. Both pilots used
London mulligans. The candidate swept Golgari Hogaak against
Drunkenmastercontrol, lost both games of Reanimator against Burn, and
split the other 16 deals. All [36 games](replay-matches.tsv) completed.
The paired 95% bootstrap interval is 41.7–58.3%.

Audit this historical score with
`python3 -B "$LAB/duels.py" "$LAB/replay-matches.tsv"`.
