# IronSmith

**IronSmith** plays the opponent in local duels. Start a game from
**Lobby → Play vs AI**, choose **IronSmith** in a seat's control menu,
or call `enableDuelAi(seat)`. The offline arena uses `ironsmith` for this
policy and [Basilisk](ENSEMBLE.md) as the comparison opponent.

## Decision order

1. At the first attacker decision, use [Ace's attack calculation](../cantrip/ace.rs)
   to check whether combined power could be lethal before blocks. If so,
   propose the entire attack. The engine resolves blocks, damage and responses.
2. At priority, also consider damage and life loss from spells and activated
   abilities, sacrifice costs with a damage or drain trigger in play, and
   combat tricks after blocks. These candidates come from compiled abilities
   and legal payments. No card names or deck identities select a strategy.
3. [Simulate](../cantrip/lethal.rs) each proposed finish from the current
   checkpoint, sampling unknown hands and libraries from the decklists and
   the acting player's knowledge. Require a win this turn with the same
   continuation twice. Replay each step only while the actor, source,
   choices, pilot answer and position fingerprint still match. Discard the
   remaining plan if any of them change.
4. Otherwise use [Ensemble](../cantrip/basilisk/mod.rs), including the
   80/20 blend of Basilisk 4 and 3 logits. For choices the networks cannot
   score, [Ace](README.md) can challenge the v115 pilot by comparing moves
   on the same sampled deals. Private searches and mana payment keep the
   regular engine path.

With Susurian Voidborn, Carrion Feeder and five expendable creatures,
sacrifice the five first. The Voidborn then sees its own death for the
sixth drain. With four expendable creatures the same line falls one short.
The [WebAssembly test](../../../../../web/ui/tests/duel-ai.wasm.test.mjs)
checks the number of activations and the actual game outcome before
combat. It also checks Viscera Seer and Goblin Bombardment.

Other hidden cards or a different defense can still defeat a simulated
win. The search tries up to two starting actions per priority window,
follows a bounded line within a phase and allows up to 48 finish probes
per game. It can miss other attacks, alternative sacrifice orders and
multi-phase combos. The ordinary search uses the existing 32-probe
Ensemble and 144-probe Ace thresholds on a shared counter. Native
`finishes` reports attempts, simulated lines and selected plans for
each seat. A selected plan can agree with the incumbent or be interrupted.

## Paired benchmarks

These are local IronSmith results against the original Ensemble.
Both players see the same decklists. Each pair uses the same seed,
ordered decks, opening deal and starting player, with controllers swapped.
A sweep means winning both seats. The two-sided exact sign test counts
deals won or lost on points. The 95% interval resamples whole deals 4,000
times with Python seed 29. Draws earn half a point. If a game fails,
both games of that deal are excluded. These results measure the whole
policy, including the fallback change. They do not isolate the effect of
the lethal search or measure a Spellbench ladder ranking.

| Sample | Wins–losses | Score | Paired 95% interval | Swept / split / lost | Two-sided p |
| --- | ---: | ---: | ---: | ---: | ---: |
| Eight Pauper decks, 1 round | 69–59 | 53.9% | 48.4–59.4% | 9 / 51 / 4 | 0.267 |
| Eight Pauper decks, 4 rounds | 267–245 | 52.1% | 49.8–54.3% | 22 / 223 / 11 | 0.080 |
| [Eight Pauper decks, 10 rounds](lethal-pauper.tsv) | 665–609 | 52.2% | 50.7–53.7% | 61 / 543 / 33 | 0.0051 |
| [Six formats, 2 rounds](lethal-panel.tsv) | 157–103 | 60.4% | 56.2–64.6% | 32 / 93 / 5 | 0.0000074 |

Each Pauper round includes all 64 ordered matchups, including mirrors.
The first two runs finished with no exclusions. Their individual records
were lost when the machine restarted. Their scores above are from the
completed runner summaries. The restart interrupted the remaining two
runs. Both were restarted from the beginning with their original seeds
and input checksums. No partial runs are counted twice.

The first two Pauper samples had 46 sweeps in 320 deals, 31 in favor
of the hybrid. Those frequencies suggested about 81% power for 640
independent deals, using a two-sided threshold of 0.05 / 3 for three
Pauper comparisons. The final ten rounds were sized and frozen before
scoring. The six-format schedule was fixed separately and uses a 0.05
threshold. For either result, also require the lower end of the paired
95% interval to exceed 50%.

On the final Pauper schedule the networks scored 96.8% of the
hybrid's live menus that reached the adapter. For the six-format panel
they scored 11.0%. This gave the Ace fallback many more opportunities
in the broader comparison. Coverage varies with the actions taken.

### Exclusions and sensitivity

- Three Pauper deals failed on the second game. The Spy deck tried to
  tap a Saruli Caretaker to pay for another Caretaker, then use the tapped
  one for mana. The engine rejected that plan. The failures were on seeds
  `43126594`, `43126930` and `43127118`. Ensemble self-play completed
  all three seeds. Disabling the new battlefield cost choices in a
  diagnostic build reproduced the same action and payment traces.
- Six-format seed `28412048` failed to resolve a continuous characteristic.
  Seed `28412102` failed on a missing effect metric, including with
  Ensemble on both sides. The runner skips retries on deals with engine
  errors. On other deals it retries only timed-out games, preserving
  the seat and seed. Seed `28412052` exceeded the 1,800-second retry limit.
  Seed `28412204` (UR Aggro vs Devoted Combo) also exceeded the longer limit.
- Counting every excluded deal as two losses still yields 52.0%
  on the last Pauper sample (p = 0.0144) and 58.6% on the six-format
  panel (p = 0.00043). This is a sensitivity check. The table uses
  only complete pairs.

To replay the first payment failure with the native runner after setup,
use the same decks in the same seats.

```bash
echo '[43126594,["basilisk","ironsmith"]]' | "$DUEL" head-to-head "$RUN/pool.json" 7 4 "$RUN/v115.json"
```

In [192 constructed combat positions](../../../../ironsmith-duel-ai/tests/guide_long.rs),
the hybrid and Ace both found 192 lethal attacks. Ensemble and Guide Long
found 183 each. The original 96 boards scored 96 vs 92 and the second
seed scored 96 vs 91. These are vanilla creatures outside the networks'
vocabulary. The metric is declaring enough attackers to force lethal
through ordinary single blocks. These positions are separate from the
full games.

## Fresh-panel checks (December 22)

The six-format panel above was also the panel used to select IronSmith,
so these checks use 126 lists that no earlier manifest or panel used
(24 per format, 6 Pioneer; `panel.py build --exclude`). Each deal is
played twice with controllers swapped (`panel.py run --h2h`). Scores
are the candidate's points per deal with a 95% bootstrap interval.

| Candidate vs opponent | Deals | Score | 95% interval |
| --- | ---: | ---: | ---: |
| IronSmith vs Ensemble | 57 | 60.5% | 54.4–66.7% |
| IronSmith, value heads refit on 519 self-play games, vs IronSmith | 101 | 49.5% | 46.5–52.5% |
| IronSmith, five confirming worlds, vs IronSmith | 26 | 48.1% | 44.2–50.0% |
| IronSmith, keep 3 and score 8 candidates, vs IronSmith | 24 | 50.0% | 50.0–50.0% |

The Ensemble result reproduces the selection panel on unseen lists.
None of the variants changes play measurably. The refit improved held-out
Brier score from 0.187 to 0.175, but almost every deal still split one game
each. Native telemetry (`skips` in head-to-head output) explains why.
Per player and game in IronSmith self-play on the first 29 fresh deals:

- About 98 menus reach IronSmith. The networks score 7. Ace searches
  about 38. About 38 are passes with no candidate, and about 5 are skipped
  as duplicates or over budget. The Ace budget of 144 never binds.
- The search changes about 3.6 of the pilot's moves per game.

Wider or deeper search and a better leaf value can only act on those few
changes. A stronger result needs a better base policy on the menus the
networks cannot read (93% outside Pauper).

Search also dominates time on mana-heavy boards. Legacy Elves against
Trini Tron (panel decks 80 and 82, seed 13000006) takes 30 seconds with
v115 on both sides and 12 to 30 minutes with IronSmith on one side,
mostly in 400 to 800 one- or two-turn rollouts.

## Reproduction

Use the [IronSmith setup](README.md#run-the-ironsmith-comparison) through
creation of `$RUN/pool.json` and `$RUN/v115.json`. For the broader
comparison every deck in [the fixed panel](lethal-decks.jsonl) plays once
per round against a shuffled opponent from the same format. There are
24 decks each in Pauper, Standard, Modern, Legacy and Vintage, plus 14 in
Pioneer. Deck indices in the results are zero-based. Rebuild the panel
from the same local Scryfall data at the repository root.

```bash
PYTHONPATH="$AI" python3 - "$LAB/lethal-decks.jsonl" cards.json "$RUN/panel.json" <<'PY'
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
```

The hash of the 1,021 compiler inputs should be
`16661779a5effcd895c03de66873300e3ccec397504537bc506ed9d6a7fff4bf`.
Run the matches or audit the saved tables from the repository root.

```bash
run_hybrid_match() {
    python3 "$LAB/duels.py" "$RUN/$1" --binary "$DUEL" --player ironsmith \
      --pool "$RUN/$2.json" --v115 "$RUN/v115.json" --first "$3" --rounds "$4" \
      --timeout "$5" --workers 4 "${@:6}"
}
run_hybrid_match first pool 21412000 1 720
run_hybrid_match second pool 36338000 4 720
run_hybrid_match final pool 43126000 10 900
run_hybrid_match six panel 28412000 2 600 --panel
run_hybrid_match six panel 28412000 2 600 --panel --retry-timeouts 1800
python3 "$LAB/duels.py" "$LAB/lethal-pauper.tsv"
python3 "$LAB/duels.py" "$LAB/lethal-panel.tsv"
cargo test --release -p ironsmith-duel-ai --test guide_long -- --include-ignored --nocapture
```

In the TSVs the two digits are the winning seats in order.
`01` means two hybrid wins, `10` means two losses, and `00` or `11`
means a split. `D`, `E` and `T` indicate a draw, an engine error or a timeout.
