# Which v115 decisions survive a change in hidden cards?

The [next experiment](JEPA-adaptive.md) extends unfinished simulations
and conditions target choices on the requesting spell or ability.

[The first intervention study](JEPA-v115.md) measured one alternative
per decision on the original shuffle. Here the engine holds the player's
observation fixed, samples unseen cards and plays both moves to the end
on each sample. All subsequent decisions belong to native v115.

## Benchmark result

**Keep v115 as the default.** The general player failed to gain ground
in five formats. Two narrow targeting changes carried over to some new
deals. Their small samples warrant further tests before deployment.

| Policy against v115 | W–L | Score | Changes | Rescued | Lost | Same winner after change |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Direct paired model | 55–63 | 46.6% | 91 | 4 | 8 | 79 |
| Paired model with simulation checks | 59–59 | 50.0% | 2 | 0 | 0 | 2 |

All 59 matchups completed for both policies. The direct policy's 95%
bootstrap interval by matchup was 41.5% to 50.8%. Three of the eight
lost games came from casting Fireblast when v115 passed. The checked
player split every matchup. Its two interventions left the winner
unchanged, so the result provides no evidence of an advantage.

**Simulation coverage was the limiting factor.** Of 156 proposals,
105 had no complete sampled pair, 22 had one and only 29 had at least
two. For the 12 direct overrides that changed a winner, 11 had no
complete pair and one had a single pair. The simulation check therefore
discarded every decisive override for lack of evidence. It did not
distinguish the four wins from the eight losses.

Across all proposals, 103 sampled pairs finished, 224 exceeded the
horizon and one failed. Separately, 277 sampling attempts were rejected
before play. The next experiment should give the most promising
decisions a longer horizon and make the spell or ability being targeted
explicit in the features. The current model compares options using their
descriptors, board statistics and neural predictions, without a dedicated
feature linking a target request to the preceding casting decision.

## Two targeting decisions worth investigating

The first sample identified three training decisions with at least two
net points gained. Each received 32 more sampled worlds using a separate
random stream. Both choices could play through the decision turn plus 16
more turns. The results below use only complete pairs. These statistics
apply to one fixed board per row.

| Seed and turn | Teacher choice | Alternative | Teacher wins | Alternative wins | Rescued / lost / unchanged |
| --- | --- | --- | ---: | ---: | ---: |
| 131001414, turn 20 | Tablet of Discovery | Stormchaser's Talent | 3/32 | 20/32 | 18 / 1 / 13 |
| 131008888, turn 8 | No target | Scion of Draco | 2/27 | 18/27 | 16 / 0 / 11 |
| 131008787, turn 14 | Three Steps Ahead | Abandon Attachments | 1/32 | 2/32 | 1 / 0 / 31 |

Five paired continuations in the Scion case exceeded the horizon.
Three further sampling attempts were rejected before the 32 worlds
were obtained. The extra follow-ups were excluded from training.

**Boomerang Basics.** The UR Aggro player had two copies of Stormchaser’s
Talent and was facing two copies of Tablet of Discovery. The spell draws a
card when it returns a permanent its caster controls. Returning a Talent
also allows the player to cast it again for another Otter. The alternative
used the last legal Talent in the menu, matching the original winning
change. No experiment isolated the contribution of the extra draw or
the token.

**Fury.** The player cast Fury, then v115 selected Done at the first
target prompt. The alternative selected the opposing Scion of Draco.
The original turn-ten observation still shows Scion on the battlefield
in the reference line and in the graveyard in the alternative line.
The first line lost on turn 13. The second won on turn 18.

### Transfer to new games

I turned the two findings into [narrow targeting rules](jepa_boomerang.py)
and tested each at its first eligible prompt in a new native v115 game.
For each match, the runner changed that single choice and replayed both
seats under v115. These are exploratory rules inferred from the simulations.
The general paired model did not supply the rules.

For Boomerang Basics, the previous prompt must be the same player's
decision to cast the spell. The trigger requires the teacher to target
an opposing Tablet and one of the player's own Talents to be legal.
The first 144 games produced eight opportunities. A further 288 games
used separate seeds. The 432 deals include 72 on the original lists
and 360 across five other Pioneer deck pairs, with repeated lists.
The game engine switches deck order on odd seeds. An initial redundant
swap in the test harness was corrected. Only correctly assigned records
are included, with all 432 seeds checked for uniqueness.

Across 28 opportunities the change rescued three games and cost none.
Two rescues came on the other lists. The remaining 404 deals never
presented the choice. At these exact prompts, the general model never
selected a Talent. It scored the change negatively on all three rescues.
The three wins are too few to infer a reliable win-rate improvement.

For Fury the rule checks the source of the target request. If the
teacher is about to finish without targets, it picks an opposing
creature with up to four remaining toughness, favoring higher power,
then higher remaining toughness and then the first menu entry.
The six test matchups use Initiative Stompy against three Legacy decks
and Bazaar Aggro against three Vintage decks. All six opposing decks
were chosen for their high creature counts. Each pair uses 24 shuffles.

Of 144 fresh Fury games, one reference reached the 1,800-prompt cap
and was excluded. A fresh process replayed the following deal because
the capped process was still waiting for input. In the 143 valid games,
12 qualified. The rule rescued three and cost none. All three rescues
came in Legacy, targeting Wastescape Battlemage, Wirewood Symbiote and
Wight of the Reliquary respectively. The other nine changes left the
winner unchanged. The general model picked the same target in two of
the three rescued positions when scored in isolation. It can spend its
single change earlier in an actual game.

All six winning transfer decisions reproduced in independent native
processes. The two transfer rules were evaluated separately from the
general policy and their results cannot be added to its benchmark.
Each had only three decisive observations. More independent matchups
would be needed to establish a general benefit.

### Evidence files

- `results.json` contains the benchmark, diagnostics and follow-ups.
- `games.csv` records both policies by seat, with their chosen moves.
- `resampled.csv` lists each training decision and its additional samples.
- `transfer.csv` and `fury.csv` include every deal, with any applicable
  target change and the model's local prediction.
- `paired.adv2` is the research checkpoint used by `jepa_world_play.py`.
  It requires the archived v125 encoder and v115 proposals.

## How much information did repeated games add?

The starting set includes 752 original comparisons from 94 valid
training games. We resampled all 49 decisions that had changed a winner
and one randomly chosen neutral decision per game. The counts below
describe an intentionally enriched sample. They cannot estimate how often
a random v115 move can be improved.

| Original effect | Decisions | At least one complete pair | Net positive decisions | Net negative decisions | Complete pairs | Rescues | Losses caused |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Helped | 13 | 9 | 2 | 3 | 36 | 8 | 7 |
| Harmed | 36 | 20 | 1 | 9 | 64 | 2 | 14 |
| Neutral | 94 | 57 | 3 | 2 | 166 | 4 | 4 |

There were 266 additional paired labels at 86 distinct decisions.
The sampler rejected 273 attempts, 130 pairs reached the turn limit
without both outcomes and three pairs had an engine error. None of those
contributed a score. For games with an original change we tried up to
five worlds through the decision turn plus ten turns. The remaining
control games used three worlds through the decision turn plus six.
This difference also affects coverage. Long games are underrepresented.

### Keeping the two lines comparable

The [native research actor](../cantrip_lab.rs) adds two operations.
`seek` advances v115 self-play to a zero-based prompt index. `roll`
plays out a particular move from a sampled node and refuses the actual
hidden state at node zero. The [collector](jepa_worlds.py) checks the
original observation bytes, seat, turn, prompt and v115 move. Its random
seeds come from the observation and a separate stream identifier.
Both branches start at the very same sampled node. Samples that alter
the visible state, action menu or teacher choice are excluded.

The existing sampler draws unknown identities from decklists and
preserves known cards. This is a simulation assumption. The hypothetical
hands need not be equally likely given the opponent's previous play.
Different decisions can also lead to different subsequent randomness.
Only pairs where both lines finish receive a label. The native parity
test compares both accelerated lines with the original engine's
step-by-step branches on a fixed sample.

### What changed in the learner

[The paired model](jepa_pairwise.py) uses the same frozen JEPA planner,
critic and action-effect predictors as the previous study. Each prompt
gets equal weight. Within a prompt, the original outcome and complete
resampled outcomes receive equal weight. The targets are the mean
positive change and mean negative change in game points, estimated
separately. The learner sees both orderings of the two moves with the
targets reversed. At inference it averages both orderings so exchanging
the moves reverses the sign of the predicted advantage.

Six training folds keep repeated deck pairs together. The threshold is
the larger of 0.005 and the 85th percentile of out-of-fold margins.
The floor of 0.005 was active. No follow-up outcomes, native evaluation
games or validation labels entered training.

| Model | Helpful above harmful | Helpful above unchanged | Unchanged above harmful |
| --- | ---: | ---: | ---: |
| Paired with resampling | 36.7% | 28.2% | 56.3% |
| Paired, original labels alone | 45.6% | 43.5% | 51.0% |
| Paired with resampling, predictive features removed | 44.9% | 39.6% | 53.5% |

The validation diagnostic reuses the earlier 755 alternatives on
different shuffles of training decks. It compares all pairs of
alternatives in each pair of outcome classes, splitting ties. Only ten
alternatives helped and 45 harmed. The comparisons share observations
and give limited precision. Taking the first sampled alternative per
seat above the margin, starting on turn two, selected 67 unchanged
moves and five losses. The full game policies start on turn four and
compare all supported options at each eligible prompt.

### Benchmark design

[The schedule](jepa_world_arena.py) rotates opponents within dataset
and format. It keeps all 118 previously evaluated mainboards, with
59 new pairings and fresh seeds. None of these lists was in the v125
training set. Their use in v115's earlier development is unknown.

For each seat, the [evaluator](jepa_world_play.py) considers only that
seat's prompts in order. The direct player takes the highest-scoring
alternative at the first prompt over the margin. The checked player
tests at most two proposals on distinct turns, each in up to three
sampled worlds through six more turns. It requires two complete pairs,
at least one net point gained, no loss and no failed continuation.
It can retry after declining a proposal. At most one move changes per
game in either policy.

The unmodified v115 game supplies the reference for both seats. A game
without a change reuses that terminal result. Every actual intervention
restarts the original executable, checks the full prefix through the
chosen move and runs to the terminal result. An identical choice by
both policies shares one replay. This measures paired outcomes and
does not measure the throughput of a live deployment.

## Reproduce

Use the prepared v125 environment and the v115 training files from
[the preceding study](JEPA-v115.md). Run from the prepared working
directory. Set `src` to this source directory, `adv` to the prior
study's raw run, `release` to the Rust release directory and `w` to
a new results directory, all as absolute paths. The original executable
remains at `./actor`. These experiments use a second executable built
from the same engine and pinned encoder.

```sh
set -eu
mkdir -p "$w"
python3 -B "$src/build.py" --release "$release" --actor-output "$w/actor-world"
JEPA_ROLLER="$w/actor-world" python3 -B "$src/test_jepa_worlds.py" -v
python3 -B "$src/jepa_worlds.py" "$adv/pairs" "$w/actor-world" "$w/train"
python3 -B "$src/jepa_worlds.py" "$adv/pairs" "$w/actor-world" "$w/supplement" \
  --supplement --count 3 --horizon 6
python3 -B "$src/jepa_recheck.py" "$adv/pairs" "$w" 9 64 65
python3 -B "$src/jepa_pairwise.py" "$adv/pairs" "$adv/more" "$adv/fit/policy.adv" "$w"
python3 -B "$src/jepa_world_arena.py" "$w/reference"
python3 -B "$src/jepa_world_play.py" "$w" "$w/reference" "$w/games"
python3 -B "$src/jepa_boomerang.py" "$w/transfer"
python3 -B "$src/jepa_boomerang.py" "$w/transfer2" --count 48 --seed 133800000
python3 -B "$src/jepa_boomerang.py" "$w/fury" --fury --count 24 --seed 134100000
python3 -B "$src/jepa_world_report.py" "$w" --replay
```
