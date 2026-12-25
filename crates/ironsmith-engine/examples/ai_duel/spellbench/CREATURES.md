# Creature Aura decisions

The previous IronSmith could put a beneficial Aura on an opposing
creature. The [WebAssembly regression](../../../../../web/ui/tests/duel-ai.wasm.test.mjs)
offers a friendly Grizzly Bears and an opposing Colossal Dreadmaw.
The previous build gave Holy Strength to the Dreadmaw.

The revised policy checks the intended controller before casting a
creature Aura and when choosing its target. It keeps a correctly sided
choice. When switching sides it ranks eligible creatures by twice their
power plus toughness. The engine supplies the legal moves. Mixed target
menus and abilities of Auras already in play keep the old behavior.

## Results

IronSmith won **86 of 128 games (67.2%)** against the previous UI policy.
All games finished with a winner. It swept 22 deals, split 42 and lost
both games on none. The paired 95% bootstrap interval was 61.7–72.7%
(4,000 resamples of whole deals, Python seed 29).

| Creature Aura decks in matchup | Deals | Wins | Losses | Win rate |
| --- | ---: | ---: | ---: | ---: |
| Both | 25 | 42 | 8 | 84.0% |
| One | 30 | 35 | 25 | 58.3% |
| Neither | 9 | 9 | 9 | 50.0% |

The [per-deal table](creature-matches.tsv) lists zero-based deck indices
and winning seats in game order. IronSmith controls seat zero first, then
seat one, so `01` is a sweep. The previous policy is selected with
`ironsmith:attachments=0,strategy=0,proactive=0,responses=0,opening=0`.

## Match design

The native arena compares the UI policy against the same controller with
`attachments=0`. The reader, search budgets, hidden information sampler,
network weights, and engine are shared. Each deal uses the same opening
hands and starting player twice, swapping only the controllers. Seat zero
starts. The arena deals seven without the UI mulligan sequence.

The [eight casual decks](creature-decks.jsonl) cover all five colors.
The first five use creature Auras, the last three do not. The decks were
used during development. The validation seeds were reserved for this test.
Every ordered pair plays once, including mirrors. This field emphasizes
the targeting issue. It cannot estimate a win rate across arbitrary decks
or tournament formats. With no creature Auras the change should have no
effect.

## Reproduce

Run from the repository root with the local Scryfall bulk file and Python
3.11 or newer. The printed SHA-256 of the compiler inputs should be
`73744b8f9427d75f748e28646c3c68f2f9743e6e2aabd9fa6a7723f4ae17f16e`.

```sh
AI="$PWD/crates/ironsmith-engine/examples/ai_duel"
LAB="$AI/spellbench"
RUN=$(mktemp -d)
cargo build --release --locked -p ironsmith-engine --features compiler-bridge --example ai_duel
PYTHONPATH="$AI" python3 -B -c 'from study_checkpoint import reconstruct, Path, json; print(json.dumps(reconstruct(Path("crates/ironsmith-duel-ai"), 115)))' > "$RUN/v115.json"
PYTHONPATH="$AI" python3 -B - "$LAB/creature-decks.jsonl" cards.json "$RUN/panel.json" <<'PY'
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
python3 -B "$LAB/duels.py" "$RUN/results" --binary target/release/examples/ai_duel \
  --player ironsmith:strategy=0,proactive=0,responses=0,opening=0 --opponents ironsmith:attachments=0,strategy=0,proactive=0,responses=0,opening=0 --pool "$RUN/panel.json" \
  --v115 "$RUN/v115.json" --first 89542000 --rounds 1 --workers 5 --export "$RUN/results.tsv"
python3 -B "$LAB/duels.py" "$LAB/creature-matches.tsv"
```
