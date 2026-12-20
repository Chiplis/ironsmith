# Basilisk in IronSmith

**Basilisk** is the default under **Opponent AI**. To select it directly,
use `enableDuelAi(seat, "basilisk")`. The browser
and native duel runner share the same Rust policy. Inference runs locally.
The original Ace selector is still `"ace"`.

## IronSmith benchmark

The revised ensemble played the same 16 deals against each opponent,
with the same seats, decks and starting player. All 64 games finished.
The weights, 80/20 logit blend, probe budget and opponent policies stayed
fixed. Basilisk now considers eligible blockers in attacker order.

| Opponent | First port | Revised | Win rate | Change | Paired 95% interval | Deals won / split / lost |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Guide Long | 19–13 | 19–13 | 59.4% | 0.0 pp | 50.00–68.75% | 3 / 13 / 0 |
| IronSmith Ace | 15–17 | 22–10 | 68.8% | +21.9 pp | 56.25–81.25% | 6 / 10 / 0 |

Against Ace the ensemble kept all 15 previous wins and converted seven
losses across six deals. The largest swing came on seed 8532224, where it
went from losing both seats to winning both with Spy and Affinity. Against
Guide Long, four losses became wins and four wins became losses.

The intervals describe the revised win rates. Resampling the same 16 deals
4,000 times with replacement (Python seed 29), keeping the two versions
together, gives a 95% interval for the **change** of +9.4 to +37.5
percentage points (pp) against Ace and −12.5 to +12.5 against Guide Long.
These were development deals. The gains still need confirmation on fresh
seeds. The experiment measures the combined changes to the observation
and combat decisions.

[Paired outcomes](ensemble-v2.tsv) and [per-game results](ensemble-v2-games.tsv)
include every deal. Both networks scored 6,363 of 6,624 live menus (96.1%)
that reached the adapter. The remaining 261 used v115. The pooled choice
differed from v115 on 2,258 menus. Search changed 37 decisions across
1,429 scored simulations. Counts depend on the paths taken through the game
and on how the controller divides combat into individual decisions.

As in the first run, Basilisk relied entirely on v115 for the Rally seat on
seed 8532228 against both opponents. No games were excluded. The native
benchmark used the desktop checkpoints and cached engine dependencies.
The rebuilt WebAssembly package passed all 11 duel AI browser tests.

## First port, before the observation changes

Basilisk won 19 of 32 games against Guide Long and 15 of 32
against the current Ace with its combat tie-break. The sample does not
establish a reliable advantage over either opponent.

| Opponent | Wins | Losses | Score | Paired 95% interval | Deals swept / split / lost | Two-sided sign test |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Guide Long | 19 | 13 | 59.4% | 46.9–71.9% | 4 / 11 / 1 | 0.375 |
| IronSmith Ace | 15 | 17 | 46.9% | 34.4–59.4% | 2 / 11 / 3 | 1.000 |

All 64 native games finished. The [paired results](ensemble.tsv) use winner
seat digits for the two games in order. A code of `01` means two wins for
the ensemble. A code of `10` means two losses. The interval resamples
whole deals 4,000 times. Only five deals per opponent produced a sweep in
either direction. Deck indices 0 through 7 are Wildfire, Rally, Affinity,
Elves, Spy, Burn, CawGates and Faeries.

[Per-game measurements](ensemble-games.tsv) include the controller seat,
both decks, the game outcome, model coverage, simulations, and elapsed
milliseconds for both seats combined. Of 7,546 live menus reaching the
adapter, both networks scored 7,050 (93.4%) and v115 answered 496. The
pooled top choice differed from v115 2,680 times. Search changed that
choice 55 times across 1,667 scored simulations. In the Rally seat on
seed 8532228, all four menus fell back to v115 against each opponent.
The coverage figures exclude forced moves and decisions outside the hook.

The benchmark used the new AI sources with cached native engine dependencies
and the desktop checkpoint files. The embedded web payloads keep all rows
reachable in this registry. A fresh Cargo release build using those payloads
reproduced outcomes, coverage and search counts on eight benchmark games
(seeds 8532222 and 8532228, both seats against both opponents) and a
separate Burn versus Rally smoke test. Browser tests covered selection,
ordinary play, reset and a supported Pauper opening. An all-Forest opening
started one probe without scoring a continuation and still played a land.
The native series does not measure browser latency or generalization outside
the tested Pauper decks.

## How it plays

[The scorer](../cantrip/basilisk/net.rs) runs both complete policy and value
networks. For each supported choice, [the controller](../cantrip/basilisk/mod.rs)
ranks moves by 80% Basilisk 4 plus 20% Basilisk 3 logits. It takes the
highest-scoring legal move. v115 supplies an answer for unsupported menus,
including private searches and mana payment. IronSmith checks legality,
executes actions, and owns the game state throughout.

Up to 32 times per game the controller can compare the leader with two
alternatives within 3.5 logit units. The first trial looks ahead seven
decision prompts. Later trials use fourteen. The prompt count excludes
forced moves and the replayed prefix. The cutoff waits for a decision by
the original actor for up to twelve additional prompts. Simulated players
use Basilisk 4 on supported prompts. A win or loss overrides the value model.
On an empty stack, the estimate blends 85% Basilisk 4 win probability with
15% of the Ace model trained on Pauper outcomes. Otherwise it uses Basilisk 4.

Each trial compares moves on the same sampled hands and draws. It uses the
decklists supplied to IronSmith and the actor's knowledge. A move needs two
successful trials and must pass the [shared evidence test](../cantrip/race.rs).
A replay mismatch discards that comparison.

## What transfers

The [encoder](../cantrip/basilisk/encode.rs) uses the same observation for
a live decision, a simulated decision and the value estimate at a search
cutoff. The adapter includes these inputs.

- The first turn includes the opening hand in draws. The engine records
  those cards separately. Later turns use the turn history directly.
- Hand identities come from the actor's own hand and explicit public
  reveals. For either library, only exact positions known to the actor get
  nodes and edges. An unordered group never supplies its hidden order.
- Board features use current types, colors, subtypes, power, toughness,
  active keywords and minimum blockers. Public counters, chosen colors,
  activation counts, goad, Undercity progress and visible object links
  have their own fields.
- Cast, activation and effect prompts carry source edges. A pending spell
  can appear before the engine puts its entry on the stack. The priority
  tracker supplies the previous pass.
- Combat decisions carry the current attacker, candidate index, prior
  selections and remaining candidates. Basilisk visits attackers in order,
  then processes each eligible blocker for the current attacker. Once
  assigned, a blocker is unavailable for subsequent attackers. IronSmith
  validates the joint declaration before using it.

The [state serializer](../cantrip/basilisk/canonical.rs) reconstructs
actor-relative JSON from the visible graph and stack metadata. It uses
the pinned registry's subtype IDs and the original SHA-512 feature
mapping. This populates the 96 state columns that the first port always
zeroed. The action digest also distinguishes inclusion from decline.

### How close the inputs are

In a native IronSmith fixture, the first Burn versus Faeries decision
(seed 88778) matches the reference byte for byte across all 11 input
arrays. The state and graph also match after playing Mountain. Combat
tests check the attack and block action and reference arrays against
decisions 7 and 8 from that game. See the
[observation tests](../../../../ironsmith-duel-ai/tests/basilisk_observation.rs).

A separate offline check isolated the state digest. Three kernel games
(Burn versus Faeries 88778, Rally versus Elves 72910 and Wildfire versus
CawGates 41886) yielded 499 decisions. Both seats chose the highest
Basilisk 4 logit. The check used the 344 ordinary priority or combat
decisions with an empty stack and no unsupported context. It cleared the
96 digest values and regenerated them from the remaining **kernel** input
arrays. Every regenerated digest matched. The remaining 155 decisions
were outside this check. It tests serialization in isolation. It cannot
establish how often an independent IronSmith game reaches an equivalent
position.

| Network | Top moves matching with digest zeroed | Top moves matching with digest restored | Largest restored logit error |
| --- | ---: | ---: | ---: |
| Basilisk 3 | 336 / 344 | 344 / 344 | 0.000010 |
| Basilisk 4 | 341 / 344 | 344 / 344 | 0.000023 |

### Remaining differences

The two engines offer different menus, triggers and decision boundaries.
Some mana and stack activity flags, ability indices and combat priority
history are inferred. The projected board cannot describe every continuous
effect, detached source, special cost or hidden choice. The digest stays
neutral when the serializer detects unsupported records, including
attachments, complex effects and multiple ability-use records on one card.
A supported projection can still differ from the reference in ordering,
subtypes, history or spell details. The 192-card registry has one padding
row for unknown visible cards. Choices referencing an unknown card and
face-down battlefields keep the v115 fallback. A Spellbench win rate
against a different opponent cannot predict an IronSmith matchup.

## Verify and reproduce

The two 741,960-byte files match the upstream browser weights byte for
byte. They contain all parameters reachable for the pinned registry. The
desktop archive's additional unused embedding rows are omitted. To rebuild
them, use the [pinned kernel checkout and player ZIP](README.md#optional-native-sparring-lab)
and the repository root as the working directory.

```sh
AI=crates/ironsmith-engine/examples/ai_duel
LAB="$AI/spellbench"
python3 "$LAB/ensemble_assets.py" "$KERNEL" "$ZIP"
cargo test --locked -p ironsmith-duel-ai --test basilisk --test basilisk_observation --test guide_long
python3 "$LAB/test_duels.py"
```

A [reference test](../../../../ironsmith-duel-ai/tests/basilisk.rs) checks
both model hashes and both networks' move scores and values on a real
kernel decision with graph edges. The full comparison used a Burn versus
Faeries game on seed 88778 with Basilisk 4 choosing the maximum logit on
both seats. On the same 236 encoded decisions, both implementations chose
the same highest-scoring move in all 472 model evaluations. Across 2,690
logits and 472 values the largest absolute difference was below 0.000016.
This checks numerical agreement when the inputs are identical.

## Run the paired comparison

Follow the [native setup](README.md#run-the-ironsmith-comparison) to build
`$DUEL` and prepare `$RUN/pool.json` and `$RUN/v115.json`. The command below
repeats 16 deals, chosen so each deck appears four times. Each deal uses
the same seed, decks and starting player for both opponents, with the
controllers swapping seats. Both games must complete to score a pair.

```sh
python3 "$LAB/duels.py" "$RUN/ensemble-v2" --binary "$DUEL" --player basilisk \
  --pool "$RUN/pool.json" --v115 "$RUN/v115.json" --first 8532214 \
  --limit 16 --workers 5 --timeout 900 --export "$RUN/ensemble-v2.tsv"
python3 "$LAB/duels.py" "$RUN/ensemble-v2.tsv"
```

The native JSON field `coverage` records, per seat, the number of live
menus scored by both networks, menus passed to v115, and times the
ensemble's initial move differed from v115. It excludes decisions handled
outside the search hook. The separate `stats` field counts search attempts,
successful simulations and moves changed by search.
