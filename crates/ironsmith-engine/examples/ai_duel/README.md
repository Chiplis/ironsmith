# IronSmith duel AI

This example uses the native engine to play seeded two-player games, records a
simple teacher's choices, learns to rank legal actions in PyTorch and runs the
result in Rust. A second network learns to evaluate post-combat boards from
completed self-play games. Expert iteration uses that evaluator to teach the
policy from searched combat plans. Everything runs locally without a card
database or external weights.

## Reproduce the first run

From the repository root, use a Python environment with PyTorch (tested with
Python 3.12 and PyTorch 2.10). The example uses the existing engine dependencies.
The commands below assume the default Cargo target directory.

```sh
set -eu
src=crates/ironsmith-engine/examples/ai_duel
out=target/duel-ai
mkdir -p "$out"
cargo build --locked --release -p ironsmith-engine --example ai_duel
duel=target/release/examples/ai_duel

"$duel" record 128 1000 > "$out/teacher.jsonl"
python3 "$src/train.py" "$out/teacher.jsonl" "$out/v1.json"
"$duel" arena 32 50000 "$out/v1.json" random
"$duel" arena 32 50000 "$out/v1.json" teacher
```

`record GAMES FIRST_SEED` writes one complete game per line. The seed picks the
shuffle and alternates which deck plays first. Each game starts at 20 life with
seven cards and no mulligans. A cancelled action rolls back and the AI passes if offered. A suspended
game, execution error or turn cap stops recording with an error. Use the file only after a successful run.

`arena PAIRS FIRST_SEED MODEL [OPPONENT]` plays each shuffled deal twice, swapping
controllers. The opponent can be `teacher` (default), `random`, or another model
file. One pair is two games. All policies choose from the same available options.
Keep the arena seeds separate from the examples used to train the models.

## Continue imitation training on a Mac

```sh
"$duel" record 256 2000 > "$out/more.jsonl"
python3 "$src/train.py" "$out/more.jsonl" "$out/imitation-update.json" \
    --init "$out/v1.json" --epochs 5 --device mps
"$duel" arena 32 60000 "$out/imitation-update.json" "$out/v1.json"
```

The default is single-threaded CPU training. Use `mps` for Apple silicon or
`cuda` for NVIDIA. The model file holds weights and a few inference checks.
Warm starts reuse weights with a new optimizer. Concatenate JSONL files with
disjoint seeds to mix old and new demonstrations. The trainer holds the full
dataset in memory and assigns every seed divisible by five to validation.
Compare policies on fresh paired deals before adopting an update.

## Version 2 – self-play and combat search

From the same shell as the first run, use distinct ranges for self-play and
evaluation. This reproduces the CPU run. Add `--device mps` to the training
command to use Apple silicon.

```sh
"$duel" selfplay 768 20000 "$out/v1.json" > "$out/boards.jsonl"
python3 -B "$src/train_value.py" "$out/boards.jsonl" "$out/v1.json" "$out/v2.json"
"$duel" arena 256 70000 "$out/v2.json" "$out/v1.json"
```

During self-play both seats run the supplied model. Ten percent of individual
combat choices sample a uniform alternative, which can include the policy's
original pick. This exploration is disabled in the arena and in search
previews. Each completed game's record contains the winning seat (or null for
a draw) and one public snapshot per second main phase reached. Terminal combat
positions do not enter the data. Seeds divisible by five are held out together
with all their positions.

Each side contributes ten numbers in this order, with the active seat first.

- Life, hand size, land count and creature count
- Total power, total toughness, maximum power and maximum toughness
- Untapped creature count and total untapped power

The evaluator targets 1 for an active-player win, 0 for a loss and 0.5 for a
draw. Log loss and Brier score measure probability error per position, with
lower scores better. Positions in a game are correlated. Use matches on new
deals to assess playing strength.

The bundle keeps the original action scorer unchanged. At combat decisions,
IronSmith branches from the current turn on up to 12 attack or block plans,
including the policy choice. Each branch runs to a terminal result or the
post-combat boundary. It predicts the defender's response using its own
frozen policy. The real opponent can choose differently. The acting seat uses
the active player's estimated win probability or its complement on defense.
Known wins and losses override predictions. The base plan wins ties and gets
a 0.03 preference to limit changes on weak evidence. Only the selected
declaration is submitted to the real game.

The arena reports how often the candidate searched and changed its plan.
`pair_scores_in_half_points` counts pairs where the candidate scored 0, 0.5,
1, 1.5 or 2 game points. For example, the last entry counts pairs won on
both sides of the deal.

To iterate, use the v2 bundle in `selfplay` with fresh seeds, then pass it to
`train_value.py` as the policy. The script trains a new evaluator from scratch
while preserving the v1 policy. Give each candidate a new filename and run
it against the previous bundle on previously unused deals.

## Version 3 – expert iteration and targeted spells

Use the v1 policy and shell variables from the first run. These commands
generate spell demonstrations, fit a new evaluator for these decks, then
run two generations of expert iteration with that evaluator held fixed.
Use a new output directory for each run.

```sh
v3="$out/spells"
mkdir -p "$v3"
"$duel" --spells record 320 31000 > "$v3/bootstrap.jsonl"
python3 -B "$src/train.py" "$v3/bootstrap.jsonl" "$v3/start.json" --init "$out/v1.json"
"$duel" --spells selfplay 512 32000 "$v3/start.json" > "$v3/boards.jsonl"
python3 -B "$src/train_value.py" "$v3/boards.jsonl" "$v3/start.json" "$v3/search.json"
python3 -B "$src/iterate.py" "$duel" "$v3/search.json" "$v3/run" --first 33000 --rounds 2

last="$v3/run/round-2"
"$duel" --spells arena 256 80000 "$last/policy.json" "$v3/start.json"
"$duel" --spells arena 256 80000 "$last/bundle.json" "$v3/search.json"
"$duel" --spells arena 256 80000 "$v3/search.json" "$v3/start.json"
"$duel" --spells arena 256 80000 "$last/bundle.json" "$v3/start.json"
```

The first two matches isolate the effect of training with search disabled
on both sides, then enabled on both sides. The last two measure the original
and updated search agents against the same starting policy. All four use
the same held-out deals. To resume, pass the latest bundle to `iterate.py`
with fresh seeds and a new directory. It infers the deck setting from the
policy schema. The script also accepts a vanilla v2 bundle.

### What the expert teaches

`expert GAMES FIRST_SEED BUNDLE` plays both sides with search enabled and
exploration off. The recorder skips preliminary combat choices and simulated
branches. It converts the final joint plan back to individual menus, removing
each committed blocker from subsequent choices. Priority and targeting retain
the current policy's decisions. Search only improves combat proposals.

Each round uses 320 new games by default. The student starts from the current
policy and trains for six epochs on the new demonstrations. Change these
settings with `--games` and `--epochs`. Each round saves its games, standalone
student and a bundle that pairs the student with the same evaluator. That
bundle plays the next round. The burn policy starts from teacher imitation.
Use results on fresh games to decide which checkpoint to keep.

### Spell fixtures and observations

`--spells` replaces four creatures per deck with two copies each of a
one-mana sorcery dealing two damage and a two-mana sorcery dealing three.
Both use green mana and can target any player or creature in these games.
The engine enumerates legal targets and resolves damage. The teacher chooses
lethal damage first, then a killable opposing creature, then the opponent.
The student scores legal options directly. Friendly options remain legal.
The arena's `missed_lethal` counts target prompts where hitting the opponent
would win immediately and another target was chosen. It cannot detect a
lethal spell the agent declined to cast.

The spell policy uses 28 inputs. The eight new columns indicate a burn cast,
damage divided by six, player target, creature target, friendly target,
enough damage to kill the target, marked damage divided by six and tapped
status. On burn casts the two combat margins instead indicate whether a
killable enemy creature or lethal player target exists. Target menus have
kind 3 and use the chosen candidate's stats. Warm starts from v1 zero the
new weights. Keep the two policy schemas in separate datasets. The public
value inputs stay unchanged. Sorcery timing keeps private responses out of
combat previews.

## Version 4 – learning whole combat plans

Start with the spell bundle from the v3 setup. The new head ranks the same
bounded set of joint declarations that search evaluates. The original
per-creature policy proposes the first declaration and continues to handle
casting and targeting. All its parameters and the board evaluator stay
frozen. Use a separate directory for each experiment.

```sh
v4="$out/plans"
python3 -B "$src/iterate.py" "$duel" "$v3/search.json" "$v4" --plans --first 33000 --rounds 2
for round in 1 2; do
    student="$v4/round-$round"
    "$duel" --spells arena 256 80000 "$student/policy.json" "$v3/start.json"
    "$duel" --spells arena 256 80000 "$student/bundle.json" "$v3/search.json"
done

# Direct comparisons against the two-round per-creature student on fresh deals.
for model in policy bundle; do
    "$duel" --spells arena 256 91000 "$v4/round-2/$model.json" "$v3/run/round-2/$model.json"
done
"$duel" --spells arena 256 91000 "$v4/round-2/policy.json" "$v4/round-1/policy.json"

# Control with the old six-epoch schedule and only the winning plan as a label.
python3 -B "$src/iterate.py" "$duel" "$v3/search.json" "$out/hard" --plans --first 33000 --hard-labels --epochs 6
"$duel" --spells arena 256 80000 "$out/hard/round-1/policy.json" "$v3/start.json"
```

The shared training seeds allow matched comparisons across the two methods.
Use fresh seeds and the last bundle to continue with `--plans`. Each round
uses 320 games and 30 epochs by default. The trainer holds the full round
in memory. Seed multiples of five are held out as entire games.

### What the ranker sees

For each attack plan, the acting seat predicts a single response with its
own frozen per-creature blocker policy. For each block plan, the attackers
are already public. The example estimates trades, marked damage, unblocked
damage and tapped survivors using the vanilla creature rules of these decks.
It estimates the entire declaration together. It never reads the opponent's
network, private cards or engine search scores at inference.

The first 20 inputs are the projected public board with the acting seat first.
The remaining 12 describe the role, initial proposal flag, attacker and
block counts, attacking power, damage to the player, power lost on each side,
immediate victory or defeat, defending power minus attacker life and the
difference between surviving defenders and untapped attacking-side creatures.
The ranker has 32 hidden units and one logit per declaration. Equal scores
prefer the first declaration. The candidate limit remains 12. Blocking is
still restricted to one creature per attacker.

### Search and training

`plan-expert GAMES FIRST_SEED BUNDLE` writes one menu per searched decision,
including the incoming policy's choice, all adjusted search scores and the
winning index. The 0.03 preference now follows the ranker's pick when present.
Full search previews use the current coordinated student to predict blocks
without further engine search. The lightweight attack features always use
the frozen proposal policy to keep their meaning stable across iterations.

The default loss mixes 75% of the softmax of the search scores at temperature
0.025 with 25% of the winning plan's one-hot label. Padded entries receive
zero probability. The `plans.training` section records exact declaration
agreement, corrections recovered, previously correct choices lost and the
mean gap from the best adjusted score. These comparisons are on the same
held-out menus within a round. Different rounds can encounter different
positions and opponents.

The standalone policy ranks declarations without running engine branches.
The bundle enables engine search on top. Arena output counts declarations
ranked, proposals changed by the ranker, searches performed and ranker
choices changed by search. The vanilla and spell-only models remain usable.

## Version 5 – opponent responses and counterattacks

The reference is the second coordinated student and its search bundle.
These commands refit the value network on its self-play outcomes, learn a
separate predictor of its searched blocks, then run one new round of expert
iteration. Use a new directory for each run. Use the existing shell variables
from the previous section.

```sh
v5="$out/counterattack"
mkdir -p "$v5"
policy="$v4/round-2/policy.json"
reference="$v4/round-2/bundle.json"

"$duel" --spells selfplay 1024 100000 "$policy" > "$v5/boards.jsonl"
python3 -B "$src/train_value.py" "$v5/boards.jsonl" "$reference" "$v5/refit.json"
"$duel" --spells plan-expert 512 102000 "$reference" > "$v5/replies.jsonl"
python3 -B "$src/train_search.py" "$v5/replies.jsonl" "$v5/refit.json" "$v5/search"
python3 -B "$src/iterate.py" "$duel" "$v5/search/deep.json" "$v5/run" --plans --first 104000

"$duel" --spells arena 128 120000 "$v5/refit.json" "$reference"
"$duel" --spells arena 128 120000 "$v5/search/response.json" "$reference"
"$duel" --spells arena 256 120000 "$v5/search/deep.json" "$reference"
"$duel" --spells arena 256 120000 "$v5/run/round-1/policy.json" "$policy"
"$duel" --spells arena 128 121000 "$v5/search/deep.json" "$v5/search/response.json"
```

### How the comparisons work

The first three arena runs compare successive changes against the same
reference. The fourth match checks transfer to a standalone student with
engine search disabled for both sides. The fifth match isolates the effect of
adding counterattack search on a second group of deals. Each seed is played twice, swapping
controllers. Compare the counts of swept and lost pairs as well as the win
rate. The first 128 seeds overlap across rows, so results cannot be pooled.

- **Refit** keeps the coordinated policy frozen. Self-play explores 10% of
  individual combat proposals before ranking. Both evaluators are scored
  on the same held-out games. Lower log loss and Brier score are better.
- **Response** adds an independent predictor trained on the reference
  agent's actual block declarations and search scores. It starts from
  the coordinated ranker and trains on block menus alone for 40 epochs.
  Column 21 marks the unsearched ranker's pick. The predictor only acts
  during hypothetical attacks. It has no access to the real opponent's
  network or hand. Its metrics compare against the unsearched prior on
  the same held-out block menus.
- **Deep** also searches the next combat on a public projection. Current
  combat still runs through IronSmith. Terminal outcomes take precedence.
  After a nonterminal combat the next attacker untaps and marked damage
  clears. The projection holds life, hand sizes, land counts and surviving
  creatures fixed until that attack. It skips draws, casting and land plays.

The projected attacker maximizes its predicted win probability against the
best defense found. Up to three attackers, all attack subsets are available.
Larger boards use at most 12 subsets including passing, attacking with all
creatures, strong groups and holding back one creature. Each subset gets
up to 32 block assignments and a pass fallback. Search can stop evaluating
a subset when a defense already makes it no better than an earlier attack.
The evaluator sees the projected board from the next attacker's perspective.
The result is inverted and blended equally with the current evaluation.
Use `train_search.py --reply-weight` to vary that weight in (0, 1].

The arena's `extended_search` counts predicted block menus, changes to
the original block prediction, projected combats and evaluated leaves.
These are simulated decisions inside candidate lines. They do not count
as extra games. The standalone student contains neither the response
predictor nor the value network. Further rounds preserve both in the
search bundle.

## Optional Cantrip teacher experiment

This is a separate offline combat teacher. The public [Cantrip Tiny
manifest](https://github.com/cantrip-rs/cantrip-rs/blob/cada5535cea5ad8119142f3f0e5945e041a204f3/crates/cantrip-ai/tests/data/tiny/manifest.json)
describes one small network trained for 40 steps on one game. The three
ONNX files handle 32, 64 and 128 tokens. They share the same training run.
Treat this checkpoint as an integration test.

In a Python environment with PyTorch, NumPy and ONNX Runtime (tested with
1.32.0), run the following from the repo root. The setup downloads and
verifies pinned files in a new output directory. Cargo builds the adapter
there as a separate binary. The engine stays independent of Cantrip.

```sh
ct="$out/cantrip"
student="$v5/run/round-1/policy.json"
python3 -B "$src/cantrip/prepare.py" "$ct"
"$duel" --spells menus 128 130000 "$student" > "$ct/menus.jsonl"
python3 -B "$src/cantrip/teach.py" "$ct/target/debug/cantrip-bridge" \
    "$ct/tiny" "$ct/menus.jsonl" "$student" "$ct/trial"
"$duel" --spells arena 128 131000 "$ct/trial/policy.json" "$student"
python3 -B "$src/cantrip/test_teach.py"
```

The standalone v5 student plays both seats. The recorder exports each live
combat menu with visible cards, hand and library counts, and battlefield
indices. The Rust bridge uses Cantrip's observation encoder and answer
factoring to turn each legal IronSmith plan into a sequence of choices.
It checks every token against Cantrip's legal mask and rejects clipped
menus. The Python runner verifies the checkpoint against all 48 upstream
reference positions before labeling new games. It adds conditional log
probabilities over each complete declaration and takes the highest total.
The candidate set comes from IronSmith. This uses raw Cantrip policy
predictions without its search algorithm.

The adapter targets the two duel decks. It hides library contents and
the opponent's hand, uses Cantrip's Forest index, and represents synthetic
cards by visible characteristics with unknown identities. The adapter
omits event history, decklists and memory of revealed cards. Only the
plan scorer learns from the new labels. Priority, spells and targets keep
the v5 policy. The outputs go to a new directory and the starting weights
remain unchanged.

## Scope and interpretation

The two default 40-card decks contain Forests and vanilla creatures on different mana
curves. The teacher plays a land first, then favors high-power creatures. It
avoids attacks into unfavorable blocks and prefers blockers that survive.
It uses a single possible defender, considers each attacker separately and
assigns at most one unused blocker per attacker. The engine handles mana
payments. Equivalent copies of a vanilla card share a choice. Forced moves
are played directly and excluded from learning metrics.

Each vanilla candidate has 20 numbers covering life, hand sizes, creature counts,
untapped creature counts, action type, price, stats and damage margins.
The inputs exclude object IDs, the order of libraries, hidden cards, teacher
scores and outcomes. The winner is recorded for later analysis. Version 1
learns only the teacher's actions. It does not learn from wins or run tree
search. The ranker uses a 32-unit ReLU layer and one logit per candidate.
The Python softmax masks padding and Rust picks the highest-scoring option.
The loader checks sample scores before playing. Bump the schema in both
languages if a feature changes meaning.

The validation agreement measures imitation. Arena results apply only to these
fixtures. General games need visibility-aware observation and support for
other targeting rules, instants, effects, special actions and multi-creature combat before this
agent can control an unrestricted seat.

## Tests

```sh
cargo test --locked -p ironsmith-engine --example ai_duel
python3 -B crates/ironsmith-engine/examples/ai_duel/test_train.py
```

## Mechanics curriculum

This is a separate tactical scorer (`ironsmith-mechanics-v1`). Use the build
and environment from the first run above. The existing duel decks, search
projections and Cantrip adapter stay unchanged. The following reproduces the
larger run on CPU.

```sh
"$duel" curriculum 3200 0 > "$out/lessons.jsonl"
python3 "$src/train_curriculum.py" "$duel" "$out/lessons.jsonl" "$out/mechanics.json" \
    --test-first 2000000 --test-count 640
"$duel" curriculum 1 3000000 "$out/mechanics.json"
cargo test --locked --release -p ironsmith-engine --example ai_duel
python3 "$src/test_curriculum.py"
```

Each line is a menu for a single decision. Native inference ranks candidate
rows before resolving any branches. The output includes the selected index
(`pick`, null without a model) and scores for checking alternatives. Inputs
are public stats, life, mana, keyword and action flags, simple differences
of visible stats, and known spell parameters. A fixed attacker assigns lethal
to blockers in order and sends excess damage to the player when allowed.
The defender learns to choose no block, either single block or both. The same
board appears with neither keyword, each alone and both together.

Casting examples offer a restricted set of plans, with at most one spell
per decision. Burn always aims at the opposing player. The options include
paying mana or mana plus life, casting a hasty creature normally or via Warp,
casting it on a later turn from exile, deploying a competing creature, and
choosing whether and which creature to return for Beam me up. The recast
position comes from playing through the Warp turn and intervening turn.
The engine must accept each plan and complete the declared payment and
target selections. A missing decision or cancellation fails the run.

Labels maximize a one-turn score. Wins and losses score +100 and -100.
Otherwise compare twice the life difference plus the difference in summed
creature power and toughness. No hand, future permission or hidden information
enters that evaluation. For example, the Warp decision does not price the
future recast even though recasting is a separate lesson. The model trains
on all tied best actions, replaying earlier lessons at each stage.

Held-out seeds cannot overlap training. Evaluation also removes repeated
menus, including swaps of interchangeable candidate ordering, and skips
all-tied decisions. The fixed baseline chooses the most frequently optimal
action in training for that lesson and action list. Keyword flips count
paired positions only if their sets of optimal blocks have no overlap.
Treat these as tactical diagnostics. Neither full-game strength nor mastery
of the corresponding CR rule follows from menu accuracy.

### Regenerate the rules inventory

Download the TXT from [Wizards' rules page](https://magic.wizards.com/en/rules).
The reviewed version is [November 6, 2026](https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt).

```sh
python3 "$src/cr_inventory.py" "$out/cr.txt" "$out/coverage.csv" --model "$out/mechanics.json"
python3 "$src/cr_inventory.py" "$out/new-cr.txt" "$out/new.csv" --previous "$out/coverage.csv"
```

The CSV indexes sections, numbered rules and subrules, including variants
inside 701 and 702. Ability words from 207.2c get separate card-text tasks.
The inventory checks the table of contents and keyword numbering. It compares
hashes of the initial rule paragraphs, excluding separately formatted examples.
A new file digest clears scenario links until the mapping is reviewed.
`indexed` records a rule with no explicit curriculum mapping. `regression`
identifies a test alone. `scenario` identifies a limited lesson and test.
Metrics describe an entire lesson, never all cases of one rule. To add a
mechanic, implement its engine fixture, test positive and negative cases, add
the lesson to the training stages, then link the exercised clauses in
`cr_inventory.py`. A change to feature semantics requires a new model schema.

## General duel policy with mechanics

The v7 checkpoint combines the frozen spell policy and coordinated plan
ranker from v5 with the v6 tactical weights. The existing Rust policy loader
accepts an optional `mechanics` field and verifies its native inference probes.
Models without that field keep their original choices on the original decks.
Use `--mechanics` to select the mixed decks, independently of which seat has
the extra model. Both `arena` and `selfplay` accept this deck selection.

To reproduce the paired matches, set `policy` to the v5 standalone policy,
`head` to the v6 mechanics checkpoint, and use `duel`, `src` and `out` from
the first run. The two matches have separate seeds and opponents play both
sides of every deal. No value search is enabled for these comparisons.

```sh
python3 "$src/duel_mechanics.py" pack "$policy" "$head" > "$out/v7.json"
"$duel" --mechanics arena 128 7200000 "$out/v7.json" "$policy" > "$out/mixed.json"
"$duel" --spells arena 64 7300000 "$out/v7.json" "$policy" > "$out/original.json"
python3 "$src/duel_mechanics.py" report "$out/mixed.json" > "$out/mixed-report.json"
python3 "$src/duel_mechanics.py" report "$out/original.json" > "$out/original-report.json"
"$duel" --mechanics selfplay 32 7550000 "$out/v7.json" > "$out/mixed-boards.jsonl"
python3 -B -m unittest discover -s "$src" -p 'test_*.py'
```

The report accepts multiple nonoverlapping batches from the same matchup.
Its sign test uses one observation per deal and omits ties. The mixed decks
keep the same Forest count and burn convention. Each includes two copies of
each new keyword creature, three hasty Warp creatures and two copies each of
the life-payment and Beam spells. They are synthetic, with no instants,
continuous buffs or hidden responses. These metrics apply to these decks.

### Where the tactical model acts

- The engine supplies the legal actions. Both sides prefer the printed cost
  when available and reject lethal life payments. The extra model can defer
  alternative casts or recasts, compare Warp against a competing two-mana
  creature and rank the engine's legal Beam returns. The duel policy still
  chooses between cards, land drops and passing, and selects burn targets.
- For each attacker, the model compares legal subsets of up to two blockers.
  It reserves other assignments in the joint plan. It can revise single
  blocks against deathtouch or trample, or propose an ordinary double block.
  Both sides use the same damage-assignment policy. The engine resolves all
  outcomes. In the original spell matchup, only double blocks can change play.
- The adapter caps observed life at 12, subtracts other unblocked threats
  from defending life and treats a deathtouch blocker as needing one damage
  to kill its attacker. Remaining damage, alternative targets and future turns
  can make local choices suboptimal. The attack ranker and optional counterattack
  projection retain their earlier simplified combat estimates. This run
  measures the combined adapter and scorer, including the wider block menu.
- The original search training formats still describe single-block plans.
  Use the mixed self-play boards for value fitting. The tactical model stays
  frozen when refitting value or exporting later policy iterations.

### Additional CR coverage

The airborne lesson adds an ineligible 9/9 to a board with a flying attacker,
a reach blocker and a flying blocker. Each branch asserts the engine's exact
blocker menu. The frozen scorer ranks the legal subsets. The challenge
compares encoded menus against the original training data even when the
lesson names differ. The extra cards do not change the feature schema.

```sh
"$duel" curriculum --air 256 7400000 "$out/v7.json" > "$out/air.jsonl"
python3 "$src/duel_mechanics.py" flight "$out/lessons.jsonl" "$out/air.jsonl" > "$out/flight.json"
python3 "$src/cr_inventory.py" "$out/cr.txt" "$out/coverage-v7.csv" \
    --model "$out/v7.json" --arena "$out/mixed-report.json" --flight "$out/flight.json"
```

To include airborne training in a future run, concatenate a separate
`curriculum --air COUNT FIRST` export with the original training JSONL before
invoking `train_curriculum.py`. That script adds airborne validation when it
detects the lesson. Use distinct seeds for training and evaluation.

The CSV column `candidate_events` counts observed plays by the integrated
seat. An attack by a creature with haste counts even on later turns. Tests
separately verify immediate attack eligibility, vigilance and lifelink.
Neither an event count nor a test pass establishes strategic mastery.

## V8 board evaluator and attack planner

Use `--advanced` for the v7 mechanics decks with seven substitutions. Two
first-strike creatures, two double-strike creatures, two menace creatures
and one indestructible creature replace seven slots. Both decks keep at
least one creature with each previous keyword. Both policies get the same
engine cost, damage and block adapters. The adapter now allows pairs against
menace and excludes single blocks against it.

### Reproduce the training set

Use the example binary and Python environment above. Set `v7` to the standalone
v7 model and `old` to the v5 search checkpoint. V7 has no standalone value
network, so the v5 evaluator initializes the new value network. Its old
opponent model and counterattack approximation are not used in this run.

```sh
mkdir -p "$out/v8"
run="$out/v8"
for i in $(seq 0 15); do
  mode=--advanced
  if [ $((i % 4)) -eq 3 ]; then mode=--mechanics; fi
  "$duel" "$mode" learn 16 $((8110000 + 16*i)) "$v7"
done > "$run/selfplay.jsonl"

python3 -B "$src/train_combat.py" "$run/selfplay.jsonl" "$v7" "$old" "$run/models" \
    > "$run/training.json"
```

The `learn` command runs self-play with v7's usual exploration of individual
combat proposals. It saves the active seat's public postcombat observations
and final game result. At each attack decision with alternatives, it also
clones the position, applies each candidate declaration, and plays to the
next main phase or a game result. The preview uses the acting policy's own
deterministic defense model. Hands cannot respond in combat in these
fixtures. The opponent's hand contents, the actual opponent policy and the
game outcome do not enter the planner inputs.

All records from a seed divisible by five stay in validation. The board model
learns from actual game outcomes. It has the 20 original inputs plus counts of
11 keywords and potential unblocked damage for each side. The attack model
starts from v7's 32 plan inputs, then adds the attackers' keyword counts and
damage potential, the same keyword and potential features for both sides,
and the v7 preference flag. New input weights initially equal zero.

The planner learns to imitate the refitted evaluator on the engine previews.
A terminal win outranks any nonterminal position. Close scores favor the v7
choice by 0.03. Training uses a mixture of soft scores and the best choice.
The per-keyword diagnostics count a menu when at least one candidate attacks
with that keyword. These groups overlap. Agreement with the evaluator is a
training diagnostic, separate from full-game results.

### Compare against v7

```sh
for mode in fast search; do
  "$duel" --advanced arena 96 8200000 "$run/models/$mode.json" "$v7" > "$run/$mode.json"
  python3 -B "$src/duel_mechanics.py" report "$run/$mode.json" > "$run/$mode-report.json"
done
"$duel" --mechanics arena 64 8300000 "$run/models/search.json" "$v7" > "$run/legacy.json"
python3 -B "$src/duel_mechanics.py" report "$run/legacy.json" > "$run/legacy-report.json"
python3 -B "$src/cr_inventory.py" "$out/cr.txt" "$run/coverage.csv" \
  --model "$run/models/search.json" --arena "$run/search-report.json" --flight "$out/flight.json"
```

The two exports have identical weights. Fast mode ranks attacks once.
Search mode also simulates every candidate through combat and uses the new
board evaluator, giving a 0.03 preference to the new planner's choice.
The two modes play the same expanded deals against v7. Original mechanics
decks use separate seeds. Both players swap seats for every deal. Compare
the matched results separately, since the expanded matches share deals.

The block model, ordinary play and targeting networks remain frozen. The
live search is limited to the current combat and a bounded set of legal
declarations. The fast model retains v7's approximate combat features in
addition to the new keyword features. Neither model covers arbitrary decks,
combat tricks, every block grouping or every interaction in the rules.

The rule ledger links the four new mechanics to engine tests, observed
plays and held-out planner diagnostics. The `attack_n_v7_v8_agreement`
column gives the number of menus followed by v7 and v8 agreement fractions.
The separate `lesson_n_and_accuracy` column still describes the original
one-turn tactical lessons. Use the previous `flight.json` with this checkpoint
because its tactical network is unchanged.

## V9 attack distillation

Build the example with this revision. Older binaries ignore the new
`combat.student` field and would silently play the v8 fast planner.

The new `--extended` decks introduce defender (702.3b), shadow (702.28b)
and horsemanship (702.31b). The decks replace one copy each of Fencer,
Prowler and Twin and two Travelers with a Rampart, two Shades and two Riders.
Tests exercise the engine's legal declarations in both directions. The CR
ledger keeps these tests separate from counts of observed attacks and blocks.
The earlier `--advanced` and `--mechanics` lists are unchanged.

### Train from the archived data

Set `run` to the unpacked run directory, `src` to this example's source
directory and `duel` to the rebuilt executable. Run from the workspace root.

```sh
python3 -B "$src/train_distill.py" "$run/games.jsonl" "$run/duel-v8-search.json" \
  "$run/student.json" --observations "$run/observations.jsonl" \
  --direct "$run/direct.json" > "$run/fit.json"
```

The archived run reuses the first 64 ordered games of v8's self-play log.
For these games `observe` replays the frozen v7 policy without engine previews.
The trainer checks every seed, result, board, event and attack row before
joining these observations to stored v8 branches. The remaining 32 games
were generated with `--extended learn`. For fresh data, the current `learn`
command emits both estimates and outcomes, so omit `--observations` when
using the following output.

```sh
v7="$run/duel-v7-policy.json"
{
  "$duel" --advanced learn 48 8110000 "$v7"
  "$duel" --mechanics learn 16 8110048 "$v7"
  "$duel" --extended learn 32 9100256 "$v7"
} > "$run/fresh.jsonl"
```

Seeds divisible by five and all their branches stay in validation. The
teacher scores resolved branches with the frozen v8 evaluator, overriding
terminal scores and adding 0.03 to the v8 fast pick. The v7 choice in the
original logs is an input to the v8 planner. It does not receive the bonus.

The student starts from the v8 evaluator and fits the teacher's scores and
relative preferences. For each plan it estimates a single defense using
the engine's blocker menu and its own frozen block policy. It predicts the
result of damage steps with printed stats, then scores those 44 public
features and preserves the incumbent bonus and predicted lethal override.
This still costs more work than one v8 fast forward pass. No game is cloned
or advanced by this scorer. The original v8 evaluator stays in the bundle
for explicit audits. The optional direct control trains only the 69-input
planner, with the same inference path as v8 fast.

These estimates assume the duel fixtures. They omit triggers, combat
tricks, responses, continuous changes to stats or keywords, and many damage
assignment decisions. The opponent can also block differently. Exact
agreement on these decks gives no guarantee outside the fixtures.

### Play both seats and audit attack decisions

```sh
"$duel" --advanced arena 96 9200000 "$run/student.json" "$run/duel-v8-fast.json" > "$run/vs-fast.json"
"$duel" --advanced arena 48 9200000 "$run/student.json" "$run/duel-v8-search.json" > "$run/vs-search.json"
"$duel" --extended arena 32 9300000 "$run/student.json" "$run/duel-v8-fast.json" > "$run/vs-extended.json"
python3 -B "$src/duel_mechanics.py" report "$run/vs-extended.json" > "$run/extended-report.json"
python3 -B "$src/cr_inventory.py" "$out/cr.txt" "$run/coverage.csv" \
  --model "$run/student.json" --arena "$run/extended-report.json" --flight "$run/flight.json"
"$duel" --advanced audit 8 9400000 "$run/student.json" > "$run/check-a.jsonl"
"$duel" --extended audit 8 9410000 "$run/student.json" > "$run/check-b.jsonl"
python3 -B "$src/duel_mechanics.py" audit "$run/check-a.jsonl" "$run/check-b.jsonl"
```

In audit mode both seats follow the student. Each attack with multiple
options also gets a v8 fast pick, a frozen v8 evaluator pick on projected
boards, and a full v8 search pick. Timing includes common plan enumeration
and ranking once in each estimate. It starts after the seed declaration is
available and ends at the selected index. These are wall-clock times for
one attack menu, excluding general turn processing and all logging. Compare
medians on the same computer. Scheduling and cache effects can affect them.

## V10 open decklists and instant responses

A deal now supplies both starting lists to the duel agent and its internal
predictors. Each list is an immutable multiset of names and copy counts,
built from the input definitions before the shuffle. The active player can
inspect its own hand. The opponent model gets the opponent's hand size,
public cards, untapped lands and published decklist. Neither library order
nor opposing hand identities enter the attack scorer. Existing checkpoints
can still use their original features.

Use the example binary built from this revision. V10 keeps the v9 neural
weights and enables an additional decision rule. The optional flag lives
at `combat.interaction`. Older binaries will ignore it.

```sh
python3 -B "$src/duel_mechanics.py" open-lists "$out/duel-v9-fast.json" > "$out/duel-v10.json"
"$duel" --interactive selfplay 4 10300000 "$out/duel-v10.json" > "$out/interactive.jsonl"
"$duel" --interactive arena 64 10210000 "$out/duel-v10.json" "$out/duel-v9-fast.json" > "$out/arena-v10.json"
python3 -B "$src/duel_mechanics.py" report "$out/arena-v10.json" > "$out/report-v10.json"
python3 -B "$src/cr_inventory.py" "$out/cr.txt" "$out/coverage-v10.csv" \
  --model "$out/duel-v10.json" --arena "$out/report-v10.json" --flight "$out/flight.json"
```

For each interactive game the original v9 extended decks swap six cards
for Surge (one mana, +3/+3 until end of turn) and Flare (two mana, three
damage to a creature). One deck runs four Surge and two Flare. The other
reverses those counts. The remaining 34 cards are identical. These are
synthetic single-color fixtures. All exiled cards are face up.

Self-play records include `starting_decks` in actual seat order. Interactive
self-play also records `interaction.attacks`, with the original and selected
plan indices and a distribution over possible opposing responses. The four
probabilities correspond to neither spell, Surge alone, Flare alone and
both. Only affordable spells count. The arena reports lists in deck order.
The first seat gets the first list for even seeds and the second for odd
seeds. Two games per deal swap the policies across seats. Batch reports
reject different decklists, overlapping seeds and mixed formats.

### What v10 models

The planner subtracts the opponent's public cards on the battlefield,
stack, in the graveyard and in exile from its immutable starting counts.
It estimates the chance of holding a payable response by sampling without
replacement analytically. It assumes a uniform hand among unaccounted cards.
It does not yet infer deliberate holds from earlier passes or remember
publicly returned cards after they leave the battlefield.

For each attack and predicted block plan, the agent scores a pass or one
instant of its own against possible replies. It uses the best defensive
reply for each possible hand category and weights those outcomes by their
probabilities. The initial action is chosen across all categories, before
learning which answers the opponent has. Predicted damage uses strike
steps and temporary toughness changes. The live priority policy independently
selects spells with the actual blockers and stack visible. Both seats use
the same rules for casting, saving a creature, responding to a pump and
removing a threat at the end step. The engine handles legal declarations,
payments, target checks, resolution and cleanup.

The planner approximates one spell per side. The real engine can resolve
longer exchanges. This model does not attempt arbitrary instant effects,
counterspells, hidden exile, tokens or card transformations. Full-state
search and preview-based training are disabled on interactive decks because
simulating an opponent with its actual hand would reveal private responses.
Use the original decks for reproducing v8 search or v9 teacher audits.

## V11 interactive training

Build the example with the new Rust sources. Use the same Python environment
as above. Both starting lists are available from the deal onward. Run the
following from the repository root with the v9 and v10 files in `$out`.

```sh
"$duel" --interactive practice 256 11100000 "$out/duel-v10.json" > "$out/games.jsonl"
python3 -B "$src/train_interactive.py" "$out/games.jsonl" "$out/duel-v10.json" \
  "$out/duel-v11.json" > "$out/training.json"
for rival in v9-fast v10; do
  "$duel" --interactive arena 64 11200000 "$out/duel-v11.json" \
    "$out/duel-$rival.json" > "$out/v11-vs-$rival.json"
  python3 -B "$src/duel_mechanics.py" report "$out/v11-vs-$rival.json"
done
```

### How the two heads learn

Practice uses exploratory v10 self-play. Every fifth seed is held out with
all of its hypothetical scenarios. The training command rejects duplicate
seeds, malformed feature rows and mismatches between the attacking seat
and the following board. The records include derived features for each
acting player. Keep them offline because those features include whether
that player could cast an instant. The live planner sees only its own
hand, public information and both unordered starting lists.

* The mana network estimates the value of leaving responses available.
  For each attack menu, compare the best line with and without a pump
  or removal spell. For defense, compare an opponent facing a represented
  response with one facing a tapped-out player. A bluff example evaluates
  the chosen line with no playable answer in the defender's hand.
  These are hypothetical labels from the v10 planner. They do not
  measure the outcome of replaying an entire game with a different cast.
* The exposure network starts with the 44-input v9 student. It adds 12
  features for the attack, the player's own responses, opposing response
  odds and the v10 estimate. Each selected attack is supervised with 70%
  frozen student value on the actual postcombat board and 30% game result.
  A game ending during combat uses its result alone. Runtime blends the
  prediction equally with v10 and preserves its certain lethal estimates.
  All other v10 weights stay frozen. Each exported network includes probes
  checked by the Rust loader.

### How to interpret the action counters

The agent can delay a normal creature cast before combat if a payable
trick adds more than 0.007 in estimated value. It reconsiders development
after combat. For defensive holds and bluffs it charges a heuristic
0.009 per point of power and toughness of the delayed creature. The
model can defer a cast only if passing priority is legal. Haste and
alternative casting methods bypass this rule.

A `bluff_hold` is a second-main deferral with no playable answer and
a credible threat from the list. A `bluff_tested` occurs if the opponent
then has multiple attack plans. A `bluff_changed_attack` compares that
choice to the same board with response odds set to zero. This diagnostic
does not add the delayed creature or replay the game. V9 ignores response
odds. `exposure_changes` compares the selected plan with the v10 plan on
that exact menu. `changes_facing_removal` requires nonzero estimated Flare
odds, and `less_power_exposed` counts the subset committing less power.
These counters describe behavior. Use seat-swapped arena results to assess
overall playing strength.

## V12 compiled card features

The native example can encode a card from the same executable definition
used for gameplay. Each line of the input has a name and IronSmith card
text. The compiler runs in strict mode. A failed compilation or a definition
with unimplemented content stops the export with a line number. Check the
exit status before consuming the file.

```sh
src=crates/ironsmith-engine/examples/ai_duel
out=target/duel-ai
mkdir -p "$out"
cargo build --locked --release -p ironsmith-engine --example ai_duel
duel=target/release/examples/ai_duel
"$duel" encode < "$src/card_examples.jsonl" > "$out/features.jsonl"
"$duel" --interactive describe > "$out/lists.jsonl"
python3 -B "$src/prepare_cards.py" "$out/duel-v11.json" "$out/duel-v12.json" \
  "$out/features.jsonl" "$out/lists.jsonl"
"$duel" --interactive selfplay 4 11300000 "$out/duel-v12.json" > "$out/replay.jsonl"
"$duel" --interactive arena 8 11200000 "$out/duel-v12.json" "$out/duel-v10.json"
```

The 32 examples cover all 15 values of the engine's CardType enum. Some
nontraditional cards serve only as type examples. Profiles describe one
face at a time. Call `cards::features` on a visible object, or use
`cards::face` to adapt an existing definition. Both starting decklists
retain their copy counts and compiled profiles. Their order is independent
of the shuffle. The display name, seat, and number of copies in the export
are metadata outside the feature vector.

### Feature contract

`ironsmith-card-features-v1` is a sparse map of named numeric inputs.
Absent values default to zero. Types, subtypes, supertypes and colors are
independent flags. Other features include printed stats, mana symbols,
loyalty, defense, payment components, alternative casts, ability kinds,
functional zones and trigger events. Each registered effect contributes
its structural kind. Specialized decoders add details for common effects,
such as actual damage, card quantities, changes to power and toughness,
and target constraints. Dynamic amounts get their own flag.

The encoder looks through transparent instruction wrappers and traverses
child programs. It distinguishes spell, triggered, activated, cost,
replacement and nested effects. A fixed damage amount reaches the old
burn adapter only for one unconditional, single-target instruction.
Response odds use the compiled shapes of the two modeled instant tricks.
Other effects are available as features but have no dedicated response
simulation. Counts of nested effects indicate capabilities. They do not
imply that every mode resolves. The map can lose program order and
relationships between multiple abilities of the same kind.

### Priority policy

An optional `ironsmith-card-priority-v1` head consumes the existing 28
context columns followed by the sorted vocabulary in the checkpoint.
The cast and land options carry features from the acting player's legal
menu. The empty profile represents passing. Identical cost and stats
alone cannot merge distinct profiles. Old models retain their original
menu and inference shape. The Python adapter transfers the five existing
mana, stat and damage inputs to the corresponding compiled columns,
preserving the old scores on equivalent inputs. All newly introduced
columns start at zero weight. Extend the vocabulary with additional
training records before fitting new weights. Inference ignores features
absent from the checkpoint vocabulary.

Version 12 covers representation and priority input. The example runs
natively and does not install a browser bot.

## Version 13 · Native prompt handling

Run the regression suite from the repository root.

```sh
RUST_MIN_STACK=67108864 cargo test --locked -p ironsmith-engine --example ai_duel -- --test-threads=1
python3 -B -m unittest discover -s crates/ironsmith-engine/examples/ai_duel -p 'test_*.py'
```

The duel runner matches all 18 current DecisionContext variants explicitly.
Adding a variant now requires a corresponding change at compile time.
The same Agent answers synchronous prompts during priority and resolution.
Both decklists remain available. The policy uses the acting player's native
menu and public state. It does not inspect the opponent's hidden hand or
the library order to choose a response.

- Keep the trained heads for supported actions, burn targets and combat.
  Untrained optional priority actions generally yield to passing. The
  engine still owns mana payment. A rolled-back action clears the planned
  trick target and the agent passes on the next opportunity.
- Use deterministic defaults for optional effects, order, partition and
  proliferate. Respect number bounds, name restrictions, available colors,
  counter supplies and distribution minima. Use point costs and repetition
  limits for modes and options. Check object alternatives, relations,
  aggregate constraints and partial search permissions.
- Validate target groups together and backtrack when an earlier selection
  prevents a later one. Check combat declarations with the engine and use
  its default damage assignment when a proposed split fails validation.
  The reply estimator retains up to 31 creatures per side. Actual combat
  declarations still use the entire menu.

An unresolved mandatory decision sets awaiting_choice. The native runner
stops the game with an error instead of training on a guessed result.
A valid but expensive choice may also suspend. The generic search uses
16,384 units of work, at most 64 target roles and a separate 512-unit
combat repair budget. The driver caps priority calls at 1,024 and turn
steps at 4,096 per turn. The existing 80-turn limit still applies.

The regression games compile eight new sorceries and check effects after
a real turn. The options test compares 4,500 small weighted menus against
exhaustive enumeration. These checks cover response legality and recovery.
They do not establish strategic mastery of arbitrary decks. Version 13
uses the existing v12 checkpoint.

## Version 14 · Frontend decks and prompt learning

This experiment uses complete catalog mainboards and the native v13 driver
with the v12 weights. Reproduce from the repository root with an empty output
directory. Set V13 to the path of the unchanged v12 checkpoint.

```sh
set -eu
src=crates/ironsmith-engine/examples/ai_duel
out=target/ai-catalog
mkdir -p "$out"
cargo build --locked --release -p ironsmith-engine --example ai_duel
duel=target/release/examples/ai_duel
python3 "$src/catalog_decks.py" "$duel" "$out/decks.json"
python3 "$src/run_catalog.py" train "$duel" "$out/decks.json" "$V13" "$out/train.jsonl" --workers 3
python3 "$src/run_catalog.py" baseline "$duel" "$out/decks.json" "$V13" "$out/baseline.jsonl" --workers 1
python3 "$src/train_catalog.py" "$out/decks.json" "$out/train.jsonl" "$V13" "$out/v14.json"
python3 "$src/run_catalog.py" arena "$duel" "$out/decks.json" "$V13" "$out/arena.jsonl" --candidate "$out/v14.json" --workers 4
python3 "$src/report_catalog.py" "$out/decks.json" "$out/baseline.jsonl" "$out/arena.jsonl" > "$out/report.json"
```

The frontend asset sync uses the local catalog directory. The sampler
deduplicates complete 60-card mainboards within each format, requires supported
single-face layouts from cards.json and runs the strict compiler. It favors
simpler rules text, selecting the first eight distinct deck names per format.
It splits lists before play. Different deck names may represent similar
archetypes. Use the saved decks.json for an identical sample across catalog
updates. Do not infer format-wide performance from this small sample.

Games use two players, 20 life, seven initial cards, no mulligan or sideboard
and no tournament-specific match rules. A format determines the matchup.
The model receives both full decklists and the same public-state restrictions
as v13. It uses no opponent hand identities or library order. Private cards in
a native choice menu may be selected when the engine allows it.

A catalog worker reads one JSON array per line with the shuffle seed,
candidate seat (2 for baseline self-play) and a one-based prompt intervention
index (0 for normal play). A failed game is logged separately. The 25-second
deadline includes first-use compilation for each worker. Timings can vary
with the host. The runner restarts a timed-out worker.

The trace counts each decision callback, including ordinary priority,
combat and mana confirmation. Generic prompts include routine choices
without a second alternative. The five counts per category are total calls,
generic answers, menus with two distinct answers, neural answers and
selections of the second answer. Unsupported actions passed over inside
a priority menu are not separate prompts. Mana confirmation follows the
engine's default plan directly. The counters exclude aborted games in the
summary to avoid overweighting loops.

Training uses up to four alternative continuations per completed shuffle.
It samples across prompt families first. The trainer checks the original
choice prefix, acting seat, observed features and per-turn material history
through the intervention. A winner change dominates the label. Otherwise
the next two turn boundaries provide a weaker preference from life, hand
sizes and battlefield material. Exact ties weakly favor the original
answer. Failed or divergent replays are discarded. A separate 64-input,
32-hidden-unit network scores the second answer against the default.
At least four directional examples are required per trained family.
All earlier network weights stay frozen. The alternate answers are
bounded examples such as another valid target assignment, reversing
candidate order or accepting an optional action. This is a binary policy
with a deterministic fallback for the remaining cases.

An arena deal runs twice with the policy seats reversed while preserving
deck ownership and the shuffle. Only complete pairs enter the win comparison.
The exact sign test compares deals won by one policy in both seats, with
split results treated as ties. Repeated deck matchups limit the independence
of the observations. The matched fallback comparison uses deals for which
v13 self-play and both arena games finished. The baseline contributes both
seats in self-play and the candidate contributes one seat in each arena game.
