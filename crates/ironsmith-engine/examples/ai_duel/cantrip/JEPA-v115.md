# Learning when to depart from v115

The [follow-up with repeated hidden-card samples](JEPA-worlds.md) tests
which of these decisions still help when the unseen cards change.

The default rival for [jepa_league.py](jepa_league.py) is now the native
Lobby v115 checkpoint. This experiment leaves Lobby gameplay unchanged.
The [compact imitation model](JEPA-v125.md) scored 87–149 against v115.
Here the challenger starts with the teacher's decision and can replace it
once per game. An unmodified v115 player would score exactly 50% over
swapped seats on a deterministic complete pair.

## Result

**Keep v115.** Across 59 matchups, two shuffles each and both seats,
the challenger won 118 and lost 118. The matchup bootstrap gives a 95%
interval of 47.5% to 52.5%. All 236 games completed without errors or
draws. The challenger changed 74 of its 28,007 prompts. The other 162
games followed v115 throughout.

| Panel | W–L vs v115 | Changed moves | Loss to win | Win to loss | Same result |
| --- | ---: | ---: | ---: | ---: | ---: |
| Earlier shuffles | 58–60 | 40 | 1 | 2 | 37 |
| Fresh shuffles | 60–58 | 34 | 5 | 4 | 25 |
| Combined | 118–118 | 74 | 6 | 6 | 62 |

On the earlier shuffles the standalone compact model won 44 of 118.
Keeping the teacher available recovered 14 wins on net, but v115
self-play alone would have won 59. The experiment found no net gain
from replacing decisions. Both shuffles used the same deck matchups.

## Which decisions changed a winner?

All twelve changes reproduced in separate engine processes. The table
shows the challenger’s perspective. Seat numbering starts at zero.
The exact choice index, observation digest and estimate are in
`overrides.csv`. The public stack, battlefield, and both terminal
records are in `verified.json` under `replayed`.

| Shuffle | Seat | Format | Turn | v115 | Alternative | Result |
| ---: | ---: | --- | ---: | --- | --- | --- |
| 131301212 | 1 | Modern | 2 | Pass | Cast Solitude | Rescued |
| 131302121 | 0 | Legacy | 5 | Pass | Cast Daze | Rescued |
| 131303232 | 0 | Legacy | 7 | Attack | Hold back one attacker | Rescued |
| 131303838 | 1 | Vintage | 8 | Target Force of Will | Target Stock Up | Rescued |
| 131304747 | 0 | Modern | 3 | Pass | Cast Solitude | Rescued |
| 129503333 | 0 | Pauper | 5 | Pass | Cast Crop Rotation | Rescued |
| 129500101 | 0 | Pauper | 8 | Target Spell Pierce | Target Counterspell | Lost |
| 129501212 | 1 | Modern | 2 | Pass | Cast Solitude | Lost |
| 131302323 | 0 | Legacy | 7 | Pass | Cast Force of Will | Lost |
| 131303636 | 0 | Pauper | 3 | Pass | Cast Desperate Ritual | Lost |
| 131303737 | 1 | Pauper | 2 | Pass | Cast Lava Dart | Lost |
| 131304646 | 0 | Pauper | 9 | Pass | Cast Lava Dart | Lost |

The Solitude pair illustrates the problem. In the Scepter Chant mirror,
both turn-two choices came with the player's Meticulous Archive on the
stack and only lands visible on the battlefield. The model estimated
similar gains of 0.080 and 0.078. The two shuffles produced opposite
effects. Across four Lava Dart overrides, two cost wins and two left
the winner unchanged. For the attack decision the observation omitted
the object's name, so the replay identifies it by index.

These results attribute an outcome to one change for one shuffle with
v115 playing out the rest of each line. The continuations can consume
randomness differently. A single win does not establish a move's expected
value over hidden cards, different shuffles or stronger continuations.

### Two Legacy follow-ups

Each probe used 48 additional shuffles, with no failures. Neither
contributed to training, model selection or the 236 benchmark games.
The counts below use live stack objects only. An initial filter also
counted history events, which skipped some eligible prompts. Both
probes were rerun after correcting the filter and checking that it
recognized the two original positions.

| Change from pass | Opportunities | Rescued | Lost | Same |
| --- | ---: | ---: | ---: | ---: |
| Force of Will, opposing spell below mana value three | 30 | 2 | 5 | 23 |
| Force of Will, opposing spell at least mana value three | 26 | 5 | 7 | 14 |
| Of those, opposing Sneak Attack | 7 | 0 | 1 | 6 |
| Daze, own Brainstorm | 8 | 1 | 1 | 6 |

The original Force of Will training win on shuffle 131001616 did not
repeat against Sneak Attack. The Daze win on 131302121 had no net
advantage in the follow-up. Multiple opportunities can come from one
deal. Each is a separate change to an unmodified line.

## What the model learned

| Sample | Valid deals | Alternatives | Helped | Harmed | Same | Selected by model, helped / harmed / same |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Training, out-of-fold scores | 94 | 752 | 13 | 36 | 703 | 0 / 0 / 13 |
| Validation, new shuffles | 95 | 755 | 10 | 45 | 700 | 0 / 1 / 9 |

Two of 96 reference games in training and one of 96 in validation
failed when a planned mana ability became illegal. One validation game
had only three eligible prompts. All attempted alternatives completed.
Only eight training deals supplied the 13 positive labels. The chosen
margin of 0.05 avoided losses during calibration but missed every
validation improvement, including the turn-six attack with Emrakul,
the Aeons Torn on shuffle 131101616.

In a follow-up diagnostic, the model ranked a helpful alternative above
a harmful one in 48.4% of all comparisons between the 10 gains and 45
losses in validation. A matched tree ensemble using board features,
option descriptors, option count and the v125 logit difference scored
54.9%. It omitted the JEPA planner, critic and effect features together.
The comparisons reuse the same decisions, and the positive sample is
small. There is no demonstrated ranking benefit from these features here.
This diagnostic did not change the frozen player or select a new margin.

The next training experiment should collect repeated outcomes for
similar visible decisions, prioritizing positions with several credible
choices. Reserve new deck matchups for a final evaluation. The current
data give little support for making blanket changes by card name.

## What the training labels mean

[The collector](jepa_intervene.py) plays v115 on both sides of a training
deal. It selects up to eight prompts from turn two onward, sampling in
round-robin order among spell choice, targeting, attacking and blocking.
For priority, the alternative must cast a spell and v115 must have chosen
a spell or passed. Each replay uses the same decks, starting seed and
hidden information. It verifies the actor, turn, type of prompt, encoded
observation and v115 choice at every step through the intervention.
It changes one option and returns control to v115 on both sides. For
joint combat decisions the engine may keep the original declaration if
the proposed combination is illegal.

The label is the change in terminal points for the player making the
decision. A win gives one point, a draw half, a loss zero. An alternative
that wins a game v115 also won has zero gain. Failed reference games and
failed alternative lines contribute no labels. The collector also keeps
the first later-turn observation for the same seat, if available, for
future diagnostics. The model receives no replay outcomes, future
observations, hidden hand labels, deal seeds or deck indices as inputs.

## Training and play

[The challenger](jepa_advantage.py) uses the frozen compact JEPA planner,
v125-64 encoder, predictive critic and action-effect predictor. The new
model sees the current public and own-player features, the two proposed
options, differences in action scores, predicted effects and alignment
with the planner's goals. A 192-tree ensemble estimates the expected
positive and negative changes in game points. Their difference determines
the ranking. The training target is entirely terminal game results.
The ensemble is stored as numeric tensors and checked against scikit-learn
predictions. This research player requires the frozen models and the
engine's v115 proposal at inference. The standalone compact Rust binary
does not implement this policy.

For threshold selection, six folds group both training shuffles of each
deck pairing. Each candidate threshold is measured on predictions from
other folds, taking the first qualifying sampled alternative per seat.
Thresholds need at least 12 selections if any meet that condition. The
rule maximizes net gain, then minimizes harms, then prefers the smaller
margin. The threshold grid is 0.01, 0.025, 0.05, 0.075 and 0.10.
These calibration scores are exploratory. The model is then refit on all
training rows and frozen before validation.

The separate validation panel uses the same training deck pool with
different shuffles. It measures decisions on sampled alternatives. At
game time the player compares every supported legal alternative at each
eligible prompt. It takes the highest estimate at the first prompt that
clears the margin. It then follows v115 for the remainder of the game.
The numerical margin is a ranking threshold, not a calibrated win probability.

## Evaluation protocol

Use the 59 disjoint deck matchups defined in [the earlier study](JEPA-v125.md).
None of the 118 mainboards is in the v125 training schedule. Their status
in v115's older development history is unknown. Each panel has swapped
seats. The matched panel uses the earlier benchmark shuffles, and the
fresh panel uses different shuffles on those same matchups. The combined
interval averages both shuffles and both seats before resampling the 59
matchups 10,000 times. An engine error excludes the entire affected pair.

To attribute a result to a decision, an unmodified game supplies the
reference. Where both seats used an override, the runner plays a third
game with v115 on both sides. The audit checks that all gains and harms
account for the observed score relative to self-play. With
`--replay-changes`, a separate process reproduces each changed outcome
from the original shuffle. It checks the observation digest, recomputes
the intervention and verifies both terminal game records.

## Reproduce

Run in a prepared v125 directory from [the prior study](JEPA-v125.md).
Use the same Python dependencies plus scikit-learn for fitting. The run
used scikit-learn 1.8.0. Set `src` to this source directory, `out` to the
prior JEPA outputs, and `adv` to a new output directory. Use absolute paths.
The optional comparison with the previous policy requires a sibling
`jepa-v115` directory in the parent of `adv`.

```sh
set -eu
python3 -B "$src/test_jepa_advantage.py" -v
python3 -B "$src/jepa_intervene.py" "$adv/pairs"
python3 -B "$src/jepa_intervene.py" "$adv/more" --seed 131100000
python3 -B "$src/jepa_advantage.py" train "$adv/pairs" "$out/small/future-5.jepa" \
    "$out/critics/predict-5.critic" "$out/effects/latent.effect" "$adv/fit"
python3 -B "$src/jepa_advantage.py" validate "$adv/more" "$adv/fit"
python3 -B "$src/jepa_advantage.py" ablate "$adv/pairs" "$adv/more" "$adv/fit"
python3 -B "$src/jepa_league.py" "$adv/fresh" "$adv/fit/policy.adv" \
    --group unused --seed 131300000 --count 59
python3 -B "$src/jepa_league.py" "$adv/matched" "$adv/fit/policy.adv" \
    --group unused --seed 129500000 --count 59
python3 -B "$src/jepa_decisions.py" "$adv" --replay-changes
python3 -B "$src/jepa_responses.py" "$adv/force-check"
python3 -B "$src/jepa_responses.py" "$adv/daze-check" --daze
```

The first response check revisits a training observation on new shuffles
of the same two Legacy lists. It studies opportunities to cast Force of
Will when v115 passes and there is a single opposing spell on the stack.
It tries the first such response per seat and mana-value band in separate
replays. The bands are below three and at least three. This probe is
exploratory and separate from both fitting and the full-game benchmark.
The second check tests the first opportunity per seat to cast Daze when
the only spell on the stack is the player's own Brainstorm and v115 passes.
Both use 48 additional shuffles of the respective original matchup.
