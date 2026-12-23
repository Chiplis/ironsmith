# IronSmith duel AI

This example uses the native engine to play seeded two-player games, records a
simple teacher's choices, learns to rank legal actions in PyTorch and runs the
result in Rust. A second network learns to evaluate post-combat boards from
completed self-play games. Expert iteration uses that evaluator to teach the
policy from searched combat plans. Everything runs locally without a card
database or external weights.

## Play locally and compare study checkpoints

Open **Lobby → Play vs AI**. Select a format, assign your deck, then
assign the AI a deck or leave its slot empty for a mirror match. You can
use catalog entries, saved decks or pasted lists. For Commander and Pauper
EDH, include a Commander section. Choose who starts and click **Start duel**.

[IronSmith](spellbench/LETHAL.md) plays the opponent seat. In a game,
use the player control menu to hand a seat to IronSmith or switch back
to manual play or automatic passing. The offline arena keeps the
[Ensemble](spellbench/ENSEMBLE.md), [Ace](spellbench/README.md), Guide Long
and Forge profiles for comparisons.

For engine games with more players, use
`ironsmith_duel_ai::ForgeController::new(seed)` as the decision maker.
Call `set_seat(player, ForgeProfile::Default, &deck)` for each seat before
the game to configure opening hands and profile preferences. Use
`set_simulation_seat(player, profile, &deck)` to enable search for an
individual seat. `search_counts(player)` returns the number of searches,
scored lines and decisions changed from the profile. Create a
fresh controller for each match. The browser duel remains a two-seat game.
See the [port scope, license and Java reference checks](forge/NOTICE.md).

Run the controller tests or compare a model against Forge on paired deals
from the repository root.

```sh
RUST_MIN_STACK=67108864 cargo test --locked -p ironsmith-engine --example ai_duel forge::
cargo run --release --locked -p ironsmith-engine --example ai_duel -- \
  --interactive arena 8 804742 crates/ironsmith-duel-ai/duel-v18.json forge
```

Use `study_checkpoint.py` to reconstruct the selected model from the
browser parameters and check a complete checkpoint and deck manifest.
The v95 archive contains separate empty panels for v84 and v95.
Previous v73 and v74 panels remain tied to their original checkpoints.

The match runs locally in the browser worker with two seats. Both original
decklists and commanders inform the policy. An opponent's unknown hand is
modeled from public information. The local deck loader reports substitutions
when a card cannot load. Deck construction and commander setup must still
pass the engine's checks.

The browser crate `ironsmith-duel-ai` and this example share `shared.rs`
and the turn runner's combat planning code. The browser embeds
`crates/ironsmith-duel-ai/duel-v18.json` and parses it on first use.
After changing the model or policy, rebuild the browser engine with
`./rebuild-wasm.sh` and run the following from the repository root.

```sh
cd web/ui
node --test tests/duel-ai.wasm.test.mjs tests/opponent-decision.test.js tests/goldfish-cleanup.test.js tests/play-workspace.browser.test.js
```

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
python3 "$src/report_catalog.py" "$out/decks.json" "$out/baseline.jsonl" "$out/arena.jsonl" --candidate "$out/v14.json" > "$out/report.json"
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
index (0 for normal play). A failed game is logged separately. The original v14 run used a 25-second deadline including
first-use compilation for each worker. The current default is 90 seconds. Timings can vary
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

## v15 expanded catalog and payment recovery

The expanded sample preserves the old 48 lists and their splits. It adds
eight training lists per original format and sixteen lists each for Commander
and Pauper Commander. Each of the eight formats has 12 training decks and four
held out. The manifest freezes card text and order. Catalog sampling favors
short, fully compilable single-face lists and distinct deck names or leaders.
It is a compatibility sample, not a tournament metagame distribution.

The two command-zone formats use two players and one public commander per
player. A 99-card library supplies each opening hand. The starting life and
commander damage limits are 40/21 and 30/16 respectively. This suite does
not cover multiplayer politics, partner choices, sideboarding or mulligans.
Both complete starting lists are public to the policies. Hidden opposing hand
identities and library order stay unavailable. Self-play snapshots are used
only by the simulator to restart an unchanged prefix, never as neural inputs.

The catalog driver bounds the cost of enumerating payment offers. Native
execution still has to authorize every payment. The agent cancels unfunded
and lethal-life plans. It remembers rejected routes per seat and turn,
including casting method. A rejected cast can try one different option when
available. If a mandatory target disappears or all mandatory options are disabled, the
engine validates the empty assignment and can roll back the cast. Independent
impossible prompts still fail closed. The agent passes after four visits to
the same coarse position for a physical card or sixteen plays of that
card per turn, including extra land plays. After 128 priority requests in
a turn it declines optional choices after eight repeated observations with the
same battlefield count, life totals, hand sizes, library sizes and graveyard
sizes for that player. These limits can interrupt a productive combo. A turn cap allows time
for control decks to draw out. An exhausted cap remains an incomplete game.

A specific native failure consuming a planned mana decision triggers a
bounded restart from the original shuffle. The runner declines the failing
plan on the same turn for the same seat, plan id and request hash. It can
remember at most three such keys. This is a harness workaround. Records show
discarded_plans, cycle_breaks and four payment counters in order, covering
rejections, retries, funding confirmations after retry and command-zone
funding confirmations. Confirmation alone does not imply resolution.

To run a new experiment, set V14 and V14_DECKS to the prior weights and
manifest. Use a new output directory. The archive also includes frozen data
for training the same weights without running the games again.

```sh
set -eu
src=crates/ironsmith-engine/examples/ai_duel
out=target/ai-catalog-v15
mkdir -p "$out"
cargo build --locked --release -p ironsmith-engine --example ai_duel
duel=target/release/examples/ai_duel
python3 "$src/expand_catalog.py" "$duel" "$V14_DECKS" "$out/decks.json"
play_catalog() {
    mode=$1
    name=$2
    shift 2
    python3 "$src/run_catalog.py" "$mode" "$duel" "$out/decks.json" "$V14" "$out/$name.jsonl" --timeout 90 --workers 4 "$@"
    python3 "$src/run_catalog.py" "$mode" "$duel" "$out/decks.json" "$V14" "$out/$name-final.jsonl" --retry-from "$out/$name.jsonl" --timeout 150 --workers 2 "$@"
}
play_catalog train train --offset 0
play_catalog train train2 --offset 1
play_catalog baseline baseline
python3 "$src/train_expanded.py" "$out/decks.json" "$V14" "$out/v15.json" "$out/train-final.jsonl" "$out/train2-final.jsonl"
play_catalog arena arena --candidate "$out/v15.json"
python3 "$src/report_catalog.py" "$out/decks.json" "$out/baseline-final.jsonl" "$out/arena-final.jsonl" --candidate "$out/v15.json" --predecessor "$V14" > "$out/report.json"
```

The two schedules rematch all 96 training decks. Together they produce 576
opening deals. Up to four continuations invert one v14 decision each. The
trainer checks v14's original choices and reverses the label when the first
run already selected the second answer. A retried deal always replaces the
whole group, including all training branches or both evaluation seats.
The primary comparison uses six shuffles per held-out matchup with seat
reversal. A timeout never counts as a draw or a loss.

Only the prompt network changes. The trainer compares a new initialization
and two learning rates starting at v14. Each configuration trains for 50
epochs and is scored on the training formats one at a time with that format
omitted. Winner-changing examples count twice in configuration selection.
These scores are for selection. The independent test is full-game play on
the 32 held-out lists. Exact sign tests treat shuffles as independent.
Repeated matchups and rare differences between policies limit precision.

## v16 joint strategy training

The native `strategy` worker uses v15 self-play and the same two-seat deck
rules as the expanded catalog. The actor always receives both full starting
lists, its own private information and the public game. Neither the opponent's
hand identities nor library order go into ranking or board inputs. Branches
reuse simulator checkpoints only before their scheduled choice. They are
offline training examples and never enter the evaluation policy.

A replay changes one card-priority choice or one coordinated attack. Standard
prompt answers continue to use the v15 prompt network. Within a turn the
recorder samples at most one land menu and one other priority menu. It favors
a second spell over passing and never asks a player to miss a lone land drop.
Attack alternatives come from the same bounded declaration generator. The
engine still validates costs and declarations. A changed proposal need not
result in a different executed action, and equal outcomes are possible.
The trainer checks the entire earlier choice sequence, board snapshots from
earlier turns and material history through the intervention. Failed branches
supply no labels. A changed winner gives the strongest preference.

The three networks start at v15. Each optimizer step fits the following tasks.

* Learn the current active player's chance of winning from postcombat public
  board states. The shared prefix of each replay is counted once. Each
  snapshot has weight one divided by its trajectory length, with a minimum
  divisor of eight to avoid overweighting short continuations.
* Rank card-priority actions, including spell order and land selection. For
  unchanged outcomes, the signal combines material and changes in the value
  model's predictions over the next two turns, from the acting seat's
  perspective. The trainer detaches those predictions from the gradients.
* Rank whole attack plans using the planner and the value of projected boards.
  Both networks receive gradients from the attack comparisons. A penalty
  discourages large changes to existing preferences.

The validation split uses the final four training lists per format, with
every opponent and branch in the same group. Choose among 12, 36 and 72 epochs
using board log loss plus 0.22 times the sum of the two pairwise losses.
Refit from the same checkpoint on all training groups. The external test uses
the separate 32 evaluation lists.

Versioned inference keeps earlier models on their original scoring path. For
v16 the three retrained heads clip normalized features to [-6,6]. The game
itself has no new stat limits. For each attack v16 keeps 55% of the existing
response-aware estimate. The other 45% is the sigmoid of the new public value
logit plus a planner adjustment. The adjustment is the difference from the
highest planner score divided by four, floored at -3. The highest-ranked plan
keeps the existing 0.03 bonus. Projected lethal lines retain precedence. This
is a fast estimate with the original response and blocking models frozen.

### Reproduce v16

Start from the frozen manifest and checkpoints supplied in the run archive.
For a new native run, set `duel` to the compiled example, `src` to this source
directory and `out` to a new directory containing decks.json, v14.json and
v15.json. Run from the repo root. The commands below use longer timeouts on
the retry pass. A failed shuffle replaces its entire group of branches or
both seats, even if one game already completed.

```sh
set -eu
catalog_run() {
    task=$1
    name=$2
    version=$3
    shift 3
    python3 "$src/run_catalog.py" "$task" "$duel" "$out/decks.json" "$out/v$version.json" "$out/$name.jsonl" --workers 3 --timeout 120 "$@"
    python3 "$src/run_catalog.py" "$task" "$duel" "$out/decks.json" "$out/v$version.json" "$out/$name-final.jsonl" --workers 2 --timeout 200 --retry-from "$out/$name.jsonl" "$@"
}
catalog_run strategy train 15 --deals 4 --offset 2 --probes 3
catalog_run strategy trainb 15 --deals 2 --offset 3 --probes 4
python3 "$src/train_strategy.py" "$out/decks.json" "$out/v15.json" "$out/v16.json" "$out/train-final.jsonl" "$out/trainb-final.jsonl"
catalog_run evaluate-boards boards 15
for version in 14 15; do
    catalog_run baseline "reference$version" "$version"
    catalog_run arena "arena$version" "$version" --candidate "$out/v16.json"
    python3 "$src/report_catalog.py" "$out/decks.json" "$out/reference$version-final.jsonl" "$out/arena$version-final.jsonl" --candidate "$out/v16.json" --predecessor "$out/v$version.json" > "$out/report$version.json"
done
python3 "$src/report_strategy.py" "$out" > "$out/results.json"
```

The fixed-board diagnostic uses v15 playing both seats. Before scoring, it
checks the winner, turn and material trace against normal v15 play. Each
game contributes equally to the Brier score and log loss. Both are better
when smaller. The win comparison uses actual native games, with the candidate
playing each side of the same seeded deal against each predecessor. The
number of attack changes measures the final value blend relative to using
the new planner with the old projection path on the same menu.

## v17 multi-turn search and expert iteration

Two separate paths let us measure the search and its student.

* `coach` generates training examples on the training split. Both players
  start with the same model. At an eligible first main phase or attack step
  on turns 3 through 14 the active player can compare two choices. Search
  considers up to two priority decisions and two attack plans per seat and
  stops collection at six accepted decisions or the end of turn 14. The
  training records are partial trajectories. They do not measure win rate.
* `search-arena` turns on the same search for just the candidate seat and
  finishes the game normally. With v16 on both sides this isolates the
  effect of search. The normal `arena` path uses the fast actors only.

Both lists, the player's own hand and public zones define the sampling pool.
The search replaces both libraries and the opponent's hand in a clone using
two deterministic shuffles of that pool. It skips inconsistent counts and
face-down cards in play, exile or the command zone. Sampling assumes a
uniform distribution among remaining cards. It does not reconstruct earlier
reveals, top-of-library knowledge or the history of cards kept in hand.

Each sample runs four plans. A plan keeps or changes the current choice,
then keeps or changes the next eligible choice of the same family on turn
T+2. Each simulation uses the incumbent policy for all other decisions,
including the opponent's turn. If the follow-up is unavailable there is no
second intervention. A terminal result scores 1, 0.5 or 0. Otherwise the
v16 evaluator scores the public board after the next combat. These estimates
can be wrong. The line comparison uses the mean across worlds for each plan,
then the better of the two follow-up rules per opening choice. A change
requires a margin above 0.012. Only the first action is applied, and only
when the live menu matches all sampled menus. The next search replans.
The horizon assumes normal alternating turns. An extra or skipped turn can
remove the planned follow-up. Normal timing and payment checks still apply.

The first fit starts with v16. The student generates the next trajectories
and provides both rollout policies. The second fit starts with that student
and replays both sets of lessons. Models for card priority and whole attacks
learn weighted pairwise preferences. Differences within 0.012 are neutral.
A penalty anchors predictions to the prior model. Value, responses, blocking,
prompt handling and timing remain frozen. For attack training the proxy
uses the planner logit divided by four plus the frozen projected board logit.
The complete live attack blend also includes the response prior and bonuses.
Agreement on fixed pairs is a diagnostic and does not measure win rate.

Each fit selects 0, 8, 24 or 48 updates separately per actor using pair loss
on the last four training lists in each format, then refits on all training
lists. These groups are for tuning, since the previous model can already have
seen them. The 32 test lists are excluded from both rounds.

### Reproduce v17

For an offline check, set `src` to this directory and `out` to the extracted
`evidence` folder. The final three lines below regenerate the summary and
run the tests. To repeat the fits, choose new output filenames because the
trainer refuses to overwrite existing checkpoints. For a fresh native run,
use a new `out` containing the frozen decks.json, v15.json and v16.json,
and set `duel` to the native example binary.

```sh
set -eu
run_catalog_v17() {
    task=$1
    name=$2
    prior=$3
    shift 3
    python3 "$src/run_catalog.py" "$task" "$duel" "$out/decks.json" "$out/$prior.json" "$out/$name.jsonl" --workers 4 --timeout 150 "$@"
    python3 "$src/run_catalog.py" "$task" "$duel" "$out/decks.json" "$out/$prior.json" "$out/$name-final.jsonl" --workers 2 --timeout 220 --retry-from "$out/$name.jsonl" "$@"
}
run_catalog_v17 coach first v16 --deals 2 --offset 0
python3 "$src/train_coach.py" "$out/decks.json" "$out/v16.json" "$out/round1.json" "$out/first-final.jsonl"
run_catalog_v17 coach second round1 --deals 3 --offset 1
python3 "$src/train_coach.py" "$out/decks.json" "$out/round1.json" "$out/v17.json" "$out/first-final.jsonl" "$out/second-final.jsonl"
run_catalog_v17 search-arena search v16 --candidate "$out/v16.json" --deals 2
python3 "$src/run_catalog.py" search-arena "$duel" "$out/decks.json" "$out/v16.json" "$out/extended.jsonl" --candidate "$out/v16.json" --deals 6 --workers 4 --timeout 240 --retry-from "$out/search-final.jsonl"
python3 "$src/run_catalog.py" search-arena "$duel" "$out/decks.json" "$out/v16.json" "$out/extended-final.jsonl" --candidate "$out/v16.json" --deals 6 --workers 2 --timeout 330 --retry-from "$out/extended.jsonl"
for version in 15 16; do
    run_catalog_v17 baseline "reference$version" "v$version"
    run_catalog_v17 arena "arena$version" "v$version" --candidate "$out/v17.json"
done
python3 "$src/report_coach.py" "$out" > "$out/summary.json"
python3 -B -m unittest discover -s "$src" -p 'test_*.py'
RUST_MIN_STACK=67108864 cargo test --locked -p ironsmith-engine --example ai_duel -- --test-threads=1
```

## Local v18 policy

Use `challenger.json` (published as `duel-v18.json`) for full v18. It uses the
v16 neural heads with resources and tactics enabled, spare-mana activations
enabled and both combat bits set. Across 448 paired-seat games the full
build went 280–168 against v16. The next student went 60–68 against full
v18 and remains experimental. The new options require this updated binary.

### Local policy trials after v17

The local candidate retains the v16 neural heads. Four optional settings
control which additional decisions the native runner handles. Existing
weight files default to the earlier fast path. Older executables can ignore
these fields, so build this version of the example before using the bundle.

* `resources` compares colored sources using the player's hand, own open list
  and current lands. It recognizes untargeted fetch activations from compiled
  costs and effects. During a legal search it ranks only the land cards
  offered by the engine, independent of the order in which they appear.
* `tactics` considers single-target counters, damage, removal, pumps and
  discard. A known intent can use any valid single target. Spell scoring
  otherwise uses the existing networks. It can still misread complex effects.
* `engines` tries selected activated abilities in the second main phase when
  the normal policy would pass. Each physical source gets at most one attempt
  that turn. This includes card draw, tokens and some loyalty abilities.
* `battle` is a bit mask. Bit 0 compares blocks and bit 1 compares attacks.
  It uses current characteristics, explores up to two blockers per attacker
  and keeps up to 16 partial assignments per step. The approximation covers
  direct combat damage including the two strike steps. It omits tricks,
  triggers and other rule changes. The engine validates declarations.

The independent `search-deep` experiment uses the v17 four-plan rollout with
a horizon of six turns instead of two. It still varies only the first and
next eligible choices and evaluates nonterminal positions with the same
board model. It does not enable live search in a normal arena.

### Reproduce the local comparison

Use the frozen manifests in the run archive for the exact comparison.
Alternatively generate `fresh.json` with the following command from the
repository root. The selection excludes all prior mainboard and leader
combinations and takes eight new lists per format. Changing the local catalog
or compiler may change the selected lists.

```sh
src=crates/ironsmith-engine/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
duel=target/release/examples/ai_duel
python3 "$src/expand_catalog.py" "$duel" "$out/decks.json" "$out/fresh.json" --fresh-only
```

Set `out` to a new directory containing decks.json, fresh.json, v16.json and
v17.json. The preparation command checks that no fresh list duplicates an
old one, then reconstructs the model files from the two checkpoints.
The development manifest schedules only original training decks. Its local
`test` tag selects the arena role. Keep those games separate from external
evaluation.

```sh
set -eu
python3 "$src/local_policy.py" "$out"
run_local_trial() {
    manifest=$1
    name=$2
    base=$3
    challenger=$4
    deals=$5
    offset=$6
    python3 "$src/run_catalog.py" arena "$duel" "$out/$manifest.json" "$out/$base.json" "$out/$name.jsonl" --candidate "$out/$challenger.json" --deals "$deals" --offset "$offset" --workers 3 --timeout 240
    python3 "$src/run_catalog.py" arena "$duel" "$out/$manifest.json" "$out/$base.json" "$out/$name-final.jsonl" --candidate "$out/$challenger.json" --deals "$deals" --offset "$offset" --workers 2 --timeout 350 --retry-from "$out/$name.jsonl"
    python3 "$src/report_local.py" "$out" "$manifest" "$name" "$base" "$challenger" --deals "$deals" --offset "$offset" > "$out/$name-report.json"
}
run_local_trial development weights candidate transfer 1 2
run_local_trial development advanced candidate challenger 1 4
run_local_trial decks historical v16 candidate 6 0
run_local_trial fresh freshcheck v16 candidate 4 0
run_local_trial decks dueltest candidate challenger 6 1
run_local_trial fresh challengertest candidate challenger 2 1
run_local_trial decks previous v16 challenger 6 0
run_local_trial fresh maximum v16 challenger 4 0
python3 "$src/time_policy.py" "$duel" "$out/decks.json" "$out/v16.json" "$out/challenger.json" > "$out/cost.jsonl"
python3 "$src/time_policy.py" "$duel" "$out/decks.json" "$out/v16.json" "$out/candidate.json" > "$out/timing.jsonl"
```

The first two comparisons are for model selection. The third uses the
previous holdout. The fourth uses entirely new lists. The fifth tests the extra combat and activation options against the fast policy on different historical pairings. The sixth changes opponents on the fresh lists, and the final two test the additional modules against v16. The summary checks the
seed, pairing and both seats, verifies prompts and excludes incomplete
pairs from win records. A retry repeats both seats of the same deal. Recovery
for a known invalid mana activation discards the interrupted state and
restarts from the same shuffle, declining just the failed payment plan. The
same rule applies to both players. The reported interval resamples entire
deck matchups within each format, keeping their shuffles together.


The full v18 checkpoint corresponds to challenger.json. In the direct
comparison the lighter build is candidate.json. To repeat the subsequent
training pass with the same seed schedule, generate two partial trajectories
per matchup from the original training split and fit one student. Use a new
output directory for repeated runs. If a process fails, replay whole failed
deals using the retry option before fitting.

```sh
python3 "$src/run_catalog.py" coach "$duel" "$out/decks.json" "$out/challenger.json" "$out/learn.jsonl" --deals 2 --workers 6 --timeout 230
python3 "$src/run_catalog.py" coach "$duel" "$out/decks.json" "$out/challenger.json" "$out/learn-final.jsonl" --deals 2 --workers 2 --timeout 300 --retry-from "$out/learn.jsonl"
python3 "$src/train_coach.py" "$out/decks.json" "$out/challenger.json" "$out/student.json" "$out/learn-final.jsonl"
run_local_trial decks studenttest challenger student 4 2
```

## Experimental duel policies v19 through v24

Classic (v18) remains selectable in the Lobby. Fast, Strong and Expert use
the same v24 checkpoint. Their names describe compute budgets. A successful
fit or a larger budget does not establish stronger play.

* **v19** adds a single attention head over compiled card features. Each
  token contains 64 floats. The first 16 describe zone, controller, damage,
  attachments, targeting, an approximate affordability flag and current
  stats. Ten columns describe cost, stats and types. The remaining 38 are
  signed feature hashes. Both original lists contribute a mean token.
  Forty-eight global features include public resources and combat keywords.
  This is a lossy representation. It retains the last eight graveyard
  cards per player and eight exiled cards, skips oversized boards and
  declines samples with face-down cards. An affordability flag counts
  untapped lands. The engine still determines legality and payments.
  The first experiment compares two actions in one sampled position.
* **v20** adds single-observer PUCT. The root considers the policy's
  preferred spell, up to two other distinct spells and passing. It shares
  sampled worlds for the first comparison. Each sample rebuilds libraries
  and the other hand from the open lists and public zone counts. Only
  the observer's decisions are tree nodes. The simulated other seat uses
  a policy with access to its own sampled hand. Downstream nodes are keyed
  by the preceding choices and observed position and menu. The search
  starts in an empty-stack precombat main phase and scores the board
  entering the next main phase. Failed rollouts supply no value.
* **v21** considers sequences of up to five choices, including attack plans
  and postcombat spells. It can replay a continuation only while the
  observation and menu still match. For ordinary small combat, alpha-beta
  uses an outer maximizing attack choice and minimizing block replies.
  Up to four attackers and four distinct blockers are considered, with
  one assignment per blocker. The bound applies only to the direct-damage
  approximation in battle.rs. Triggers, tricks, special block requirements
  and unrestricted damage assignment can change the outcome. The engine
  validates declarations. Large positions retain the v18 planner.
* **v22** rolls through the opponent's turn. Six smoothed odds ratios
  learned from own end-step hands adjust sampling without replacement for
  affordable instants. Public untapped land counts and hand size select
  the bucket. The model does not infer a specific held card or track all
  prior reveals. Sampling fails closed if the reconstructed pool disagrees
  with the number of unknown cards.
* **v23** fits a 160-input priority head to root visits and retrains the
  evaluator on completed outcomes. league.py can repeat self-play, fit,
  tournament and promotion against a rotating population. The optional
  aggro and control opponents are manually biased training opponents.
  Promotion requires a complete paired tournament, a positive point margin
  and a one-sided paired sign test below 0.05. Repeated tests and shared
  matchups limit statistical interpretation. Confirm on fresh lists.
* **v24** blends the visit distribution with softmax of root values and
  upweights decisions where a different action has higher estimated value.
  Fast uses only the distilled preference and tactical solver. Strong and
  Expert allow four and twelve simulations respectively on up to three
  qualifying decisions per game. Remaining decisions use the fast path.
  Training allows five searches. Timer or node targets for larger budgets
  should be based on actual device measurements. Native checkpoints can
  set planner.simulations up to 1024. These builds have no wall-clock
  guarantee for an individual rules-engine step.

### Training and tournaments

Use Python with PyTorch, the native example, and the v18 catalog manifest
with its original train/test flags. Each output path must be new. A fork
changes the first eligible precombat spell decision from turn three onward
and plays to game end. Baseline and changed branches share a validation
partition. The validation split is for early stopping and varies as new
deals enter the training corpus. Tournament lists are excluded by both
the native worker and the trainer.

```sh
set -eu
src=crates/ironsmith-engine/examples/ai_duel
base=crates/ironsmith-duel-ai/duel-v18.json
cargo build --locked --release -p ironsmith-engine --example ai_duel
bin=target/release/examples/ai_duel
out=$(mktemp -d)
decks=/path/to/evidence/decks.json
v16=/path/to/evidence/v16.json
python3 "$src/roadmap.py" positions "$bin" "$decks" "$base" "$base" "$out/base.jsonl" --pairs 2
python3 "$src/roadmap.py" positions-alt "$bin" "$decks" "$base" "$base" "$out/fork.jsonl" --pairs 2
for v in 19 20 21 22; do
    budget=6
    if [ "$v" = 19 ]; then budget=2; fi
    python3 "$src/train_roadmap.py" "$base" "$out/v$v.json" "$out/base.jsonl" "$out/fork.jsonl" --version "$v" --simulations "$budget"
done
python3 "$src/roadmap.py" positions "$bin" "$decks" "$base" "$out/v22.json" "$out/expert.jsonl" --round 1
python3 "$src/train_roadmap.py" "$base" "$out/v23.json" "$out/base.jsonl" "$out/fork.jsonl" "$out/expert.jsonl" --version 23 --simulations 6
python3 "$src/roadmap.py" positions "$bin" "$decks" "$v16" "$out/v23.json" "$out/population.jsonl" --round 2
python3 "$src/train_roadmap.py" "$base" "$out/v24.json" "$out/base.jsonl" "$out/fork.jsonl" "$out/expert.jsonl" "$out/population.jsonl" --version 24 --simulations 0
python3 "$src/roadmap.py" tournament "$bin" "$decks" "$base" "$out/v24.json" "$out/arena.jsonl" --round 4
python3 "$src/roadmap.py" report "$out/arena.jsonl"
python3 "$src/league.py" "$bin" "$decks" "$base" "$out/v23.json" "$out/league" --population "$v16" --specialists --rounds 4 --history "$out/base.jsonl" "$out/fork.jsonl" "$out/expert.jsonl" "$out/population.jsonl"
```

The browser embeds only the planner object from v24 alongside the
unchanged v18 weights. The loader checks dimensions, bounds and PyTorch
parity vectors before accepting either network. Use the repository's
usual WASM build after changing the checkpoint. Run the Rust example tests,
the Python unittest suite here, and web/ui/tests/duel-ai.wasm.test.mjs.
The league writes its champion path locally. It never replaces the Lobby
default or the packaged weights automatically.

## v25 outcome-based self-play

The native experiment freezes v24 Fast and learns a small network that predicts
the change in final game points if the acting player takes a specific alternative.
Both seats start with v24 Fast. The worker samples decisions across both seats
and four categories without consulting the winner. Choices include another
main-phase cast or pass, a different attack or block plan and a different
hostile target. At most one eligible spell choice per main phase is sampled.
This covers a subset of decisions. It does not enumerate all legal lines.

The training worker saves the original game every four turns and replays from
the last checkpoint preceding each selected choice. Each branch forces exactly
one change, then uses the frozen policy for both players. A matching menu prefix,
the intended alternative and a complete result are required. Payment-plan
restarts, failed branches and unfinished games supply no labels. The live
network receives 116 features describing the public board, the turn and
available mana, the decision type and the two choices. The base policy retains
access to both starting deck lists. The result and the shuffled deck order
stay out of the live input.

For a win, draw or loss the acting player receives 1, 0.5 or 0 points.
The target is the alternative's points minus the original points. Training
weights each example by 1 + 9 times the absolute change. Four small ReLU
regressors are averaged into one portable 32-unit network. Five-fold validation
keeps all deals from the same unordered matchup together. The model selects a
separate minimum score for each decision category using validation predictions,
penalizing frequent overrides and requiring at least three decisive examples
and two gains. A threshold of 100 disables a category. These validation results
are for model selection. The seat-swapped tournament is the independent test.

To reproduce the experiment, extract the run archive and set `run` to the
directory containing the manifests and full JSON checkpoints. Use an empty
output directory. Run these commands from the repository root with PyTorch
installed. The example uses two-player games even in the Commander formats.

```sh
src=crates/ironsmith-engine/examples/ai_duel
bin=target/release/examples/ai_duel
out=$(mktemp -d)
cargo build --locked --release -p ironsmith-engine --example ai_duel
collect_games() {
    file=$1
    shift
    python3 "$src/outcome_games.py" impact "$bin" "$run/decks.json" "$run/v24.json" "$run/v24.json" "$out/$file.jsonl" "$@"
}
collect_games train0 --pairs 2 --deals 4 --limit 8
collect_games train1 --offset 1 --pairs 6 --deals 3 --limit 8
collect_games mirror --offset 2 --pairs 4 --mirrors --deals 3 --limit 10
python3 "$src/train_outcome.py" "$run/decks.json" "$run/v24.json" "$out/v25.json" "$out/train0.jsonl" "$out/train1.jsonl" "$out/mirror.jsonl"
python3 "$src/report_outcome.py" manifest "$run/decks.json" "$run/fresh.json" "$out/test.json"
for version in 18 24; do
    python3 "$src/outcome_games.py" tournament "$bin" "$out/test.json" "$run/v$version.json" "$out/v25.json" "$out/vs$version.jsonl" --workers 3 --offset 8 --pairs 6 --deals 2 --timeout 240
    python3 "$src/report_outcome.py" report "$bin" "$out/test.json" "$run/v$version.json" "$out/v25.json" "$out/vs$version.jsonl" > "$out/vs$version.report.json"
done
```

The training schedule can be partitioned with `--formats` and recombined by
concatenating disjoint JSONL files. Duplicate deals are rejected. The evaluation
manifest rejects training main decks and repeated lists. Both opponents face
the same 48 deck pairings, two shuffles per pairing, with both assignments of
the candidate to seats. The audit checks hashes and rejects incomplete schedules.
Use the matchup-level two-sided sign test when reporting the result. Deals
sharing a pair or branches sharing a starting game are correlated. A single
winning continuation can depend on future draws and does not establish that
the choice is generally stronger. This experiment leaves the Lobby unchanged.

For the December v25 run, the control used the identical schedule with v24
Fast in the candidate seat and v18 as the opponent. The original schedule
hit an engine error in Modern. The original reports preserve the error and
return a nonzero exit status. The archive includes a second audit on deals
that completed in all three comparisons, plus a supplemental set using the
next common shuffle for each affected matchup. Replacement selection uses only
completion status. All three comparisons use the same substitutions.

To repeat this audit after the commands above, save the control tournament as
`control18.jsonl` and its report as `control18.report.json`. Copy the three raw
tournament logs and reports into a fresh directory alongside `duel` (the native
example executable), `test.json`, `v18.json`, `v24.json` and `v25.json`.
Set environment variable `d` to the absolute path of this directory and `a` to
the absolute path of the example source directory. From the extracted run
archive run `python3 ablate.py 3`. It calls `supplement.py` and then compares
each changed game against the same deal with the new layer disabled, reusing
the v24 Fast versus v18 controls. For the v24 Fast opponent, the control is
v24 Fast on both sides. Do not count the same changed deal against two
opponents as independent evidence.

## v26 sampled continuations and v27 human pilot

The local Lobby offers **Experimental · v27** as an opt-in two-player opponent.
It uses v24 Fast plus the v26 outcome weights, an opening-hand heuristic and
a small set of explicit v27 card sequences. The optional rules cover selected hand-to-battlefield effects,
precombat Sneak Attack activations, reanimation with life costs and searching
for missing combo pieces. These are incomplete expert rules. Passing a test
for one line does not imply the bot can pilot the surrounding archetype.

### What changes during training

Use the v25 archive for the baseline and self-play logs. The belief worker
replays the original game to the requested decision step. It samples both
future libraries and the opponent's hand from the starting lists minus known
cards, preserving our own hand. One world is uniform and two change the
relative sampling weight of affordable opposing instants to 1.75 and 0.75.
The two branches share the same world. The runner checks all earlier
observations and the chosen decision, discards any mismatch or incomplete
pair and then plays to a result using the frozen v24 Fast policy. This sampler
does not reconstruct all information from earlier reveals, searches or
scry decisions. It rejects inconsistent public counts and face-down states.

The sampling schedule takes one uniformly selected decisive fork from each
starting game with a reversal, and one unchanged spell, attack or block
from each unordered pairing where available. Selection favors informative
positions, so these frequencies do not estimate the population reversal rate.
At least two valid samples are needed to replace a label. The new target is
the mean change in game points across the original and accepted samples.
Each fork is still one training row. Both assignments of a deck pair stay in
the same cross-validation fold.

The opening policy is independent of that neural fit. It checks mana
sources, cheap action and card draw, and can take up to two paid London
mulligans. For each redraw it scores possible retained hands by mana
development, colors and curve. The native two-player benchmark uses a
separate deterministic redraw stream per player. The Lobby supplies its
own pregame shuffle and legal prompts.

### Local reproduction

Set `old` to the v25 archive, `out` to a fresh directory and run from the
repository root with Python 3 and PyTorch. The existing v25 candidate file
is the full checkpoint. The two v26 variants differ only in the outcome
head. Rebuild before collecting data. Archived logs carry hashes of the
exact workers that produced them, so use freshly generated logs for a
fresh build's audit.

```sh
src=crates/ironsmith-engine/examples/ai_duel
bin=target/release/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
python3 "$src/resample.py" "$bin" "$old/decks.json" "$old/v24.json" "$out/worlds.jsonl" "$old/train0.jsonl" "$old/train1.jsonl" "$old/mirror.jsonl"
python3 "$src/train_outcome.py" "$old/decks.json" "$old/v24.json" "$out/v26.json" "$old/train0.jsonl" "$old/train1.jsonl" "$old/mirror.jsonl" --worlds "$out/worlds.jsonl" --opening
python3 "$src/strategy_pool.py" "$bin" "$out/pool.json" "$old/decks.json" "$old/test.json"
python3 - "$old" "$out" <<'PY'
from pathlib import Path
import json,sys
old,out=map(Path,sys.argv[1:])
for base,name,patch in [(old/'v25.json','v26a',dict(opening='london-v1',outcome_version=26)),(out/'v26.json','v27',dict(sequences='lines-v1',outcome_version=27))]:
    with (out/(name+'.json')).open('x') as f:
        json.dump({**json.loads(base.read_bytes()),**patch},f,separators=(',',':'))
PY
run_strategies() {
    file=$1
    shift
    python3 "$src/strategy_bench.py" play "$bin" "$out/pool.json" "$@" "$out/$file.jsonl"
    python3 "$src/strategy_bench.py" report "$bin" "$out/pool.json" "$@" "$out/$file.jsonl" > "$out/$file.report.json"
}
run_strategies opening "$old/v25.json" "$out/v26a.json" --round 0
run_strategies both "$old/v25.json" "$out/v26.json" --round 1
run_strategies challenge "$out/v26.json" "$out/v27.json" --round 2 --focus combo
python3 "$src/isolate_openings.py" "$bin" "$out/pool.json" "$old/v25.json" "$out/v26a.json" "$out/v26.json" "$out/both.jsonl" "$out/isolation.jsonl"
python3 "$src/human_panel.py" prepare "$out/pool.json" "$out/v27.json" "$out/human"
python3 "$src/human_panel.py" report "$out/pool.json" "$out/v27.json" "$out/human"
```

### Interpreting the scores

The strategy pool uses conservative deck-name rules, excludes prior training
and test main decks and freezes the selected cards before evaluation.
Labels are approximate, especially for hybrid decks. Each full round pairs
lists in a cycle within a format. Every deck plays once in each position.
A focused round retains every pairing containing the specified strategy.
The native simulator reverses the deck indices on odd seeds. Use
`deck_at(pair, seed, seat)` when assigning outcomes to decks.

Each deal runs the baseline on both sides, then puts the challenger in each
seat in turn. Compare its game points with those of the same seat in the
control. Raw win rates by strategy are confounded by deck strength.
Exclude incomplete triples as a whole. Rounds use different shuffles.
The opening ablation repeats the exact second-round mulligans with the
v25 head and uses the paired control for unchanged opening hands.

The human panel uses 24 pseudonymous participants by default, with one
game per strategy per participant and balanced starting positions. Include
only independently recruited real players in the designated cohort.
Document each result locally with its own game record. The audit checks
file identity, assignments, evidence reuse and completeness. A person
still needs to verify the records and participant eligibility. The
simultaneous one-sided bounds are a conservative screen for parity. The
script assumes independent participants within each strategy and fixed
assignments. No human strength claim follows from AI-only results.

### Native experiments after the v27 pilot

Freeze v27 for human games. The two optional models below are separate
experiments over the same parent. Neither changes the default Lobby AI.

* v28 sequences Thassa's Oracle with Demonic Consultation, proposes cards
  for a Doomsday selection and tries to fund Seize the Storm using rituals.
  The scripted games have deterministic hands without opposing interaction.
  The policy does not solve Doomsday pile order or guarantee colored mana.
* v29 picks between legal counters using estimated card cost, flexibility
  and opposing untapped lands plus floating mana. It sometimes lets a
  cantrip resolve. The land estimate can be wrong, e.g. with utility lands.
  The model keeps the original v27 combo policy.

Continue in the same shell as the v26 commands. The second manifest excludes
the first manifest as well as the earlier training and evaluation lists.

```sh
run_strategies classic "$old/v18.json" "$out/v27.json" --round 3
python3 "$src/strategy_pool.py" "$bin" "$out/fresh.json" "$old/decks.json" "$old/test.json" "$out/pool.json" --limit 3
python3 - "$out" <<'PY'
from pathlib import Path
import json,sys
p=Path(sys.argv[1])
for v, delta in [(28, dict(finishers="finishers-v1")), (29, dict(reserve="counter-v1"))]:
    data=json.loads((p/"v27.json").read_bytes())
    with (p/f"v{v}.json").open("x") as f:
        json.dump(dict(data, outcome_version=v, **delta), f, separators=(",",":"))
PY
run_focus() {
    file=$1
    manifest=$2
    base=$3
    model=$4
    turn=$5
    subset=$6
    for mode in play report; do
        python3 "$src/strategy_bench.py" "$mode" "$bin" "$out/$manifest.json" "$base" "$out/$model.json" "$out/$file.jsonl" --round "$turn" --focus "$subset" >"$out/$file.$mode.json"
    done
}
run_focus development pool "$out/v27.json" v28 4 finishers
run_focus confirmation fresh "$out/v27.json" v28 5 finishers
run_focus confirmation2 fresh "$out/v27.json" v28 6 finishers
run_focus counter pool "$out/v27.json" v29 7 control
run_focus counter2 fresh "$out/v27.json" v29 8 control
run_focus same fresh "$old/v24.json" v27 9 paired
python3 "$src/human_panel.py" prepare "$out/fresh.json" "$out/v27.json" "$out/paired" --paired
python3 "$src/human_panel.py" report "$out/fresh.json" "$out/v27.json" "$out/paired"
```

The paired schedule uses two different decks from the same strategy and
format. Two independently assigned participants exchange the decks and
starting seats across separate games with fresh shuffles. Each strategy
has equal starts for humans and the AI, and the starting deck stays fixed
within each pair. Randomly assign players to codes before playing. Record
engine failures and substitutions. Use exact lists only. Do not count
a game with substituted cards as a valid completion.

The paired AI benchmark copies deck assignments only, using the standard
24-player schedule and seed 26019. It runs each deal at a fixed shuffle
with both assignments and a baseline control. It reads no human results.
Neither experiment demonstrates general play strength outside these lists.

### Opening-hand reference and v30

The native `openings` command samples seven distinct physical cards per hand
with the seeded generator. It measures v27 and the stricter first-seven
policy on the same draws. Its seed for each list is the input seed XOR
the list index. Only the resulting seven cards enter the decision.
The public data in `opening_reference.py` is a frozen snapshot of aggregate
MyMTGO hand sizes. The script matches format and catalog name exactly.
Individual 60-card lists, sideboarding, opposing decks and player skill
can differ. Treat the rates as descriptive. Agreement with them is
insufficient to validate a mulligan strategy.

The v30 experiment starts from v27 and requires a playable early spell in
short-mana hands, more action with one mana and cheap draw with five lands.
Unrecognized mana sources are treated as flexible. This estimate can miss
tapped lands, repeated colored costs, special land combinations and the
value of particular cards. The stricter checks only apply before a redraw.
There is no hidden opponent information or aggregate rate in this rule.

```sh
"$bin" openings "$out/pool.json" 20000 31000000 $(seq 0 95) > "$out/openers-pool.ndjson"
"$bin" openings "$out/fresh.json" 20000 32000000 $(seq 0 81) > "$out/openers-fresh.ndjson"
python3 "$src/opening_reference.py" "$out"/openers-*.ndjson > "$out/reference.json"
python3 - "$out" <<'PY'
from pathlib import Path
import json,sys
p=Path(sys.argv[1])
with (p/"v30.json").open("x") as f:
    json.dump(dict(json.loads((p/"v27.json").read_bytes()), outcome_version=30, opening="curve-v1"), f, separators=(",",":"))
PY
for mode in play report; do
    python3 "$src/strategy_bench.py" "$mode" "$bin" "$out/fresh.json" "$out/v27.json" "$out/v30.json" "$out/curve.jsonl" --round 10 > "$out/curve.$mode.json"
done
```

### v31–v33 land assembly and alternative plans

These optional native variants inherit v27. The Lobby pilot stays pinned to
the older parameters. v31 uses the three named Urza lands to prioritize
distinct land drops, Expedition Map, and finding an absent piece from an
offered search. A repeated land in hand does not count as a new piece.
The engine still validates payments. The planner approximates two available
mana with untapped lands and floating mana. It does not model every mana rock,
tax, nonproducing land, extra land drop or type-changing effect.

v32 adds a first-seven decision for lists with four copies each of the three
lands and Map. The 16 possible masks track whether each distinct name has
been seen. Each unseen class has four remaining hits. For each draw the
algorithm moves probability to masks with one more class and keeps the
remaining mass on the same mask. The event is having three distinct lands
by the fourth turn or two and Map by the third turn. The score ignores
opposing interaction and payment sequencing. A fresh seven must project
more than 15 percentage points better to override a keep in a two- to
five-land hand. This margin is a heuristic for the extra card cost.
Bottoming favors distinct pieces and Map. v33 preserves a playable
alternative when the visible hand has an early colored answer. The
color check is conservative for double pips and approximate for dual lands.

Compare each experiment with its own parent. In the v31 archive, holdout
uses rounds 13 and 14, and confirm uses rounds 15 and 16. The archived
holdout logs named rerun and rerunB have the corrected public battlefield
observations. The timing metrics are first observed possession of all three
named lands by the pilot's fourth turn and a permanent with printed mana
value at least six by the fifth. This approximates turn counts in alternating
games. An early loss counts as a missed milestone. Do not sum turn numbers
as event frequencies. The report uses actual deck contents to determine
who piloted Tron. The arena run includes games with the AI on the other side.

Set `run` to the extracted v31–v33 inputs and `out` to a fresh directory.
Use a local IronSmith checkout with the matching example source. The
v31–v33 checkpoints differ from v27 only in `outcome_version` and
`ramp`, with respective values `trio-v1`, `trio-v2` and `trio-v3`.

```sh
src=crates/ironsmith-engine/examples/ai_duel
bin=target/release/examples/ai_duel
cargo build --release --locked -p ironsmith-engine --example ai_duel
run_ramp() {
    set -- "$bin" "$run/$1.json" "$run/$2.json" "$run/$3.json" "$out/$4.jsonl" --round "$5" --focus ramp
    python3 -B "$src/strategy_bench.py" play "$@"
    python3 -B "$src/strategy_bench.py" report "$@" > "${5%.jsonl}.report.json"
}
run_ramp holdout v27 v31 rerun 13
run_ramp holdout v27 v31 rerunB 14
run_ramp holdout v31 v32 openA 13
run_ramp holdout v31 v32 openB 14
run_ramp confirm v27 v31 confirmA 15
run_ramp confirm v27 v31 confirmB 16
python3 -B "$src/report_ramp.py" "$run/confirm.json" "$run/v27.json" "$run/v31.json" "$out/confirmA.jsonl" "$out/confirmB.jsonl"
"$bin" probe-openers "$run/guide.json" "$run/v33.json"
python3 -B "$src/opening_pairs.py" "$bin" "$run/blue.json" "$run/v32.json" "$run/v33.json" "$out/blue.jsonl"
```

`probe-openers` returns two booleans per supplied hand for keeping on the
play and on the draw. It never receives the expected answers. The six
guide examples are development fixtures derived from TKOS7's [Mono U Tron
primer](https://storage.boxup.org/MonoUTronv2.0.pdf#page=54), pages 54,
55 and 57, using a synthetic deck with four Maps. The full-game opening
comparison uses different hands. It screens 36 seeds per opponent and seat,
freezes the first changed choice in each group, and only then plays both
policies with matching shuffles. These games estimate effects on divergent
choices. They cannot establish the strength of unselected openings, overall
match win rates or human proficiency.

## v34–v38 Modern Reanimator

The model flag `grave_plan` is optional. No previous model opts in. The
checkpoints retain v31's neural weights. Each flag includes the earlier
decisions. They are rule changes, and the paired games are evaluation data.

* v34 (`discard-v1`) uses the pilot's own hand and open list to identify
  creatures for Goryo's Vengeance or Persist. Check the legend requirement,
  choose a legal discard and prioritize a return before attacking or during
  the opponent's end step. The deck needs two copies in total of these spells.
* v35 (`single-v1`) declines optional splice when casting Goryo's Vengeance,
  including cases where the extra cost could have been paid. In development
  deal 34030004 the original attempt rolled back 25 times. Declining splice
  gave a turn-three creature, no rejections and a win on game turn seven.
* v36 (`flicker-v1`) follows a returned creature across zones using its
  stable identity. It reserves Ephemerate until after combat or responds
  to an opposing effect targeting that creature. It tracks one target.
* v37 (`thought-v1`) permits self-targeted Thoughtseize with a matching
  creature and spell in hand, no live return and more than five life.
* v38 tests the existing `opening=curve-v1` on v37. This switch changes
  opening behavior across decks, so this checkpoint is a diagnostic.

The paired runner leaves the opposing model fixed for the whole comparison.
A row contains two independent deals, each played with both pilots on the
same side and shuffle. The second deal puts the designated deck on the
draw. It is a separate seed. The primary outcome is a game win by that
deck. The report tracks unresolved games separately, verifies every seat,
seed, model, engine and manifest hash, and rejects incomplete runs. Event
counts include choices that could roll back. Timing columns use observed
states at priority during the pilot's active turn, counting alternating
turns. Ready means a compatible creature costing at least five in the
graveyard. Large means a creature costing at least seven on the battlefield.
Neither measure proves a particular spell resolved. Count early losses as
misses. Sign tests are descriptive given related lists and repeated opponents.

In the v38 archive, `runs.json` gives the pool, baseline, candidate, worker
build, initial round and round count. The first four pilot lists are in the
development pool. The 15 other lists share an Esper shell. Three more lists
needed unsupported Sink into Stupor and were excluded. The transfer pool
uses the same 15 pilots against control, prison and tempo decks drawn from
the earlier catalog. Repeated lists and new shuffles do not provide a new
independent sample of strategies.

Extract the archive to a writable directory and set `run` to its path.
Use a matching IronSmith engine checkout and the final source in `ai_duel`.
The worker fingerprints in the archive are for auditing the original runs.
A rebuilt worker gets its own fingerprint.

```sh
bin=target/release/examples/ai_duel
cargo build --release --locked -p ironsmith-engine --example ai_duel
python3 -B "$run/audit.py"
python3 -B "$run/verify.py" "$bin"
python3 -B "$run/reproduce.py" "$bin" "$run/new-trials"
```

[MyMTGO's Goryo Reanimator table](https://mymtgo.com/metagame/modern/goryo-reanimator)
showed 1,032 seven-card keeps in 1,493 games in the snapshot checked on
December 14, 2026. That table includes mixed lists and game numbers. The
15-list native sample has 300,000 hands. The default and stricter rules
kept 258,908 and 220,366 of them respectively. Use this as a behavioral
diagnostic. It cannot establish that a particular keep was correct or
estimate head-to-head ability against people.

## v39–v42 openings, combat timing and pitch spells

These experimental checkpoints share v37 weights. Their rule switches
let a paired experiment isolate changes in decisions.

| Model | grave_plan | pitch | Change |
|---|---|---|---|
| v39 | opener-v1 | absent | First-seven keep and London bottom selections for lists with at least two Goryo's Vengeance and an Atraxa, Grand Unifier |
| v40 | timing-v1 | absent | Also delays proactive upkeep Mending and Ephemerate, preserving temporary attackers through combat unless targeted |
| v41 | timing-v1 | guard-v1 | Also guards Solitude and Force of Negation |
| v42 | thought-v1 | guard-v1 | v37 and just the pitch changes |

The Solitude guard avoids announcing an alternative cast from hand
without a face-up opposing creature. Its optional trigger chooses a
legal opposing creature, ranking power first and toughness second, or
declines. This can miss strategic self-exile for life. Force of Negation
can still answer early acceleration. After three opposing lands it saves
the alternate cast against a short list of mana artifacts on an otherwise
empty stack. Save events count games with a filtered option. They do not
imply the old policy would have spent the card.

The `pilot_pairs.py` manifest accepts `pilot_styles` to designate one or
more groups. Omission preserves the combo-only schedule. The other groups
supply opponents of the same format. `report_pilots.py` reports separate
tallies by piloted and opposing strategy. A pair always uses the same
opponent policy. Earlier versions did not use a strategy label to make
decisions and these versions do not either.

The v42 bundle includes 100 catalog decks for a six-format v37 vs v18
cross-check, three paired experiments on 48 Modern development deals,
a v41 confirmation on 54 deals with nine different pilots and six different
opponent decks, a v42 comparison on those same deals, and a separate
28-deal trial piloting control and prison. The reserved lists were used
in prior milestones. Confirmation measures new deals, with disjoint
lists for development and confirmation within this experiment. Consider
the archetype overlap before interpreting the sign tests.

The native `openings` command now reports an extra `reanimator` count.
It evaluates the rule on every sampled hand for diagnosis. Only apply the
count to supported decks. `strategy_reference.py` checks all listed deck
identities, signatures, samples and seeds. It compares seven strategy
groups with the linked MyMTGO observations as of December 14, 2026.
The reference includes mixed list variants and sideboard games. An
aggregate keep-rate difference cannot score individual decisions.

Extract the v42 bundle to a writable directory and set `run` to its
path. With a matching engine checkout and the supplied example sources,
the following commands audit the original records, replay one pair per
pilot experiment, then run fresh copies of all schedules with the local
binary. The original binaries are identified by digest and excluded from
the bundle. The included `runs.json` records pool, base model, candidate,
build, initial round and round count. The arena uses round 39.

```sh
bin=target/release/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
python3 -B "$run/audit.py"
python3 -B "$run/verify.py" "$bin"
python3 -B "$run/reproduce.py" "$bin" "$run/repeat"
```

## v43–v46 Scepter Chant

Each checkpoint adds decisions to v41 and preserves its neural weights.
Without the optional `prison` field the new policy is off. The pilot
also needs Isochron Scepter in its starting list.

* `chant-v1` (v43) holds Scepter for Orim's Chant or Silence, selects
  a legal imprint, and looks for an activation on the opponent's upkeep.
  It uses the current artifact's face-up linked card. It estimates two
  spare lands for activation when considering discretionary spells.
* `upkeep-v1` (v44) also allows using a spell directly from hand and
  paying an offered kicker when opposing creatures threaten combat.
  It preserves the last eligible instant when Scepter is already in hand.
* `draw-v1` (v45) uses Narset, Parter of Veils to find cards from the
  engine's legal offers. It pairs her draw restriction with Day's Undoing
  and waits for a completed opposing draw before using Geier Reach Sanitarium.
* `finish-v1` (v46) also tries Hall of Storm Giants before combat with
  enough other lands to pay for it and no apparent untapped blockers.

The [Pro Tour Jeskai Chant profile](https://www.magic.gg/news/the-spiciest-modern-decks-from-pro-tour-edge-of-eternities)
describes the interactions in the first three stages. It supplies strategic
context, not matched human-game observations. The lists in these runs are
catalog lists with full native definitions. The agent never receives the
opponent's hidden cards or the order of either library. It uses public
hand sizes and the options the engine offers the controller.

The test runner records a silenced upkeep once per opponent turn where
the engine reports that the active player cannot cast spells during
upkeep. This may include an effect other than Chant. A selected activation,
kicker or spell can still fail to resolve. The controlled tests inspect
actual results for repeated spell denial, preventing a lethal attack,
Narset's seven-to-one refill and a Hall attack. The Sanitarium test checks
the draw-step decision boundary. It does not prove discard resolution.

The v46 archive supplies inputs, paired records, hashes, model files
and source snapshots. With the archive extracted to a writable directory
and a matching IronSmith checkout, use these commands to audit the
original records, replay a pairing per experiment and rerun the schedules.

```sh
bin=target/release/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
python3 -B "$run/audit.py"
python3 -B "$run/verify.py" "$bin"
python3 -B "$run/reproduce.py" "$bin" "$run/repeat"
```

The archive excludes the native executables. The additional `filters.py`
comparison requires workers built from the v44 and v46 sources named
`worker44` and `worker46` beside the script. It checks a counter for
rejected Solitude menu options whose frequency depends on the order of
two filters. The paired report uses presence per game for this counter.

### V47 to v49, removing a lock and testing Prowess

The three opt-in experiments use v46 weights. The branches separate their
effects. No Lobby settings are involved.

* V47 sets `prison` to `bounce-v1`. In a Scepter deck it prioritizes
  Teferi, Time Raveler against a visible Blood Moon, Magus of the Moon or
  opposing attacker. It recognizes the draw ability in the offered actions,
  checks the actual target menu again and can decline an optional target.
  It skips this line with one or fewer cards left to draw.
* V48 starts from v46 and sets `prowess` to `pressure-v1`. When both
  Monastery Swiftspear and Cori-Steel Cutter are in the open list, the
  first seven must have an early threat and potential red mana. The
  London bottom choice rewards retaining a playable threat. The colors
  are estimates. A source with no recognized output is treated as flexible.
* V49 adds `flurry` set to `cutter-v1` to v48. It can save the last
  Mishra's Bauble during the first turn cycle for Cutter, play hasty
  threats before combat and accept the optional Monk attachment.

Each paired comparison holds the opponent fixed. The Prowess comparison
reuses the same deals for the two changes and requires identical v48 records
apart from the worker seat selector. The Scepter diagnosis is excluded from
the new trials. The separate rotation reuses development lists with new
opponents and seeds. Each statistical comparison is conditional on the
decks in that pool. The human Prowess reference measures opener behavior
only. `strategy_reference.py` keeps the original snapshot for earlier audits
and uses a separate reference for the land distribution.

From the repository root, set `run` to the extracted v49 archive directory.

```sh
bin=target/release/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
python3 -B "$run/audit.py"
python3 -B "$run/verify.py" "$bin"
python3 -B "$run/reproduce.py" "$bin" "$run/repeat"
```

The native `openings` command reports each heuristic on the same physical
sample, even for decks that would not enable it. Apply the deck gates before
interpreting these counters. To reproduce the full opening sample, run
`"$bin" openings "$run/hands.json" 20000 48000000 {0..33}` in Bash or Zsh.
The final worker includes extra land histograms that the original v48
sampler omitted. The audit checks the three matching decks against both
sets of records.

### V50 to v54, Pauper Jund Wildfire

The native and shared inference paths use `wildfire.rs`. Only open lists
containing Cleansing Wildfire, Ichor Wellspring and Writhing Chrysalis
enable the new decisions. All candidates start from v47 weights.

| Version | Checkpoint field `wildfire` | Scope |
|---|---|---|
| v50 | `conserve-v1` | Protect lands and rank sacrifice options for Fanatical Offering and Eviscerator’s Insight |
| v51 | `bridge-v1` | Add Cleansing Wildfire on an indestructible land, accept the optional search and select among offered basics |
| v52 | `curve-v1` | Add an opening-hand experiment to v51 |
| v53 | `sweep-v1` | Try Krark-Clan Shaman and Toxin Analysis from v51 |
| v54 | `timing-v1` | Extend the sweep to upkeep and handle the activated ability's sacrifice prompt |

V51 is the current Jund candidate. Its extra mana is most useful when the
pilot can find both colors for Chrysalis. The bridge play can still be
unavailable if the second land enters tapped. The generic policy handles
unrecognized target and payment prompts. The Shaman value estimate uses
visible creatures, flying, indestructible, damage and current toughness.
It does not simulate prevention, responses or death triggers.

The v54 archive contains nine fixed-opponent comparisons. The development
and validation pools have disjoint exact main decks. The two follow-ups
exchange the pools of opposing decks. A smaller trial emphasizes creature
matchups for the revised Shaman line. The counters for targets and sacrifices
describe decisions, which can be repeated or rolled back. `report_pilots.py`
counts games with each event. The four-land and creature timing counters
require observing the permanents in play during the pilot’s own priority.

From the repository root with `run` set to the extracted archive directory,
rebuild the worker, audit saved records, replay one pair per comparison,
and rerun the schedule in a new directory.

```sh
bin=target/release/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
python3 -B "$run/audit.py"
python3 -B "$run/verify.py" "$bin"
python3 -B "$run/reproduce.py" "$bin" "$run/repeat"
"$bin" openings "$run/test.json" 25000 52000000 0 1 2 3 > "$run/repeat/hands.ndjson"
cmp "$run/hands.ndjson" "$run/repeat/hands.ndjson"
```

The Jund reference in `strategy_reference.py` checks the four eligible
lists against the sampled human keep and land-count tables. These tables
use separate denominators. They do not measure head-to-head strength.

## Pauper Dimir Control experiments, v55–58

Use the v56 experiment for lists with Baleful Strix, Counterspell and
Lórien Revealed. Its policy inherits v51 and adds the v55 land sequencing
and Islandcycling logic, plus Campfire activations on opposing end steps.
The optional v57 timing rules and the v58 experiment with the existing
global curve mulligan rule are separate challengers. These versions use
the same neural weights. Older models omit `control` and retain their
existing behavior.

The v58 archive includes an audit of paired game records, a replay of
one complete pairing per trial, and an opening-hand sampler. Use the
commands in the preceding section for the worker, audit, verify and
reproduce steps. To repeat this opening sample after reproduction, run

```sh
"$bin" openings "$run/panel.json" 15000 55000000 0 1 2 3 4 5 6 7 8 > "$run/repeat/open.ndjson"
cmp "$run/open.ndjson" "$run/repeat/open.ndjson"
```

The v51 comparisons hold the opposing AI fixed in each pair. The
`fire` and `timed` development experiments change the reference opponent
between experiments. The `stricter` comparison uses fresh deals and a v56
opponent. `control_reference.py` checks the six opposing lists before
summarizing matchups and spells seen in public cast history. These
diagnostics use separate denominators from the
[human match data](https://mymtgo.com/metagame/pauper/dimir-control).
They cannot establish human-level performance.

## Pauper Ruby Storm experiments, v59–63

The v62 experimental checkpoint extends v56 with a Storm policy for
open starting lists containing Seize the Storm, Manamorphose and
Seething Song. V59 retests the older v28 finishers option. V60 chooses
red or red and green for Manamorphose, and v61 preserves the combo spells
for a main phase with an empty stack. V62 estimates available mana,
prioritizes reducers and rituals before the draw and payoff spells, and
looks for First Day of Class before Seize the Storm. V63 experiments
with prioritizing discards. Models without `storm` keep their existing
behavior. The neural weights and default Lobby policy are unchanged.

Use the v63 archive with the audit, verify and reproduce commands from the
Jund section above. The two control comparisons use the same eight Dimir
opponents. The fresh schedule has two additional lists each for aggro,
midrange, ramp, synergy and tempo. Use the following opening probe.

```sh
"$bin" openings "$run/panel.json" 20000 59000000 0 1 2 3 4 > "$run/repeat/open.ndjson"
cmp "$run/open.ndjson" "$run/repeat/open.ndjson"
```

In the evaluation, `ruby_payoff` records a selected action and `ruby_seize`
requires seeing a face-up cast in the public history. `ruby_haste_pair`
requires seeing First Day of Class followed by Seize the Storm that turn.
It does not establish that either resolved or the token attacked.
`ruby_peak` is the largest number of the pilot’s visible spell casts seen
in a turn. `storm_reference.py` and `control_reference.py` use a shared
offline audit of both seats, each matchup and conditional cast results.
The [MyMTGO reference](https://mymtgo.com/metagame/pauper/ruby-storm)
uses human tournament matches, while self-play uses unsideboarded games.

## Pauper Madness Burn experiments, v64–68

V64 changes mandatory discards of one or two cards. V65 also reserves
Mountains and holds some burn for the main phase. V66 develops creatures
and uses discard outlets before spending the remaining mana. These rules
require Lightning Bolt, Faithless Looting, Fiery Temper and Sneaky Snacker
on the actor's starting list. The opening policy is unchanged in v64–67.
V68 separately tests the existing global curve mulligan rule on v66.

V67 adds a 24-input, 32-hidden-unit ReLU network to v66. It can choose
the original legal discard over the ranked discard, or switch between
a legal burn target and the opposing player. It leaves immediate lethal
damage alone. Inputs describe the pilot’s own resources, public board,
opponent hand size and candidate choices. Outcomes and deal identifiers
are restricted to offline training and audits. The burn-probe worker
requires training decks, two baseline seats and an explicitly selected
decision index. It records the alternative only for that decision.

The v68 archive includes the exact training and evaluation decks,
branches, model files and paired game records. From the matching
workspace with Python and NumPy installed, set `run` to the extracted
directory. Reproduce training in a new output directory.

```sh
bin=target/release/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
python3 -B "$run/audit.py"
python3 -B "$run/verify_training.py" "$bin"
python3 -B "$run/verify.py" "$bin"
python3 -B "$run/reproduce.py" "$bin" "$run/repeat"
python3 -B "$run/ai_duel/burn_rollouts.py" "$bin" "$run/train.json" "$run/v66.json" "$run/repeat/train.jsonl"
python3 -B "$run/ai_duel/train_burn.py" "$bin" "$run/train.json" "$run/v66.json" "$run/repeat/train.jsonl" "$run/repeat/v67.json"
"$bin" openings "$run/panel.json" 10000 64000000 0 1 2 3 4 5 6 7 8 9 10 11 > "$run/repeat/open.ndjson"
cmp "$run/open.ndjson" "$run/repeat/open.ndjson"
```

The audit retrains the model from the frozen logs. For reproducibility
the original run used Python 3.12.10 and NumPy 2.1.3. The
[Red Madness reference](https://mymtgo.com/metagame/pauper/red-madness)
describes aggregate human matches. Single AI games cannot establish
human-level strength.

## Experimental Pauper Faeries policies v69–73

Use the extracted v73 run directory for `run` below. All five candidates
retain v66's weights. Only a player with Spellstutter Sprite, Faerie Seer,
Moon-Circuit Hacker and Ninja of the Deep Hours in their original list uses
these rules. The `faeries` setting defaults to off.

* `sprite-v1` saves Sprite for opposing spells it can potentially counter.
* `ninja-v1` adds exchanges after blockers and before damage.
* `develop-v1` adds early creature development to the Ninja policy.
* `reserve-v1` starts from the Ninja policy and saves mana for an exchange.
* `tempo-v1` adds timing and targeting for bounce and tap effects to the reserve policy.

The pilot alternates seats. The opponent uses v66 throughout. The audit
checks both arms of each deal and reports individual list changes. It also
separates activation decisions from observed unblocked Ninjas and casts.
The [Dimir](https://mymtgo.com/metagame/pauper/dimir-faeries) and
[Mono-Blue](https://mymtgo.com/metagame/pauper/mono-blue-faeries)
human records are descriptive. Direct human comparison remains open.

```sh
bin=target/release/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
python3 -B "$run/audit.py"
python3 -B "$run/verify.py" "$bin"
python3 -B "$run/reproduce.py" "$bin" "$run/repeat"
"$bin" openings "$run/panel.json" 10000 69000000 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 > "$run/repeat/dimir.ndjson"
"$bin" openings "$run/blue.json" 10000 69010000 0 1 2 3 4 5 6 7 > "$run/repeat/mono.ndjson"
cmp "$run/dimir.ndjson" "$run/repeat/dimir.ndjson"
cmp "$run/mono.ndjson" "$run/repeat/mono.ndjson"
```

## First-seven human decisions • v74 and v75

These experimental policies use the same compiled card features in the
native replay tool and at the table. A first-hand classifier reads seven
visible cards and whether the pilot starts. It cannot inspect the next draw,
the opponent's hand, hidden order, later decisions or results. It runs
after the existing specialized opening plans. Subsequent redraws and
London bottom choices are unchanged. The `human_opening` field is optional
and requires `opening` set to `london-v1`. Version 75 can only veto a keep.

The human benchmark uses anonymized [17Lands public data](https://www.17lands.com/public_datasets)
via [TrevorJS's corpus](https://huggingface.co/datasets/TrevorJS/17lands-corpus).
These are game-one Traditional Draft decisions from selected win-rate and
experience groups. FDN teaches the coefficients. BLB chooses the threshold.
Only then is DSK scored. The archive includes the data selection scripts,
exclusions, source hashes and reproducer. The test measures agreement
on Limited hands. Constructed play requires a separate outcome test.

With the extracted run directory in `run`, use Python with NumPy for the
audit. Native replay requires the full checkout.

```sh
src=crates/ironsmith-engine/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
bin=target/release/examples/ai_duel
python3 -B "$run/audit.py"
python3 -B "$run/replay.py" "$bin" FDN BLB DSK
python3 -B "$src/opening_transfer.py" "$bin" "$run/fresh.json" "$run/v73.json" "$run/v74.json" "$run/repeat.jsonl" --run 1 --count 32 --workers 3
```

The constructed screen fixes one opponent per list within its format.
It selects the first disagreement for each seat across 32 seeds and saves
the choices before playing. The opponent stays on v73. These games
measure the effect of changed opening decisions and cannot estimate an
unconditional win rate without accounting for unchanged hands.

## Legacy Aluren experiment (v76)

The native catalog runner now registers the same four compiled dungeons
as the browser before dealing a game. They are outside the decks. Missing
dungeons previously allowed Acererak to return to hand with no venture
progress. Comparisons with older game records involving those cards
require a new baseline run.

The optional model field `"venture": "drain-v1"` enables an explicit
policy for a pilot whose original list includes Acererak the Archlich. It
preserves combo pieces through Brainstorm and Show and Tell, prefers the
free legal cast via Aluren or Omniscience, and takes Mine Tunnels into
Dark Pool. The engine resolves each spell, trigger, draw and response
window. No hidden draws or opponent hand identities are inputs. A cast
attempt counter includes announcements that could later be declined.

The normal per-card cap of 16 attempts in one turn can be extended for
that free route only with a dungeon completion AND net opposing life loss
over the previous eight attempts. The cap of four attempts at the same
coarse position remains, and 128 is an absolute ceiling. These are safety
limits. A legal line with higher opposing life can still stop early.
This experimental policy is available to the native runner. It does not
change the Lobby study checkpoints.

From a checkout, set `run` to the extracted v76 archive. Both pools use
a single Aluren pilot with the same opposing v73 policy in both arms.
Run 0 plays four shuffles per opposing Legacy list on the development
pool, run 1 plays eight on the separate validation pool. Even seeds put
the pilot on the play. Each worker loads one fixed pair. To rerun, use
fresh output directories.

```sh
src=crates/ironsmith-engine/examples/ai_duel
cargo build --locked --release -p ironsmith-engine --example ai_duel
bin=target/release/examples/ai_duel
python3 -B "$src/venture_panel.py" "$run/new-dev" "$run/fresh.json" "$run/v73.json" "$run/v76.json" --run 0 --play "$bin"
python3 -B "$src/venture_panel.py" "$run/new-verify" "$run/pool.json" "$run/v73.json" "$run/v76.json" --run 1 --play "$bin"
```

Omit `--play` to validate and score existing output with its original
input files. The archived arms used v73-drain.json, which differs from
v76.json only in version metadata. The checks require every scheduled
game and reject missing winners, intervention events in the other seat,
opening mismatches and policy changes beyond this experiment.
Opponent groups describe the deck facing Aluren. Their results do not
measure the agent's ability to pilot those opposing decks.

## Legacy Show and Tell families, v77–v81

These native experiments preserve the v76 weights. The optional `combo`
field activates only for a starting list with at least three Show and
Tell and one or more Aluren, Omniscience or Sneak Attack. The Lobby and
default policy are unchanged.

| Version | Field | Changes |
| --- | --- | --- |
| 77 | `select-v1` | Score the cards left together after Brainstorm, Stock Up, Impulse or Ponder. Tie the shuffle decision to that Ponder. |
| 78 | `opener-v1` | Reassess the first seven and choose one or two cards to bottom after a London mulligan. |
| 79 | `both-v1` | Selection and openings |
| 80 | `mana-v1` | Prioritize land, Lotus Petal and Sneak Attack sequencing. Defer selected expensive normal casts. |
| 81 | `line-v1` | Mana sequencing and selection, retaining v76 openings |

The heuristic values mana, missing pieces, protection and card selection.
It reads the pilot's deck and hand, public resources and offered choices.
It does not scan the library or opponent's hand. A premature attempt can
exhaust a casting option before a land drop. The mana estimate uses card
names and printed costs, so reductions, fixing and unusual mana abilities
can fool it. The deferral filter leaves alternate casting methods alone.

Development used three pilot lists. On 12 separate pilots with fixed v76
opponents, v76 won 170 of 288 deals, v79 won 195 and v81 won 203. The
12-list bootstrap interval for v81 minus v79 includes zero. Opponent
categories say nothing about skill piloting the opposing decks. Player
opening frequencies provide a separate descriptive comparison only.

To reproduce the v81 archive, set `run` to its extracted directory. From
the checkout, build the example and use new output paths for each rerun.

```sh
cargo build --locked --release -p ironsmith-engine --example ai_duel
bin="$PWD/target/release/examples/ai_duel"
cd "$run"
python3 -B audit.py
python3 -B replay.py "$bin" new-replay
diff -qr replay new-replay
mkdir rerun
cp db.json v76.json v79.json v81.json rerun/
python3 -B ai_duel/combo_panel.py rerun --play "$bin" --workers 3
python3 -B ai_duel/constructed_openings.py . legacy --play "$bin" --destination new-legacy
python3 -B ai_duel/constructed_openings.py . pauper --play "$bin" --destination new-pauper
```

Omit both `--play` and `--destination` to score archived opening records.
The per-list sample is 1,000 distinct draws by trial index, with repeat
hands possible. Both starting seats are checked, and each hand counts
once. Public hand-size tables and land-count tables have separate
denominators. Frequencies are never passed into game play or the probe.

## First-seven decisions across constructed decks, v82–v84

The three opt-in native models leave the Lobby choices unchanged. v82
uses `combo=complete-v1`, combining v81's mana and selection plans with
v79's opening and bottom decisions. Its deck trigger is unchanged.
v83 adds `opening=development-v1` for the general first seven. On hands the
baseline accepts it checks sources, distinct colored payments, early plays,
land cycling and some sacrifice requirements. This is an approximation.
Fetchability, hybrid mana, discounts, delayed sources, and the availability
of targets can make the estimate wrong. Established specialty plans run
first. All later redraw and bottom decisions are unchanged from v82.

v84 adds a `redraw_value` regression. On an extra redraw proposed by v83,
it estimates the gain relative to keeping. The pilot follows the extra
redraw only for a positive prediction. It cannot undo an existing v82
mulligan. The input is the same 32 first-seven features used for human
decision studies. The training response is the paired difference in
pilot wins, including zero when both arms agree. The training code checks
list identities and requires training-only games. The model has no access
to opposing cards in hand, library order, seeds, or later game events.

Run the following from the checkout with `run` set to the extracted v84
archive. Python needs NumPy for fitting. The audit checks the archived
records, refits the signed regression and recomputes the estimates.
The source snapshot covers the AI example. Native replay also needs
the engine and its compiler dependencies.

```sh
cargo build --locked --release -p ironsmith-engine --example ai_duel
bin="$PWD/target/release/examples/ai_duel"
cd "$run"
python3 -B audit.py
python3 -B ai_duel/redraw_value.py . refit.json
cmp refit.json v84.json
python3 -B boundaries.py "$bin"
python3 -B combo_run.py "$bin" new-legacy v82.json
python3 -B by_seat.py "$bin" new-crossed
python3 -B gather.py "$bin" new-practice 2
python3 -B ai_duel/opening_transfer.py "$bin" pauper-pool.json v82.json v83.json new-wide.jsonl --run 83 --count 48 --workers 2
python3 -B ai_duel/opening_transfer.py "$bin" fresh.json v82.json v83.json new-independent.jsonl --run 84 --count 16 --workers 2
python3 -B shadow.py "$bin" new-shadow 2
python3 -B exact.py "$bin" new-exact
python3 -B ai_duel/constructed_openings.py . pauper --play "$bin" --versions 84 --by-seat --destination new-pauper-probe
```

Use new destinations for fresh runs. Binary digests can differ across
builds. The last three checks use the archive's original selection screens,
so the test positions remain fixed. `opening-features` emits actor features
and decisions without game outcomes. `opening-fit` runs the paired training
trials. Each evaluation screen plays the first disagreement per seat and
pilot list. The v84 decision selects one of the two recorded continuations
because all policies are identical after this one choice. The estimate
weights each result by the frequency of v82/v83 disagreements in that
seat and list, then weights lists equally. The direct v84 replay covers
a subset. A score on selected hands alone cannot estimate an overall win
rate. No game in this comparison was played against a human.

### Native Affinity experiment, v85–89

These optional policies keep v84's neural weights. The artifact field
accepts open-v1 for a one-land first seven, sequence-v1 for ordering,
both-v1 for their combination, price-v1 for the opener and a cost check,
and selective-v1 for the cost and opener checks plus ordering in
Thoughtcast lists. The search estimates up to five actions at width 16.
The actual choice must be on the current filtered menu and the engine
handles payment. The estimates can be wrong on conditional mana, triggered
effects and alternate routes. The combined v87 setting has no match result.
No version in this experiment changes Lobby defaults.

In the extracted v89 archive, run these commands using a freshly built
ai_duel binary. The audit uses the supplied data and needs no binary.
The new directories keep comparisons separate from the original evidence.

```sh
python3 -B audit.py
python3 -B panel.py "$bin" new-base dev 84 3
python3 -B panel.py "$bin" new-screen opening 85 3
python3 -B control.py "$bin" new-control 3
python3 -B challenger.py "$bin" new-mixed 3 validation 89
python3 -B replay.py "$bin" new-replay
python3 -B samples.py "$bin" new-samples
```

### Optional sequence scorers from v91–93

A policy can include a `spell_sequence` object with a `schema` and
`weights`. The loader checks tensor shapes and reference logits. The
creature-sequence-v1 scorer can switch between offered creature spells
through turn eight. The spell-sequence-v1 research variant also considers
other spells and later turns. Both run after the incumbent's spell choice.
They never introduce a new action, change a land drop or take over a
payment prompt. An untapped-land count is a rough budget, so some selected
spells may still be rejected by the engine. A missing decklist, unsupported
position, opposing turn, nonempty stack or detected lethal burn keeps the
prior choice. Removing the field restores the prior behavior.

The network embeds each offered card and each card in the actor's hand
with the same 64-to-32 ReLU layer. A linear projection of the difference
between the two known deck summaries is added to the mean hand embedding.
A 48-unit hidden layer combines these features with life totals, hand
sizes, creature counts, mana, turn and the candidate's cost relative to
mana. The full policy retains the incumbent specialists and planner.
The deck projection starts at zero and receives a training signal only
for paired games with both lists available. Do not treat an unknown
opposing hand, shuffle or future draw as a policy input.

The v93 study archive contains the frozen panels, projected decisions,
training code, policies and reproduction instructions. Run these inside
an extracted copy with the Python dependencies from requirements.txt.

```sh
python3 -B audit.py
python3 -B human_audit.py
python3 -B refit.py
```

Human comparisons use [17Lands public replay data](https://www.17lands.com/public_datasets)
via [TrevorJS](https://huggingface.co/datasets/TrevorJS/17lands-corpus)
under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
They measure agreement among reconstructed early creature choices
in Traditional Draft. Match strength is measured separately in paired
constructed games against the incumbent. Neither test supplies a direct
human win rate. The experiments leave the Lobby defaults alone.

## Paired spell continuations (v94)

Use `spell-worlds` to compare two spells offline from the same main-phase
choice. Both decks must have split `train`. Pass the teacher policy twice.
It plays both seats. The first pass lists the available menus for a deal.

```sh
printf '%s\n' '[900000000,0,0,0,0]' |
  "$bin" spell-worlds train.json 0 50 v84.json v84.json
```

Each JSON line has five unsigned integers. The first is the deal seed.
Four trailing zeros enumerate menus. In each entry of `positions`, the
fields are seat, global features, tokens, action rows, encoded cards and
the zero-based index chosen by the teacher. For a comparison supply the
**one-based** menu and **one-based** alternate option after the seed,
followed by a sample start index and count (1 to 12). Select two distinct
offered spells. Check the top-level error and each sample's error before
using the results. The top-level winner follows the alternate on the
original deal. The paired labels are in `samples[].base` and
`samples[].alt`. A failed branch gives neither label.

For each sample the runner uses both starting lists and current public
zones, keeps the acting player's hand and resamples the opposing hand
and both libraries. It requires an unchanged encoded observation and
rechecks each action at the priority prompt. The two continuations
receive copies of the same world and RNG seed. Use disjoint sample ranges
for independent tests. The sampler rejects revealed opposing hands,
face-down public zones and inconsistent hidden counts. It does not track
partial hand knowledge or prior library manipulation. Each continuation
starts with a fresh agent, so transient memory from earlier turns is lost.

The v94 experiment used four paired samples per menu and then eight
additional samples per held-out menu after freezing the model. The
full-game test used 60 held-out lists. v94 won 117 of 240 games against
v84, compared with 116 for v92 and 120 for the matched v84 baseline.
The v94 experiment did not change the Lobby default.

## Lobby opponent and earlier search experiments

**Lobby → Play vs AI** uses [IronSmith](spellbench/LETHAL.md).
The browser API takes just the seat index, `enableDuelAi(seat)`.
It combines coordinated lethal search with the 80/20 Basilisk 4/3
ensemble and Ace search on menus the networks cannot score.

The v115 asset, `duel-v115-direct.json`, adds the joint planner weights
and targeting rules to v84's pilots and distilled student. The game caches the assembled pilot across matches. Use `study_checkpoint.py` with the full v115 checkpoint
to verify the assembled parameters. See **Direct joint inference** below
for the spell selection rule.

The earlier v84 policy (ID `study84`) inherits v73 and adds the development
mulligan policy, redraw value, combo and venture logic. It uses the distilled
policy without leaf search. The v95 opponent (ID `search95`) adds four
simulations using the exported deep model and a separate cache. The
`ironsmith-planner-v2` schema replaces only the search leaf evaluator and
requires a positive simulation budget with the v24 planner. It projects the
same 64 feature inputs per token to width 32. Each of two residual blocks
uses pre-normalization, four global heads of width 8, an output projection
and a 32 → 64 → 32 feed-forward network. Padding is masked. The normalized
mean is combined with the original 48 public features to predict a win
logit from the active seat. The token limit remains 96, including a
summary of each open decklist. The engine continues to determine legal
actions and pays costs. No other player's private hand is an input.

To train from `positions` logs, store a single training matchup per numbered
JSONL file, with both seats using the baseline (seat code 2). Provide the
file numbers for the validation and held-out matchups. Use a new output
directory. The v95 archive uses the following command.

```sh
python3 -B "$src/train_transformer.py" snapshots train.json v84.json fitted \
  --validation 5 9 13 16 21 25 --held 2 7 12 17 20 22
```

The training objective is binary cross-entropy on final results, weighted
inversely by game length in recorded positions. The best validation epoch
is selected separately per model. Training checks for repeated deals,
cross-split deck overlap and reserved test lists. The exported policies
use the same four simulations, student and opponent-hand model. Original
uses the previous weights, single refits the previous architecture, and
deep uses the two-block network. All three include parity examples that
the Rust loader verifies before accepting the model. A second experiment
adds `--lr 0.00035 --dropout 0.10` to regularize individual card features.

## Shared transformer for search and spell selection, v98–v101

The native `ironsmith-planner-v3` checkpoint keeps the two attention blocks
and the 96-token limit from v95. Its 27,815 parameters include a shared
32-dimensional state, a value logit, a policy logit and action-value logit
per proposed move, and four auxiliary forecasts. This count excludes the
existing planner's student and other independently trained components.
Actions combine the 28 priority features and the 64 compiled-card features
with the state and an elementwise state/action product. The same weights
score each action. The search still proposes at most three spells and a
pass. The planner never adds legal actions or targets.

For `positions` traces the collector records the current actor's observation
at each search root **before** playing the action. Use the root's own view,
not the preceding main-phase snapshot. Keep each pair in one numbered JSONL
file. Both seats must use the teacher, with seat code 2 and probe 0. The
ten-simulation teacher is a copy of the complete v95 policy with only
`planner.simulations` changed. The v95 Lobby patch alone is insufficient.
Run the following from the extracted experiment directory.

```sh
python3 -B "$src/train_joint.py" lessons train.json v95.json fitted \
  --replay snapshots --validation 5 9 13 16 21 25 --held 2 7 12 17 20 22 \
  --lr .00008 --blend .45 --human human --weights 1 .6 .5 .15 \
  --epochs 10 --selective
```

The trainer selects the epoch by validation loss. v101 uses the following
objectives, in the order of the four CLI weights.

* **Value** uses binary cross-entropy with final outcome from the active
  player's perspective. Three quarters of the term samples a game uniformly,
  then a snapshot uniformly within that game. The rest uses search roots.
* **Policy** uses weighted categorical cross-entropy against the average
  of normalized search visits and a softmax of action values at temperature
  0.08. v101 also adds 0.45 times the example loss for early creature plays
  from Foundations. Only the policy and shared layers see the human loss.
* **Action value** uses weighted binary cross-entropy with soft targets from
  the rollouts. The head adds a learned residual to the state logit. An
  optional relative objective and an optional paired-continuation objective
  are separate experiments. Neither is part of the v101 fit.
* **Auxiliary** predicts four yes/no features at this player's next recorded
  turn. They indicate at least four opposing power counting double strike,
  at least three mana available to the actor, at least one mana available
  to the opponent, and a drop in the actor's life total. Missing future
  observations are masked. Future features and search results are labels only.

The deployed priors mix the earlier student with policy logits and relative
action values. Search uses Q as a fractional observation and updates the
continuation path to match the final choice. Live players have separate
three-root limits. Collection preserves the five-root limit per game.
The optional `spells-v1` allocation saves search when both heads agree on
casting the only spell over passing. Later spell ordering requires agreement
between both heads and cannot change a cast to a pass. Existing guardrails
for lethal actions and legal prompts remain in place.

The human reference is a projection of early creature choices from
[17Lands](https://www.17lands.com/public_datasets) via the
[TrevorJS corpus](https://huggingface.co/datasets/TrevorJS/17lands-corpus)
under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The anonymous records omit decklists and most battlefield details.
Use `joint_human.evaluate` to compare direct policy scores with the
incumbent card scorer, assigning fractional credit to ties and resampling
whole drafts. This measures agreement on a limited decision type. It
cannot establish a match win rate against people.

Use `report_duel_pairs.py` for trials with one control per deal and a
candidate in each seat. `deal_format` reverses the original pair on odd
seeds, so the piloted deck index is `pair[seat ^ (seed & 1)]`. Winner and
event indices always refer to actual seats. Earlier v90–v94 tables that
indexed the original pair directly need this correction for strategy and
deck breakdowns. The overall win totals are unchanged.

v102 uses the pairwise Q objective with Foundations examples. v103 freezes
v101 weights and sets `planner.allocation` to `compare-v1`, also available
as `--compare` instead of `--selective`. On one available spell it keeps
the distilled cast-or-pass decision. For multiple spells it ranks casts
by policy logit plus Q probability divided by 0.08. If the two best scores
are within 0.15 at an eligible root, the normal search and its pass option
are available. This allocation is experimental.

### Card selection, spell targets and X costs

The opt-in native allocations below extend v103. Each retains the same
shared value, policy, Q and auxiliary layers, loaded with the existing
`ironsmith-planner-v3` parity checks. To use a frozen v103 checkpoint, copy
the full JSON file and set `planner.allocation` to the desired value.
The switches below also select an allocation when exporting new weights
with `train_joint.py`. Only one switch can be active.

| Version | Allocation | Export switch | Added decisions |
| --- | --- | --- | --- |
| v106 | `filter-v1` | `--filter-cards` | Ponder, scry, surveil, selected draws and discards |
| v108 | `aim-v1` | `--aim` | Compound damage spells, independent target roles and combat timing |
| v110 | `variable-v2` | `--variable` | Selected X spells, energy payments and sweepers |

Each row includes the previous row. For eligible card selections, the
agent ranks the offered cards by mana needs and the shared heads' scores
for prospective casts. The learned adjustment can change the order of
spells within a band. The mana thresholds determine the binary scry or
surveil decision. These scores are a proxy derived from spell training.
The evaluator sees only the active player's own hand, both registered
lists and the public position. When the chooser is inactive the ranker
skips the transformer and uses the chooser's own cards and public mana.
The selection code accesses library cards only through the presented menu.
Existing combo-specific choices retain priority.

Target selection reads compiled effects and validates the full assignment
against the legal menu. Two-role handling currently covers Jeskai Revelation
and Together as One. Unknown effects fall back to the existing policy.
The X policy estimates available mana from untapped lands and floating
mana, accounts for the fixed cost and repeated X symbols, and respects
the prompt bounds. The engine checks actual payment. The estimate can
miss multi-mana sources, color requirements, cost changes and alternative
prices. The earlier unrestricted X experiment is omitted from inference.
All three allocations are native experiments and leave Lobby selection
unchanged.

### Early mana decisions and removal experiments

The optional `land_choice` object adds a separately trained conditional
logit model to the v110 joint policy. The shared transformer stays frozen.
v111 ranks early land drops from hand. v112 uses the same 18 coefficients
to rank legal land searches as well. Only the drop task has human labels.
A land search can have different costs, timing and incentives.

The observations come from [17Lands](https://www.17lands.com/public_datasets)
via the [TrevorJS corpus](https://huggingface.co/datasets/TrevorJS/17lands-corpus)
under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). From game
one of traditional drafts, `land_replays.py` reconstructs a hand from
the last opposing turn or the opening hand and the normal draw. It checks
the hand and land multisets at end of turn, requiring one land drop, no
tutors or discards, at least two distinct choices and a compiled 40-card
list. It selects players in the 100+ game and 60%+ win-rate buckets.
Sequences within a turn are approximate. A player could cast a spell
before playing the land. Inputs omit the opponent's hand, draw order,
player identities and match results.

Use the preprocessed per-set card maps, inputs, features, turns and hash
files from the human panel and the corresponding games and deck parquet
files. The run bundle also includes the derived anonymous lessons so the
fit can be repeated without reprocessing the source tables.

```sh
python3 -B "$src/land_replays.py" human parquet lessons FDN DSK BLB
python3 -B "$src/train_lands.py" lessons v110.json fit --binary "$bin"
```

The native `land-rows` command and live policy share a color matching
function that assigns each source to at most one pip. It estimates mana
from printed outputs and unconditional tapped entry. Actual payment,
temporary effects and alternative costs remain the engine's responsibility.
Unknown candidate sources, more than three lands in play and face-down
battlefields fall back to the previous policy. The search variant only
ranks legal own-library candidates supplied by the engine.

The fit minimizes mean cross-entropy plus 0.001 times the squared weight
norm. One in five anonymized Foundations drafts is reserved for validation.
Duskmourn and Bloomburrow are separate evaluations. The reported agreement
uses the previous score as a secondary tie break and splits credit over
remaining ties. Confidence intervals resample whole drafts 2,000 times.
These numbers describe early Limited decisions. Evaluate full games
separately before adopting a policy for constructed play.

v113 starts from v110 and sets `removal` to `hostile-v1`. It checks the
engine's target requirements for selected hostile spells before casting,
checks both modes for Abrade and Suplex, and validates final choices
against the offered targets. This is an opt-in tactical rule. Unsupported
roles and ambiguous target previews retain the prior decision path.

v114 sets `removal` to `roles-v2` on the same joint weights. It keeps
v113 and recognizes single-role damage triggers and targeted card draw
from the compiled effects. The target must be explicitly offered. For
a forced draw, the policy uses public library counts to avoid drawing
more cards than remain and to identify an opponent who would lose to
the draw. Replacement effects can change that outcome. A trigger with
a competing role, a choice of modes or divided damage uses the existing
fallback. These target rules are independent of the land scorer.

### Direct joint inference

v115 keeps the v114 checkpoint, adds `planner.direct = "agreement-v1"`
and sets `planner.simulations = 0`. This option requires a checked v3
joint model with the `variable-v2` allocation. A first-main root starts
from the distilled student's choice. Later menus start from the normal
spell selection. A deliberate pass stays a pass. A different cast needs
a policy margin greater than 0.10 logit and a Q margin greater than 0.01
against every competing cast. These are experimental decision thresholds.
They do not represent calibrated differences in match win probability.
The model records `joint_agreed_change` and `joint_retained` for those
menus. It runs no simulated continuations. Fit with a separate search
teacher if new action-value labels are required.

## Prowess and transferable spell sequencing, v116 through v120

The Lobby used v115 during this experiment. These native challengers add a small specialist to
the frozen v115 policy. A missing `academy` section keeps the old behavior.
The specialist only ranks existing, filtered legal actions. It sees the
active player's cards and public battlefield, with no hand or draw-order
access for the other player. Its 32 inputs include estimated lands, attack
power, blockers, compiled cast-trigger types, candidate costs, and affordable
two-spell continuations. Color constraints, changing costs and restrictions
can invalidate the estimated follow-up. The actual engine rechecks each
payment. The specialist skips mixed land menus, alternative costs, stack
responses, postcombat main and menus larger than twelve. It does not learn
defense against Prowess.

* v116 ranks competing precombat spells from Prowess roots.
* v117 uses follow-up menus and decisions after blockers. A timing rule
  defers eligible early instants on an empty stack until main or blocks.
* v118 adds other noncreature triggers, instant/sorcery triggers and
  second-spell payoffs. Trigger features come from compiled programs.
* v119 generates combinations with trample and double strike. The eight
  templates randomize hand order, spell type, mana, guards, stats and life.
* v120 weights families using v119 errors and regret on a calibration split.
  It also trains an opening-hand head from anonymous 17Lands games. A strong
  human estimate can override the development mulligan on first sevens with
  one to four lands and a recognized payoff. This is a Limited-to-Constructed
  transfer experiment.

The native teacher replays up to three priority choices per line with the
same engine turn driver and automated opponent. Its terminal score is 100 for
a win. Otherwise it uses four times damage, net surviving creature material
and cards in hand. This heuristic is a one-turn proxy. A 32-unit ReLU layer
learns from probability mass on optimal actions, with auxiliary squared
regret and immediate-win cross entropy at combined weight 0.2. Only the
policy is exported. The margin to override the original choice is 0.45.
No additional forward search runs in the Lobby.

To reproduce the training run, use the native ai_duel example, a full v115
checkpoint, and the first-seven files from the v74 run. Run from an output
directory. Set `src`, `duel` and `hands` to absolute paths.

```sh
for i in 0 1 2 3; do
  "$duel" academy teach v115.json $((16000 + 1024*i)) 1024 > "train$i.jsonl"
done
python3 -B "$src/train_academy.py" v115.json "$hands" . train?.jsonl
for v in 115 116 117 118 119 120; do
  "$duel" academy test "v$v.json" 12000000 1600 > "test$v.jsonl"
done
python3 -B "$src/academy_bench.py" .
```

Training and calibration use disjoint seed groups. All subtrees from the
same position stay together. Test turns use new seeds and compiled Monastery
Swiftspear for the three Prowess families. The other templates reuse the
mechanic shapes. Count immediate wins, including positions where no specialist
was invoked. To run the full-game panels from the accompanying archive,
copy the checkpoints, schedule and deck JSON files to an empty directory.

```sh
python3 -B "$src/academy_bench.py" . focus repeat --binary "$duel"
python3 -B "$src/academy_bench.py" . broad --binary "$duel"
```

Omit the binary argument to summarize completed folders. Both seats must be
present. The bootstrap resamples whole matchups and keeps all repeated deals.
An all-split panel has no empirical variation and returns a null interval.

### Optional post-game lessons

No Lobby telemetry is collected. To review a turn manually, place a redacted
position on each line of a local file. Use a catalog with a `cards` mapping
from card name to compiler source. Use unique integer seeds outside the
training and evaluation ranges.

```json
{"seed":91000002,"family":"prowess","life":[20,5],"hand":["Lightning Bolt","Monastery Swiftspear"],"field":["Mountain","Mountain"],"opposition":[]}
```

```sh
"$duel" academy review v115.json fresh.json cases.jsonl > reviewed.jsonl
mkdir -p revised
python3 -B "$src/train_academy.py" v115.json "$hands" revised train?.jsonl --review reviewed.jsonl
```

The first player is the AI. Use at most five hand cards, twelve friendly
and eight opposing permanents. The puzzle starts with untapped permanents,
no summoning sickness, an empty opposing hand, and Mountain fillers for
future draws. It cannot reproduce an arbitrary game log. Only v120 receives
the extra menus. The published study used no personal games.

First-seven training uses [17Lands public data](https://www.17lands.com/public_datasets)
via [TrevorJS](https://huggingface.co/datasets/TrevorJS/17lands-corpus)
under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Inputs
are derived anonymous features and keep labels. FDN fits the weights,
BLB selects the cutoff and DSK measures agreement. These data do not
label combat timing.

## Defensive timing and three-turn resources, v121 and v121b

These are offline challengers. The browser still defaults to v115. Both
models retain the v120 checkpoint and add three separately fitted 32-unit
ReLU networks. They cover main-phase mana allocation, timing an answer on
the opposing turn, and assigning a direct-damage spell to a legal target.
The original planner handles complex utility spells and token engines that
were poorly represented in the one-turn curriculum. The scorer only
compares actions already admitted by the engine and the ordinary filters.
The target head requires one mandatory target and skips a possible lethal
shot at the opposing player. It can rank opposing creatures with a cast
payoff ahead of a larger creature. It does not cover every removal effect.

The benchmark generates three families of small positions. In each training
position the teacher replays every alternative at the first eligible decision
of the selected family against v115. All branches use the same shuffle,
opponent, hidden cards and subsequent v115 policy. Game outcomes are worth
+100 or -100. For unfinished games the teacher measures the differential
in life, hand size, lands, creature stats and cast payoffs after three
individual turns. That heuristic is capped at 90 in either direction.
The inputs only use the acting player's cards, public information and the
opponent's hand size. Both cards in hand and hidden draw order are excluded
for the opponent. The reported test outcomes keep unfinished games separate.

The loss uses the v116 policy, relative regret and win objectives from
`train_academy.py`. Every sixth group of three consecutive seeds calibrates
the override margins. The grid first minimizes lost winning continuations on
the calibration fold, then maximizes aggregate score improvement. The
specialists only replace the original choice above their respective margins.
The v121b variant retains the older tactical decisions when the visible board,
haste and spells in hand suggest a possible finish. This is an optimistic
estimate ignoring blockers and colored costs. It was introduced after seeing
the v121 tactical results, so that comparison is exploratory.

Run the following in a fresh output directory containing the full v115 and
v120 checkpoints. Use absolute paths for the example binary and source.

```sh
for i in 0 1 2 3; do
  "$duel" horizon teach v115.json v115.json $((121200 + 900*i)) 900 > "teach$i.jsonl"
done
for i in 4 5 6 7; do
  "$duel" horizon teach v115.json v115.json $((130200 + 1800*i)) 1800 > "teach$i.jsonl"
done
python3 -B "$src/train_horizon.py" v120.json v121.json teach?.jsonl
python3 -B "$src/train_horizon.py" v120.json v121b.json teach?.jsonl --protect
for v in 115 120 121 121b; do
  "$duel" horizon test "v$v.json" v115.json 1219000000 2400 > "test$v.jsonl"
  "$duel" academy test "v$v.json" 12000000 1600 > "one$v.jsonl"
done
python3 -B "$src/report_horizon.py" . --turns test*.jsonl
```

The three-turn comparison uses compiled Monastery Swiftspear in place of
the generated training creature. In test mode there is no probe, forced
action or intervention by the teacher. The two defensive families start
on the opposing turn. They allow two attacking turns and one defending
turn in the evaluation window. The offensive family starts with the
candidate on play. Compare policies within the same family.

Use `report_horizon.py . focus115 focus120` in the study archive to validate
pairs and report each matchup panel separately. A deal is run twice with
the policies swapped. Odd seeds swap which deck occupies seat zero. The
eight deals selected because v120 lost both games are diagnostic only.
Always report the new-seed comparison separately from those replays.

## v122 unified strategic evaluator

The optional `unified` block uses v115 as the fallback. A shared network
with 48 inputs, two ReLU layers of width 64 and 32, and five outputs ranks
first-main spending, defensive burn timing and single-target damage.
It sees the public board, own hand features, opponent hand size and
aggregate counts from open lists after removing visible cards. The model
never takes opponent hand identities or library order as inputs.

Offline search branches once at the first eligible decision on the starting
turn and replays each supported choice under fixed continuation policies.
A seed selects five through eight individual turns. A terminal score or a
bounded estimate of board and resource advantage at that cutoff trains the
search output. Simulation continues to the actual result for the win label.
An unfinished line at 64 turns is an error. The two threat labels measure
net loss of at least three life and disappearance of an existing friendly
creature through the end of the first opposing turn or earlier game end.
These proxies include self-inflicted costs. They do not identify the cause.

The loss combines negative log probability of all tied best actions, terminal
binary cross-entropy, 0.6 times smooth L1 search loss, 0.4 times binary
cross-entropy for the two risks and 0.08 times constructed game outcome
loss. Winning takes priority over cutoff scores. All branches of a position
stay together in calibration or fitting. At play time the agent scores
eligible actions once and keeps the incumbent unless the calibrated margin
is exceeded. There are no live rollouts. Other prompts use the base agent.

To reproduce from the run archive, set `src` to the absolute path of this
directory. Run from a fresh directory with the archive's original base
models, deck JSON files, schedule.json, real.py, league.py and gen.sh.
Place the built ai_duel example there as ./duel. The supplied schedule
already fixes all deck pairs and seeds. Use a fresh output directory for a
new league since the runner refuses to overwrite an existing panel.

```sh
export PYTHONPATH="$src"
bash gen.sh
python3 -B real.py
python3 -B "$src/train_unified.py" v115.json v122.json teach?.jsonl --games real/*.jsonl > fit.json
for v in 115 120 121b 122; do
  ./duel unified test "v$v.json" v115.json 122600000 1200 > "test$v.jsonl"
done
./duel unified forecast v115.json v115.json 122600000 1200 > forecasts.jsonl
for v in 115 120 121b; do
  python3 -B league.py "$v"
done
python3 -B "$src/report_unified.py"
```

To audit the existing archive without rebuilding, run
`python3 -B src/report_unified.py` from the extracted directory with PyTorch
installed. The script checks model and deck hashes, deal assignments, both
seats, terminal outcomes and probe parity. It writes results.json and
games.csv. Task arrays use the order spending, defensive timing, targeting.
Forecast Brier scores compare with fixed training rates. The single-decision
comparison holds the continuation at v115. The policy comparison lets the
candidate intervene again on later turns. Keep these results separate.

## v123 defensive sequences

The optional `defense` module starts from v115. It evaluates one supported
alternative to the existing priority choice, after checking payments,
exhausted actions and tactical restrictions. The normal target selector
remains in charge. The model sees public life totals, combat and stack
state, its own resources, aggregate open-list information, and the previous
eligible choice within two turns. Hidden card identities, future draws,
seeds and outcomes are excluded from the input.

A delay can preserve an instant until attackers, the end of combat, or a
turn change. A reservation on the acting player's own turn can decline a
creature when its mana competes with interaction. An increase in opposing
power or a response window can release the hold. Event counters count
new decisions. Automatic passes that continue an existing reservation
are excluded. The previous-choice feature records the policy's intent,
which the engine may still reject when paying a cost.

### Training

Each eligible starting deal is played through to a terminal result using
the same shuffle four times. Bit 0 changes the first eligible priority
decision. Bit 1 changes the next eligible decision on that trajectory.
Ordinary priority, payment, targeting and combat prompts can intervene
between the two. A missing follow-up must yield identical terminal results
and turn counts on both sibling lines. A position with no eligible root
needs only one replay.

For a first choice b, the teacher uses
`Q(b) = 0.35 * win[b] + 0.65 * max(win[b], win[b+2])`.
The first target uses the sign of Q(1) minus Q(0). The follow-up uses the
difference in terminal results under the same first choice. Each training
example gets a binary cross-entropy weight equal to its absolute advantage.
Ties retain a small 0.012 weight favoring v115. Constructed decisions get
triple weight. A 64-input network with 32 ReLU units predicts the logit
for changing the choice. The student learns a conditional policy. It has
no access to the four outcomes during a game.

All alternatives for a generated deal stay together. One in six groups
of four seeds calibrates a shared margin using the full two-step result.
An action family with fewer than five positive or negative examples
uses a conservative margin of 20. In this run the teacher never offered
bringing forward an instant after a base pass. The measured changes cover
delay and mana reservation. Do not infer an ability to accelerate a spell
from these tests.

### Reproduction

Set `src` to the absolute ai_duel example directory and use a fresh
working directory. Copy the archive's deck files, schedule.json, v115.json,
v121b.json, v122.json, gen.sh, mana.sh, league.py and real.py.
Build the native example from the
repository and place a copy named duel in that directory. The original
league runner used the filename duel2 for the build with mana scenarios.
Both modes are available in the current build.

```sh
export PYTHONPATH="$src"
ln -s duel duel2
bash gen.sh
bash mana.sh
python3 -B real.py 30
python3 -B "$src/train_defense.py" v115.json v123.json teach?.jsonl reserve?.jsonl --games real/0[012]?.jsonl > fit.json
for v in 115 121b 122 123; do
  ./duel defense test "v$v.json" v115.json 123600000 1600 > "test$v.jsonl"
  ./duel defense mana-test "v$v.json" v115.json 123800000 800 > "mana$v.jsonl"
  ./duel unified test "v$v.json" v115.json 123700000 1200 > "prowess$v.jsonl"
done
for mode in first two; do
  ./duel defense "$mode" v123.json v115.json 123600000 1600 > "$mode.jsonl"
  ./duel defense "mana-$mode" v123.json v115.json 123800000 800 > "mana$mode.jsonl"
done
./duel defense probe v115.json v115.json 123600000 800 > probe0.jsonl
./duel defense probe v115.json v115.json 123600800 800 > probe1.jsonl
./duel defense mana-probe v115.json v115.json 123800000 800 > probe2.jsonl
for v in 115 121b 122; do
  python3 -B league.py "$v"
done
python3 -B "$src/report_defense.py"
```

The run archive also supports an audit without rebuilding. From its root,
run `python3 -B src/report_defense.py` with PyTorch installed. This checks
the two-step choices against independent engine runs, validates the model
and deck hashes and matched seats, and recreates games.csv and results.json.
The generated panels use compiled Monastery Swiftspear in held-out play,
with a fixed v115 opponent. The constructed panels use separate test decks
and switch candidate seats on every deal. Pairing a game with its reverse
seat is essential when interpreting the league.

## v124 · Cantrip network challenger

This is a native experiment. Lobby selection and shipped weights stay unchanged.
The reference is Cantrip's [implemented network](https://github.com/cantrip-rs/cantrip-rs/blob/d7a0701c6f962ed7d0886d080f4aa5cb9e3159e9/ai/cantrip_ai/model.py)
and its [AI player plan](https://github.com/cantrip-rs/cantrip-rs/blob/d7a0701c6f962ed7d0886d080f4aa5cb9e3159e9/docs/ai-player-plan.md).
The run pins nine files, including Cantrip's Unlicense, by commit and SHA-256.
Cantrip sources live under the run directory. No upstream dependency is required
by the normal IronSmith build.

The serving checkpoint loads into the unmodified upstream Net with exactly
`Config(width=32, ffn=128)`. This retains four pre-norm layers, four heads,
full attention across non-padding tokens, the frozen 64-dimensional text table,
categorical and numeric projections, reference pointers, a masked option policy,
a seat value, life swing, death and per-card hand belief. The largest bucket has
128 tokens. Use `cantrip/network.py` to load checkpoints with their matching
`names.json`. The card vocabulary covers the public text of all five catalogs.
Deck splits hold out full mainboards, not card names.

The adapter builds Decklist observations with both starting lists, the private
view of the acting seat and the public state. The other hand supplies training
labels only, except for what the rules publicly reveal. Native tree nodes use
cloned IronSmith positions, sampled hands and shuffled libraries. A hypothetical
root must re-encode to the original observation. The host rejects attempts to
branch from the original hidden deal. Inference reads only the compact input.
Search uses belief-weighted sampling, one PUCT tree per accepted world, backup
from each acting seat and summed visits. With four worlds and four simulations
per world, training attempts six uncertain choices per game, evaluation three
per candidate game, starting on turn two. Other supported decisions use the
network directly. Expert self-play samples early moves from the visit counts.

IronSmith supplies a subset of decisions as Cantrip steps. These include ordinary
casts from hand, lands, passing, single targets, single cards, modes, small
number ranges, yes/no choices and per-creature decisions within candidate combat
plans. Existing code handles opening decisions, payment, complex choices and
unrepresentable states. The safe action filter, combat candidates, deck sampling,
lack of historical event tokens and incomplete keyword, reveal and special-state
fields are engine differences. Counters marked skipped count failed encodings
across both seats. They exclude choices that never reach the adapter.

Training uses teacher cross-entropy or normalized search visits, terminal
seat-value MSE, 0.2 times life-swing MSE plus death BCE, 0.5 times hand-belief
BCE when labeled and 0.5 times Q MSE for visited edges. Future labels use the
first recorded decision on a later turn or the terminal snapshot, which can be
sparse during expert play. Checkpoint selection minimizes validation loss on
the sixth deal of each training pair. The Q head is used only for training.
The exporter removes it and tests compare all four output tensors exactly on
the validation set. The report resamples complete two-seat deals for confidence
intervals. Each duel is an observation from this specific panel of decks.

### Reproduce the native run

Use Python 3.12 with numpy 2.1.3, torch 2.10.0 and zstandard 0.26.0.
Build the release dependencies from the repository root. Run the rest in a
fresh directory populated with train.json, focus.json, fresh.json, shifted.json,
red.json, schedule.json, v115.json and v123.json from the archive. The optional
upstream directory permits offline builds. Completed game files are reused on
restart, so give a different checkpoint or deck panel its own directory.

```sh
cargo build --locked --release -p ironsmith-engine --example ai_duel
src="$PWD/crates/ironsmith-engine/examples/ai_duel/cantrip"
cd "$RUN"
python3 -B "$src/build.py"
python3 -B "$src/rollouts.py"
python3 -B "$src/network.py" bootstrap.pt >fit.log
python3 -B "$src/search.py" bootstrap.pt 18 5
python3 -B "$src/network.py" v124.pt bootstrap.pt >refine.log
python3 -B "$src/export.py" v124.pt v124-serving.pt
python3 -B "$src/test_challenger.py"
python3 -B "$src/evaluate.py" v124.pt 115 3 58 5
python3 -B "$src/evaluate.py" v124.pt 115 0 58 5
python3 -B "$src/evaluate.py" v124.pt 123 3 12 2
python3 -B "$src/report.py"
```

For an audit without compilation, run `python3 -B src/cantrip/report.py` from
the archive root. It checks the upstream files, reloads the narrower model,
validates mainboard splits, seats and seeds, and recreates results.json and
games.csv. To build from the archived sources, pass the local release directory
to `src/cantrip/build.py --release`.

## v125 · Controlled size comparison

The native challenger scales Cantrip's four-layer, four-head transformer at widths 32, 64 and 144 with FFN width four times the model width. All three runs use the same frozen public text table, inherited from v124, and newly initialized trainable weights. The largest configuration is the upstream default. Every model sees the same training batches and the same held-out deals. The optimizer learning rate scales with the inverse square root of width. The serving checkpoint excludes the training-only Q head.

Use the v124 release dependencies, Python environment and upstream checksums above. The archive also includes the pinned source. Start from an empty run directory with v115.json, v124.pt (the v124 serving checkpoint), names.json, texts.json, train.json, schedule.json, focus.json, shifted.json, fresh.json, red.json and the upstream directory. From the repository root, with RUN set to that directory, run these commands.

```sh
src="$PWD/crates/ironsmith-engine/examples/ai_duel/cantrip"
cd "$RUN"
python3 -B "$src/build.py"
python3 -B "$src/volume.py" 192 5
python3 -B "$src/arena125.py" experts 48 2 16
python3 -B "$src/bridge125.py" 1
python3 -B "$src/test_scale125.py"
python3 -B "$src/scale125.py" 192 48 16
python3 -B "$src/bridge125.py" fit
python3 -B "$src/diagnose125.py"
python3 -B "$src/profile125.py"
for width in 32 64 144; do
  python3 -B "$src/arena125.py" "v125-$width.pt" 12 5
done
python3 -B "$src/measure125.py"
```

Completed shards and an optimizer checkpoint allow local restarts. Use a fresh directory for changes to data, schedule, or model configuration. The training process can overlap collection and waits for each required shard. It logs an input digest per update group. The archive contains the fitted models, the input panel and decision traces. From its root, run `shasum -a 256 --check SHA256SUMS` followed by `python3 -B src/cantrip/measure125.py` to audit without compilation. Use Python 3.12, numpy 2.1.3, torch 2.10.0 and zstandard 0.26.0. Regenerated training on another device may differ numerically.

### Observations and decisions

The adapter now represents recent public actions with Cantrip event IDs, exact known library positions, individually revealed cards, mulligans, monarch, speed, spell X and activated abilities. Hypothetical worlds preserve known positions and reject ambiguous known orderings. The later supplemental panel adds the alternative cast routes mapped in port.rs, back-face lands, supertypes and optional or multiple independent card, mode and target selections. It carries earlier picks through Cantrip's chosen-token input and validates target assignments. The upstream factor machine provides the step when the legal tokens match, preserving the engine's indexing. The supplemental adapter removes the incumbent's strategic hold filters from offered actions while preserving payment safeguards. After the search budget is consumed, the live actor asks for remaining moves directly to avoid replaying the preceding priority loop.

The study covers open-list duels in six constructed formats. Public event history uses eight recent supported events across the current and preceding turns. It is incomplete for unusual actions. Keyword and subtype fields, restricted mana, private searches, ordering, aggregate choices and combat plans remain limited by the IronSmith translation. The engine supplies mulligan strategy, auto-payment and fallback decisions. The three candidates use the full adapter for evaluation. For simple attacks and blocks the policy selects per creature. The engine tries changed joint declarations on a copy and retains the incumbent declaration when they fail. Multiple attack destinations, unusual blocking capacities and absent combat snapshots can still require the original plans. v124 plays through the original adapter with its original choice set and same three-root budget. v115 plays its frozen policy. These full-game comparisons include adapter and training differences relative to the older opponents.

### Supervision and evaluation

Each teacher shard contains six games. The sixth game of each of the first 48 shards is reserved for validation. The rest of the successful trajectories form the primary training pass. For self-play, frozen v124 guides both seats with the expanded observations, four sampled worlds and sixteen simulations per world. Up to six uncertain choices are searched per seat. The two refinement passes mix at most twelve uniformly sampled decisions per training game with six copies of each search example. A final shared pass uses the supplemental trajectories and three copies of the search examples. Targets and loss weights follow v124. Auxiliary labels spanning more than one turn are masked. A lower probability Brier score is better.

The 12 paired deals per opponent use new shuffle seeds, a broad deal per format and six Prowess deals. The tested full mainboards are disjoint from the training mainboards. Search uses four worlds and four simulations per world with a three-root budget for each neural player. Summaries count both seats of complete pairs. Draws count half. Unfinished pairs are retained for inspection and excluded from scores. The script also compares equal-seed score differences between model sizes by resampling whole deals.

## December 2026 · Evaluation protocol and plateau study

### Panels and stopping rule

Earlier comparisons used 96–236 games, often on lists that had also been
used for selection. Their intervals of ±4–8 points hid real 2–4 point
changes. [`panel.py`](panel.py) replaces them:

- `build` draws lists that no archived manifest or earlier panel used (by
  id and by exact mainboard), keeps one list per archetype name and requires
  every card to compile strictly. Each panel is used for evaluation only. A
  panel that drove a selection is retired. The first panel
  (`output/ai-panel-2026-12/panel.json`) became the IronSmith selection panel
  (`spellbench/lethal-decks.jsonl`), so later checks use `panel2.json`.
- `schedule` fixes the format round-robin, deck pairs and seeds up front.
- `run` plays every deal twice with seats swapped. `--h2h V115.json` plays
  two named controllers, for example `ironsmith` against
  `ironsmith:worlds=5,value=PATH`.
- `report` scores each deal as the candidate's mean over both games and adds
  a paired bootstrap interval and a GSPRT (H0 50%, H1 53%, α = β = 0.05,
  at least 100 deals). `--vs` reports the paired difference between two
  candidates on the same deals.

The planned 2,000-game ceiling was not needed: the sequential test decided
the main questions first.

### Results

| Question | Deals | Result |
| --- | ---: | --- |
| Guide Long vs v115 (fresh panel) | 206 | 56.1% [53.2, 59.0], SPRT H1 |
| Guide Long, 4 worlds vs 2 (paired) | 203 | +4.2 points [+1.5, +7.1], SPRT H1, 1.6× time |
| Guide Long, 8 worlds or one extra turn (paired) | 26–30 | no difference detected; stopped when IronSmith replaced Guide Long |
| Guide Long, value refit on 352 self-play games (paired) | 34 | −1.5 points [−7.4, +2.9] |
| IronSmith vs Ensemble (panel2) | 57 | 60.5% [54.4, 66.7] |
| IronSmith variants vs IronSmith (panel2) | 24–101 | no difference; see [Fresh-panel checks](spellbench/LETHAL.md#fresh-panel-checks-december-22) |

Search width mattered for Guide Long but not for IronSmith, whose Ace search
already confirms over three worlds. Refitting the value heads on self-play
outcomes (`cantrip/train_guide_value.py`, warm-started, early stopping on
games split by hash) improves held-out Brier score from 0.187 to 0.175.
In play it changes too few moves to measure: the search changes about 3.6
pilot moves per game, and the networks read about 7% of non-Pauper menus.

### Human games

Players can opt in under **Menu → Settings → Save my games to improve the
AI**. Finished local games are stored in the browser (IndexedDB, at most 500)
and can be exported as JSONL. They are uploaded only when the build sets
`VITE_GAME_RECORD_ENDPOINT`. A record holds the engine journal of that game:
decks, seed and every call. In `web/ui`,

```sh
node scripts/game-records.mjs report records.jsonl --decisions human.jsonl
```

replays each record, rejects any record whose replay diverges from its
recorded fingerprints, prints the AI's score against people per AI with a
Wilson interval, and writes each human decision with the menu offered.
`tests/game-records-replay.wasm.test.mjs` checks an exact replay.

### Frozen deck pilots

The v28–v93 archetype modules (burn, storm, faeries, wildfire, prison,
control, ramp, grave_plan, combo, venture, finishers, sequence, assembly)
are frozen. [`frozen_pilots.py`](frozen_pilots.py) and
`test_frozen_pilots.py` fail if one changes without updating the manifest,
if a new file carries a card-name table, or if `policy.rs` gains a new
per-deck plan switch. General improvements go through search and learned
evaluation, measured with `panel.py`.

### Reader: a learned policy that reads card text (December 23)

Basilisk's networks score only moves whose cards are in their 194-name
vocabulary (the eight Pauper decks), so they read about 7% of menus in other
formats. The reader ([`cantrip/reader.rs`](cantrip/reader.rs)) never sees a
name. Each legal move is described by 48 features of what it does (move kind,
zone, controller, types, power, toughness, mana value, tapped, token, and
so on) and by two 256-wide vectors of hashed words and word pairs of the
rules text of the card it touches and of the card that makes the move. The
card's own name is replaced by `~` before hashing. That rules text is the
compiler's canonical text (`card_text`), the same in native runs and in the
browser. A 224-feature board summary (the guide-long value features) comes
first. The scorer is a 784→128→64→1 MLP, and moves are softmaxed within a menu.

[`cantrip/train_reader.py`](cantrip/train_reader.py) fits it from menus
recorded in IronSmith self-play (`IRONSMITH_READER_RECORD=1`):

- Basilisk's blended logits as soft targets.
- Ace's first-world rollout values as a listwise target over the moves it searched.
- The pilot's move at weight 0.3.

The hashing in Python and in Rust is pinned by the `text_hash_matches_trainer` test.

Training used 274 games (56,421 menus) on the eight Pauper decks and the
training lists. `ai_duel card-texts DECKS.json` dumps the hashed texts. On
held-out games the reader picks Basilisk's top move 87% of the time, where
the pilot picks it 67% of the time.

The reader plugs into IronSmith through the bot knobs
(`ironsmith:reader=PATH,mode=N,conf=P`). Results against `ironsmith` on
`panel2` (lists never used in training, both seats, paired by deal):

| Mode | Deals | Score | 95% CI |
| --- | ---: | ---: | --- |
| reader answers every fallback menu (`mode=2,conf=0`) | 12 | 33.3% | [20.8, 45.8], stopped |
| reader answers when ≥50% sure (`mode=2,conf=50`) | 57 | 49.1% | [43.0, 54.4] |
| reader answers only menus no search compared (`mode=4,conf=50`) | 29 | 50.0% | [44.8, 55.2] |
| reader proposes its top 2 moves as Ace candidates (`mode=1`), development deals 0–199 | 110 | 54.5% | [50.9, 58.2] |
| **`mode=1`, retrained on compiled text, fresh deals 200–399** | **155** | **54.2%** | **[51.6, 57.1], SPRT H1** |

Playing the reader's move directly loses: it imitates its teachers, and
replacing the pilot without a check costs more than it gains. As a source of
candidates for Ace's rollouts it wins. Search now considers moves the pilot
never offered, on decks Basilisk cannot read, and keeps only those that win
rollouts. The cost is two more Ace candidates on those menus. Games
averaged 179 s in the confirmation run, which ran 8 workers, and about
100 s in the development run, which ran 3–6 workers. Those numbers are
not a clean speed comparison.

Measured on the same deals with 4 games in parallel and the machine under
heavy load, the reader costs 1.8× per decision: 2.2 s against 1.2 s per menu
over 9 and 8 games. Most of the time goes to the menus where Ace was already
searching.

IronSmith ships with it. `ironsmith-duel-ai/reader.bin` (r3) is embedded and
`mode=1` is the default, so the browser opponent and the `ironsmith` bot both
use it. `ironsmith:reader=off` gives the earlier IronSmith, and the other
policies (`ace`, `basilisk`, `guide-long`) leave it off unless `reader=` is
given.
